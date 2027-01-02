# Application integration fixture

This opt-in prototype connects the real Rust registry and settings coordinator to a separate Tauri shell. Its design choices and fixture budgets are owner-approved. It is implemented in PR #81. It does not change normal application startup, app-data paths, CSP, capabilities or the default bundled plugin host.

Read the [approved integration guide](../../docs/plugins/application-integration-plan.md) for contracts and production boundaries. Read the [consolidated changelog section](../../docs/plugins/change-log.md#consolidated-application-integration-design) for validation results. Implementation alone does not establish a passing packaged campaign.

## Build and test

Install the repository dependencies first. Use the toolchain in [CONTRIBUTING.md](../../CONTRIBUTING.md#toolchain), with Node 26 on `PATH` for these fixture commands. Run all commands below from the repository root:

First build the static frontend:

```sh
node prototypes/application-integration/build.mjs
```

The fixture's Tauri config selects its own PNG and the repository's existing `src-tauri/icons/icon.ico`. Tauri needs the ICO to compile Windows executable resources, including the subprocess launcher. No separate icon-generation step is required.

On Windows, prebuild the native subprocess launcher before running the Node runner tests. Fetch dependencies, then build:

```sh
cargo fetch --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml
cargo build --offline --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --bin process_launcher
```

Then run the checks on each platform:

```sh
node --test prototypes/application-integration/frontend.test.mjs
node --test prototypes/application-integration/platform.test.mjs prototypes/application-integration/run.test.mjs prototypes/application-integration/resolve-pnpm-cli.test.mjs
cargo test --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --all-targets
cargo check --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --all-targets
cargo fmt --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --all-targets -- -D warnings
```

On Windows/MSVC, the fixture build script embeds a Common Controls v6 activation manifest in test executables. The library test harness links UI code that imports v6 APIs, but Tauri supplies its normal resource manifest only to binary targets. A binary-only linker override preserves Tauri's existing manifest, icon and version resources. A Windows-only library test parses its own embedded manifest and requires the Common Controls name and version `6.0.0.0` on the same assembly identity. Cross-platform regressions cover XML formatting variations and reject mismatched identities. Historical platform results and their exact source attribution belong in the [validation record](../../docs/plugins/change-log.md#consolidated-application-integration-design); they do not validate the current baseline.

If the Windows fixture-test step fails in the manual workflow, download its `windows-test-loader-<run_id>-<run_attempt>` artifact. It contains OS/Rust versions, test executable paths, PE import/dependency information when Visual Studio's `dumpbin` is available, and relevant recent Windows events when available. These logs help investigate loader failures before the test harness starts, such as `STATUS_ENTRYPOINT_NOT_FOUND`. They do not turn a failed test run into a pass. Diagnostic collection is bounded to three minutes, and the artifact is retained for seven days.

The all-target native test command includes environment-probe and launcher parsing/quoting tests, probe CLI integration tests and Windows-only process-tree integration tests. Running it on macOS or Linux does not execute the Windows-specific tests. The Linux FFI module is compiled in macOS tests without loading Linux libraries or connecting to a display; this is not native Linux preflight validation.

The frontend build writes static entries and import/source-graph audits to `dist/`. The manager graph rejects editor, plugin-host, workspace-package and Svelte dependencies. No development server is needed. See the [frontend guide](frontend/README.md) for adapter composition and controls.

The prototype's native suite compiles shared registry, integrity, manifest and resource modules alongside fixture-specific tests. It is separate from the main application's native suite. For changes to shared opening and settings adapters, also run these checks from the repository root:

```sh
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib bootstrap
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib opening_attempt
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib command_resource_settings
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
```

The native seed and campaign processes use the fixture directory as their working directory when launched by the runner. Do not manually launch the native executable against an arbitrary path or real app data.

## Bundled lifecycle campaign

The [approved lifecycle fixture plan](../../docs/plugins/bundled-lifecycle-fixture-plan.md) defines a separate opt-in campaign in this prototype. Native, frontend and runner infrastructure is implemented. **There are now 26 distinct historical passing local macOS variants across separate invocations. The two new L10 results provide current runtime evidence for their tested pre-final-documentation snapshot. The older 24 variants remain historical evidence for their tested snapshots.** The earlier approved 11-case sequence reran the six replacement-foundation cases, then ran the five L09 Quit-race cases. All 11 passed sequential exact-selector runs without runtime code changes or retries. Eight verified graceful exit code 0 and scratch removal. `l07-completion-loss`, `l07-destroy-during-create` and `l09-show-uncertain` verified expected-incomplete exit code 2 with retained scratch, not graceful cleanup. Native report assertions and supervisor process-tree cleanup were verified for all 11. The earlier 11 have desktop evidence for their tested pre-L10 source snapshot, not the current L10 implementation. They share one native/frontend source-hash pair, but have distinct rebuilt executable hashes; they are not one binary artifact. The older 13 results, including the coordinated manual cases and expected-incomplete L05 results, remain historical evidence with varying source hashes. The five-case desktop authorization is consumed and complete; no further desktop execution is approved. Smoke stays frozen at its original ten IDs. This is not a single clean smoke aggregate, full 47-variant matrix PASS or common-source run. Four distinct historical failed cases remain retained: the earlier three and the prior `l10-last-window` failure, and source hashes vary across the complete evidence set. Qualification remains false. See the [cumulative validation record](../../docs/plugins/change-log.md#durable-bundled-plugin-planning) for exact results and source attribution. Planning the remaining 21 cases and further evidence review require an owner decision. Further execution, full desktop campaigns, VM execution and new privileges remain separately gated. Manual reruns require coordination.

This campaign tests the shared lifecycle model with a generated-text workspace and an independent plugin-free status window. It opens no registry, performs no seeding and uses no manuscript files or real plugin host. Frontend consumer/provider callbacks and a separately awaited native sentinel are synthetic cleanup obligations. They do not prove registry draining or real host disposal. Reports retain `registryUsed:false`, `realHostCleanup:false` and `qualification:false`.

[`lifecycle-cases.json`](lifecycle-cases.json) fixes 47 variant IDs and their platform/manual flags. The original smoke selection remains these ten variants:

- `l01-cancel`, `l01-stale`, `l01-window-control`;
- `l03-fast`;
- `l05-failure`, `l05-pending`, `l05-stall`;
- `l06-front`, `l06-native`, `l06-destroy`.

Native, frontend and validator code also covers `l02-lost-reply`, `l04-hidden` and `l04-other-application`. Catalog metadata marks these three implemented. The manual other-application confirmation path uses the approved [status-readiness notification](../../docs/plugins/bundled-lifecycle-fixture-plan.md#manual-status-readiness). Native code validates both probe reports before the status page enables confirmation. The approved automatic `l02-lost-reply` and `l04-hidden` desktop runs passed locally with graceful cleanup. The separately approved manual `l04-other-application` case also passed in a coordinated local run. The six replacement-foundation cases are also implemented: `l06-old-incarnation-replay`, `l07-completion-loss`, `l07-destroy-during-create`, `l08-reopen-frontend`, `l08-reopen-native` and `l09-before-create`. All six are automatic exact-ID cases. The catalog now marks 26 of 47 implemented; the other 21 are unimplemented and explicitly not-run. Their [approved exact contract](../../docs/plugins/bundled-lifecycle-fixture-plan.md#approved-exact-replacement-contract) separates hidden creation, page readiness, admission, Show and frontend starts. Native and Node validators independently check both workspace lifetimes and each status lifetime. They remain part of the required full matrix. The full selector cannot PASS while required cases are not-run. Renderer-crash triggering, platform-native Quit routing, complete navigation evidence and minimum-version/architecture coverage remain unresolved gates.

The [five additional L09 cases](../../docs/plugins/bundled-lifecycle-fixture-plan.md#implemented-quit-race-slice) are also approved and implemented: `l09-during-create`, `l09-before-admit`, `l09-before-show`, `l09-show-success` and `l09-show-uncertain`. Their [approved exact contract](../../docs/plugins/bundled-lifecycle-fixture-plan.md#approved-exact-quit-race-contract) adds shared `ReadyToShow`/native-only `begin_show`, exact native aborts for never-shown candidates and fresh empty-document consent with a frontend acknowledgement after successful Show. It grants no initialization or starts. Cancellation retains the visible disabled child. All five passed in the earlier approved 11-case local macOS sequence above. Portable integration checks, including L10, passed for the pre-fix baseline; see the [cumulative validation record](../../docs/plugins/change-log.md#durable-bundled-plugin-planning). Production wiring, public SDK and permissions are unchanged.

The [two-case L10 slice](../../docs/plugins/bundled-lifecycle-fixture-plan.md#implemented-last-window-and-fixture-quit-slice) and its [exact contract](../../docs/plugins/bundled-lifecycle-fixture-plan.md#approved-exact-last-window-and-fixture-quit-contract) are approved and implemented. `l10-last-window` observes macOS Idle for at least five native monotonic seconds between two UI-thread acknowledgements, then ends the test through a separately attributed fixture Quit. Windows/Linux require direct model Exit. `l10-fixture-quit` uses the shared native Quit dispatcher and the approved `fixture-native-quit-intent` assertion. It does not activate an OS menu callback. The inspected public Tauri menu API has no portable activation method; actual application-menu/Dock routes remain separate and unimplemented. Both cases retain the exact model exit permit through status retirement and actual destruction, consume it once before terminal reporting, and arm the bridge exit slot only after report commit. The report ends before the final native exit callback; actual exit code and process-tree cleanup remain supervisor requirements. Before the validator fix, full portable integration checks for L10 passed; see the [cumulative validation record](../../docs/plugins/change-log.md#durable-bundled-plugin-planning). The full main native library suite and main Clippy results remain prior evidence and were not rerun. The earlier six-case sequence stopped at the failed `l10-last-window` attempt after four passing regressions; `l10-fixture-quit` was not run in that sequence. The failed attempt remains failed with retained evidence. The owner then approved both validator fixes and portable checks. The native and Node validators now accept the [optional, strictly bound `exit-source-gate-retained` observation](../../docs/plugins/bundled-lifecycle-fixture-plan.md#optional-unclassified-exit-observation). It grants no Quit or exit authority and replaces none of the required L10 evidence. Full portable final checks for this fix passed: the static frontend build, combined Node checks, fixture all-target native suite, fixture Clippy with warnings denied and formatting checks. See the [durable validation record](../../docs/plugins/change-log.md#durable-bundled-plugin-planning) for verified results and scope. The owner separately approved local macOS `l10-last-window`, then `l10-fixture-quit`, with inspection between launches, a stop on the first unexpected result and no automatic retry. Both passed in separate invocations without runtime changes or retries between them. Both verified native code 0, all assertions, graceful cleanup, supervisor process-tree cleanup and scratch removal, without exceeding the deadline. They share one tested native/frontend source pair, not a verified identical rebuilt binary. See the [completed two-case results and evidence limits](../../docs/plugins/bundled-lifecycle-fixture-plan.md#completed-two-case-local-macos-sequence). The two-run approval is consumed and complete. No further desktop execution is approved. The earlier desktop results describe their tested pre-L10 snapshots. The two later L10 PASS results provide current runtime evidence for their tested snapshot. The four regressions remain pre-validator-fix evidence. Smoke IDs, production wiring, public APIs, permissions and qualification gates are unchanged.

### Portable lifecycle checks

Use Node 26, installed repository dependencies and cached locked fixture Rust dependencies. Build the static frontend before native compilation. Do not rebuild it concurrently with Cargo. Run from the repository root:

```sh
node prototypes/application-integration/build.mjs
node --test prototypes/application-integration/lifecycle-frontend.test.mjs
node --test prototypes/application-integration/lifecycle-runner.test.mjs
cargo test --offline --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --lib lifecycle_fixture
```

On Windows, first prepare the native process launcher as described under [Build and test](#build-and-test). These checks do not launch a desktop app. The [cumulative validation record](../../docs/plugins/change-log.md#durable-bundled-plugin-planning) records verified portable checks and remaining platform limitations. Full portable integration, including L10, passed for the pre-fix baseline: the static frontend build, combined Node checks, fixture all-target native suite, focused shared lifecycle suite, fixture all-target Clippy with warnings denied, and both Cargo formatting checks. The full main native library suite and main Clippy results remain prior evidence and were not rerun. Portable checks themselves supply no desktop authorization or evidence; the earlier 11-case sequence supplies historical desktop evidence. The stopped six-case sequence adds four passing pre-validator-fix regressions, one failed L10 attempt and one case not run in that sequence. The later separately approved two-case sequence adds both L10 PASS results.

The [native/frontend contract](src-tauri/src/lifecycle_fixture/FRONTEND.md) defines the fixed documents, private `lifecycle_workspace` and `lifecycle_status` commands, authenticated callers, strict messages and evidence ordering. The frontend build audits both import graphs. Neither graph may import feature plugins, the component host, editor, settings workspace or enablement workspace. Commands and fixed-entry permissions belong only to this opt-in fixture path. Production startup and permissions are unchanged.

### Desktop selectors and manual steps

Prior local macOS smoke execution and the earlier 11-case exact-selector sequence are complete. The later six-case authorization stopped at the failed fifth case and is consumed; the sixth case was not run in that sequence. A subsequent separately approved two-case sequence completed both L10 cases with PASS. That approval is also consumed and complete. The five-case L09 desktop authorization is consumed. No further desktop execution is approved. Before further manual execution, coordinate the operator steps and complete the [dependency/native prebuild](#prepare-dependencies-and-native-builds) and [platform prerequisites](#packaged-campaign). Windows also needs the [absolute pnpm CLI and desktop preflight setup](#windows-pnpm-cli-and-desktop-preflight). Linux needs the documented X11/D-Bus environment. These commands describe the available selectors and run from the repository root on a prepared desktop. The original ten smoke cases and three recovery/hidden-progress exact cases have prior approved local macOS runs. The six replacement-foundation cases were rerun, then the five L09 cases ran; all 11 passed the earlier approved sequential 11-case local macOS exact-selector sequence. Further execution needs separate approval. `all` and other desktop targets remain separately gated:

```sh
node prototypes/application-integration/run.mjs --lifecycle=smoke
node prototypes/application-integration/run.mjs --lifecycle=all
node prototypes/application-integration/run.mjs --lifecycle=l03-fast
```

Choose exactly one selector per invocation. `smoke` stays frozen at the original ten variants, including their two manual variants. Marking the sixteen exact-ID additions implemented does not add them to smoke. `all` selects the complete catalog. An exact ID selects one known variant; unknown IDs reject. Do not combine lifecycle and enablement selectors, repeat selectors or add another argument. With no selector, the existing eight default campaigns still run; lifecycle is never implicit. Existing enablement campaigns and the older shutdown campaign's two-second threshold remain unchanged.

Coordinate an operator before launching a manual exact-case run. A visible Ready window alone does not exercise a close control. Without the required actions, the 120-second watchdog fails the case and the runner stops; remaining smoke cases are not-run. The manual variants require these actions:

1. **`l01-window-control`:** wait for the generated text to be ready. Use the actual window close control. Choose Cancel in the visible loss decision. Confirm the same text remains. Use the actual close control again, then choose Discard test text and close. The fixture disables Discard until the first Cancel has completed. A programmatic close is not a substitute.
2. **`l05-stall`:** the workspace must wait at its visible loss decision. The fixture must not fence, accept or start the stall automatically when `automatic:false`. When the operator is ready, choose Discard test text and close. The workspace hides and blocks its JavaScript thread for at most 15 seconds. Use Keep waiting in the independent status window during that stall. The native reply and its frontend acknowledgement must bind the same accepted attempt. Do not automate this click or use polling, script evaluation or unhide to wake the workspace. A missed step is not-run or failed evidence, never PASS.

The manual `l04-other-application` case is outside smoke and passed a coordinated local macOS desktop run. After separate execution approval, explain its steps before launch: choose **Discard test text and close**, switch to another application during the hidden interval, then return to status after at least a minute. Wait until native readiness enables **I switched to another application**, then confirm. The existing 120-second case bound still applies. A local elapsed timer never enables that button. Keep waiting acknowledges the same attempt without terminating an L04 case.

The three L05 variants and `l07-completion-loss` and `l07-destroy-during-create` declare expected-incomplete termination with native exit code `2` and retained scratch. `l09-show-uncertain` also requires expected-incomplete code `2` with retained scratch. The other 20 implemented variants require graceful termination with code `0`. Among the six replacement-foundation cases, four are graceful and the two L07 cases are expected-incomplete. Passing an expected-incomplete assertion never means successful cleanup. Force confirmation is not implemented in this smoke subset and no functioning Force control is exposed.

The runner uses fresh owned scratch and retained reports under `reports/<invocation>/`, distinct native and aggregate schemas, bounded output and evidence, strict source hashes and process-tree containment. It does not run the database seed path. Approved lab limits include one variant process at a time, 30-second setup, 120-second armed cases, 10-second containment grace and a 32-minute aggregate deadline. Unavailable prerequisites, failed assertions and not-run required cases produce nonzero results. An expected runner stop after verified negative assertions is test containment, not application Force or graceful cleanup. No automatic retries, production integration, VM runs or new privileges are authorized.

## Native enablement campaigns

The owner separately approved B1–B9 for bounded native enablement in this fixture. Use `node prototypes/application-integration/run.mjs --enablement=normal` or `--enablement=faults` from the repository root. Each selector creates a separate owned invocation and a report with `campaign: 'enablement'`. Do not combine it with another campaign selector. The normal and faults selectors retain 13 and 18 required stages respectively. The argument-free runner has eight default scenarios.

The portable `enablement-parity.test.mjs` suite builds the TypeScript reference with the standalone fixture `tsconfig.json`, not the application's generated SvelteKit configuration. It includes a clean-source regression with an unavailable `$app/tsconfig` extension. Run it after building the native planner probe as shown in the [native fixture guide](../../docs/plugins/enablement-native-review.md#run-the-fixture). An earlier application build is not a prerequisite.

The Rust and TypeScript planners read the private catalog with `schemaVersion: 1`. The manifest format also stays at version 1. The parity cases cover `project.content.read` on `project` alone and with other requirements. Only project components may require it. Even with permission coverage, the fixture reports `native-unavailable` and does not start the component. The seed and wire tests use disposable inputs. They do not change the trusted campaign package or grant content access.

The fixture's `enablement_planner.rs` retains strict artifact capture and request validation, then calls the unchanged private semantic core in `src-tauri/src/plugin_management/planner/semantic.rs`. The native fixture source fingerprint includes that exact extracted file. The separate pure bundled adapter shares those semantics without accepting artifact inputs or exposing a public JSON graph API. `bundled-planner-parity.test.mjs` independently builds the actual TypeScript planner and compares complete native plan, ordered work and write intent across 1,296 cases. Its temporary installed-artifact reference inputs stay on the TypeScript side. The manual workflow's Node parity step includes both suites. See [bundled native planner checks](../../CONTRIBUTING.md#bundled-native-planner-checks) for setup, probe build, both parity commands and focused native checks. This adds no fixture broker wiring, normal startup changes or production effects.

The normal campaign uses the plugin-free manager, two workspace WebViews, real selected-artifact records and trusted static callbacks. It checks reviewed saves, exact-instance Retry, policy, content/undo/placement preservation and controlled-reopen persistence. This does not prove verified executable delivery. Package marker files require LF line endings for exact-byte integrity checks.

The faults campaign is implemented. It requires actual native evidence, not a legacy report or manufactured stages. Scoped aggregate encoded accounting has native boundary and saved-but-unfinished tests. The campaign covers native cutoff closures, receipt expiry, full ordinary-budget exhaustion, real transaction/completion uncertainty and three controlled replacement rounds. Native errors preserve typed uncertainty at their origin; the broker does not infer it from later service validity.

The owner-approved [shared-native fault adapter and stable replacement router](../../docs/plugins/enablement-native-review.md#approved-shared-native-fault-adapter-and-replacement-routing) are implemented. The prototype enables the adapter through a fixture-only Cargo feature. Normal production builds exclude it. Native campaign code arms a fault for the exact service, write kind and durable stamp; it exposes no arbitrary SQL, callback or IPC endpoint. Each command retains its captured broker across awaits. Controlled replacement retires and drains the old broker/settings/registry, confirms old WebView destruction and reopens the owned disposable registry before installing fresh service/document identities. It adds no automatic recovery loop.

These are bounded fixture implementations, not production readiness. The fixture uses SQLite schema 3. Earlier schema-1 results do not establish packaged coverage for schema 2 or 3. See the [current validation record](../../docs/plugins/change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for evidence and remaining limitations. The owner reported passing CI and app verification for the earlier baseline. Per-platform reports have not been independently reviewed. This does not establish production or storage qualification. See [contracts, setup and source entry points](../../docs/plugins/enablement-native-review.md#implementation-status-and-caller-setup) and the [validation record](../../docs/plugins/change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning).

Build the frontend before native tests. Do not run a frontend rebuild concurrently with native compilation: Tauri embeds generated assets during compilation. The new private command requires a channel argument for every invoke; the frontend adapter supplies the workspace event channel or an inert control channel. Normal app startup, native plugin credentials and external loading remain unchanged.

## Packaged campaign

The approved cross-platform runner is implemented. The fixture uses SQLite schema 3. Earlier schema-1 results do not establish packaged coverage for schema 2 or 3. See the [current validation record](../../docs/plugins/change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for evidence and remaining limitations. The owner reported passing CI and app verification for the earlier baseline. Per-platform reports have not been independently reviewed. This does not establish production or storage qualification. The [consolidated changelog](../../docs/plugins/change-log.md#consolidated-application-integration-design) retains historical platform results and source attribution. No platform/storage configuration is qualified for production publication. Run commands from the repository root with Node 26 on `PATH`.

| Platform | Artifact exercised                                                         | Required environment                                                                       |
| -------- | -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| macOS    | Unsigned debug `.app`                                                      | Native desktop and Tauri build tools                                                       |
| Windows  | Debug executable with embedded frontend assets                             | Native desktop, installed WebView2 Runtime, MSVC build tools and prebuilt process launcher |
| Linux    | Self-built `.deb`, extracted into `reports/<invocation>/artifacts/AppDir/` | WebKitGTK 4.1, Tauri build dependencies, `dpkg-deb`, X11 display and D-Bus session         |

Windows uses Tauri's `--no-bundle` build. It does not build or test an installer. Linux uses `dpkg-deb --extract` and runs `AppDir/usr/bin/application-integration-fixture`. It never installs the package into the system's `/usr/bin`. Application artifacts, extracted files, logs and scratch stay in fixture-owned output. Toolchain and system dependency installation are separate setup steps, not runner operations.

### Prepare dependencies and native builds

Install the repository's JavaScript dependencies and platform build tools first. The [manual workflow](../../.github/workflows/application_integration.yml) lists the exact Linux packages for build-only checks and desktop runs. Desktop runs additionally need `dpkg-dev`, `xvfb`, `xauth`, `dbus-x11`, fonts and Mesa libraries. These are system prerequisites, not files the fixture installs.

The runner disables Cargo network access. Tool lookup validates executable targets but preserves the invoked path, including `cargo` and `rustc` symlinks. Rustup uses those filenames to select the tool; invoking their resolved `rustup` target would change argument handling. Populate both crates' dependency caches explicitly before invoking it. Build the static frontend before native prebuilds because native source attribution includes that output:

```sh
cargo fetch --locked --manifest-path src-tauri/Cargo.toml
cargo fetch --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml
node prototypes/application-integration/build.mjs
```

On Windows, build the launcher before any runner subprocess or preflight:

```sh
cargo build --offline --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --bin process_launcher
```

The workflow then prebuilds all fixture binaries with the same custom-protocol feature used for embedded assets. This avoids spending the runner's bounded build deadline on an initial native compilation:

```sh
cargo build --offline --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --bins --features custom-protocol
```

### Windows pnpm CLI and desktop preflight

Windows requires `WIDE_FIXTURE_PNPM_CLI` to contain the absolute path to the installed pnpm JavaScript CLI. The runner invokes it through its Node executable. It never executes `pnpm.cmd` or a shell command shim.

The workflow calls `resolve-pnpm-cli.mjs` with `pnpm/action-setup`'s `dest` output. The helper reads the installed package's `bin` metadata. It uses the declared JavaScript entry, or pnpm 12's shipped `bin/pnpm.mjs` entry when the declared bin is native. It verifies the file before exporting its path through `GITHUB_ENV`.

For a manual session where pnpm 12.4.1 is already installed globally through npm, run this PowerShell setup from the repository root. It supplies the parent of npm's global module directory to the same resolver, then sets the runner's environment variable:

```powershell
$ErrorActionPreference = 'Stop'
$env:PNPM_SETUP_DEST = Split-Path -Parent ((npm root -g).Trim())
$cli = node --input-type=module -e "import { resolvePnpmCli } from './prototypes/application-integration/resolve-pnpm-cli.mjs'; console.log(await resolvePnpmCli(process.env.PNPM_SETUP_DEST));"
if ($LASTEXITCODE -ne 0) {
    throw 'Could not resolve the installed pnpm JavaScript entry.'
}
$env:WIDE_FIXTURE_PNPM_CLI = $cli.Trim()
```

This discovers an existing installation; it does not install pnpm. A standalone pnpm executable does not by itself supply the required JavaScript entry. The Windows preflight runs PowerShell through the Job Object launcher. It calls `OpenInputDesktop` and reads registry observations of an installed WebView2 Runtime. It does not create a WebView or prove that one can start. Missing required launcher or CLI files make the invocation unavailable. A confirmed missing desktop or runtime also makes it unavailable. The aggregate exits nonzero, never PASS or a successful skip. Probe execution, parsing and supervisor failures remain failed invocations.

### Run locally or through the manual workflow

On macOS or a prepared Windows desktop:

```sh
node prototypes/application-integration/run.mjs
```

On Linux, run inside an X11 and D-Bus session. For a virtual desktop, use:

```sh
GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 xvfb-run -a dbus-run-session -- node prototypes/application-integration/run.mjs
```

With no selector, the runner executes the default campaign. Separate enablement and lifecycle selectors are described above and cannot be combined. The default path builds the platform artifact through the repository's Tauri CLI and builds the separate `seed` binary. Build output stays in this prototype's `src-tauri/target/`. Linux requires `dpkg-deb` and a usable display session. Its native `environment_probe` loads GTK and WebKitGTK 4.1 through `dlopen`, reads the WebKit version and calls `gtk_init_check` to attempt a real display connection. It inherits the run's backend/display environment and creates no window or WebView. This is stronger than checking `DISPLAY`, but it does not prove that application WebViews will start.

A probe must exit `0` and return validated JSON. The Linux probe's JSON is parsed from stdout only. GTK diagnostics on stderr remain visible in the job output and retained in `environment.log`; they do not become JSON input. Both streams count toward the shared output budget. Extra text or multiple JSON objects on stdout still fail validation. A negative `available: false` report uses `desktop-unavailable` or `webkit-unavailable` on Linux, and `desktop-unavailable` or `webview2-unavailable` on Windows. These confirmed negative observations produce aggregate `unavailable` status with a nonzero exit. Native probe error `125`, malformed output, supervisor errors and timeouts produce `failed`, not `unavailable`. Linux classifies missing libraries as unavailability; incompatible libraries, missing symbols and other probe errors remain failures.

The [Application Integration workflow](../../.github/workflows/application_integration.yml) runs only through `workflow_dispatch`. Its portable checks run on Windows and Linux. The `run_desktop` input defaults to true and enables separate desktop jobs after the checks. Setting it false selects portable checks only; that is not desktop validation. Portable checks include native planner parity and enablement report validation. Desktop jobs run all eight default scenarios once, then launch the normal and faults enablement selectors as separate invocations. A failed step fails the job; the workflow adds no retries. Reports and logs are uploaded with run/attempt-specific names for seven days, even after failure. Scratch databases, artifacts, extracted applications and Cargo targets are excluded from uploads.

Windows subprocesses run through the native [`process_launcher`](src-tauri/src/bin/process_launcher.rs). Windows assigns each suspended child to a Job Object atomically during creation, before it can resume. `KILL_ON_JOB_CLOSE` terminates descendants if the launcher exits. Combined child output and deadlines are bounded; completion requires process-tree cleanup, with a separate five-second cleanup grace. No shell fallback or retry is added.

The runner snapshots the prebuilt Windows launcher into `artifacts/supervisor/process_launcher.exe` in its owned invocation directory. It hashes and executes that immutable invocation copy, so later Cargo builds cannot overwrite the supervisor being used. Standalone subprocess tests also receive a private snapshot. This binds the recorded hash to the copied bytes; it is not independent binary reproduction.

On POSIX, every subprocess leader exit triggers termination of its isolated process group. Bounded live-process verification must complete before the runner can remove scratch. Inert zombie/dead process entries do not block cleanup because they cannot execute or retain open files. A live survivor or failed cleanup fails the run.

The runner creates a fresh invocation directory under `reports/`. Each campaign gets a separate disposable `scratch/` parent with an exact ownership marker and random run ID. On Windows, native command arguments use the namespace-prefixed path spelling returned by Rust canonicalization. Node ownership and cleanup checks keep their original canonical spelling. Seed and campaign require an exact canonical, non-link parent and matching marker. Integration and shutdown campaigns prepare two closed SQLite schema-3 databases and matching selectors. The thin seed executable calls the fixture library and uses shared registry initialization through the ordered migration list. The runner requires `schema: 3` for ordinary and enablement seeds. Resource-policy reports must include `strict-schema3-owned-startup` and `preseededSchema: 3`. The scratch marker still uses `schema: 1` and the native report still uses `version: 1`. See [registry schema status](../../docs/plugins/application-integration-plan.md#registry-schema-status). One input is primary; the other is the fixed replacement at resource revision `0`. Preseeding is test preparation, not publication or a publication receipt. Neither seed nor campaign calls publication APIs or qualification bypasses. The separate current/unknown opening cases prepare current or unsupported inputs as described below.

The runner executes eight default campaigns in separate disposable processes. Two check resource policies:

- `strict-baseline` checks the restrictive shell CSP, including blocked custom-resource connectivity.
- `requester-denial` permits connectivity to the fixed inert resource for the authorization test. Native requester checks must allow both associated workspaces with HTTP 200 and deny the manager and probe with HTTP 403. This is not permission to load package scripts.

Each run creates four separate native peers: a plugin-free manager, two real command-hosting workspaces and an unauthorized probe. The campaign checks persistence, conflicts, no-ops, duplicate-save handling, acknowledgments, cancellation accounting, frozen-workspace expiry, explicit reattachment, navigation/popup denial, reload and label reuse. The reload campaign explicitly detaches and awaits native cleanup before requiring a fresh acknowledged attachment, so it works whether the previous attachment is healthy or expired. It also performs an explicit fresh-service replacement. The stable native router switches only after old admission closes. Old shells are destroyed and recreated with fresh document lifetimes. Real frontend hosts attach to the fresh revision-`0` service. Delayed old-document requests must fail. This is controlled fixture replacement, not generation publication, restoration or automatic recovery.

Four campaigns check `slow`, `failure`, `active-save` and `force` shutdown. The failure is synthetic; real drains still run and retain the original failure warning. The active-save scenario holds an admitted native save before execution, then releases and drains it after ordinary admission closes. It does not interrupt an already-executing SQLite transaction.

Success for the two integration policies requires every mandatory native stage, both policy-specific checks, fresh-service frontend evidence and awaited cleanup. The runner compares the retained native report with stdout before removing scratch storage. It verifies ownership again before deletion. Failed runs retain scratch evidence. Logs and aggregate `result.json` remain outside scratch storage. Setup and per-campaign errors are also printed in the job log. If the output does not identify a cause, inspect the aggregate report's `error` field and each `runs[].error`, then the corresponding logs in the uploaded workflow artifact. Deadlines and output budgets are bounded. A timeout, watchdog termination, unexpected cleanup failure or missing stage fails the run even if other stages passed. The explicit `force` scenario is different: the runner requires exit code `2`, native `ok: false`, `cleanupComplete: false` and retained scratch. Its scenario PASS means expected incomplete termination was verified, never successful cleanup or rollback. WebView-reported cases are observations, not proof that hostile JavaScript applied settings honestly.

### Persistent VM development

The same runner can execute inside persistent UTM guests. Install the tools and native packages listed above inside each guest. Keep the checkout on the guest's native filesystem, not a host-shared mount. Persistent dependency caches and Cargo output reduce rebuild time. On Windows, use a short checkout path to avoid native linker output exceeding path limits.

Ubuntu desktop runs can start over SSH with the Xvfb and D-Bus command above. Install `xvfb` and `dbus-x11` as system prerequisites. If sudo requires a password, the owner must perform that installation interactively. Do not send passwords to the agent.

Windows SSH sessions may not have access to the logged-in desktop. Keep the guest user logged in. An authorized one-shot scheduled task with an interactive user token can launch the campaign in that session without storing a password. The task must run as the standard test user, collect the runner's actual exit code, and remove its task registration after completion. The campaign script must initialize its own Node/pnpm and MSVC environment; it does not inherit an SSH shell's setup. The existing runner still performs its desktop and WebView2 preflight.

The observed ARM64 Windows setup required explicitly selecting the installed ARM64 MSVC toolset with `vcvarsall.bat arm64 -vcvars_ver=14.44`. This is a guest-specific setup observation, not a required toolset version for every machine. Process-local PowerShell execution-policy bypass was used for the generated setup scripts; no machine policy was changed.

For low-memory guests, single-job Cargo builds and disabled incremental compilation reduce resource pressure. The recorded VM run also disabled dev/test debug information. Keep these settings in the test environment and record them with the evidence; they do not change the campaign's required outcomes.

Use a separate checkout or recorded source snapshot when an existing guest checkout has changes. Record the base revision and all tested working-tree changes. Preserve prior failed reports and unrelated lab evidence. These application campaigns do not require raw-device or storage replay experiments.

The current UTM guests are ARM64. Their results are useful platform evidence, but do not establish success on GitHub's x64 runners. The [consolidated changelog](../../docs/plugins/change-log.md#consolidated-application-integration-design) records exact tested snapshots and results.

## Schema-opening scenarios

The runner supplies the native-only `--upgrade-scenario` selector to the seed and native executable. Its supported values are `current` and `unknown`. The seed calls the fixture library to prepare inputs through the same registry migration path. Inputs include identity, allocation, history and permission sentinels. Each process uses a separate owned parent. Neither case migrates an older database. Ordinary opening accepts only schema 3. Schemas 1 and 2 are known legacy versions. The explicit upgrade path backs up the source once and applies all remaining steps in one transaction. Direct restore accepts only schema-3 backups. See [upgrade and restore rules](../../docs/plugins/enablement-persistence-review.md#s5-use-the-shared-schema-and-migration-path).

| Scenario  | Required outcome                                                                                                                                                          |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `current` | SQLite schema 3; resource revision `3`, caller limit `9`, shared enablement revision `5` and Manual policy preserved; no backup added even when retained evidence is full |
| `unknown` | Unsupported SQLite schema 4 refused with no ready service or new backup                                                                                                   |

The bounded backup helper retains limits of two attempts, 8 MiB per backup database and 16 MiB total evidence, including auxiliary outputs. Empty and partial attempts count. Before backup writes, it reserves the pinned source database size plus 512 KiB for transient SQLite output. It uses a fresh DELETE/FULL target and bounded inventory checks. It never prunes or reuses evidence. The directory must be exclusively host-owned; this is not a quota against hostile concurrent writers. Unit tests exercise obstruction, capacity and copy safeguards directly with current databases. Separate native tests cover both upgrade paths and rollback of the complete chain.

Opening retains ownership through readiness and separately awaited cleanup. Settings and ordinary windows start only after successful opening. Refused startup creates no windows, retries or recovery actions. The runner requires `unsupported-schema` and the exact reason `registry recovery required: unsupported registry schema version 4`. An unrelated error fails validation. The unknown case exits `1`, retains native `ok: false` with `startupOutcome: refused`, confirms cleanup and keeps scratch. Its PASS means the expected refusal was verified, not successful startup. The current case exits `0`; scratch deletion requires matching reports, confirmed cleanup and ownership verification.

Checks compare schema and logical data, not byte-identical database files. Opening can change SQLite journal configuration. These packaged cases do not establish migration rollback, crash recovery or power-loss durability. See the [full contract](../../docs/plugins/application-integration-plan.md#fixture-schema-opening-scenarios).

## Native and frontend contracts

Rust creates each fixed-entry WebView and records its role and random document-lifetime session. Every protected operation checks the actual invoking WebView, fixed entry, role capability and live session. URL parameters, copied markers and caller-supplied roles do not confer authority. Navigation and destruction revoke the old lifetime. The fixture registers no opener plugin or general filesystem, SQL, window-control or credential endpoint.

Ordinary invokes pass `{ payload: JSON.stringify(dto) }`. `settings_attach` also passes a Tauri channel as `events`. Only `session_handshake` has no arguments. `bootstrap_status` requires the ordinary version/session payload. Rust checks the 4 KiB raw UTF-8 string bound before strict object DTO decoding. Tauri may allocate the invoke envelope before this check. Native markers are 32 lowercase hexadecimal characters. Revisions and sequences are canonical nonnegative signed-64-bit decimal strings; save and delivery sequences start at `1`.

Each selected wire snapshot retains its exact native subscription snapshot. Only the matching post-application acknowledgment releases native delivery capacity. Channel-send success, reads and save responses are not application acknowledgments. Each subscriber keeps one in-progress and one latest snapshot, not a history queue.

Single-flight renewal uses a ten-second cadence, five-second response deadline and 30-second local lease measured from challenge send time. Initial attach and delivery acknowledgment each have a ten-second deadline. The frontend uses one lifetime scheduler and checks the lease synchronously on command admission. Expiry marks the client stale even if a frozen JavaScript thread missed timer callbacks. Explicit reattachment within a workspace lifetime preserves its existing ledger, dispatcher and counters. Recreated WebViews instead create fresh frontend hosts.

Save IDs are consecutive sequences within a manager lifetime. Native admission reserves bounded result capacity and advances a constant-space high-water mark together. Identical retained duplicates share their original result; changed payloads fail. Expired or evicted IDs never become new writes. Completed results expire after ten minutes or oldest-completed capacity eviction. Pending writes are not evicted or canceled by closing the manager. A transport timeout is an unconfirmed result, not rollback. Native transaction uncertainty remains a separate error.

All approved numerical bounds are listed in the [fixture budget table](../../docs/plugins/application-integration-plan.md#approved-fixture-budgets). They are not release defaults. The eight resource-setting defaults and policies remain unchanged.

## Shared adapters and cleanup

The fixture compiles shared modules directly; it does not expose a public Rust registry SDK. Source entry points are:

- [`bootstrap/mod.rs`](../../src-tauri/src/plugin_registry/bootstrap/mod.rs): ownership before strict selector validation, ordinary current-schema opening without migration, explicit bounded upgrade opening and no fallback initialization.
- [`worker/mod.rs`](../../src-tauri/src/plugin_registry/worker/mod.rs): `Registry::begin_owned`, `RegistryOpening`, `OpeningFailure` and separate awaited cleanup.
- [`command_resource_settings/mod.rs`](../../src-tauri/src/plugin_registry/command_resource_settings/mod.rs): the real settings coordinator and multiple independent `SettingsAssociation::closed().await` waiters.
- [`campaign.rs`](src-tauri/src/campaign.rs), [`owned.rs`](src-tauri/src/owned.rs) and [`replacement.rs`](src-tauri/src/replacement.rs): disposable ownership, startup, draining and explicit replacement.
- [`router.rs`](src-tauri/src/router.rs), [`commands.rs`](src-tauri/src/commands.rs), [`policy.rs`](src-tauri/src/policy.rs), [`wire.rs`](src-tauri/src/wire.rs) and [`transport.rs`](src-tauri/src/transport.rs): stable routing, authorization, strict DTOs, result retention and acknowledged delivery.
- [`shutdown.rs`](src-tauri/src/shutdown.rs), [`shutdown_commands.rs`](src-tauri/src/shutdown_commands.rs) and [`shutdown_window.rs`](src-tauri/src/shutdown_window.rs): cleanup observation, exclusive native commands and dedicated status-window authority.
- [`shutdown_campaign.rs`](src-tauri/src/shutdown_campaign.rs): isolated shutdown scenarios and bounded evidence.
- [`upgrade.rs`](src-tauri/src/upgrade.rs) and [`upgrade_data.rs`](src-tauri/src/upgrade_data.rs): current/unknown opening cases and logical preservation evidence.
- [`upgrade_backup/mod.rs`](../../src-tauri/src/plugin_registry/upgrade_backup/mod.rs): bounded non-overwriting backup evidence.
- [`run.mjs`](run.mjs) and [`platform.mjs`](platform.mjs): platform artifact selection, preflight, build, library-backed seed, eight default packaged campaigns, report validators and owned cleanup.
- [`process_launcher_windows.rs`](src-tauri/src/process_launcher_windows.rs): Windows Job Object containment, bounded output and awaited process-tree cleanup.
- [`environment_probe.rs`](src-tauri/src/bin/environment_probe.rs) and [`environment_probe_linux.rs`](src-tauri/src/environment_probe_linux.rs): Linux GTK/WebKitGTK library/version checks, display connection and explicit unavailability reporting.

A failed opening preserves its original typed error separately from its cleanup receipt. Awaiting that receipt observes worker completion. Initial database-open failures already close their partial connection in the store helper; no failed connection is reconstructed or magically retained. Maintenance failures that actually return owned resources follow the existing recovery-only retention policy. Dropping an opening attempt or owner requests cleanup but does not certify completion.

Normal exit is intercepted until attachment tasks, the native scheduler, admitted saves/results, settings operations/delivery/watchers and registry cleanup finish. Location ownership survives that cleanup. Closure notification is not drain completion. Shared `drain_settings` first waits for wire-admitted save results, then calls `settings.shutdown()`. Normal shutdown, setup-error cleanup and replacement cleanup all use this ordering so a reserved save can still enter the coordinator.

The approved [shutdown interface](../../docs/plugins/application-integration-plan.md#implemented-fixture-shutdown-interface) is implemented in a dedicated plugin-free `shutdown.html` WebView with its own native document lifetime. It appears after two seconds, or immediately on failure. Ordinary manager/workspace authority stays closed. Only the actual shutdown caller can use its four commands, through strict 4 KiB JSON payloads. It retains at most one progress channel and one confirmation token, valid for 30 seconds.

Keep waiting has default focus. Force quit opens a separate confirmation with this exact warning: “Unfinished changes may not be saved. A transaction may already have committed without a delivered response.” Cancel, Escape and closing the panel discard the token and keep waiting. Native prevents status-window closure while cleanup remains unfinished. There is no automatic force termination. Completed cleanup atomically claims normal completion before writing its report or requesting exit. If force termination wins, the normal path writes no normal result. Real failed cleanup remains unfinished in the status UI with manual Force quit available; it never automatically exits. Channel callback invocation and destruction are panic-isolated outside state locks. Confirmed force termination records failed/incomplete evidence before exit code `2`. Neither force termination nor waiting proves rollback. Four packaged reload stages verify shutdown-window destruction/recreation, a fresh lifetime and progress channel, Keep waiting focus, and old-session/token denial. The cancellation check dispatches the dialog's `cancel` event; it does not send an OS-level Escape keystroke. The full production shutdown interface remains planned.

## Limits

This fixture imports no external plugin package. Its resource asset is verified and inert. It implements no production installer, permission grants, recovery actions, application launch forwarding, first-run publication or upgrade-backup retention policy. Normal application data and startup remain untouched.

Production publication qualification is blocked. Windows research remains deferred. macOS fixture results cannot qualify Windows, Linux, macOS 13.3, device power-loss behavior or production release settings. Current validation belongs in the changelog, not an inferred PASS from implemented campaign code.
