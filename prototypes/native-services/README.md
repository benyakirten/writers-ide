# Native services fixture

This standalone Tauri app tests the [private plugin bridge](../../docs/plugins/native-ipc-review.md#packaged-read-fixture). It does not start WIDE, load a plugin, open a registry or read a project. Only this fixture registers the three plugin commands. In the default mode, Rust selects a synthetic activation with either `project.files.read` or `project.files.list` for each workspace document. There is no native link opener.

## Generated content capture

The `--capture` executable flag selects the [approved Stage 3 transport](../../docs/plugins/content-transport-review.md) instead of the default read and index checks. T1–T5 are implemented. The packaged capture checks passed locally on macOS. The [Stage 4A tests](../../docs/plugins/word-count-review.md#stage-4a-evidence) check the counter and Git body identities separately. No executable runs the counter yet.

The [Rust host](src-tauri/src/capture/transport.rs) creates three WebViews. It starts with [three generated chapters in memory](src-tauri/src/capture/data/mod.rs). It does not connect the desktop editor to Git.

- The [editor](frontend/capture/editor.ts) enrolls a channel with `editor_capture`. It pins the generated position before sending any data. For `live`, it uploads a plan and pending bodies one frame at a time. Each frame needs a matching acknowledgement. For `recorded`, it sends no data frames.
- The [consumer](frontend/capture/consumer.ts) first requests a snapshot with file access alone. Rust must refuse before notifying the editor. After reload, a new activation has a separate synthetic content grant. The consumer requests a Unicode draft, a recorded snapshot, a 100-chapter outline and a near-limit draft. It claims each snapshot, reads selected chapters and disposes the handle. It also checks read cancellation and body versions.
- The [capture probe](frontend/capture/probe.ts) must be denied both editor and plugin commands. The editor and consumer also check that neither can use the other's routes.

Rust requires all three reports, the file-only refusal, four claims and an idle capture owner within 75 seconds. The frontend reports timings and byte counts. Rust tracks peak staged and retained bytes. These counters do not measure total process memory or recording latency.

## Check without launching

Follow the [toolchain setup](../../CONTRIBUTING.md#toolchain) and install the Tauri desktop build prerequisites for your platform. Run these commands from the repository root. The first Cargo fetch may contact the registry.

```sh
cargo fetch --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml
pnpm build:locales
pnpm exec tsc -p prototypes/native-services/tsconfig.json
pnpm exec svelte-check --tsconfig ./prototypes/native-services/tsconfig.json
node --test prototypes/native-services/workspace.test.mjs
pnpm exec vitest run --root prototypes/native-services frontend/capture frontend/word-count
node prototypes/native-services/build.mjs
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib -- local_project::storage::tests::capture plugin_native::fixture::content
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --all-targets
cargo clippy --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path prototypes/native-services/src-tauri/Cargo.toml --check
```

The application Vitest configuration only searches `src/`. The explicit fixture root selects the [capture frontend tests](frontend/capture/capture.test.ts). Build the frontend before compiling the Rust fixture. The fixture's [capture tests](src-tauri/src/capture/tests.rs) use a controlled clock. They cannot verify Tauri capability enforcement or raw WebView transfers.

The [Stage 4C.1 protocol tests](../../docs/plugins/word-count-ipc-review.md#stage-4c1-evidence) exercise writer operations, refresh hints and result delivery with a controlled clock. Add `plugin_native::capture::count` after `--all-targets` in the fixture test command to select them. They do not register commands or open WebViews.

The [Stage 4C.2 tests](../../docs/plugins/word-count-ipc-review.md#stage-4c2-evidence) use `tempfile` and the same vendored `git2` build as WIDE. Cargo builds libgit2 locally. Rust creates a temporary 100-chapter project, reads snapshots through desktop storage and removes the project after each test. No project path or system Git command is needed. The executable still uses only generated in-memory capture. To run just the Git integration tests:

```sh
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --all-targets plugin_native::capture::count::writer::project
```

The [Stage 4C.3 workspace test](workspace.test.mjs) needs the Chromium and WebKit binaries from the toolchain setup. Run `pnpm build:locales` first to generate the messages used by shared workspace modules. The test builds the Svelte editor in memory and serves its assets through Playwright request interception. It opens chapter 42, types, captures a draft, delays a recording reply, checks Undo and closes. The test supplies both transports. It does not open a Git project, start a desktop app or add a page to the packaged fixture. The [editor tests](frontend/word-count/editor.test.ts) also check interruption and upload deadlines.

The [Stage 4C.4 coordination tests](frontend/word-count/coordination.test.ts) use a simulated host to connect the snapshot adapter, incremental counter and display. They run in the Vitest command above. The browser test separately checks the mounted workspace with supplied totals. It rejects a result when typing makes it stale. Neither test connects to the Rust storage process. See [what these checks establish](../../docs/plugins/word-count-ipc-review.md#stage-4c4-evidence).

The Rust test target also includes the [project content model and word counter](../../docs/plugins/project-content-review.md#first-implementation-and-verification). They use generated chapters and a synthetic grant. The executable does not run the counter.

The Rust test target also includes the [generated filesystem tests](../../docs/plugins/native-permission-review.md#generated-saved-reads) on macOS and Linux. These require `mkfifo` and a local temporary filesystem that supports symbolic links and hard links. The disk worker is not compiled into the packaged executable.

## Run the macOS bundle

From `prototypes/native-services/`, build the unsigned debug app. Choose one mode to run from a desktop terminal.

```sh
../../node_modules/.bin/tauri build --debug --bundles app --no-sign -- --offline --locked
```

For generated content capture, run:

```sh
'src-tauri/target/debug/bundle/macos/Native Services Fixture.app/Contents/MacOS/native-services-fixture' --capture
```

Leave the three windows open until the app exits. Require exit code 0, `capture-probe: passed`, `editor: passed`, `consumer: passed` and `Capture fixture passed` with byte counts. The three reports can arrive in any order.

For the default read and index checks, run:

```sh
'src-tauri/target/debug/bundle/macos/Native Services Fixture.app/Contents/MacOS/native-services-fixture'
```

The build embeds all five HTML entries. The default mode opens only the workspace and probe. No development server is needed. Leave both windows open. The app exits automatically. Require exit code 0, `probe: passed`, `workspace: passed` and `Native services fixture passed`. The first two lines may appear in either order. A watchdog requests failure after 30 seconds.

## What the windows check

This section describes the default mode.

Rust creates both windows and checks the actual caller, local entry and document lifetime. Both can request a session and report a result. The [probe](frontend/probe.ts) must receive Tauri access denials for enrollment, recovery, status, advancing the synthetic index and all three plugin commands.

The [workspace](frontend/workspace.ts) registers a channel for Rust to deliver a one-use offer. Rust chooses the reader and grants. The workspace uses the private TypeScript adapter and deliberately drops one successful attachment reply and one confirmation reply. It checks bounded recovery, then reads `fixture.bin`. The [shared worker](../../src-tauri/src/plugin_native/fixture/memory.rs) returns eight fixed bytes (`87 73 68 69 0 255 128 10` in decimal). The workspace checks a missing file, malformed input, a denied subscription and a denied link request before reloading with an active credential.

The [second round](frontend/index-round.ts) has list access only. A read must fail. Rust sends a small notice for each available delivery. The adapter retrieves the status and acknowledges it. The test holds one acknowledgement while the [synthetic source](src-tauri/src/index.rs) publishes 10,000 changes and a readiness change with the same revision. A second subscriber continues receiving updates. The first must receive only the newest pending status when released. The test fills four subscription slots, checks that a fifth is refused and disposes three. Reload must release the fourth. See [bounded index delivery](../../docs/plugins/native-ipc-review.md#bounded-index-delivery).

The third document has read access again. It attaches without confirming setup. Two reads wait for confirmation. A third must fail at capacity. The workspace cancels one, fills the slot again and ends the activation. Rust must observe cancellation, end at capacity and cleanup before the run can pass.

The fixture does not test real filesystem policy, plugin setup, live grants, a real index, filesystem watchers or production traffic limits. An observed offer send failure revokes the matching session. A silent renderer hang may not produce a send failure. See the [validation record](../../docs/plugins/change-log.md#95--plugin-organization-and-native-services) for tested scope.
