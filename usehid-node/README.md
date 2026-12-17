# useHID Node.js bindings

Synchronous napi-rs bindings for the useHID Agent v1 JSON API.

## Installation

```sh
npm install usehid
```

The main package selects exactly one native optional dependency for the current platform. Version 0.2.0 supports:

- `linux-x64-gnu`
- `win32-x64-msvc`
- `darwin-x64`
- `darwin-arm64`

Do not disable optional dependencies. If a native package is missing or cannot be loaded, constructing `AgentHID` throws an actionable error; there is no JavaScript stub fallback.

## API

```js
const { AgentHID } = require('usehid');

const agent = new AgentHID();
const response = JSON.parse(agent.executeJson('{"action":"failsafe_status"}'));
console.log(response);

agent.close();
agent.close(); // Idempotent.
```

`executeJson(jsonString) -> string` accepts the Agent v1 wire format and returns the core JSON response unchanged in structure. Actions are parsed and validated by the Rust core, not by JavaScript. `close()` releases native resources; calling `executeJson` after close throws an `Error`.

```js
// Pure static preflight; no input, desktop query, capture, enumeration, or sleep.
const preflight = JSON.parse(agent.executeJson(JSON.stringify({
  action: 'validate',
  request: { action: 'click', x: 100, y: 200 },
})));

// Synchronous read-only wait; error === 'timeout' when the condition stays absent.
const window = JSON.parse(agent.executeJson(JSON.stringify({
  action: 'wait_for_window', title: 'Editor', timeout_ms: 3000, diagnostics: true,
})));
```

The same JSON contract includes multi-display capture metadata, multi-scale/masked image matching, and window/element/image waits. Wait diagnostics contain `attempts` and `elapsed_ms`. The State + Action engine adds `capabilities`, runtime `preflight`, scoped `observe`, and `act` with preconditions, verification, and submission/cleanup receipts.

**Event-loop blocking:** both methods are synchronous. `executeJson` runs on Node's event-loop thread and blocks it until the action completes, including typing intervals, animations, and other waits. Run an instance in a Node worker thread if your application must keep its main event loop responsive. To cancel an active `act`, execute `{"action":"cancel","action_id":"..."}` from a separate worker thread/handle; the main event loop cannot issue cancellation while it is blocked. Cancellation and mutation busy protection are process-local and cooperative.

The Agent v1 request and response contract is documented in `../docs/AGENT_API_SPEC.md` in the source repository.

## Build and test from source

Node.js 16 or newer, npm, and a Rust toolchain are required.

```sh
cd usehid-node
npm ci
npm run build
npm test
```

The build compiles the current host's release addon into its local platform package and generates native declarations beside the addon. The main `index.d.ts` describes the narrow public wrapper. For a debug build, run `npm run build:debug`. To cross-build a supported Rust target:

```sh
node scripts/build.js --target aarch64-apple-darwin
node scripts/build.js --target x86_64-apple-darwin
node scripts/build.js --target x86_64-pc-windows-msvc
node scripts/build.js --target x86_64-unknown-linux-gnu
```

The native target must be installed with `rustup target add` first. Tests use the actual native addon and the shared fixtures; they do not perform real input, screenshots, or window actions.

## License

MIT
