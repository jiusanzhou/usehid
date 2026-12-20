# 🎮 useHID

> Cross-platform virtual HID device library for AI agents

[![Crates.io](https://img.shields.io/crates/v/usehid.svg)](https://crates.io/crates/usehid)
[![PyPI](https://img.shields.io/pypi/v/usehid.svg)](https://pypi.org/project/usehid/)
[![npm](https://img.shields.io/npm/v/usehid.svg)](https://www.npmjs.com/package/usehid)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-lightgrey.svg)](#platform-support)

**useHID** lets AI agents control computers like humans do — moving the mouse, typing on the keyboard, pressing gamepad buttons, taking screenshots, and reading UI elements. Built in Rust with bindings for Python, TypeScript, and Go.

```python
from usehid import AgentHID

agent = AgentHID()
agent.execute({"action": "key_combo", "modifiers": ["cmd"], "key": "space"})
agent.execute({"action": "type", "text": "Google Chrome"})
agent.execute({"action": "key_press", "key": "enter"})
```

---

## ✨ Features

- 🖱️ **Virtual Mouse** — Move, click, double-click, drag, scroll
- ⌨️ **Virtual Keyboard** — Type text, press keys, key combinations
- 🎮 **Virtual Gamepad** — Joysticks, buttons, triggers
- 📸 **Screenshot** — Capture full screen or regions as PNG
- 🔍 **Image Matching** — Grayscale NCC with multi-scale, masks, NMS, and logical coordinates
- ⏱️ **Deterministic Waits** — Synchronous window, element, and image polling with stable timeouts
- ✅ **Pure Validation** — Statically validate any Agent request without input, capture, enumeration, or sleeps
- 🧭 **Runtime Capabilities & Preflight** — Discover backends, permissions, and current targets before acting
- 👁️ **Scoped State Snapshots** — Observe displays, windows, cursor, bounded accessibility trees, and budgeted capture
- 🎯 **Fresh Semantic Targets** — Unique, window-scoped element resolution for targeted click and click-focus-then-type
- 🧾 **Reliable Actions** — Preconditions, submission/verification/cleanup receipts, cooperative cancellation, and busy protection
- 🖥️ **Multi-display Geometry** — Opaque display IDs, negative origins, DPI-aware capture metadata
- 🪟 **Window Management** — List, focus, minimize, maximize, move, resize, and close native windows
- 🌳 **UI Tree / Accessibility** — Read the OS accessibility tree (elements, roles, bounds)
- 🤖 **Agent-Ready API** — Simple JSON interface for LLM agents
- 🦀 **Pure Rust Core** — Safe, fast, zero-copy where possible
- 🐍 **Multi-language** — Python, TypeScript, Go bindings

---

## 🚀 Quick Start

### For AI Agents (Recommended)

The `AgentHID` class provides a JSON-based interface perfect for LLM tool-calling:

```python
from usehid import AgentHID

agent = AgentHID()

# Query screen info
result = agent.execute({"action": "size"})        # Returns: {width: 1920, height: 1080}
result = agent.execute({"action": "position"})    # Returns: {x: 100, y: 200}

# Screenshot
result = agent.execute({"action": "screenshot"})  # Returns: {data: "<base64 PNG>"}
result = agent.execute({"action": "screenshot_region", "x": 0, "y": 0, "width": 400, "height": 300})

# UI Tree (Accessibility)
result = agent.execute({"action": "get_ui_tree", "depth": 3})  # Returns: {tree: {role, title, children, ...}}
result = agent.execute({"action": "find_ui_element", "role": "AXButton", "title": "Submit"})

# Mouse actions
agent.execute({"action": "mouse_move_to", "x": 500, "y": 300})  # Absolute move
agent.execute({"action": "mouse_move", "x": 100, "y": 50})      # Relative move
agent.execute({"action": "mouse_click", "button": "left"})
agent.execute({"action": "mouse_drag_to", "x": 600, "y": 400})  # Drag to position
agent.execute({"action": "mouse_scroll", "delta": -3})

# Keyboard actions
agent.execute({"action": "type", "text": "Hello, World!"})
agent.execute({"action": "key_press", "key": "enter"})
agent.execute({"action": "key_combo", "modifiers": ["ctrl", "shift"], "key": "s"})
```

### State + Action Engine

Use the same synchronous JSON API to inspect readiness, observe state, and execute with explicit preconditions and receipts:

```python
capabilities = agent.execute({"action": "capabilities"})
preflight = agent.execute({
    "action": "preflight",
    "request": {"action": "window_move", "id": "42", "x": 160, "y": 140},
})
observed = agent.execute({
    "action": "observe",
    "scope": {"displays": True, "windows": True, "cursor": True},
})
acted = agent.execute({
    "action": "act",
    "action_id": "move-fixture-1",
    "request": {"action": "window_move", "id": "42", "x": 160, "y": 140},
    "preconditions": {"state_version": observed["snapshot"]["state_version"]},
    "verify": {"window": {"id": "42", "exists": True}},
})
# From another thread/handle while the act is active:
cancelled = agent.execute({"action": "cancel", "action_id": "move-fixture-1"})
```

Snapshots are independently queried, not an atomic view of the desktop. `state_version` is scoped to one `AgentHID` instance. `click` and `type` accept a fresh, window-scoped semantic `target` as well as their existing coordinate and focused-input forms:

```python
agent.execute({
    "action": "act",
    "action_id": "semantic-fixture-1",
    "request": {
        "action": "click",
        "target": {"window_id": "42", "role": "button", "name": "Run"},
    },
})
agent.execute({
    "action": "type",
    "text": "fixture-typed",
    "target": {"window_id": "42", "role": "text_field", "name": "Input"},
})
```

A target requires a native `window_id` and at least one exact role/name/value/description/native-role selector. `click.target` is mutually exclusive with `x`/`y`. Every action resolves a unique element again; stale, duplicate, truncated, disabled, and off-display targets emit no input. Targeted typing moves absolutely, left-clicks to focus, then types — it does not clear or replace text. `double_click`, drag, scroll, and key-down do not accept targets. These actions require the independent `element_target` capability (macOS AX / Windows UIA); Linux is explicitly unsupported.

Action receipts distinguish backend submission from target verification; `emitted` or `submitted` does not prove the application processed the input. Cancellation and the nonblocking mutation gate are process-local and cooperative. See [the Agent API specification](docs/AGENT_API_SPEC.md) for capture budgets, accessibility limits, verification, cleanup, and binding-specific cancellation boundaries.

### Rust job session

Rust callers can schedule the same JSON requests without adding an async runtime:

```rust
use std::time::Duration;
use usehid::{AgentSession, EventCursor, JobStatus};

let session = AgentSession::new();
let job = session.submit(r#"{"action":"capabilities"}"#)?;
let snapshot = session.wait_for(job, Some(Duration::from_secs(5)))?;
if snapshot.status.is_terminal() && snapshot.status != JobStatus::Cancelled {
    let receipt = session.result(job)?; // Preserves the original AgentResult.
}
let events = session.next_event(EventCursor(0), Some(Duration::ZERO))?;
session.close()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Each session owns one `AgentHID` on a dedicated, joined worker. Jobs are FIFO, and accepted/started/terminal events have bounded replay and explicit TTL. `submit` means queued, not validated or submitted. `wait_for` timeout does not cancel; queued cancellation has no synthetic result, while running cancellation delegates to the active core `action_id`. `close` rejects new work, cancels queued jobs, waits for running cleanup, and joins the worker. Session workers still share the process-wide nonblocking mutation gate. FFI/Go, Python asyncio, Node async, and persistent CLI sessions are not implemented yet.

### Direct Functions (Python)

```python
import usehid

# Screen info
width, height = usehid.size()       # Get screen dimensions
x, y = usehid.position()            # Get mouse position
usehid.move_to(500, 300)            # Move mouse to absolute position

# Screenshot
png_bytes = usehid.screenshot()              # Full screen → PNG bytes
png_bytes = usehid.screenshot_region(0, 0, 800, 600)  # Region → PNG bytes

# Accessibility / UI Tree
tree = usehid.get_ui_tree(depth=3)           # Returns dict with role, title, children, bounds...
elements = usehid.find_ui_element(role="AXButton")  # Find matching elements
```

### Direct Device Control

For more control, use the device classes directly:

```python
from usehid import Mouse, Keyboard

mouse = Mouse()
mouse.move_by(100, 50)
mouse.click("left")
mouse.drag(200, 100)   # Drag by relative offset
mouse.scroll(-3)

keyboard = Keyboard()
keyboard.type_text("Hello!")
keyboard.combo(["cmd"], "s")  # Cmd+S to save
```

---

## 📋 Supported Actions

### Screen/Query

| Action | Parameters | Returns | Description |
|--------|------------|---------|-------------|
| `size` | — | `width`, `height` | Get screen dimensions |
| `position` | — | `x`, `y` | Get current mouse position |

### Screenshot

| Action | Parameters | Returns | Description |
|--------|------------|---------|-------------|
| `display_list` | — | `displays` | Enumerate displays with global logical bounds |
| `screenshot` | `display`? | `data` (base64 PNG), `capture` | Capture the default screen or selected display |
| `screenshot_region` | `x`, `y`, `width`, `height` | `data` (base64 PNG), `capture` | Capture a global logical screen region |

**Usage:**
```python
# Full screen
result = agent.execute({"action": "screenshot"})
png_base64 = result["data"]

# Region
result = agent.execute({"action": "screenshot_region", "x": 100, "y": 100, "width": 400, "height": 300})
```

**Platform backends:** macOS (CGDisplayCreateImage / CGWindowListCreateImage), Linux (ImageMagick `import`), Windows (DPI-aware GDI BitBlt). `capture` records the actual display ID, logical bounds, and PNG pixel dimensions; default capture behavior remains primary display on macOS/Windows and the X11 root desktop on Linux.

### Image Matching and Window Management

| Action | Parameters | Returns | Description |
|--------|------------|---------|-------------|
| `find_image` | `template`, `threshold`?, `region`? or `display`?, `scales`?, `mask`?, `max_matches`?, `nms_threshold`?, `diagnostics`? | `found`, best-match fields, `matches`?, `capture`, `diagnostics`? | Match a Base64 PNG template in a screenshot |
| `window_list` | — | `windows` | Enumerate native windows |
| `window_focus` / `window_minimize` / `window_maximize` / `window_close` | `id` or `title` | — | Modify the selected window |
| `window_move` | `id` or `title`, `x`, `y` | — | Move the selected window |
| `window_resize` | `id` or `title`, `width`, `height` | — | Resize the selected window |

Template matching uses normalized grayscale NCC with optional bilinear scales, independent binary masks, multi-result NMS, diagnostics, and bounded resource use. Defaults remain single-scale and best-only; rotation and feature-point recognition are not provided. Results use logical screen coordinates, including Retina scaling and region offsets. Window titles are exact matches; ambiguous titles must be replaced with a native window `id`. Linux window management supports X11/XWayland only. See [the Agent API specification](docs/AGENT_API_SPEC.md) for the complete contract and limits.

### Validation and Deterministic Waits

| Action | Parameters | Returns | Description |
|--------|------------|---------|-------------|
| `validate` | `request` | `valid` | Parse and statically prepare a nested request without desktop side effects |
| `wait_for` | bounded `condition`, timing?, `diagnostics`? | `diagnostics`? | Wait for composed window/element/image/cursor conditions |
| `wait_for_window` | `id` or `title`, timing? | one-element `windows` | Wait for a unique native window |
| `wait_for_element` | `role`?, `title`?, timing? | `elements` | Wait for any matching accessibility element |
| `wait_for_image` | image matching parameters, timing? | image match fields | Recapture and match until the image appears |

```python
# Pure preflight: does not move the pointer or click.
result = agent.execute({"action": "validate", "request": {"action": "click", "x": 100, "y": 200}})

# Read-only synchronous polling; default timeout=5000ms and poll=100ms.
result = agent.execute({"action": "wait_for_window", "title": "Editor", "timeout_ms": 3000, "diagnostics": True})

# Conditions support bounded all/any/not composition.
result = agent.execute({
    "action": "wait_for",
    "condition": {"all": [
        {"window": {"id": "42", "title": "Fixture"}},
        {"element": {"target": {"window_id": "42", "role": "button", "name": "Run"}}},
    ]},
})
```

Conditions use three-valued matching: duplicate matches can prove presence, but a truncated search cannot prove absence and `not` never turns indeterminate into success. Timeout waiting for a condition returns `error:"timeout"`; using the same condition as `act.verify.condition` returns `verification_failed` and preserves the submission receipt. Condition polling does not advance `state_version`. Scoped semantic element conditions require macOS Accessibility or Windows UIA; Linux currently reports the element resolver as unsupported.

Standalone wait timeouts return `success:false` and `error:"timeout"`; backend, permission, and ambiguous-window errors return immediately. Wait diagnostics contain `attempts` and `elapsed_ms`. Validation shares normal execution's parsing and static checks but never creates devices, reads the desktop, captures images, or sleeps.

### Accessibility / UI Tree

| Action | Parameters | Returns | Description |
|--------|------------|---------|-------------|
| `get_ui_tree` | `depth`?, `app`? | `tree` (UIElement) | Get accessibility tree from focused/named window |
| `find_ui_element` | `role`?, `title`? | `elements` (UIElement[]) | Find matching elements in the focused window |

**UIElement structure:**
```json
{
  "role": "AXButton",
  "title": "Submit",
  "value": null,
  "description": "Submit the form",
  "bounds": {"x": 200, "y": 150, "width": 80, "height": 32},
  "children": [],
  "actions": ["AXPress"]
}
```

**Usage:**
```python
# Get full UI tree (depth-limited)
result = agent.execute({"action": "get_ui_tree", "depth": 3})
tree = result["tree"]

# Get UI tree for a specific app
result = agent.execute({"action": "get_ui_tree", "app": "Safari"})

# Find all buttons
result = agent.execute({"action": "find_ui_element", "role": "AXButton"})
buttons = result["elements"]

# Find element by title
result = agent.execute({"action": "find_ui_element", "title": "Save"})
```

**Platform backends:** macOS (AXUIElement API), Linux (xdotool), Windows (UI Automation)

> ⚠️ Requires **Accessibility** permissions on macOS (System Settings → Privacy & Security → Accessibility)

### Mouse

| Action | Parameters | Description |
|--------|------------|-------------|
| `mouse_move` | `x`, `y`, `duration`?, `tween`? | Move by relative offset |
| `mouse_move_to` | `x`, `y`, `duration`?, `tween`? | Move to absolute position |
| `mouse_click` | `button`? | Click (left/right/middle) |
| `mouse_double_click` | `button`? | Double click |
| `mouse_down` | `button`? | Press and hold |
| `mouse_up` | `button`? | Release |
| `mouse_scroll` | `delta` | Scroll wheel (+up/-down) |
| `mouse_drag` | `x`, `y`, `button`?, `duration`?, `tween`? | Drag by relative offset |
| `mouse_drag_to` | `x`, `y`, `button`?, `duration`?, `tween`? | Drag to absolute position |

### Keyboard

| Action | Parameters | Description |
|--------|------------|-------------|
| `type` | `text`, `interval`? | Type a string (interval in ms) |
| `key_press` | `key` | Press and release a key |
| `key_down` | `key` | Press and hold |
| `key_up` | `key` | Release |
| `key_combo` | `modifiers[]`, `key` | Key combination |

**Supported modifiers:** `ctrl`, `shift`, `alt`, `cmd`/`meta`/`win`

**Supported keys:** `a-z`, `0-9`, `enter`, `escape`, `backspace`, `tab`, `space`, `up`, `down`, `left`, `right`, `home`, `end`, `pageup`, `pagedown`, `delete`, `insert`, `f1-f12`

### Tween Functions

For smooth movement animations, use the `tween` parameter:

| Tween | Description |
|-------|-------------|
| `linear` | Constant speed (default if duration=0) |
| `ease_in` / `ease_in_quad` | Slow start |
| `ease_out` / `ease_out_quad` | Slow end |
| `ease_in_out` / `ease_in_out_quad` | Slow start and end (default) |
| `ease_in_cubic` | Cubic slow start |
| `ease_out_cubic` | Cubic slow end |
| `ease_in_out_cubic` | Cubic slow start and end |
| `ease_out_elastic` | Elastic bounce effect |
| `ease_out_bounce` | Bounce effect |

### Failsafe

Emergency stop mechanism - moving mouse to any screen corner triggers failsafe and blocks further actions.

| Action | Returns | Description |
|--------|---------|-------------|
| `failsafe_status` | `enabled`, `triggered` | Check failsafe state |
| `failsafe_enable` | — | Enable failsafe (default) |
| `failsafe_disable` | — | Disable failsafe |
| `failsafe_reset` | — | Reset triggered state |

**Usage:**
```python
# Check status
result = agent.execute({"action": "failsafe_status"})
# {success: true, enabled: true, triggered: false}

# If triggered, reset to continue
agent.execute({"action": "failsafe_reset"})

# Disable for specific operations (use with caution!)
agent.execute({"action": "failsafe_disable"})
# ... operations ...
agent.execute({"action": "failsafe_enable"})
```

### Gamepad

| Action | Parameters | Description |
|--------|------------|-------------|
| `gamepad_press` | `button` | Press button |
| `gamepad_release` | `button` | Release button |
| `gamepad_left_stick` | `x`, `y` | Left stick (0-255) |
| `gamepad_right_stick` | `x`, `y` | Right stick (0-255) |
| `gamepad_triggers` | `left`, `right` | Triggers (0-255) |

**Buttons:** `a`, `b`, `x`, `y`, `lb`, `rb`, `back`, `start`, `guide`, `left_stick`, `right_stick`, `dpad_up`, `dpad_down`, `dpad_left`, `dpad_right`

---

## 🖥️ Platform Support

| Platform | Mouse | Keyboard | Gamepad | Screenshot | UI Tree | Backend |
|----------|:-----:|:--------:|:-------:|:----------:|:-------:|---------|
| **macOS** | ✅ | ✅ | ⚠️ | ✅ | ✅ | CGEvent / CoreGraphics / AXUIElement |
| **Linux** | ✅ | ✅ | ✅ | ✅ | ⚠️ | uhid / ImageMagick / xdotool |
| **Windows** | ✅ | ✅ | ⚠️ | ✅ | ✅ | SendInput / GDI / UI Automation |

> ⚠️ Gamepad notes:
> - macOS: Requires code signing with `com.apple.developer.hid.virtual.device` entitlement
> - Windows: Requires [ViGEmBus](https://github.com/ViGEm/ViGEmBus) driver

Template matching is available on all three desktop platforms. Native window management uses CGWindow + Accessibility on macOS, Win32 on Windows, and X11/XWayland on Linux; native Wayland window control is not currently supported. Node and Go currently expose the synchronous `AgentHID` JSON API rather than every direct device wrapper available in Rust and Python.

### macOS Permissions

useHID requires **Accessibility** permissions for HID control and UI tree access:

1. Go to **System Settings → Privacy & Security → Accessibility**
2. Add your terminal app or the application using useHID

> Screenshot capture requires **Screen Recording** permission on modern macOS.
> UI Tree / Accessibility and window modification features require Accessibility permission.

### Windows

Mouse and keyboard use Win32 `SendInput`. Windows security boundaries still apply: controlling elevated applications may require matching privileges, and UI Automation or window operations can be denied by the target application or system policy.

---

## 📦 Installation

### Rust

```toml
[dependencies]
usehid = "0.2"
```

### Python

```bash
pip install usehid
```

### TypeScript / Node.js

```bash
npm install usehid
```

### Go

The Go binding uses CGO and requires the Rust `usehid-ffi` static library at build time. From a source checkout:

```bash
cargo build --release -p usehid-ffi
cd usehid-go
CGO_LDFLAGS="-L../target/release" go test ./...
```

See [the Go binding documentation](usehid-go/README.md) for importing the module, platform link flags, and library discovery in downstream projects.

---

## 🧪 Examples

### Practical Desktop Applications

Three focused tools solve everyday desktop problems: save and restore a multi-window work layout, rescue windows lost after a display disconnect, and create a local PNG + geometry manifest for desktop bug reports. Window-changing operations are dry-run by default and require explicit native IDs plus `--execute`.

```bash
cargo run -p usehid --example workspace_layout -- list
cargo run -p usehid --example rescue_windows -- list
cargo run -p usehid --example capture_evidence -- \
  --region 0 0 640 480 --output-dir desktop-evidence
```

See [the practical example guide](usehid-core/examples/README.md) for save/restore commands, display selection, failure semantics, and privacy boundaries.

### Test-Owned Browser Loopback (Agent Test)

```bash
USEHID_BROWSER_ACCEPTANCE=I_AUTHORIZE_ISOLATED_BROWSER_CHANGES \
cargo run -p usehid --example agent_browse
```

This explicitly authorized example starts two separate Chrome/Chromium app windows with temporary profiles, never an existing user browser. It targets a loopback form, verifies the typed value and submitted output, independently confirms the HTTP POST, then proves that an intentionally wrong verifier returns `verification_failed` without erasing the emitted receipt.

Set `USEHID_BROWSER_BINARY` to an installed Chrome/Chromium executable when automatic discovery cannot find one. This is an acceptance harness, not a production browser launcher; Linux only runs the explicit element-targeting-unsupported assertion without starting a browser. See [the test-owned acceptance guide](usehid-core/examples/README.md#test-owned-acceptance) for the ignored-test command and isolation boundaries.

### Basic Mouse Control

```bash
cargo run --release -p usehid --example mouse
```

### Keyboard Typing

```bash
cargo run --release -p usehid --example keyboard
```

### Screenshot Capture

```bash
cargo run --release -p usehid --example screenshot
```

### UI Tree (Accessibility)

```bash
cargo run --release -p usehid --example ui_tree
```

---

## 🏗️ Architecture

```
usehid/
├── usehid-core/          # Rust core library
│   ├── src/
│   │   ├── lib.rs            # Public API
│   │   ├── mouse.rs          # Virtual mouse
│   │   ├── keyboard.rs       # Virtual keyboard
│   │   ├── gamepad.rs        # Virtual gamepad
│   │   ├── screenshot.rs     # Screenshot capture (PNG)
│   │   ├── accessibility.rs  # UI tree / accessibility API
│   │   ├── agent.rs          # JSON API for agents
│   │   ├── screen.rs         # Screen info & mouse position
│   │   ├── failsafe.rs       # Emergency stop mechanism
│   │   ├── tween.rs          # Smooth animation functions
│   │   ├── hid.rs            # HID report descriptors
│   │   └── platform/         # Platform backends
│   │       ├── macos/        # CGEvent + IOHIDUserDevice
│   │       ├── linux.rs      # uhid
│   │       └── windows.rs
│   └── examples/
├── usehid-python/            # Python bindings (PyO3)
├── usehid-node/              # Node.js bindings (napi-rs)
├── usehid-ffi/               # Versioned C ABI for native consumers
└── usehid-go/                # Go bindings (CGO)
```

---

## 🔧 Building from Source

```bash
# Clone the repository
git clone https://github.com/jiusanzhou/usehid
cd usehid

# Build the core library
cargo build --release

# Run tests
cargo test

# Build Python bindings
cd usehid-python
maturin develop --release
```

---

## 🤖 OpenClaw Integration

useHID can be integrated with [OpenClaw](https://github.com/openclaw/openclaw) to give AI agents full control over your computer.

### Quick Setup

1. **Install useHID:**
```bash
pip install usehid
```

2. **Grant Permissions (macOS):**
System Preferences → Security & Privacy → Privacy → Accessibility

3. **Copy the skill to OpenClaw:**
```bash
cp -r skills/usehid ~/.openclaw/skills/
```

4. **Use it:**
```
You: Click the Chrome icon on the dock
OpenClaw: [executes mouse_click at dock position]

You: Type "github.com" and press enter  
OpenClaw: [types text and presses enter]

You: Scroll down slowly
OpenClaw: [executes mouse_scroll multiple times]
```

### Example Commands

| User Request | useHID Action |
|--------------|---------------|
| "Click here" | `{"action": "mouse_click"}` |
| "Type hello world" | `{"action": "type", "text": "hello world"}` |
| "Press Enter" | `{"action": "key_press", "key": "enter"}` |
| "Save the file" | `{"action": "key_combo", "modifiers": ["cmd"], "key": "s"}` |
| "Scroll down" | `{"action": "mouse_scroll", "delta": -3}` |
| "Take a screenshot" | `{"action": "screenshot"}` |
| "What's on screen?" | `{"action": "get_ui_tree", "depth": 2}` |
| "Find the Submit button" | `{"action": "find_ui_element", "role": "AXButton", "title": "Submit"}` |
| "Select all and copy" | Two actions: Cmd+A then Cmd+C |

See [skills/usehid/SKILL.md](skills/usehid/SKILL.md) for full documentation.

---

## 🤝 Use Cases

- **AI Agents** — Let LLMs control desktop applications
- **Browser Automation** — Alternative to browser-specific APIs
- **Game Bots** — Gamepad simulation for testing
- **Accessibility Tools** — Alternative input methods
- **Testing** — Automated UI testing without browser dependencies

---

## 🔄 Comparison with Other Libraries

### Why useHID?

| Feature | useHID | PyAutoGUI | enigo | autopilot-rs | RobotGo |
|---------|:------:|:---------:|:-----:|:------------:|:-------:|
| **Agent-Ready JSON API** | ✅ | ❌ | ❌ | ❌ | ❌ |
| **Failsafe (Emergency Stop)** | ✅ | ✅ | ❌ | ❌ | ❌ |
| **Multi-language Bindings** | Rust/Python/Node/Go | Python | Rust | Rust | Go |
| **Gamepad Support** | ✅ | ❌ | ❌ | ❌ | ❌ |
| **Smooth Tween Animations** | ✅ (10+ functions) | ✅ | ❌ | ❌ | ✅ |
| **True HID-level Simulation** | ✅ (Linux uhid) | ❌ | ❌ | ❌ | ❌ |
| **Zero C Dependencies** | ✅ (macOS/Windows) | ❌ | ❌ (libxdo) | ❌ | ❌ (CGO) |
| **Screenshot** | ✅ | ✅ | ❌ | ✅ | ✅ |
| **UI Tree / Accessibility** | ✅ | ❌ | ❌ | ❌ | ❌ |
| **Image Recognition** | ✅ (multi-scale + masks) | ✅ | ❌ | ❌ | ✅ (OpenCV) |
| **Window Control** | ✅ | ✅ (Win) | ❌ | ❌ | ✅ |

### Key Advantages

**🤖 Built for AI Agents**
```python
# Other libraries: function calls
pyautogui.moveTo(100, 200)
pyautogui.click()

# useHID: JSON actions (perfect for LLM tool-calling)
agent.execute({"action": "mouse_move_to", "x": 100, "y": 200})
agent.execute({"action": "mouse_click"})
```

**🛡️ Safety First**
- Built-in failsafe: move mouse to any screen corner to stop all automation
- Query and control failsafe state via API
- No accidental runaway scripts

**🎮 Unique Gamepad Support**
- Virtual gamepad for game automation and testing
- Full controller emulation: buttons, sticks, triggers

**🌐 True Multi-language**
- Single Rust core with native bindings
- No subprocess spawning or IPC overhead
- Consistent API across Python, Node.js, and Go

**⚡ Pure Rust Performance**
- No C dependencies on macOS/Windows
- Memory-safe by design
- Fast and lightweight

### When to Use Others

| Library | Best For |
|---------|----------|
| **PyAutoGUI** | Screenshot + image recognition workflows |
| **RobotGo** | Go projects needing OpenCV integration |
| **enigo** | Rust projects needing Wayland support |
| **autopilot-rs** | Simple Rust automation with screenshots |

---

## 📄 License

MIT License - see [LICENSE](LICENSE) for details.

---

## 🙏 Acknowledgments

- Inspired by [foohid](https://github.com/unbit/foohid) for macOS virtual HID
- Agent API design inspired by [browser-use](https://github.com/browser-use/browser-use)

---

<p align="center">
  Made with 🦀 by <a href="https://github.com/jiusanzhou">Zoe</a>
</p>
