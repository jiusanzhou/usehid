# usehid

[![Crates.io](https://img.shields.io/crates/v/usehid.svg)](https://crates.io/crates/usehid)
[![Documentation](https://docs.rs/usehid/badge.svg)](https://docs.rs/usehid)
[![License](https://img.shields.io/crates/l/usehid.svg)](LICENSE)

Cross-platform virtual HID device library for AI agents. Control mouse, keyboard, and gamepad programmatically.

## Features

- 🖱️ **Virtual Mouse** - Move, click, double-click, scroll
- ⌨️ **Virtual Keyboard** - Type text, press keys, key combinations
- 🎮 **Virtual Gamepad** - Joysticks, buttons, triggers
- 🤖 **Agent API** - JSON-based interface for LLM tool-calling
- 📸 **Desktop Awareness** - Multi-display capture metadata, windows, accessibility, and multi-scale image matching
- ⏱️ **Reliable Automation** - Pure request validation, deterministic condition waits, and bounded Rust job sessions
- 🦀 **Pure Rust** - Safe, fast, no unsafe dependencies

## Platform Support

| Platform | Mouse | Keyboard | Gamepad | Backend |
|----------|:-----:|:--------:|:-------:|---------|
| **macOS** | ✅ | ✅ | ⚠️ | CGEvent (fallback) / IOHIDUserDevice |
| **Linux** | ✅ | ✅ | ✅ | uhid (`/dev/uhid`) |
| **Windows** | ✅ | ✅ | ⚠️ | SendInput API |

> ⚠️ macOS/Windows Gamepad requires special drivers (IOHIDUserDevice entitlements / ViGEmBus)

## Quick Start

Add to your `Cargo.toml`:

```toml
[dependencies]
usehid = "0.2"
```

### For AI Agents (Recommended)

```rust
use usehid_core::AgentHID;

let mut agent = AgentHID::new();

// Mouse actions
agent.execute_json(r#"{"action": "mouse_move", "x": 100, "y": 50}"#);
agent.execute_json(r#"{"action": "mouse_click", "button": "left"}"#);
agent.execute_json(r#"{"action": "mouse_scroll", "delta": -3}"#);

// Keyboard actions
agent.execute_json(r#"{"action": "type", "text": "Hello, World!"}"#);
agent.execute_json(r#"{"action": "key_press", "key": "enter"}"#);
agent.execute_json(r#"{"action": "key_combo", "modifiers": ["ctrl"], "key": "s"}"#);

// Static preflight only: no device creation, desktop query, capture, or sleep.
let result = agent.execute_json(r#"{"action":"validate","request":{"action":"click","x":100,"y":200}}"#);
assert_eq!(result.valid, Some(true));

// Synchronous read-only polling with a stable timeout error on failure.
let result = agent.execute_json(r#"{"action":"wait_for_window","title":"Editor","timeout_ms":3000}"#);
```

The Agent v1 API also supports display enumeration and capture metadata, native window management, multi-scale/masked image matching, and `wait_for_element`/`wait_for_image`.

The State + Action engine adds `capabilities`, runtime `preflight`, scoped `observe`, and `act` envelopes with preconditions, submission/verification/cleanup receipts, and cooperative `cancel`. Snapshots are not atomic across components, and revisions are scoped to each `AgentHID`. All mutations share a process-local nonblocking gate. Use `AgentHID::cancel_action("action-id")` from another thread or handle; it does not borrow the executing instance. Cancellation does not interrupt an OS call already in progress. See `docs/AGENT_API_SPEC.md` for the complete contract and safety boundaries.

For process-local asynchronous scheduling without an async runtime, `AgentSession` queues the same raw Agent v1 JSON on a dedicated worker thread:

```rust
use std::time::Duration;
use usehid::{AgentSession, EventCursor, JobStatus};

let session = AgentSession::new();
let id = session.submit(r#"{"action":"capabilities"}"#)?;
if session.wait_for(id, Some(Duration::from_secs(5)))?.status == JobStatus::Succeeded {
    let result = session.result(id)?; // The unmodified AgentResult.
}
let events = session.next_event(EventCursor(0), Some(Duration::ZERO))?;
session.close()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Queue acceptance is not schema validation or desktop submission. The FIFO queue and accepted/started/terminal replay are bounded; expired jobs and cursors report explicit errors. `wait_for` timeout never cancels. Queued cancellation has no fabricated result; running cancellation delegates to the active core action ID. `close` rejects new submissions, cancels queued jobs, waits for running cleanup, drops `AgentHID`, and joins the worker—no detached desktop mutations. Different session workers still share the process mutation gate. This initial API is Rust-only; FFI/Go, Python asyncio, Node async, and a persistent CLI session are not yet exposed. See [the session contract](../../docs/AGENT_API_SPEC.md#rust-agentsession---有界任务事件与安全关闭).

For practical applications, see [`examples/README.md`](examples/README.md): `workspace_layout` saves and restores selected window geometry, `rescue_windows` recovers explicitly selected off-screen windows, and `capture_evidence` writes a scoped PNG plus capture-metadata manifest. Window changes are dry-run by default and require `--execute`.

### Direct Device Control

```rust
use usehid_core::{Device, Mouse, Keyboard, MouseButton, Key, Modifiers};

// Mouse
let mut mouse = Mouse::new();
mouse.create()?;
mouse.move_by(100, 50)?;
mouse.click(MouseButton::LEFT)?;
mouse.scroll(-3)?;
mouse.destroy()?;

// Keyboard
let mut keyboard = Keyboard::new();
keyboard.create()?;
keyboard.type_text("Hello!")?;
keyboard.tap(Key::Enter)?;
keyboard.press_combo(Modifiers::CTRL, Key::S)?;
keyboard.destroy()?;
```

## API Reference

### AgentHID Actions

#### Mouse

| Action | Parameters | Description |
|--------|------------|-------------|
| `mouse_move` | `x: i32, y: i32` | Move by relative offset |
| `mouse_click` | `button?: string` | Click (left/right/middle) |
| `mouse_double_click` | `button?: string` | Double click |
| `mouse_down` | `button?: string` | Press button |
| `mouse_up` | `button?: string` | Release button |
| `mouse_scroll` | `delta: i8` | Scroll wheel (+up/-down) |

#### Keyboard

| Action | Parameters | Description |
|--------|------------|-------------|
| `type` | `text: string` | Type a string |
| `key_press` | `key: string` | Press and release key |
| `key_down` | `key: string` | Press key |
| `key_up` | `key: string` | Release key |
| `key_combo` | `modifiers: [string], key: string` | Key combination |

**Modifiers:** `ctrl`, `shift`, `alt`, `cmd`/`meta`/`win`

**Keys:** `a-z`, `0-9`, `enter`, `escape`, `backspace`, `tab`, `space`, `up`, `down`, `left`, `right`, `home`, `end`, `pageup`, `pagedown`, `delete`, `insert`, `f1-f12`

#### Gamepad

| Action | Parameters | Description |
|--------|------------|-------------|
| `gamepad_press` | `button: string` | Press button |
| `gamepad_release` | `button: string` | Release button |
| `gamepad_left_stick` | `x: u8, y: u8` | Left stick (0-255, 128=center) |
| `gamepad_right_stick` | `x: u8, y: u8` | Right stick |
| `gamepad_triggers` | `left: u8, right: u8` | Triggers (0-255) |

**Buttons:** `a`, `b`, `x`, `y`, `lb`, `rb`, `back`, `start`, `guide`, `left_stick`, `right_stick`, `dpad_up`, `dpad_down`, `dpad_left`, `dpad_right`

### Mouse API

```rust
impl Mouse {
    pub fn new() -> Self;
    pub fn with_name(name: &str) -> Self;
    pub fn move_by(&mut self, dx: i32, dy: i32) -> Result<()>;
    pub fn press(&mut self, button: MouseButton) -> Result<()>;
    pub fn release(&mut self, button: MouseButton) -> Result<()>;
    pub fn click(&mut self, button: MouseButton) -> Result<()>;
    pub fn double_click(&mut self, button: MouseButton) -> Result<()>;
    pub fn scroll(&mut self, delta: i8) -> Result<()>;
}
```

### Keyboard API

```rust
impl Keyboard {
    pub fn new() -> Self;
    pub fn with_name(name: &str) -> Self;
    pub fn type_text(&mut self, text: &str) -> Result<()>;
    pub fn press_key(&mut self, key: Key) -> Result<()>;
    pub fn release_key(&mut self, key: Key) -> Result<()>;
    pub fn tap(&mut self, key: Key) -> Result<()>;
    pub fn press_modifiers(&mut self, mods: Modifiers) -> Result<()>;
    pub fn release_modifiers(&mut self, mods: Modifiers) -> Result<()>;
    pub fn press_combo(&mut self, mods: Modifiers, key: Key) -> Result<()>;
    pub fn release_all(&mut self) -> Result<()>;
}
```

### Gamepad API

```rust
impl Gamepad {
    pub fn new() -> Self;
    pub fn with_name(name: &str) -> Self;
    pub fn press(&mut self, button: GamepadButton) -> Result<()>;
    pub fn release(&mut self, button: GamepadButton) -> Result<()>;
    pub fn tap(&mut self, button: GamepadButton) -> Result<()>;
    pub fn set_left_stick(&mut self, x: u8, y: u8) -> Result<()>;
    pub fn set_right_stick(&mut self, x: u8, y: u8) -> Result<()>;
    pub fn set_left_trigger(&mut self, value: u8) -> Result<()>;
    pub fn set_right_trigger(&mut self, value: u8) -> Result<()>;
    pub fn reset(&mut self) -> Result<()>;
}
```

## Examples

```bash
# Basic mouse control
cargo run --example mouse

# Keyboard typing
cargo run --example keyboard

# Explicitly authorized isolated-browser loopback test
USEHID_BROWSER_ACCEPTANCE=I_AUTHORIZE_ISOLATED_BROWSER_CHANGES \
cargo run --example agent_browse

# Auto-fill login form
cargo run --example auto_login

# Copy & paste
cargo run --example copy_paste

# Browser shortcuts
cargo run --example browser_shortcuts

# Window management
cargo run --example window_mgmt

# Screenshot
cargo run --example screenshot

# Drag and drop
cargo run --example drag_drop

# Mouse drawing
cargo run --example draw_mouse
```

## Permissions

### macOS
Requires **Accessibility** permissions:
1. System Preferences → Security & Privacy → Privacy → Accessibility
2. Add your terminal or application

### Linux
Requires access to `/dev/uhid`:
```bash
sudo chmod 666 /dev/uhid
# Or add user to input group
sudo usermod -aG input $USER
```

### Windows
No special permissions required for mouse/keyboard (uses SendInput API).

## License

MIT License - see [LICENSE](https://github.com/jiusanzhou/usehid/blob/main/LICENSE)

## Links

- [GitHub Repository](https://github.com/jiusanzhou/usehid)
- [Documentation](https://docs.rs/usehid)
- [Changelog](https://github.com/jiusanzhou/usehid/releases)
