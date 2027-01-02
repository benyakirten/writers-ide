# Native services fixture

This standalone Tauri app tests the [private plugin bridge](../../docs/plugins/native-ipc-review.md#packaged-read-fixture). It does not start WIDE, load a plugin, open a registry or open a user project. Only this fixture registers the three plugin commands. In the default mode, Rust selects a synthetic activation with either `project.files.read` or `project.files.list` for each workspace document. There is no native link opener.

## Registry-backed content tests

The [Stage 5B Rust tests](../../docs/plugins/content-authorization-review.md) create a temporary registry, verified packages and generated chapters. They check saved decisions, setup, live and recorded reads, and revocation. The [Stage 5C tests](../../docs/plugins/content-concurrency-review.md) add three independently authorized components. They check shared limits, writer priority, chapter scheduling, subscription delivery and stale results. These tests do not start the executable or change its synthetic grants. Run them from the repository root:

```sh
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --all-targets -- capture::registry_fixture capture::authorization capture::owner capture::concurrent
```

## Generated content capture

The `--capture` executable flag selects the [approved Stage 3 transport](../../docs/plugins/content-transport-review.md) instead of the default read and index checks. T1–T5 are implemented. The packaged capture checks passed locally on macOS. The [Stage 4A tests](../../docs/plugins/word-count-review.md#stage-4a-evidence) check the counter and Git body identities separately. The separate [word-count mode](#incremental-project-word-count) uses Git.

The [Rust host](src-tauri/src/capture/transport.rs) creates three WebViews. It starts with [three generated chapters in memory](src-tauri/src/capture/data/mod.rs). It does not connect the desktop editor to Git.

- The [editor](frontend/capture/editor.ts) enrolls a channel with `editor_capture`. It pins the generated position before sending any data. For `live`, it uploads a plan and pending bodies one frame at a time. Each frame needs a matching acknowledgement. For `recorded`, it sends no data frames.
- The [consumer](frontend/capture/consumer.ts) first requests a snapshot with file access alone. Rust must refuse before notifying the editor. After reload, a new activation has a separate synthetic content grant. The consumer requests a Unicode draft, a recorded snapshot, a 100-chapter outline and a near-limit draft. It claims each snapshot, reads selected chapters and disposes the handle. It also checks read cancellation and body versions.
- The [capture probe](frontend/capture/probe.ts) must be denied both editor and plugin commands. The editor and consumer also check that neither can use the other's routes.

Rust requires all three reports, the file-only refusal, four claims and an idle capture owner within 75 seconds. The frontend reports timings and byte counts. Rust tracks peak staged and retained bytes. These counters do not measure total process memory or recording latency.

## Incremental project word count

Use `--word-count` as the only argument. The [twenty-pass scenario](../../docs/plugins/word-count-ipc-review.md#stage-4c8-evidence) passed in the unsigned debug bundle on macOS. The earlier [macOS run](../../docs/plugins/word-count-ipc-review.md#stage-4c7-evidence) covered only the first ten passes. **Further packaged runs require separate approval.** Rust creates and publishes a generated 100-chapter project in a private temporary directory. The fixture accepts no path. It does not use a writer’s project or normal application settings.

- The [editor](frontend/word-count/editor-entry.ts) opens chapter 42 directly in the paged workspace. It alone can call `fixture_writer`, `editor_capture` and `fixture_display`. It checks for one chapter at a time and one writer load. Undo and Redo of the second edit each replace the view of chapter 42.
- The [consumer](frontend/word-count/consumer-entry.ts) alone can use the three plugin commands and `fixture_counter`. File access must grant neither snapshot access nor counter binding. After ending that activation and reloading once, the consumer receives a separate synthetic content grant. Its TypeScript counter reads all 100 chapters for each initial count. It disposes each snapshot before sending a total. Completion waits for the editor to acknowledge that it showed the result.
- The [probe](frontend/word-count/probe-entry.ts) can only request a session and report its verdict. All three documents test the [role restrictions](../../docs/plugins/word-count-ipc-review.md#p1-separate-callers-and-dependencies).

The [integrated native reader](../../docs/plugins/word-count-ipc-review.md#stage-4c14-evidence) gives recording and history moves priority over new chapter reads. Each claimed snapshot creates a private repository only if it reads Git. The [packaged regression](../../docs/plugins/word-count-ipc-review.md#stage-4c15a-evidence) passed all 20 checks with this reader. Use the [controlled native comparison](#measure-the-integrated-native-reader) to check overlap without launching the app.

The editor starts with 200 words in each mode. The script adds a word and checks 201 live words against 200 recorded words. It starts recording and holds the successful reply while the editor accepts a second word. Both totals are hidden until the editor applies the reply and the queued count can run. The live total reaches 202 while the recorded total reaches 201. After the second recording both show 202. Undo restores 201 and Redo restores 202. Up to this point, only chapter 42 is read again. Rust checks that its ordinary file still matches the initial publication.

The extended scenario runs five scripted actions in the isolated workspace. In Project Outline, **Rename Chapter** changes `Chapter 42` to `Revised chapter`. **Move Down** places it after `Chapter 43`. **Add Chapter** inserts a blank `Chapter 101` after the moved chapter. Undo and Redo target the addition. After each action, require 202 live words followed by 202 recorded words. Each mode reads 0, 0, 1, 0 and 1 bodies respectively. Only the blank chapter needs a read. Separate removal and merge cases use controlled tests only.

The editor then closes the project. Native Close revokes content access without waiting for the consumer’s report. Rust requires all three reports and its own count and read checks within 75 seconds. After the event loop returns, it allows up to 30 seconds for workers to drain before removing the temporary directory. This scenario does not exercise Visit, file-update failures or performance comparisons.

## Packaged word-count measurement

The [M1–M5 contracts](../../docs/plugins/word-count-packaged-measurement.md#approved-contracts) are approved. They are implemented in this fixture only. The [first campaign](../../docs/plugins/word-count-packaged-measurement.md#first-packaged-campaign) stopped after idle passed and active exited with code 1. The [second campaign](../../docs/plugins/word-count-packaged-measurement.md#stage-4c15f-packaged-comparison) passed all five pairs and the cancellation trial. It did not explain the earlier failure. **Further packaging or launches require separate approval.** Do not rerun the supervisor as a test.

The [campaign supervisor](measure-packaged-word-count.mjs) selects the small workload with no arguments. It creates a fresh `performance-results/word-count-campaign-` directory with a random suffix. It writes `campaign.json` there. A failed trial can also produce `failure.json` with [validated native evidence](../../docs/plugins/word-count-packaged-measurement.md#stage-4c15e-failure-evidence-for-timing-trials). Timing trials do not enable frontend progress. Missing failure evidence does not imply success. The supervisor leaves earlier reports untouched.

The approved [M6–M9 manuscript comparison](../../docs/plugins/word-count-packaged-measurement.md#stage-4c17-manuscript-comparison) passed [all 11 packaged launches](../../docs/plugins/word-count-packaged-measurement.md#packaged-manuscript-results) on macOS. Further builds and launches need separate approval. The supervisor accepts `--manuscript` as its sole argument for this workload. Rust selects one fixed idle, active or cancel trial. The session identifies the workload and trial across the consumer reload. The session's measurement field, native timing and failure output, and saved reports use V2. **Terminal `fixture_report` messages still use V1.** Only manuscript gestures add `firstFrameUs` and `frameGapUs`. Both edits start on a frame. Reports go to a separate `performance-results/word-count-manuscript-` directory with a random suffix. The active diagnostic remains small only.

Each comparison uses five alternating idle and active pairs. Both variants edit chapter 42 twice. Only the active consumer counts the generated project. Rust must show that a read paused during the first recording and resumed on the original snapshot. A separate cancellation trial targets the paused read. Neither trial delays the writer to force overlap. A missed window is inconclusive. A stale total shown as current is a failure. The ordinary twenty-pass scenario remains separate.

### Active trial diagnostics

[D1–D4](../../docs/plugins/word-count-packaged-measurement.md#stage-4c15c-failure-diagnostics) are approved and implemented only in this fixture. The separate active diagnostic uses the same workload and deadlines. Rust freezes the first native failure before teardown. Each role can send bounded progress markers for slow or failed operations. The [single packaged diagnostic](../../docs/plugins/word-count-packaged-measurement.md#stage-4c15d-packaged-diagnostic) passed with no markers. Missing markers are inconclusive. The cause of the first campaign failure remains unknown.

The [diagnostic supervisor](diagnose-packaged-word-count.mjs) checks the active workload but saves only [diagnostic and process evidence](../../docs/plugins/word-count-packaged-measurement.md#d4-keep-failure-evidence-separate-from-benchmark-results) in `performance-results/word-count-diagnostic.json`. It does not contribute a timing pair. **Do not run either supervisor, package the fixture or launch it. Preserve `performance-results/word-count-packaged.json`.**

## Check without launching

Follow the [toolchain setup](../../CONTRIBUTING.md#toolchain) and install the Tauri desktop build prerequisites for your platform. Run these commands from the repository root. The first Cargo fetch may contact the registry.

```sh
cargo fetch --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml
pnpm build:locales
pnpm exec tsc -p prototypes/native-services/tsconfig.json
pnpm exec svelte-check --tsconfig ./prototypes/native-services/tsconfig.json
node --test prototypes/native-services/workspace.test.mjs
node --test prototypes/native-services/measure-packaged-word-count.test.mjs
node --test prototypes/native-services/diagnose-packaged-word-count.test.mjs
node --test prototypes/native-services/frontend/word-count/trial-browser.mjs
pnpm exec vitest run --root prototypes/native-services frontend/capture frontend/word-count
node prototypes/native-services/build.mjs
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib -- local_project::storage::tests::capture plugin_native::fixture::content
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --all-targets
cargo clippy --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path prototypes/native-services/src-tauri/Cargo.toml --check
```

The [campaign tests](measure-packaged-word-count.test.mjs) use synthetic process output and memory samples. The [diagnostic tests](diagnose-packaged-word-count.test.mjs) use simulated processes and temporary files to check the parser, watchdog, cleanup and report separation. Use only the `.test.mjs` files for supervisor checks. Vitest includes [progress marker tests](frontend/word-count/progress.test.ts). The [native recorder](src-tauri/src/capture/transport/diagnostics.rs) observes state without granting access or completing a role.

The [trial browser test](frontend/word-count/trial-browser.mjs) opens WebKit with simulated transport for idle, active and cancellation. The [frame alignment comparison](../../docs/plugins/word-count-packaged-measurement.md#stage-4c16-second-edit-frame-alignment) runs 36 additional WebKit samples in the same command. It prints paired second-edit timings for the original simulated replies and two controlled release schedules. The test does not enforce a performance threshold. These checks do not start Tauri. Vitest covers the [trial protocol](frontend/word-count/trial.test.ts) and [role reports and timeouts](frontend/word-count/run.test.ts). The fixture Cargo suite includes [native trial scenarios](src-tauri/src/capture/transport/integration/measurement.rs) with temporary Git storage.

The application Vitest configuration only searches `src/`. The explicit fixture root selects the [capture frontend tests](frontend/capture/capture.test.ts). Build the frontend before compiling the Rust fixture. The fixture's [capture tests](src-tauri/src/capture/tests.rs) use a controlled clock. They cannot verify Tauri capability enforcement or raw WebView transfers.

The [Stage 4C.1 protocol tests](../../docs/plugins/word-count-ipc-review.md#stage-4c1-evidence) exercise writer operations, refresh hints and result delivery with a controlled clock. Add `plugin_native::capture::count` after `--all-targets` in the fixture test command to select them. They do not register commands or open WebViews.

The [Stage 4C.2 tests](../../docs/plugins/word-count-ipc-review.md#stage-4c2-evidence) use `tempfile` and the same vendored `git2` build as WIDE. Cargo builds libgit2 locally. Rust creates a temporary 100-chapter project, reads snapshots through desktop storage and removes the project after each test. No project path or system Git command is needed. To run just the Git integration tests:

```sh
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --all-targets plugin_native::capture::count::writer::project
```

The native integration test supplies the writer requests directly. It checks five records and both pairs of history moves. It does not run the editor or the TypeScript counter. To check the [native role transitions and cleanup](src-tauri/src/capture/transport/integration.rs) without WebViews, run the first command below. The optional second command builds the binary with embedded assets. It does not package or launch the app.

```sh
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --all-targets plugin_native::capture::transport
cargo build --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --features custom-protocol --bin native-services-fixture
```

The [Stage 4C.3 workspace test](workspace.test.mjs) needs the Chromium and WebKit binaries from the toolchain setup. Run `pnpm build:locales` first to generate the messages used by shared workspace modules. The test builds the Svelte editor in memory and serves its assets through Playwright request interception. It opens chapter 42, types, captures a draft, delays a recording reply, checks Undo and closes. The test supplies both transports. It does not open a Git project, start a desktop app or add a page to the packaged fixture. The [editor tests](frontend/word-count/editor.test.ts) also check interruption and upload deadlines.

The [Stage 4C.4 coordination tests](frontend/word-count/coordination.test.ts) use a simulated host to connect the snapshot adapter, incremental counter and display. They run in the Vitest command above. The browser test separately checks the mounted workspace with supplied totals. It checks all five records and both pairs of history moves. It compares the two typing requests against the same edits with analysis disabled. It rejects a result when typing makes it stale. Neither test connects to the Rust storage process. See [what these checks establish](../../docs/plugins/word-count-ipc-review.md#stage-4c4-evidence).

The [Stage 4C.9 failure checks](../../docs/plugins/word-count-ipc-review.md#stage-4c9-evidence) run with the same non-launch commands. Vitest checks failed and superseded counts, cancellation and fresh openings. Chromium and WebKit use a controlled clock to check rejected and late writer replies. Cargo tests check revocation during a held Git read and recovery after an unconfirmed recording. The packaged `--word-count` script does not inject these failures.

The [Stage 4C.10 checks](../../docs/plugins/word-count-ipc-review.md#stage-4c10-evidence) use Cargo for Git revision visits and an ordinary file conflict. Vitest checks incremental reads across simulated visits. To exercise the application’s Revision History controls and file-update failures with simulated storage, run `pnpm exec playwright test e2e/local-project-git-undo.test.ts --grep 'Editor content capture' --workers=2` from the repository root. These browser tests do not launch the desktop app. The packaged writer still restricts Visit to the seed revision.

The Rust test target also includes the [project content model and word counter](../../docs/plugins/project-content-review.md#first-implementation-and-verification). They use generated chapters and a synthetic grant. This Rust reference counter is test-only. The word-count executable mode uses the TypeScript counter.

The Rust test target also includes the [generated filesystem tests](../../docs/plugins/native-permission-review.md#generated-saved-reads) on macOS and Linux. These require `mkfifo` and a local temporary filesystem that supports symbolic links and hard links. The disk worker is not compiled into the packaged executable.

## Check the generated manuscript

From the repository root, run the [native manuscript checks](src-tauri/src/capture/data/tests/manuscript.rs) with the locked dependencies from [fixture setup](#check-without-launching):

```sh
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --bin native-services-fixture capture::data::tests::manuscript -- --include-ignored --nocapture --test-threads=1
```

Expect three tests. The generator and reference checks run in the ordinary suite. The 200,000-word test runs only when selected with ignored tests enabled. It creates a temporary Git project and prints document and request sizes, not manuscript text. It checks one writer load, two recordings and live and recorded snapshot reads. It does not start a WebView or run the TypeScript counter. See the [native snapshot results](../../docs/plugins/word-count-packaged-measurement.md#native-manuscript-checks).

After [fixture setup](#check-without-launching), run the manuscript trial checks separately from the repository root. The environment variable adds cases to the default frontend and WebKit suites. It does not select a desktop workload. The supervisor tests need no opt-in flag.

```sh
WIDE_TEST_MANUSCRIPT=1 pnpm exec vitest run --root prototypes/native-services frontend/capture frontend/word-count
WIDE_TEST_MANUSCRIPT=1 node --test prototypes/native-services/frontend/word-count/trial-browser.mjs
node --test prototypes/native-services/measure-packaged-word-count.test.mjs
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --bin native-services-fixture capture::transport::integration::measurement::manuscript -- --ignored --test-threads=1
```

Vitest runs the TypeScript counter against simulated chapter reads. WebKit mounts the paged editor with simulated replies and totals. Both use 37 paragraphs of 54 repeated `example` words after the title. They do not reproduce Rust's prose or its encoded size. The supervisor tests simulate process output and cleanup. The last command runs one ignored native transport test. It checks idle, active, cancellation, late cancellation and a redundant refresh in five separate temporary Git projects. None of these checks measures a packaged app.

## Measure word count without launching the desktop app

These two opt-in diagnostics run independently. Use the [toolchain](../../CONTRIBUTING.md#toolchain), Playwright Chromium and the locked Cargo dependencies above. From the repository root, run one command at a time. Avoid other builds and benchmarks while sampling.

```sh
pnpm build:locales
node prototypes/native-services/measure-word-count.mjs
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --bin native-services-fixture plugin_native::capture::count::writer::project::tests::measurements::paired_record_and_cancel -- --exact --ignored --nocapture --test-threads=1
```

The [browser comparison](../../docs/browser-performance/context.md#controlled-word-count-benchmark) builds in memory. It prints medians and replaces `performance-results/word-count.json` with the raw samples and summary. The Rust command selects one ignored test. It creates its own temporary Git projects and prints recording and cleanup times in microseconds. Check that Cargo ran one test, not zero. Neither command measures desktop IPC or enforces a performance target. See [measurement limits and results](../../docs/plugins/word-count-ipc-review.md#stage-4c11-evidence). Packaging and launching the [separate comparison](#packaged-word-count-measurement) still require approval.

### Investigate recording contention

Run this separate diagnostic from the repository root with no other benchmark running:

```sh
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --bin native-services-fixture local_project::storage::record_contention::compare_reader_loads -- --exact --ignored --nocapture --test-threads=1
```

This ignored test compares nine reader workloads over four rounds. It uses a new generated Git project for each trial. It does not launch a WebView. Expect 36 sample lines and one passing test. Group lines by `load` and compare the median `record_us` across rounds. The first four phase fields measure parts of that same recording. `steps` counts reader operations, including an operation that finishes after the write. `reader_us` includes any time parked. The remaining fields are accumulated reader phase times, not writer delays. A zero can mean the phase was not instrumented for that workload. See [workloads, results and limitations](../../docs/plugins/word-count-ipc-review.md#stage-4c12-evidence).

### Compare writer priority and private read passes

Run this ignored native test from the repository root with no other benchmark running. It does not launch the app.

```sh
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --bin native-services-fixture plugin_native::capture::count::writer::project::tests::measurements::compare_passes -- --exact --ignored --nocapture --test-threads=1
```

Expect 25 sample lines and one passing test. Group samples by `mode`. Compare median `record_us` from request decoding through settlement and `scan_us` from the first request through disposal. `Off` has no scan. `Current` is the original comparison baseline. It uses a new private repository per chapter. `Scheduling` pauses new reads for recording. `StorageOnly` reuses one private repository and skips flushing disposable read copies. `Combined` does both. Each active scan checks 100 Git bodies. `reads_during` counts completions inside the recording interval, not admissions. See [results and limits](../../docs/plugins/word-count-ipc-review.md#stage-4c13-evidence).

### Measure the integrated native reader

Run from the repository root without other benchmarks. This ignored test uses the native word-count request handlers and workers. It does not start a WebView.

```sh
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --bin native-services-fixture plugin_native::capture::transport::integration::priority::compare_integrated_scans -- --exact --ignored --nocapture --test-threads=1
```

Expect five pairs and one passing test. Both cases claim a live snapshot. Compare `record_us` with an idle handle (`scan=false`) and with 100 reads (`scan=true`). `paused` counts requests held for a writer. `scan_us` includes disposal but not asynchronous directory removal. The test checks the original chapter texts, the recorded edit after reopening, unchanged publication and cleanup. See [results and limits](../../docs/plugins/word-count-ipc-review.md#integrated-native-comparison).

## Run the macOS bundle

Run `pnpm build:locales` from the repository root before building the Svelte entries. Then from `prototypes/native-services/`, build the unsigned debug app. Choose one mode to run from a desktop terminal.

```sh
../../node_modules/.bin/tauri build --debug --bundles app --no-sign -- --offline --locked
```

The bundle embeds eight HTML entries. For the [incremental count](#incremental-project-word-count), after approval, run:

```sh
'src-tauri/target/debug/bundle/macos/Native Services Fixture.app/Contents/MacOS/native-services-fixture' --word-count
```

Leave all three windows open without typing. Require exit code 0, `count-editor: passed`, `count-consumer: passed`, `count-probe: passed` and `Word-count fixture passed: 20 passes, live/recorded 200/200, edit 201/200, second edit live 202, record 1 recorded 201, record 2 202/202, Undo 201/201, Redo 202/202, rename/reorder/Add/Undo Add/Redo Add 202/202; 212 consumer reads, 210 Git reads, one editor load, five records, ordinary file unchanged; temporary project removed`. A timeout or missing cleanup confirmation is not a pass.

For generated content capture, run:

```sh
'src-tauri/target/debug/bundle/macos/Native Services Fixture.app/Contents/MacOS/native-services-fixture' --capture
```

Leave the three windows open until the app exits. Require exit code 0, `capture-probe: passed`, `editor: passed`, `consumer: passed` and `Capture fixture passed` with byte counts. The three reports can arrive in any order.

For the default read and index checks, run:

```sh
'src-tauri/target/debug/bundle/macos/Native Services Fixture.app/Contents/MacOS/native-services-fixture'
```

The default mode opens only the workspace and probe. No development server is needed. Leave both windows open. The app exits automatically. Require exit code 0, `probe: passed`, `workspace: passed` and `Native services fixture passed`. The first two lines may appear in either order. A watchdog requests failure after 30 seconds.

## What the windows check

This section describes the default mode.

Rust creates both windows and checks the actual caller, local entry and document lifetime. Both can request a session and report a result. The [probe](frontend/probe.ts) must receive Tauri access denials for enrollment, recovery, status, advancing the synthetic index and all three plugin commands.

The [workspace](frontend/workspace.ts) registers a channel for Rust to deliver a one-use offer. Rust chooses the reader and grants. The workspace uses the private TypeScript adapter and deliberately drops one successful attachment reply and one confirmation reply. It checks bounded recovery, then reads `fixture.bin`. The [shared worker](../../src-tauri/src/plugin_native/fixture/memory.rs) returns eight fixed bytes (`87 73 68 69 0 255 128 10` in decimal). The workspace checks a missing file, malformed input, a denied subscription and a denied link request before reloading with an active credential.

The [second round](frontend/index-round.ts) has list access only. A read must fail. Rust sends a small notice for each available delivery. The adapter retrieves the status and acknowledges it. The test holds one acknowledgement while the [synthetic source](src-tauri/src/index.rs) publishes 10,000 changes and a readiness change with the same revision. A second subscriber continues receiving updates. The first must receive only the newest pending status when released. The test fills four subscription slots, checks that a fifth is refused and disposes three. Reload must release the fourth. See [bounded index delivery](../../docs/plugins/native-ipc-review.md#bounded-index-delivery).

The third document has read access again. It attaches without confirming setup. Two reads wait for confirmation. A third must fail at capacity. The workspace cancels one, fills the slot again and ends the activation. Rust must observe cancellation, end at capacity and cleanup before the run can pass.

The fixture does not test real filesystem policy, plugin setup, live grants, a real index, filesystem watchers or production traffic limits. An observed offer send failure revokes the matching session. A silent renderer hang may not produce a send failure. See the [validation record](../../docs/plugins/change-log.md#95--plugin-organization-and-native-services) for tested scope.
