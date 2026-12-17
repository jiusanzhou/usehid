# useHID Python Bindings

[![PyPI](https://img.shields.io/pypi/v/usehid.svg)](https://pypi.org/project/usehid/)
[![Python](https://img.shields.io/pypi/pyversions/usehid.svg)](https://pypi.org/project/usehid/)

Cross-platform virtual HID device library for Python.

## Installation

```bash
pip install usehid
```

CPython 3.9–3.13 is supported. Release wheels are built separately for each interpreter on macOS, Windows, and Linux; Linux releases use manylinux. The current package does not provide a single ABI-independent wheel.

## Quick Start

```python
from usehid import Mouse, Keyboard, AgentHID

mouse = Mouse()
mouse.move_by(100, 50)
mouse.click()
mouse.double_click("left")
mouse.scroll(-3)

keyboard = Keyboard()
keyboard.type_text("Hello, World!")
keyboard.press("enter")
keyboard.combo(["ctrl"], "c")

agent = AgentHID()
result = agent.execute({"action": "move", "x": 100, "y": 200})
result = agent.execute({"action": "type", "text": "Hello from AI!"})
result = agent.execute({
    "action": "key_combo",
    "modifiers": ["ctrl", "shift"],
    "key": "s",
})
```

`AgentHID.execute()` accepts a dictionary and returns a dictionary. `AgentHID.execute_json()` accepts and returns JSON strings. Both are synchronous and block the calling thread until the operation completes or fails. Agent v1 uses canonical names such as `move`, `move_to`, `click`, `scroll`, and `drag`; corresponding `mouse_*` names remain available as compatibility aliases.

## Agent Capabilities

The shared JSON API supports mouse, keyboard, gamepad, multi-display screenshots and capture metadata, Accessibility queries, failsafe controls, multi-scale/masked PNG template matching (`find_image`), and native window management (`window_*`). `wait_for_window`, `wait_for_element`, and `wait_for_image` provide synchronous read-only polling with stable `timeout` failures. `{"action":"validate","request":{...}}` performs the same static preparation without devices, desktop queries, captures, enumeration, or sleeps.

The State + Action engine also provides `capabilities`, runtime `preflight`, scoped `observe`, and `act` with preconditions, verification, and submission/cleanup receipts. During Agent core execution both binding methods release the GIL, so another Python thread can submit `{"action":"cancel","action_id":"..."}` through another handle. Cancellation and busy protection are process-local and cooperative; the calling thread still blocks until the operation returns. Platform permissions and backend limitations apply. Linux window management supports X11/XWayland only.

See [the Agent API specification](../docs/AGENT_API_SPEC.md) for request/response fields, stable error codes, and platform boundaries.

## Building

```bash
cd usehid-python
maturin develop
```

To test the actual distribution rather than the source tree, build a wheel and install it into a fresh environment with `--no-index`. From outside the repository, run `python -I -m unittest discover -s /path/to/usehid/usehid-python/tests -p 'test_*.py'` so imports resolve to the installed wheel while the shared fixtures remain readable.

## License

MIT
