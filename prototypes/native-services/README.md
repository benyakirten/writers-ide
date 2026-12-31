# Native services fixture

This standalone Tauri app tests the [private plugin bridge](../../docs/plugins/native-ipc-review.md#packaged-read-fixture). It does not start WIDE, load a plugin, open a registry or read a project. Only this fixture registers the three plugin commands. Rust selects a synthetic activation with either `project.files.read` or `project.files.list` for each document. There is no native link opener.

## Check without launching

Follow the [toolchain setup](../../CONTRIBUTING.md#toolchain) and install the Tauri desktop build prerequisites for your platform. Run these commands from the repository root. The first Cargo fetch may contact the registry.

```sh
cargo fetch --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml
pnpm exec tsc -p prototypes/native-services/tsconfig.json
node prototypes/native-services/build.mjs
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --all-targets
cargo clippy --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path prototypes/native-services/src-tauri/Cargo.toml --check
```

The Rust test target includes the [project content model and word counter](../../docs/plugins/project-content-review.md#first-implementation-and-verification). They use generated chapters and a synthetic grant. The executable does not expose manuscript access.

The Rust test target also includes the [generated filesystem tests](../../docs/plugins/native-permission-review.md#generated-saved-reads) on macOS and Linux. These require `mkfifo` and a local temporary filesystem that supports symbolic links and hard links. The disk worker is not compiled into the packaged executable.

## Run the macOS bundle

From `prototypes/native-services/`, build the unsigned debug app and launch its executable from a desktop terminal:

```sh
../../node_modules/.bin/tauri build --debug --bundles app --no-sign -- --offline --locked
'src-tauri/target/debug/bundle/macos/Native Services Fixture.app/Contents/MacOS/native-services-fixture'
```

The build embeds both HTML entries. No development server is needed. Leave both windows open. The app exits automatically. Require exit code 0, `probe: passed`, `workspace: passed` and `Native services fixture passed`. The first two lines may appear in either order. A watchdog requests failure after 30 seconds.

## What the windows check

Rust creates both windows and checks the actual caller, local entry and document lifetime. Both can request a session and report a result. The [probe](frontend/probe.ts) must receive Tauri access denials for enrollment, recovery, status, advancing the synthetic index and all three plugin commands.

The [workspace](frontend/workspace.ts) registers a channel for Rust to deliver a one-use offer. Rust chooses the reader and grants. The workspace uses the private TypeScript adapter and deliberately drops one successful attachment reply and one confirmation reply. It checks bounded recovery, then reads `fixture.bin`. The [shared worker](../../src-tauri/src/plugin_native/fixture/memory.rs) returns eight fixed bytes (`87 73 68 69 0 255 128 10` in decimal). The workspace checks a missing file, malformed input, a denied subscription and a denied link request before reloading with an active credential.

The [second round](frontend/index-round.ts) has list access only. A read must fail. Rust sends a small notice for each available delivery. The adapter retrieves the status and acknowledges it. The test holds one acknowledgement while the [synthetic source](src-tauri/src/index.rs) publishes 10,000 changes and a readiness change with the same revision. A second subscriber continues receiving updates. The first must receive only the newest pending status when released. The test fills four subscription slots, checks that a fifth is refused and disposes three. Reload must release the fourth. See [bounded index delivery](../../docs/plugins/native-ipc-review.md#bounded-index-delivery).

The third document has read access again. It attaches without confirming setup. Two reads wait for confirmation. A third must fail at capacity. The workspace cancels one, fills the slot again and ends the activation. Rust must observe cancellation, end at capacity and cleanup before the run can pass.

The fixture does not test real filesystem policy, plugin setup, live grants, a real index, filesystem watchers or production traffic limits. An observed offer send failure revokes the matching session. A silent renderer hang may not produce a send failure. See the [validation record](../../docs/plugins/change-log.md#95--plugin-organization-and-native-services) for tested scope.
