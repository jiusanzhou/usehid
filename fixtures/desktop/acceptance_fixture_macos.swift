// Development-only desktop acceptance fixture; never used by normal tests.
import AppKit
import Foundation

let arguments = CommandLine.arguments
func option(_ name: String) -> String {
    guard let index = arguments.firstIndex(of: name), index + 1 < arguments.count else {
        fatalError("Missing required \(name)")
    }
    return arguments[index + 1]
}

let fixtureTitle = option("--title")
let readyPath = option("--ready")
let eventsPath = option("--events")
let commandsPath = option("--commands")
FileManager.default.createFile(atPath: commandsPath, contents: nil)
FileManager.default.createFile(atPath: eventsPath, contents: nil)

func jsonObject(_ object: Any) -> String {
    let data = try! JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
    return String(data: data, encoding: .utf8)!
}

let eventLock = NSLock()
func record(_ fields: [String: Any]) {
    eventLock.lock()
    defer { eventLock.unlock() }
    var fields = fields
    fields["title"] = fixtureTitle
    guard let handle = FileHandle(forWritingAtPath: eventsPath) else {
        FileManager.default.createFile(atPath: eventsPath, contents: nil)
        return record(fields)
    }
    defer { try? handle.close() }
    try! handle.seekToEnd()
    try! handle.write(contentsOf: Data((jsonObject(fields) + "\n").utf8))
}

final class FixtureWindow: NSWindow {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }
    override func sendEvent(_ event: NSEvent) {
        let point = contentView?.convert(event.locationInWindow, from: nil) ?? .zero
        switch event.type {
        case .leftMouseDown, .rightMouseDown, .otherMouseDown:
            var button = 1
            if event.type == .rightMouseDown { button = 3 }
            if event.type == .otherMouseDown { button = 2 }
            record(["kind": "button", "x": Int(point.x), "y": Int(point.y), "button": button])
        case .leftMouseUp, .rightMouseUp, .otherMouseUp:
            record(["kind": "button_release", "x": Int(point.x), "y": Int(point.y)])
        case .keyDown, .keyUp:
            record([
                "kind": event.type == .keyDown ? "key" : "key_release",
                "key": event.charactersIgnoringModifiers ?? "",
                "char": event.characters ?? "",
            ])
        case .scrollWheel:
            record(["kind": "scroll", "delta": Int(event.scrollingDeltaY)])
        default:
            break
        }
        super.sendEvent(event)
    }
}

final class FixtureController: NSObject, NSApplicationDelegate, NSWindowDelegate {
    var window: FixtureWindow!
    var primary: NSButton!
    var entry: NSTextField!
    var output: NSTextField!
    let counts = NSMutableDictionary(dictionary: ["primary": 0, "duplicate": 0])
    var commandLines = 0

    func applicationDidFinishLaunching(_ notification: Notification) {
        window = FixtureWindow(
            contentRect: NSRect(x: 120, y: 500, width: 480, height: 320),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = fixtureTitle
        window.delegate = self
        window.isReleasedWhenClosed = false

        let content = NSView()
        content.wantsLayer = true
        content.layer?.backgroundColor = NSColor(red: 32 / 255, green: 36 / 255, blue: 44 / 255, alpha: 1).cgColor
        window.contentView = content
        for (frame, color) in [
            (NSRect(x: 32, y: 168, width: 128, height: 88), NSColor.systemRed),
            (NSRect(x: 192, y: 168, width: 128, height: 88), NSColor.systemGreen),
            (NSRect(x: 352, y: 168, width: 96, height: 88), NSColor.systemBlue),
        ] {
            let view = NSView(frame: frame)
            view.wantsLayer = true
            view.layer?.backgroundColor = color.cgColor
            content.addSubview(view)
        }
        let title = label("useHID test-owned fixture", frame: NSRect(x: 130, y: 84, width: 240, height: 24))
        content.addSubview(title)
        primary = NSButton(frame: NSRect(x: 24, y: 126, width: 112, height: 32))
        primary.title = "Run"
        primary.bezelStyle = .rounded
        primary.target = self
        primary.action = #selector(runAction(_:))
        content.addSubview(primary)
        entry = NSTextField(frame: NSRect(x: 188, y: 126, width: 224, height: 28))
        entry.placeholderString = "Input"
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(entryTextDidChange(_:)),
            name: NSTextField.textDidChangeNotification,
            object: entry
        )
        content.addSubview(entry)
        for x in [24, 144] {
            let duplicate = NSButton(frame: NSRect(x: CGFloat(x), y: 18, width: 96, height: 32))
            duplicate.title = "Duplicate"
            duplicate.target = self
            duplicate.action = #selector(duplicateAction(_:))
            content.addSubview(duplicate)
        }
        output = label("ready", frame: NSRect(x: 268, y: 24, width: 200, height: 24), alignment: .left)
        content.addSubview(output)
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        window.makeFirstResponder(entry)
        Timer.scheduledTimer(withTimeInterval: 0.025, repeats: true) { [weak self] _ in
            self?.applyCommands()
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
            let ready = [
                "pid": String(ProcessInfo.processInfo.processIdentifier),
                "title": fixtureTitle,
                "native_id": String(self?.window.windowNumber ?? 0),
                "geometry": self.map { NSStringFromRect($0.window.frame) } ?? "",
            ]
            try! Data(jsonObject(ready).utf8).write(to: URL(fileURLWithPath: readyPath))
        }
    }

    func label(_ text: String, frame: NSRect, alignment: NSTextAlignment = .center) -> NSTextField {
        let label = NSTextField(labelWithString: text)
        label.frame = frame
        label.textColor = .white
        label.alignment = alignment
        return label
    }

    func appAction(_ control: String) {
        let count = (counts[control] as! Int) + 1
        counts[control] = count
        output.stringValue = "\(control):\(count)"
        record([
            "kind": "app_action",
            "control": control,
            "count": count,
            "entry": entry.stringValue,
            "output": output.stringValue,
        ])
    }

    @objc func runAction(_ sender: NSButton) { appAction("primary") }
    @objc func duplicateAction(_ sender: NSButton) { appAction("duplicate") }

    @objc func entryTextDidChange(_ notification: Notification) {
        output.stringValue = entry.stringValue
        record(["kind": "app_text", "control": "entry", "value": entry.stringValue, "output": output.stringValue])
    }

    func windowDidBecomeKey(_ notification: Notification) { record(["kind": "focus_in"]) }
    func windowDidResignKey(_ notification: Notification) { record(["kind": "focus_out"]) }
    func windowDidResize(_ notification: Notification) {
        record(["kind": "configure", "width": Int(window.frame.width), "height": Int(window.frame.height)])
    }
    func windowWillClose(_ notification: Notification) {
        record(["kind": "close"])
        NSApp.terminate(nil)
    }

    func applyCommands() {
        guard let text = try? String(contentsOfFile: commandsPath, encoding: .utf8) else { return }
        let lines = text.split(separator: "\n", omittingEmptySubsequences: true).map(String.init)
        guard lines.count >= commandLines else {
            commandLines = lines.count
            return
        }
        for line in lines[commandLines...] {
            guard let data = line.data(using: .utf8),
                  let command = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let kind = command["kind"] as? String else {
                commandLines = lines.count
                return
            }
            switch kind {
            case "rename": primary.title = command["name"] as! String
            case "move":
                var frame = primary.frame
                frame.origin = NSPoint(x: command["x"] as! Int, y: command["y"] as! Int)
                primary.frame = frame
            case "destroy": primary.removeFromSuperview()
            default: continue
            }
            record(["kind": "fixture_control", "operation": command])
        }
        commandLines = lines.count
    }
}

signal(SIGTERM) { _ in exit(0) }
let application = NSApplication.shared
let controller = FixtureController()
application.delegate = controller
application.setActivationPolicy(.regular)
application.run()
