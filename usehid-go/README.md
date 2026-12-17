# useHID Go bindings 0.2.0

Go bindings for the `usehid_core::AgentHID` Agent v1 JSON API. The native C ABI
is provided by the sibling `usehid-ffi` Rust static library.

## Build from source

A Rust toolchain, Go 1.21 or later, CGO, and the platform C toolchain are
required. Build the static library from the repository root, then tell CGO
where to discover `libusehid_ffi.a` (or `usehid_ffi.lib` on Windows):

```sh
cargo build --release -p usehid-ffi

cd usehid-go
CGO_ENABLED=1 CGO_LDFLAGS="-L/path/to/usehid/target/release ${CGO_LDFLAGS}" go test ./...
CGO_ENABLED=1 CGO_LDFLAGS="-L/path/to/usehid/target/release ${CGO_LDFLAGS}" go build ./...
```

`-lusehid_ffi` is supplied by the package; the caller supplies the target
library directory through `CGO_LDFLAGS`. This also supports non-release and
cross-target build directories. Binary library artifacts are not included in
this repository. The package adds the required native system libraries and
macOS frameworks.

## Usage

```go
package main

import (
    "fmt"
    "log"

    usehid "go.zoe.im/usehid"
)

func main() {
    agent, err := usehid.NewAgentHID()
    if err != nil {
        log.Fatal(err)
    }
    defer agent.Close()

    result, err := agent.Execute(map[string]any{
        "action": "failsafe_status",
    })
    if err != nil {
        log.Fatal(err) // transport/lifecycle failure
    }
    fmt.Printf("success=%v error=%s enabled=%v\n", result.Success, result.Error, result.Enabled)

    // Raw JSON uses exactly the same core Agent v1 contract.
    result, err = agent.ExecuteJSON(`{"action":"not_an_action"}`)
    if err != nil {
        log.Fatal(err)
    }
    fmt.Printf("success=%v error=%s message=%s\n", result.Success, result.Error, result.Message)
}
```

`AgentResult.Error` is an action error code from the core JSON contract. A Go
`error` instead means request marshaling, native FFI, response decoding, ABI
compatibility, or handle lifecycle failure. See the repository's
`fixtures/agent/v1/contract.json` for the shared action contract cases.

`AgentResult` retains display and capture data through `Displays`, `DisplayInfo`,
`Capture`, and `CaptureMetadata`. `Matches`, `ImageMatch`, and `Diagnostics`
retain multi-scale matching results and action-specific counters. Wait diagnostics
use `Attempts`/`ElapsedMs`; pure `validate` responses use `Valid`. `WindowInfo.DisplayID`
is optional and uses the same global logical coordinate model as `DisplayInfo.Bounds`.
Timeout responses use `AgentResult.Error == "timeout"`; the C ABI remains version 1.

The State + Action engine is exposed through typed `Capabilities`, `Preflight`, `Snapshot`, `Receipt`, and `Cancel` fields, together with observation scopes and act precondition/verification DTOs. Optional scalar values and snapshot slices use pointers where omitted differs from zero, false, or empty. Another goroutine can execute `{"action":"cancel","action_id":"..."}` while an `act` is active, including on the same Go handle; the C fast path signals cancellation without waiting for the core agent mutex. Cancellation remains process-local and cooperative.

`Close` is idempotent. `Execute`/`ExecuteJSON` and `Close` are concurrency-safe:
close waits for active native calls, and calls after close return `ErrClosed`.
Execution on one agent is serialized by the Rust core.

## C handle lifetime

Direct C users should read `../usehid-ffi/include/usehid.h`. In brief, handles
must be closed exactly once and must not be used afterward. C callers must
synchronize close with all other handle operations; the Go wrapper adds this
synchronization. Every returned response string must be copied if needed and
then freed exactly once with `usehid_agent_string_free` from the same library.
Go copies the response before freeing it.

Only tests that validate requests or query failsafe state are included here;
the test suite does not perform real input, screenshots, or desktop changes.

## Platform support

The binding builds on macOS, Linux, and Windows with the corresponding native
Rust/Go toolchains. Native accessibility and input permissions remain subject
to the core library's platform requirements. This package does not bypass OS
permissions.

## License

MIT; see [LICENSE](../LICENSE).
