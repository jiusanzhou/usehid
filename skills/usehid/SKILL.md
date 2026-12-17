---
name: usehid
description: Install or upgrade useHID and safely use its mouse, keyboard, screenshots, accessibility, window management, and State + Action engine. Use when asked to install useHID, inspect desktop state, automate explicit UI actions, save/restore window layouts, rescue off-screen windows, or capture a local diagnostic bundle.
---

# useHID

useHID is a Rust desktop input/observation engine with Python, Node.js, Go, C ABI, and CLI entry points. The model or calling application supplies planning and authorization; useHID supplies state, actions, runtime checks, and receipts.

## 1. Choose the correct installation

**Published packages and current source are not necessarily the same thing.** Registry versions change independently, and a source version number alone does not prove that a release exists. The `0.2.0` source line introduces State + Action; published `0.1.x` packages do not contain it. Install the latest registry artifact, then probe the actual artifact rather than inferring capabilities from its version.

| Needed capability | Installation |
| --- | --- |
| Latest published Agent/device API | Install from PyPI, npm, or crates.io below |
| `capabilities`, `preflight`, `observe`, `act`, `cancel` | Use published `0.2.0+` when available, or build a reviewed source checkout that contains them |
| `workspace_layout`, `rescue_windows`, `capture_evidence` | Build the source examples; they are not standalone registry packages |

Never infer availability from a source `Cargo.toml`/`pyproject.toml` version. Probe the installed artifact with `capabilities` before using engine actions.

### Latest published Python package

Use a virtual environment rather than modifying the system Python:

```bash
python3 -m venv .venv
source .venv/bin/activate                 # Windows: .venv\Scripts\activate
python -m pip install --upgrade pip usehid
python -c "from importlib.metadata import version; print(version('usehid'))"
```

CPython 3.9–3.13 is supported by the current source metadata. A published wheel must match the interpreter, OS, and architecture; if none exists, install Rust and use the source route.

### Latest published Node.js or Rust package

```bash
npm install usehid@latest
# Do not use --no-optional: npm selects a native platform package through optionalDependencies.

cargo add usehid
```

Node requires Node.js 16+. The Go binding is source-distributed and needs a separately built `usehid-ffi` static library; see `usehid-go/README.md`.

### Current source checkout, including unreleased capabilities

Use an existing reviewed checkout, or clone the repository. Cloning default `main` alone does **not** prove that an unreleased local branch or commit is present.

```bash
git clone https://github.com/jiusanzhou/usehid.git
cd usehid
# Select only a ref you have verified contains the required implementation.

python3 -m venv .venv
source .venv/bin/activate                 # Windows: .venv\Scripts\activate
python -m pip install --upgrade pip
python -m pip install ./usehid-python      # Requires a Rust toolchain; builds the local wheel.

# Optional: install the CLI from this same checkout.
cargo install --path usehid-cli
```

For an existing checkout, start at its repository root and run the same venv/package commands. Do not use a stale previously installed `.so`/`.node` when testing a new source build.

## 2. Grant only required OS permissions

- **macOS:** Accessibility for input, accessibility-tree reads, and window writes; Screen Recording for capture. Grant permission to the actual terminal/host application, then restart it if macOS still reports denial. `capabilities` distinguishes unknown, denied, and unavailable instead of assuming consent.
- **Linux:** input injection needs authorized `/dev/uhid` access; use the distribution's group/udev policy rather than world-writable permissions. Native window management supports X11/XWayland, not arbitrary Wayland windows. Capture/portal requirements are desktop-specific.
- **Windows:** SendInput and integrity-level/UIPI rules apply; a normal process cannot bypass permission or elevation boundaries.

Permission success for one feature does not imply success for another. In particular, window enumeration does not prove window write or Accessibility permission.

## 3. Verify the installed artifact

Set this to the directory containing this skill, then use the same Python interpreter/environment into which useHID was installed:

```bash
SKILL_DIR=/path/to/skills/usehid
python "$SKILL_DIR/usehid_tool.py" '{"action":"position"}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"capabilities"}'
```

`position` is a basic read-only probe. `capabilities` is the engine/runtime probe. If it returns `unsupported_action`, the installed artifact is too old for State + Action; install a verified source checkout instead of retrying the other engine actions.

The helper prints the core response directly and exits nonzero when `success:false`. A JSON array runs sequentially in **one** `AgentHID` session and stops at the first failure:

```bash
python "$SKILL_DIR/usehid_tool.py" '[
  {"action":"mouse_move_to","x":500,"y":300},
  {"action":"mouse_click","button":"left"}
]'
```

Only execute that example after the user has authorized a click at those coordinates. Each separate helper invocation creates a new session. Never carry `state_version` or an active `action_id` into a later process.

## 4. Core usage

### Read state before acting

```bash
python "$SKILL_DIR/usehid_tool.py" '{"action":"display_list"}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"window_list"}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"find_ui_element","role":"AXButton","title":"Submit"}'
```

Window IDs are native, session-lifetime identifiers, not durable identities. Titles and accessibility contents are sensitive desktop data; collect only what the task needs.

### Mouse and keyboard

```bash
# Relative move, absolute move, click, scroll.
python "$SKILL_DIR/usehid_tool.py" '{"action":"mouse_move","x":20,"y":0}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"mouse_move_to","x":530,"y":315}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"mouse_click","button":"left"}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"mouse_scroll","delta":-3}'

# Text and shortcuts.
python "$SKILL_DIR/usehid_tool.py" '{"action":"type","text":"Hello from useHID"}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"key_press","key":"enter"}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"key_combo","modifiers":["cmd"],"key":"c"}'
```

Common modifiers: `ctrl`, `shift`, `alt`, `cmd`/`meta`/`win`. Common keys: letters/digits, `enter`, `escape`, `tab`, `space`, arrows, `home`, `end`, `pageup`, `pagedown`, `delete`, and `f1`–`f12`.

A drag must normally end with `mouse_up`, and a held `key_down` with `key_up`. Prefer an application-owned fixture for testing. An OS submission success does not prove that the target application processed the event.

### Screenshots and accessibility

```bash
python "$SKILL_DIR/usehid_tool.py" '{"action":"screenshot","display":"DISPLAY_ID"}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"screenshot_region","x":100,"y":100,"width":400,"height":300}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"get_ui_tree","depth":3}'
```

The JSON screenshot response contains Base64 PNG data and capture metadata. Do not paste large Base64 into chat, overwrite existing image files, or upload/share captures without explicit authorization. A region capture may include overlapping windows.

### Validation and deterministic waits

```bash
python "$SKILL_DIR/usehid_tool.py" '{"action":"validate","request":{"action":"click","x":530,"y":315}}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"wait_for_window","title":"Editor","timeout_ms":3000}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"wait_for_element","role":"AXButton","title":"Submit"}'
python "$SKILL_DIR/usehid_tool.py" '{"action":"wait_for_image","template":"BASE64_PNG","timeout_ms":3000}'
```

`validate` is static only: it does not probe permissions or targets and does not execute input. Waits are synchronous and read-only; `timeout` means the condition stayed absent, while permission/backend/target ambiguity errors are different failures.

## 5. State + Action engine: one live session

Use Python directly when an observation feeds preconditions into an action. This preserves the same `AgentHID` session; separate helper invocations do not.

```python
from usehid import AgentHID

agent = AgentHID()

def checked(request):
    result = agent.execute(request)
    if not result.get("success"):
        raise RuntimeError(result)
    return result

capabilities = checked({"action": "capabilities"})
observed = checked({
    "action": "observe",
    "scope": {"displays": True, "windows": True, "cursor": True},
})

# Use only a native ID explicitly selected by the user from this fresh snapshot.
window_id = "USER_SELECTED_WINDOW_ID"
request = {"action": "window_move", "id": window_id, "x": 160, "y": 140}
ready = checked({"action": "preflight", "request": request})
if not ready["preflight"]["ready"]:
    raise RuntimeError(ready)

receipt = checked({
    "action": "act",
    "action_id": "user-authorized-window-move-1",
    "request": request,
    "preconditions": {"state_version": observed["snapshot"]["state_version"]},
    "verify": {"window": {"id": window_id, "exists": True}},
})
print(receipt["receipt"])
```

Engine rules:

- `capabilities` reports feature/backend/runtime/permission state; `preflight` checks a concrete request without executing it.
- `observe` components are independently sampled, not an atomic desktop transaction. `state_version` is a checked revision scoped to one `AgentHID` instance.
- `target_stale` means re-observe and rebuild the request. Concurrent mutations return `busy` rather than queueing.
- Every `act` has submission/verification/cleanup receipts. `emitted`/`submitted` is not proof of application processing; `partial`, `unknown`, cleanup failure, and `verification_failed` must not be blindly retried. `action_id` is not an idempotency key.
- Cancellation is process-local and cooperative at checkpoints. From another Python thread/handle, send `{"action":"cancel","action_id":"user-authorized-window-move-1"}` while the action is active. It cannot interrupt an OS call already in progress, and another CLI process cannot cancel it.
- Python releases the GIL around core execution. Node `executeJson` is synchronous and blocks the event loop; use worker threads for responsive apps/cancellation. Go and direct C have their own handle-lifetime rules.

For capture/accessibility observation scopes, byte/element limits, exact receipt states, and all action fields, read [the Agent API specification](https://github.com/jiusanzhou/usehid/blob/main/docs/AGENT_API_SPEC.md) from the matching source revision.

## 6. Practical source applications

Run from a source checkout containing these examples. Window-changing commands are dry-run unless `--execute` is present.

```bash
# Save and later restore explicitly selected window geometry.
cargo run -p usehid --example workspace_layout -- list
cargo run -p usehid --example workspace_layout -- \
  save --output coding-layout.json --id 123 --id 456
cargo run -p usehid --example workspace_layout -- restore --input coding-layout.json
cargo run -p usehid --example workspace_layout -- restore --input coding-layout.json --execute

# List and recover windows with no positive-area intersection with any display.
cargo run -p usehid --example rescue_windows -- list
cargo run -p usehid --example rescue_windows -- rescue --id 123
cargo run -p usehid --example rescue_windows -- rescue --id 123 --execute

# Write a new local evidence directory; never overwrite an existing one.
cargo run -p usehid --example capture_evidence -- \
  --region 0 0 640 480 --output-dir evidence-region
```

Layouts persist exact `app + title + bounds`, not native/display IDs, focus, z-order, documents, or application contents. Restore/rescue can be partially completed and has no rollback. Evidence capture stays local and includes `capture.png` plus `manifest.json`; review both before sharing. See `usehid-core/examples/README.md` for full constraints.

## 7. Safety and reporting

- Obtain authorization for the target and action. Confirm destructive actions such as closing unsaved work, deletion, purchases, or sending content.
- Start with read-only `capabilities`/`observe` and dry-run/preflight. Test real input only in a disposable or test-owned fixture, never by selecting arbitrary existing user windows.
- Keep the failsafe enabled where appropriate: moving the mouse to a screen corner requests an emergency stop. Do not treat it as a substitute for scoped authorization.
- Stop on `success:false`; preserve receipts and partial-completion counts. Never relabel backend submission as verified application behavior.
- Report skipped permissions, unavailable backends, unverified platforms, and failed acceptance tests explicitly. Do not claim a release, push, tag, or package upload unless it actually completed.
