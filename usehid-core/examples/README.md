# Practical desktop applications

These examples solve concrete desktop problems rather than touring individual APIs. Run the commands from the repository root. Window-changing commands are dry-run by default and require `--execute` before changing anything.

| Application | Real-world task | Default behavior |
| --- | --- | --- |
| `workspace_layout` | Restore an editor/terminal/browser work layout | Reads or plans only |
| `rescue_windows` | Recover windows lost after unplugging a display | Lists or plans only |
| `capture_evidence` | Produce a local desktop bug-report bundle | Captures only an explicit scope |

## 1. Save and restore a workspace layout

Discover the native IDs for this login session:

```bash
cargo run -p usehid --example workspace_layout -- list
```

Save only the windows you explicitly select:

```bash
cargo run -p usehid --example workspace_layout -- \
  save --output coding-layout.json --id 123 --id 456
```

The JSON file stores exact application names, window titles, and logical bounds. Native window IDs and display IDs are deliberately **not** persisted: they are not durable identities. Saving refuses duplicate selections, ambiguous `app + title` identities, and existing output files.

Preview a restore:

```bash
cargo run -p usehid --example workspace_layout -- \
  restore --input coding-layout.json
```

Apply it:

```bash
cargo run -p usehid --example workspace_layout -- \
  restore --input coding-layout.json --execute
```

Restore re-resolves every exact `app + title`, rejects missing or ambiguous windows, checks that saved rectangles intersect a current display, and preflights every operation before the first mutation. Each move/resize then uses fresh state and exact window preconditions with verified bounds.

This is a **geometry** layout, not a complete desktop session: focus, z-order, minimized/maximized/fullscreen state, open documents, and application contents are not saved. Exact title matching is intentionally conservative; a changing document title may require saving the layout again.

## 2. Rescue off-screen windows

List windows with no positive-area intersection with any current display:

```bash
cargo run -p usehid --example rescue_windows -- list
```

Preview recovery onto the primary display:

```bash
cargo run -p usehid --example rescue_windows -- rescue --id 123
```

Or select a current display and execute:

```bash
cargo run -p usehid --example rescue_windows -- \
  rescue --id 123 --display DISPLAY_ID --execute
```

Rescue requires explicit IDs. It leaves partially visible windows alone, preserves a window's size when it fits, shrinks oversized windows, and places them inside the destination with a small margin. Geometry uses global logical coordinates, so displays above or left of the primary display and negative origins are supported.

Visibility is calculated from rectangle intersection—not `display_id`, which may name the nearest display even when a window is geometrically invisible. Display work areas such as menu bars and taskbars are not exposed as a separate cross-platform contract, so the margin is a conservative placement heuristic rather than a guarantee.

## 3. Capture a desktop evidence bundle

Capture one explicitly selected display:

```bash
cargo run -p usehid --example capture_evidence -- \
  --display DISPLAY_ID --output-dir evidence-display
```

Or capture a bounded global logical region, including a negative-origin display:

```bash
cargo run -p usehid --example capture_evidence -- \
  --region -1920 0 2560 1440 --output-dir evidence-region
```

The new output directory contains:

- `capture.png` — raw PNG pixels, never Base64 in terminal output.
- `manifest.json` — the explicit scope, current display topology, and actual `CaptureMetadata` including logical bounds, display association, and pixel dimensions.

The output path must not already exist. There is no default full-screen capture and no implicit output directory. The tool does not enumerate windows, collect titles, access accessibility trees, or upload anything.

A region is **not** a window-only capture and can contain occluding content. Topology and pixels are sampled independently. Screen Recording permission is required on macOS. Review the PNG and manifest before sharing them with another person or service.

## Reliability and failure semantics

- Observations are not atomic across displays and windows. `state_version` belongs to one `AgentHID` session; exact window attributes provide the additional target check.
- All candidate operations are resolved and preflighted before execution, but external changes can still occur between operations.
- Multi-window restore/rescue stops at the first error and reports how many windows completed. Earlier changes are **not rolled back**; submission and verification receipts must not be mistaken for a transaction.
- Native IDs are valid only for a native window's lifetime and can be reused. Durable layout restore therefore uses exact `app + title`, while current native IDs identify each mutation target.

## Test-owned acceptance

Unit tests run normally:

```bash
cargo test -p usehid --examples
```

The feature-gated, ignored desktop tests use only a unique Python/Tk fixture from `fixtures/desktop/acceptance_fixture.py`. They cover layout round-trip, moving an owned fixture off-screen and rescuing it, and capturing a small region inside an owned fixture. They require the exact authorization token and a Python 3 with Tk:

```bash
USEHID_DESKTOP_ACCEPTANCE=I_AUTHORIZE_TEST_OWNED_DESKTOP_CHANGES \
USEHID_DESKTOP_FIXTURE_PYTHON=/opt/homebrew/bin/python3.11 \
cargo test -p usehid --features desktop-acceptance --examples test_owned_ \
  -- --ignored --nocapture --test-threads=1
```

These tests never intentionally select existing user windows or capture the full host desktop. Fixture processes and temporary output directories are cleaned up on drop. macOS may clamp a normal fixture window to a display edge instead of permitting a fully off-screen starting position; in that case the rescue test explicitly reports that rescue execution remains unverified rather than claiming a pass.

The browser harness starts Chrome/Chromium directly with a new temporary `user-data-dir`, an explicit app window, and renderer accessibility. It never opens Spotlight, an address bar, an external website, an existing profile, or an existing tab. The loopback form uses only local HTTP; its server-side POST record independently proves application processing. Both the successful case and the intentionally incorrect-verifier case run in separate browser processes and profiles.

```bash
USEHID_BROWSER_ACCEPTANCE=I_AUTHORIZE_ISOLATED_BROWSER_CHANGES \
cargo test -p usehid --features desktop-acceptance \
  --test browser_acceptance test_owned_browser_semantic_submission \
  -- --ignored --exact --nocapture --test-threads=1
```

Use `USEHID_BROWSER_BINARY` to select a Chrome/Chromium executable if the standard macOS/Windows installation paths are not available. The `agent_browse` example uses this same harness. The Linux ignored test requires `USEHID_DESKTOP_ACCEPTANCE`, returns `unsupported_platform` before input, and does not launch a browser. Browser tests run only on explicitly provisioned interactive macOS/Windows runners; an ignored test or an unavailable runner is not a platform pass.
