# Contributing

Writer's IDE is a word processor built with Svelte 5, ProseMirror, Tauri and Rust.
Keep changes focused. Follow the existing patterns and add tests when behavior changes.

## Toolchain

Use these versions:

| Tool    | Required version                       |
| ------- | -------------------------------------- |
| pnpm    | 12.4.1, pinned in `package.json`       |
| Node.js | `^22.22.2` or `^24.15.0` or `>=26.0.0` |
| Rust    | 1.90 or newer                          |

CI uses Node.js 24. The Node.js minimum follows jsdom's supported releases.

Install dependencies and browser test engines:

```sh
pnpm install --frozen-lockfile
pnpm exec playwright install chromium webkit
```

On Linux, add `--with-deps` to the Playwright command to install system dependencies.

The unit suite and manifest-to-runtime browser fixture also compile a private Rust producer. Fetch its locked dependencies once before running those tests:

```sh
cargo fetch --locked --manifest-path tooling/manifest-runtime/Cargo.toml
```

This setup step may access the Rust package registry. Test generation is offline and locked. `pnpm test:manifest-runtime:build` runs its Rust and Node tooling checks; `pnpm test:manifest-runtime` runs the two-page Chromium/WebKit integration fixture. These tests do not enable production plugins or native services.

The frontend uses SvelteKit 3, Vite 8, and plain CSS.
SvelteKit configuration lives in `vite.config.ts`, not `svelte.config.js`.
The macOS minimum is 13.3 Ventura, as set in `src-tauri/tauri.conf.json`.
Firefox is not part of the Tauri test matrix described below.

See [dependency maintenance](docs/dependencies.md) for upgrade commands and outstanding advisories.

## Organize code around APIs and ownership

Group TypeScript, Svelte and Rust files by the capability they provide. An API is the set of operations and types that other code should use. It can be internal to the application. A directory does not make its contents part of the public plugin SDK.

- Give each substantial module an obvious entry point. A descriptive file such as `planner.ts` works as well as `index.ts`. In Rust, use a named module file or `mod.rs`. Follow the surrounding convention.
- Keep the implementation, types, tests and fixtures close to their owner. For example, an enablement planner can own `planner.ts`, `model.ts`, `snapshot.ts` and `planner.test.ts` in one folder. Keep integration tests at the level they exercise.
- Nest a helper under the one API that owns it. Put a genuinely shared capability at the nearest common level. Coordinators call narrower modules. Avoid imports back into the coordinator and cycles through entry points. The tree shows ownership, not every call.
- Import another module through its intended entry point. Keep private helpers private. In Rust, expose only the items callers need and use the narrowest practical visibility. Keep workspace-only TypeScript entry points separate from package exports for plugin authors.
- A small API can stay in one file. Avoid folders for individual helpers, broad collections of unrelated types or utilities, and naming rules based on file counts.

When moving files, preserve supported imports and behavior. Check build scripts, test discovery, fixtures, generated SDK inputs and current guides as well as source imports. See the [organization plan](docs/organization/context.md) for the review order and checks.

## Code style

These rules apply to JavaScript, TypeScript and Svelte `<script>` blocks.

### Use types for data and interfaces for behavior

Use `type` for struct-like data: records, component props, options, snapshots, event payloads and registration descriptions. A data record can contain callbacks without becoming a behavioral contract. Context objects that group data and service references are also data types.

Use `interface` for behavioral contracts. These describe operations an implementation must provide, such as service methods, lifecycle methods or a callable function signature. A class can use `implements` to declare that it fulfills one of these contracts. An object literal can fulfill the same contract without a class. Behavioral interfaces may include state needed by their operations, such as a task handle's status and cancellation signal.

The following declarations illustrate the convention. They are not application APIs:

```ts
type DocumentSummary = {
	id: string;
	title: string;
};

interface DocumentReader {
	read(id: string): DocumentSummary | null;
}

interface Dispose {
	(): void;
}
```

Use type aliases for unions, tuples, mapped types and aliases of existing types as well. Use intersections to combine data shapes. Preserve method-versus-function-property syntax when refactoring; changing it can change TypeScript's function assignability rules.

Keep interfaces where TypeScript requires declaration merging or module augmentation. For example, adding a property to the browser's global `Window` interface requires another interface declaration. Do not rewrite generated declarations or third-party code to enforce this convention.

### Keep processing steps separate

Use roughly one meaningful action per statement. Give intermediate results descriptive names when an expression combines collection transformation, collection construction and inspection. Put those steps before the condition that uses their results. Wrapping a long expression across several lines does not separate its steps.

This standalone validation helper illustrates the rule:

```ts
// Avoid
if (new Set(values.map(getKey)).size !== values.length) {
	throw new Error('Duplicate declaration');
}

// Prefer
const keys = values.map(getKey);
const uniqueKeys = new Set(keys);
if (uniqueKeys.size !== keys.length) {
	throw new Error('Duplicate declaration');
}
```

Separate chains with distinct processing stages, such as filtering records, mapping their values and sorting the result. Keep simple function composition, short predicates, ordinary property access and fluent APIs when they remain easy to read. For example, `unique(array(row.commands, 32, command), (value) => value.id)` is fine when `array`, `command` and `unique` are small validation helpers. Do not introduce a variable for every nested call.

Preserve evaluation order, short-circuiting, callback receivers and asynchronous behavior. Do not move work out of a branch if it was conditional. Do not add intermediate full-size copies merely to satisfy this rule.

### Give long inline implementations a name

Extract long inline callbacks into named functions or local helpers when their implementation obscures the surrounding call or data declaration. A permissions field should show which parser it uses, rather than contain that parser's validation algorithm. Keep the helper close to its caller when it depends on local state.

Short predicates, small object projections and simple wrappers can stay inline. Test bodies, lifecycle callbacks and browser evaluation callbacks can also stay inline when the callback is the natural unit of work. Extract the algorithms nested inside them when needed. This is a readability rule, not a fixed line-count limit.

These readability rules require review. Oxfmt and Oxlint do not enforce the distinction between simple composition and separate processing stages.

### Keep mutations out of conditions

Do not put assignments, `++` or `--` in an `if`, `while`, `do…while` or `for` condition.
Update values in separate statements.

```ts
// Avoid
if (owners++ === 0) {
	startWorker();
}

// Prefer
owners++;
if (owners === 1) {
	startWorker();
}
```

Preserve the original order of operations when making this change.
A postfix increment compares the old value. A prefix increment compares the new value.

Increment and decrement expressions are allowed outside conditions.
For example, they may appear in a `for` loop's update clause:

```ts
for (let index = 0; index < count; index++) {
	processItem(index);
}
```

Ordinary predicate calls such as `if (isReady())` are allowed.
Do not hide mutations in a predicate helper to avoid this rule.
Linting cannot generally detect that behavior.

### Always use braces for control flow

Use braces for `if`, `else`, `for`, `for…of`, `for…in`, `while` and `do…while` bodies.
This includes single statements. Ordinary `else if` chains are allowed.

```ts
// Avoid
if (stopped) return;

for (const job of jobs) job.cancel();

// Prefer
if (stopped) {
	return;
}

for (const job of jobs) {
	job.cancel();
}
```

### Formatting and linting

Use the existing Oxfmt and Oxlint configuration.
Oxfmt formats code, including Svelte components and CSS.
Oxlint checks code rules. Formatting does not replace those checks.

```sh
pnpm lint
pnpm lint:fix
```

`lint` checks formatting and lint rules.
`lint:fix` applies safe lint fixes, then formats the files.

For a focused change, check the files you touched:

```sh
pnpm exec oxfmt --check path/to/file.ts
pnpm exec oxlint path/to/file.ts
```

Oxlint preserves the supported rules from the previous ESLint configuration.
This includes the underscore-prefix exception for unused variables.
It checks Svelte `<script>` blocks, not templates.
It therefore does not replace every `eslint-plugin-svelte` check.
Use `pnpm check` for Svelte and TypeScript diagnostics.

Do not assume either tool adds braces or removes mutations from conditions.
The project rules still apply when a tool does not enforce them.
They do not prohibit all uses of `++` or `--`.

Use the project's toolchain requirements above, even if an individual tool supports an older Node.js version.

## Writing documentation

These five rules apply to all documentation, including READMEs, examples and design guides. Review all five before finishing a documentation change.

1. **Use simple sentences.** Include only necessary clauses. Split a sentence when it tries to explain several things. More short sentences can be clearer than one dense sentence.
2. **Choose clarity over cleverness.** Minimize metaphor. Use jargon only when it is the best term. Explain unfamiliar terms before relying on them.
3. **Assume little or no project context.** Write for someone who does not know the repository, surrounding conversation or implementation history. Start with the document's purpose and what the reader needs to know.
4. **Explain API-specific context.** Assume JavaScript knowledge, not knowledge of this project's API design. Explain where an example belongs, who calls it, when it runs and how its inputs are supplied. Make it understandable on its own, or link directly to the prerequisite explanation. For example, explain that the plugin host calls `activate(context)` when enabling a registered plugin. Do not expect readers to infer that lifecycle from a code fragment.
5. **Keep discarded designs out of current guides.** Describe current behavior and genuinely planned work. Remove ideas rejected during discussion and APIs replaced before release. Keep that history only in changelogs. There is no need for migration commentary about unreleased designs that nobody has used. Preserve warnings about real current limitations.

Separate current behavior, approved plans and open decisions. Put detailed history and verified test results in changelogs. Do not make readers decode branch names or phase numbers before understanding a feature.

Keep examples accurate and supply their prerequisites. Link to exact sections rather than asking the reader to search another guide.

**Keep all documentation up to date.** Review documentation whenever behavior, APIs, examples, setup or plans change. Update every affected guide in the same change, including related references. Do not defer known stale instructions to a later cleanup. Preserve historical changelogs as records of their time; keep current guidance accurate separately.

Document completed functionality in the pull request that implements it. Do not leave it marked as planned until merge. State where it works, such as in Storybook or in the app. Keep commit IDs, branch status and merge metadata in changelogs rather than general overviews. General guides should explain the current system without requiring an edit for every commit or merge.

## Validation

Start with tests for the changed behavior. Then run broader checks as needed:

```sh
pnpm check
pnpm test:unit:ci
pnpm test:e2e
pnpm build
```

`pnpm check`, `pnpm check:watch`, and `pnpm check:performance` run `pnpm build:locales` before SvelteKit sync and typechecking. Both Storybook commands run the same preparation before starting or building Storybook. This compiles `messages/` and `project.inlang/settings.json` into real modules under `src/lib/paraglide/`. A clean checkout does not need an earlier Vite build. Run `pnpm build:locales` separately when you need only generated locale modules. The watch command generates locales once at startup; rerun generation after editing translation sources if no Vite server is running.

`pnpm test:locales` checks the performance typecheck from an owned temporary source copy without generated locales, SvelteKit output or cached `$app` aliases. It reuses installed third-party dependencies and links workspace packages to the copy. It does not delete generated files in your checkout. Browser Performance CI runs this regression before its normal typecheck and browser suite.

`pnpm test:unit:ci` runs the application unit suite, SDK runtime tests, SDK compile-time checks, Node profile/build/server tests and portable SDK/sample checks. Run `pnpm test:plugin-profile:build` for focused profile/build/server checks. Run `pnpm test:plugin-sdk` for portable declaration and standalone sample checks. The sample is copied outside the checkout with real SDK packages, third-party dependencies and build tools. It uses strict `svelte-check` and audits compiler resolution without workspace aliases or source fallbacks.

Run `pnpm build:plugin-profile` to generate shared runtime artifacts. Run `pnpm build:plugin-sdk` to generate five private declarations-only packages in `node_modules/.cache/plugin-sdk`. They are not published npm packages and contain no JavaScript. The [portable SDK guide](docs/plugins/portable-sdk.md) explains local package delivery and the independent sample. Neither builder enables application external loading. For package-local SDK work, optionally run `pnpm --filter @writers-ide/plugins test` and `pnpm --filter @writers-ide/plugins check` directly.

### Internal command resource-settings checks

Stage B's fake-source coordinator/client and opt-in application assembly ledger integration are implemented internally. They are not public SDK APIs or production saved-settings transport. Read [fixture setup and lifetime](docs/plugins/resource-settings-plan.md#internal-fixture-setup-and-lifetime) before changing them. The service client reads/subscribes without a setter. The defaults of 16 operations and 64 subscribers are fixture bounds, not approved production transport budgets. Stage A native persistence and its validation scope are unchanged. The approved internal real-registry Rust coordinator is also implemented. Read its [native API and lifetime](docs/plugins/resource-settings-plan.md#internal-rust-coordinator-and-remaining-production-integration). It requires an injected ready `RegistryHandle`, explicit positive operation/subscriber caps and a running supplied Tokio runtime. Await settings shutdown before registry shutdown and runtime teardown. Owner drop closes associations but does not certify task completion. Startup also requires one admitted registry service-validity reader. Awaited shutdown drains that watcher as well as operations and delivery.

Run these commands from the repository root:

```sh
pnpm --filter @writers-ide/plugins test
pnpm --filter @writers-ide/plugins check
pnpm exec vitest run src/lib/plugins/host/application-command-resource-settings.svelte.test.ts src/lib/plugins/host/application-component-host.svelte.test.ts
```

The package suite includes coordinator/client, reservation and dispatcher tests. The application tests cover opt-in injection, initial admission, updates, lowered limits, unfinished cancellation, disconnects, explicit reattachment and disposal. Neither fake delivery nor browser unit tests validate production multi-window IPC. The Rust coordinator has separate real-worker tests. Internal lifecycle observation, live-store invalidation and the native settings validity watcher are implemented. The separate application-integration fixture now adds frontend transport and native window notifications. Production IPC/window integration remains absent. Production saved-resource-settings loading, IPC, native startup, UI, external loading and publication remain separately gated. The default bundled host now uses the component assembly with session-only enablement; it does not load saved resource settings. See the [cumulative validation record](docs/plugins/change-log.md#resource-settings-persistence-and-distribution) for results and outstanding checks.

### Bundled application enablement checks

The default application uses the component host for bundled Word processing and Basic Menu. Both start Enabled. Choices apply only to the current session and reset on reload. The [application contracts](docs/plugins/enablement-application-review.md) describe reviewed management, ownership, cleanup and limits. This path does not initialize the native registry or load external packages.

Run focused tests from the repository root:

```sh
pnpm exec vitest run src/lib/plugins/enablement/core/enablement-core.test.ts src/lib/plugins/bundled/bundled-session-source.test.ts src/lib/plugins/bundled/bundled-catalog.svelte.test.ts src/lib/plugins/bundled/bundled-application-session.svelte.test.ts src/lib/plugins/bundled/BundledPluginManager.svelte.test.ts
pnpm test:smoke --workers=2
```

The browser suite uses the actual workspace in Chromium and WebKit. It checks reviewed choices, dependency consent, editor and undo preservation, docking/floating retention, reload defaults and dialog focus. Unit tests cover stale reviews, setup failure, exact Retry, source atomicity and failed cleanup ownership. Continue to run the shared planner, host, native-parity and dedicated browser fixtures after changing the shared core. Packaged-app smoke verification remains separate from browser tests.

The separate private [workspace discard fence](docs/plugins/enablement-bundled-durable-review.md#approved-and-implemented-exact-fence-contract) has focused unit and browser coverage. Run from the repository root:

```sh
pnpm exec vitest run src/lib/editor/prosemirror/view/guarded-editor-view.test.ts src/lib/editor/state/workspace-discard-fence.svelte.test.ts src/lib/editor/state/discard-membership.svelte.test.ts src/lib/components/pagination/queue-fence.svelte.test.ts src/lib/testing/word-processing/word-processing-fence.svelte.test.ts
pnpm test:word-processing e2e/word-processing-discard-fence.test.ts
```

The browser command uses the dedicated word-processing fixture, with four cases in each engine. Synthetic composition is not OS IME qualification. The browser fixture samples exact baseline plugin identities as soon as session shutdown fulfills, before `tick()` or later inspection. Its test requires `cleanupAtShutdown: true`, not just eventual removal. The `word-processing-fence.svelte.test.ts` unit suite also uses the real manager and private cleanup promise. It holds the gate to verify that shutdown waits for physical behavior/renderer removal, preserves model/history/mount state, and retains an actual `updateState` failure that prevents lease replacement. Session unit tests cover failure retention across disable/reactivation, failure notification and subscription capacity. Retained preparation handles also recheck session availability; a regression verifies that delayed cleanup failure permits neither preparation release nor automatic restart. These checks do not establish native close wiring. Ordinary startup does not invoke confirmation. For the separate Ubuntu verification mode and its limits, see [pre-acceptance Discard verification](docs/plugins/enablement-bundled-durable-review.md#ubuntu-pre-acceptance-discard-verification). Read the [fixture scope](e2e/fixtures/word-processing/README.md#workspace-discard-fence) before interpreting its results.

For the [Ubuntu status show failure case](docs/plugins/enablement-bundled-durable-review.md#ubuntu-injected-status-show-failure-verification) and the separate [Ubuntu status creation failure case](docs/plugins/enablement-bundled-durable-review.md#ubuntu-injected-status-creation-failure-verification), run these portable checks from the repository root. They do not launch the app:

```sh
python3 -B -m unittest discover -s tooling/session-close-safety -v
node --test tooling/session-close-safety/*.test.mjs
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib plugin_management::session_close
```

The portable checks cover the close Core transition, the fixed banner checks and the supervisor's evidence rules. To observe GTK and X11 windows, use the corresponding default-off Ubuntu workflow option or run the same verifier in a local Ubuntu VM.

#### Run selected close-safety cases in an Ubuntu VM

Run the [VM runner](tooling/session-close-safety/run_ubuntu_vm.py) from the repository root on the host. The host needs Python 3, Git, SSH and rsync. The guest needs rsync, the [Ubuntu build dependencies](.github/workflows/session_startup_build.yml), Node 26 through nvm, the pinned pnpm and Rust toolchains, and system Python with `Xlib`. Set up SSH first. Verify the guest's host key and confirm that the selected identity works in a noninteractive SSH session. The runner does not change SSH or prompt for passwords.

Use your own SSH host alias and identity path in this example. Repeat `--case` to build once and run multiple cases. The runner also accepts `--case status-uncertain-creation` for the [uncertain creation fixture](docs/plugins/enablement-bundled-durable-review.md#ubuntu-uncertain-status-creation-verification) and `--case status-uncertain-retirement` for the [normal-exit retirement fixture](docs/plugins/enablement-bundled-durable-review.md#ubuntu-uncertain-status-retirement-verification). Use `--case status-constructor-error` for the [no-handle error fixture](docs/plugins/enablement-bundled-durable-review.md#ubuntu-status-constructor-error-verification).

```sh
python3 -B tooling/session-close-safety/run_ubuntu_vm.py \
  --host ubuntu-vm --identity ~/.ssh/ubuntu-vm \
  --case status-creation-failure --case status-show-failure
```

The runner sends tracked files and non-ignored untracked files from the working tree. Use a trusted guest and avoid editing files during that copy. Each run uses a new guest directory. It shares downloaded dependencies, but does not reuse compiled output or alter existing checkouts. Each case runs under Xvfb and private D-Bus with an isolated home directory. The batch is limited to 35 minutes, with a separate 45-second timeout per case. The batch continues to the next selected case if a verifier fails.

The runner streams progress and writes `run.log`, `summary.json` and available case evidence to the printed directory under `test-results/`. It attempts to retrieve evidence even when a build or case fails. Guest snapshots, build output and scratch directories are retained for inspection. Remove the printed guest run directory when you no longer need it to reclaim disk space. A local ARM64 pass is not an x86-64 GitHub workflow result.

### Bundled native planner checks

The internal management owner is tested by the `plugin_management` command below. It joins the planner and bookkeeping models to a real disposable registry. Native callers supply an already-ready configured registry session, a running Tokio runtime and native identity/clock inputs. Read [owner setup and limitations](docs/plugins/enablement-bundled-protocol-review.md#internal-management-owner) before using it. Its attachment replies include the initial renewal challenge. Full status/result reads share one protected reply slot. The owner adds no production startup or window hooks.

The [internal planner contract](docs/plugins/enablement-bundled-protocol-review.md#implemented-first-slice-and-remaining-integration) covers pure bundled planning, original-stamp capture and typed plan/work/write intent. It shares private semantic code with the strict installed-artifact fixture adapter. Neither adapter wires production startup or executes its planned effects.

Use Node 26 on `PATH`, installed JavaScript dependencies and cached locked Rust dependencies for the main crate, application fixture and [manifest-runtime producer](docs/plugins/manifest-runtime-plan.md#setup-and-validation-commands). Build the fixture frontend before native fixture compilation. Run from the repository root:

```sh
node prototypes/application-integration/build.mjs
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib plugin_management::planner::tests
cargo test --offline --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --lib enablement_planner::tests
cargo build --offline --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --bin enablement_planner_probe
node --test prototypes/application-integration/enablement-parity.test.mjs prototypes/application-integration/bundled-planner-parity.test.mjs
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib plugin_management
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo fmt --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --check
cargo clippy --offline --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo clippy --offline --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --all-targets -- -D warnings
```

The first Node suite compares the Rust and TypeScript planners. It checks that the version-1 private catalog accepts all four permission pairs and rejects invalid declarations. A project component requiring `project.content.read` remains blocked even when it also requires file access. Declaration support does not enable a native service. The bundled suite independently builds the actual TypeScript planner and compares complete native plan, ordered work and write-intent projections across 1,296 cases. It explicitly invokes the ignored Rust reference-input test with a bounded temporary input file. An ordinary Cargo test run does not execute that differential test. Artifact provenance belongs only to the installed TypeScript reference fixture; the bundled native adapter receives no fabricated artifacts. The application fixture fingerprints the exact shared `planner/semantic.rs` source. The manual Application Integration workflow includes both parity suites. Focused results do not establish production drivers, native lifetime behavior or storage qualification. See the [cumulative validation record](docs/plugins/change-log.md#durable-bundled-plugin-planning) for verified results and pending checks.

### Internal live enablement checks

The [live enablement guide](docs/plugins/enablement-live-review.md#internal-caller-setup-and-inputs) documents the owner-approved internal in-process fixture. Its source requires a valid complete planner snapshot with empty `windows` and `instances`; the coordinator supplies live observations. Use Node 26 on `PATH` and run from the repository root:

```sh
pnpm exec vitest run src/lib/plugins/enablement/live/enablement-live.test.ts src/lib/plugins/enablement/planner/planner.test.ts src/lib/plugins/enablement/planner/snapshot.test.ts
pnpm --filter @writers-ide/plugins test
pnpm --filter @writers-ide/plugins check
pnpm test:enablement-live:build
pnpm test:enablement-live
pnpm test:enablement-live --project=webkit
```

The core suite's real catalog handoff needs the [locked Rust producer dependencies](docs/plugins/manifest-runtime-plan.md#setup-and-validation-commands). The separate [browser fixture](e2e/fixtures/enablement-live/README.md) uses a synthetic graph, two logical owners in one page, real hosts with independent injected workspace registries, and activation-independent ProseMirror document/history state. The build command builds only that fixture. The browser command builds, serves and tests it in Chromium and WebKit through `playwright.enablement-live.config.ts`. Run it explicitly with its dedicated server. The default `playwright.config.ts` excludes `plugin-enablement-live.test.ts`; run the dedicated command alongside app e2e. Browser checks do not establish full singleton-workbench integration, Rust persistence, native IPC or multi-WebView behavior. See the [cumulative validation record](docs/plugins/change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for final local focused, full-unit-pipeline and browser results, plus the existing whole-app typecheck limitation.

### Isolated native services fixture

The [native services fixture](prototypes/native-services/README.md) connects the private TypeScript adapter to a Rust worker through Tauri. Its default mode reads fixed bytes from memory and tests bounded subscriptions with synthetic index changes. It is separate from the application-integration campaigns below. After [preparing dependencies](prototypes/native-services/README.md#check-without-launching), run these checks from the repository root:

```sh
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
```

The [packaged comparison](prototypes/native-services/README.md#packaged-word-count-measurement), [timing failure evidence](docs/plugins/word-count-packaged-measurement.md#stage-4c15e-failure-evidence-for-timing-trials) and [D1–D4 failure diagnostics](docs/plugins/word-count-packaged-measurement.md#stage-4c15c-failure-diagnostics) are implemented only in the isolated fixture. Use the two supervisor `.test.mjs` files above. They use simulated processes and leave `performance-results/word-count-packaged.json` untouched. **Do not run either supervisor. Packaging and launches are not authorized.**

The trial browser test opens WebKit with simulated replies. Vitest checks frontend coordination. The fixture Cargo suite exercises temporary Git storage without desktop WebViews.

To include the [200,000-word manuscript trials](prototypes/native-services/README.md#check-the-generated-manuscript), run these commands separately from the repository root after the setup above:

```sh
WIDE_TEST_MANUSCRIPT=1 pnpm exec vitest run --root prototypes/native-services frontend/capture frontend/word-count
WIDE_TEST_MANUSCRIPT=1 node --test prototypes/native-services/frontend/word-count/trial-browser.mjs
cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --bin native-services-fixture capture::transport::integration::measurement::manuscript -- --ignored --test-threads=1
```

The environment variable adds frontend and WebKit tests. It does not launch a campaign. These tests use repeated words and simulated transport, not the native generator. The campaign supervisor tests above cover both workloads with synthetic evidence. The Cargo filter runs one ignored test with five manuscript scenarios against temporary Git projects. See [M6–M9](docs/plugins/word-count-packaged-measurement.md#stage-4c17-manuscript-comparison) for workload selection, V1 terminal reports and separate V2 manuscript output.

The separate [capture mode](prototypes/native-services/README.md#generated-content-capture) implements [T1–T5](docs/plugins/content-transport-review.md) with a generated baseline only. The explicit Vitest root selects tests outside the application's `src/` tree. The fixture Cargo command includes the Rust capture tests and [temporary Git integration tests](docs/plugins/word-count-ipc-review.md#stage-4c2-evidence). Cargo builds vendored libgit2. The tests create their own projects and require no user files. The packaged capture checks passed locally on macOS. The [Stage 4A tests](docs/plugins/word-count-review.md#stage-4a-evidence) check the counter and Git body identities separately. The [incremental word-count mode](prototypes/native-services/README.md#incremental-project-word-count) connects the TypeScript counter and editor to a generated Git project. The earlier ten-pass macOS run covered overlapping edits.

The fixture Cargo suite checks the [twenty-pass scenario](docs/plugins/word-count-ipc-review.md#stage-4c8-evidence) without opening WebViews. Native tests supply the writer requests for Rename Chapter, Move Down, Add Chapter, Undo Add and Redo Add. Each action requires 202 live words followed by 202 recorded words. Expect 212 consumer reads, 210 Git body reads, one editor load and five records. These checks do not verify UI interaction. The packaged macOS fixture passed all 20 count checks. Desktop runs need separate approval. The [opt-in word-count measurements](prototypes/native-services/README.md#measure-word-count-without-launching-the-desktop-app) compare Chromium editing and native Git recording separately. Run them serially, outside the regular test suites.

For Git history regressions, run `pnpm exec playwright test --config playwright.word-processing.config.ts word-processing-git-history.test.ts`. The default Playwright configuration serves the application instead of the word-processing fixture.

The Rust suite includes a [test-only project content service and word counter](docs/plugins/project-content-review.md#first-implementation-and-verification). They use generated chapters, not real projects. To run only these tests, use `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib plugin_native::fixture::content`.

On macOS and Linux the Rust suite also runs [generated filesystem tests](docs/plugins/native-permission-review.md#generated-saved-reads). These need `mkfifo` and a local temporary filesystem with symbolic links and hard links. They do not open writer projects. To run only those tests, use `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib plugin_native::fixture::read::tests::filesystem`.

The [isolated workspace test](docs/plugins/word-count-ipc-review.md#stage-4c3-evidence) runs the Svelte editor in Chromium and WebKit with controlled replies. It uses the generated locale files. The Vitest command also checks [incremental counting and result delivery](docs/plugins/word-count-ipc-review.md#stage-4c4-evidence) with a simulated host. These commands do not launch a desktop WebView. The [macOS bundle instructions](prototypes/native-services/README.md#run-the-macos-bundle) distinguish the default, capture and word-count modes.

### Isolated application-integration fixture

The [prototype README](prototypes/application-integration/README.md) documents the approved, implemented fixture and its limits. It does not use normal app data or change production startup, CSP, capabilities or the default host. Use Node 26 on `PATH`. Run these commands from the repository root:

First build the static frontend:

```sh
node prototypes/application-integration/build.mjs
```

On Windows, fetch the fixture dependencies and prebuild the launcher before the Node runner tests or packaged runner:

```sh
cargo fetch --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml
cargo build --offline --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --bin process_launcher
```

Then run the checks on each platform:

```sh
node --test prototypes/application-integration/frontend.test.mjs
node --test prototypes/application-integration/platform.test.mjs prototypes/application-integration/run.test.mjs
cargo test --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --all-targets
cargo check --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --all-targets
cargo fmt --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --all-targets -- -D warnings
```

The native fixture suite includes shared modules and separate integration regressions. It does not replace the main native library suite. For shared adapter changes, also run `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib` from the root.

The separate [bundled lifecycle campaign](prototypes/application-integration/README.md#bundled-lifecycle-campaign) has approved lab design and implemented native/frontend/runner infrastructure. The original ten-case smoke set, three recovery/hidden-progress cases, six replacement-foundation cases and five L09 Quit-race cases are implemented. The [exact Quit-race contract](docs/plugins/bundled-lifecycle-fixture-plan.md#approved-exact-quit-race-contract) and portable implementation are approved. All five passed in the earlier approved 11-case local macOS exact-selector sequence after the six replacement-foundation reruns. Portable integration checks, including L10, passed for the pre-fix baseline; see the [cumulative validation record](docs/plugins/change-log.md#durable-bundled-plugin-planning). Production wiring, public SDK and permissions are unchanged. The six-case exact contract and implementation are approved. All six also passed separately approved sequential local macOS exact-selector runs without runtime code changes or retries. The approved [status-readiness notification](docs/plugins/bundled-lifecycle-fixture-plan.md#manual-status-readiness) is implemented, including the manual confirmation path. The catalog marks 26 of 47 variants implemented; 21 remain unimplemented and explicitly not-run, so its full selector cannot PASS. There are now 26 distinct historical passing local macOS variants across separate invocations. The two new L10 results provide current runtime evidence for their tested pre-final-documentation snapshot. The older 24 variants remain historical evidence for their tested snapshots. The earlier 11 passed sequentially without runtime code changes or retries. Eight verified graceful exit code 0 and scratch removal. `l07-completion-loss`, `l07-destroy-during-create` and `l09-show-uncertain` verified expected-incomplete code 2 and retained scratch, not graceful cleanup. Native report assertions and supervisor process-tree cleanup were verified for all 11. The earlier 11 have evidence for their tested pre-L10 source snapshot, not the current L10 implementation. They share one native/frontend source-hash pair but have distinct rebuilt executable hashes, not one binary artifact. The older 13 results remain historical with varying source hashes. This is not a single clean smoke aggregate, full-matrix PASS or common-source 26-variant run. The five-case desktop authorization is consumed and complete; no further desktop execution is approved. Four distinct historical failed cases remain retained: the earlier three and the prior `l10-last-window` failure. It uses no registry, real feature host or manuscript data, and qualification remains false.

The [two-case L10 slice](docs/plugins/bundled-lifecycle-fixture-plan.md#implemented-last-window-and-fixture-quit-slice) and its [exact contract](docs/plugins/bundled-lifecycle-fixture-plan.md#approved-exact-last-window-and-fixture-quit-contract) are approved and implemented. The catalog includes `l10-last-window` and `l10-fixture-quit`. They add five seconds of macOS Idle observation between two native UI acknowledgements, separately attributed fixture Quit and exact one-shot permit finalization through status retirement. The approved assertion is `fixture-native-quit-intent`, not menu activation. The inspected public Tauri menu API has no portable activation method. Actual application-menu/Dock routes remain separate and unimplemented. Before the validator fix, full portable integration checks for L10 passed; see the [cumulative validation record](docs/plugins/change-log.md#durable-bundled-plugin-planning). The full main native library suite and main Clippy results remain prior evidence and were not rerun. The earlier six-case sequence stopped at the failed `l10-last-window` attempt after four passing regressions; `l10-fixture-quit` was not run in that sequence. The failed attempt remains failed with retained evidence. The owner then approved both validator fixes and portable checks. The native and Node validators now accept the [optional, strictly bound `exit-source-gate-retained` observation](docs/plugins/bundled-lifecycle-fixture-plan.md#optional-unclassified-exit-observation). It grants no Quit or exit authority and replaces none of the required L10 evidence. Full portable final checks for this fix passed: the static frontend build, combined Node checks, fixture all-target native suite, fixture Clippy with warnings denied and formatting checks. See the [durable validation record](docs/plugins/change-log.md#durable-bundled-plugin-planning) for verified results and scope. The owner separately approved local macOS `l10-last-window`, then `l10-fixture-quit`, with inspection between launches, a stop on the first unexpected result and no automatic retry. Both passed in separate invocations without runtime changes or retries between them. Both verified native code 0, all assertions, graceful cleanup, supervisor process-tree cleanup and scratch removal, without exceeding the deadline. They share one tested native/frontend source pair, not a verified identical rebuilt binary. See the [completed two-case results and evidence limits](docs/plugins/bundled-lifecycle-fixture-plan.md#completed-two-case-local-macos-sequence). The two-run approval is consumed and complete. No further desktop execution is approved. The earlier results for the original 24 variants remain evidence for their tested pre-L10 snapshots. Smoke selection, production wiring, public APIs, permissions and qualification gates are unchanged.

After the frontend build above, run portable checks from the repository root with Node 26 and cached locked fixture Rust dependencies:

```sh
node --test prototypes/application-integration/lifecycle-frontend.test.mjs
node --test prototypes/application-integration/lifecycle-runner.test.mjs
cargo test --offline --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --lib lifecycle_fixture
```

These checks do not launch the app. The exclusive desktop selectors are `--lifecycle=smoke|all|<exact-id>`. All ten implemented smoke variants have passing local macOS evidence across separate invocations. This is not a single clean smoke aggregate or full 47-variant matrix PASS. L05 results verify expected-incomplete termination, not graceful cleanup. Prior failures remain retained, and source hashes vary across fixes. The six replacement-foundation cases use existing exact IDs and are all automatic. Four require graceful exit code 0. The two creation-negative cases require expected-incomplete exit code 2 and retained scratch. See the [implemented six-case contract](docs/plugins/bundled-lifecycle-fixture-plan.md#implemented-replacement-foundation-slice). The five additional Quit-race cases are automatic exact-ID cases: four require graceful code 0; `l09-show-uncertain` requires expected-incomplete code 2 and retained scratch. See their [implemented contract](docs/plugins/bundled-lifecycle-fixture-plan.md#implemented-quit-race-slice). Further execution and expansion remain separately gated; manual reruns require coordination. Smoke includes physical-close and CPU-stall Keep waiting variants that require manual actions. Follow the README's prerequisites and coordinate manual actions before any further run. Full desktop campaigns, VM execution and new privileges remain gated. The default and enablement campaigns are unchanged. See the [cumulative validation record](docs/plugins/change-log.md#durable-bundled-plugin-planning) for current portable results and remaining platform limitations.

For packaged runs, follow the README's [dependency and native prebuild steps](prototypes/application-integration/README.md#prepare-dependencies-and-native-builds). Its all-binary prebuild uses `--features custom-protocol`. Windows also requires [absolute pnpm JavaScript CLI setup](prototypes/application-integration/README.md#windows-pnpm-cli-and-desktop-preflight): `WIDE_FIXTURE_PNPM_CLI` must name the installed `pnpm.cjs`, not `pnpm.cmd`. The workflow resolves it through `pnpm/action-setup`; the README also shows discovery for an existing global npm installation.

On macOS or a prepared Windows desktop, run the packaged campaign from the repository root:

```sh
node prototypes/application-integration/run.mjs
```

On Linux, use an X11 display and D-Bus session. With the [documented system dependencies](prototypes/application-integration/README.md#prepare-dependencies-and-native-builds), run:

```sh
GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 xvfb-run -a dbus-run-session -- node prototypes/application-integration/run.mjs
```

The argument-free runner builds an unsigned debug macOS `.app`, a Windows embedded-assets executable without installer testing, or a Linux `.deb` extracted under the owned invocation artifacts. Linux executes the extracted `AppDir/usr/bin` binary without system installation. It also builds a seed executable. It runs eight campaigns against separate owned disposable parents: two resource-policy campaigns, four shutdown scenarios and two [schema-opening cases](docs/plugins/application-integration-plan.md#fixture-schema-opening-scenarios), `current` and `unknown`. Separate enablement selectors retain 13 normal and 18 faults stages. Cargo builds run offline and require cached dependencies. Native subprocesses use the fixture directory as their working directory. The runner verifies required stages, explicit fresh-service frontend replacement and awaited cleanup before removing owned scratch data. Unexpected failures retain evidence under the prototype's `reports/` directory. The expected-force scenario must exit with code `2`, retain native `ok: false` and `cleanupComplete: false`, and keep scratch evidence. Its runner PASS verifies incomplete termination, not successful cleanup or rollback. The failure scenario is synthetic but awaits real drains and preserves the original warning. Real failed cleanup stays unfinished in status UI for waiting or confirmed manual force, not automatic exit. Shared cleanup drains wire-admitted results before shutting down settings on normal, setup-error and replacement paths. Four packaged reload stages check a fresh shutdown lifetime/channel, default focus and stale authority denial. The dismissal test dispatches a dialog `cancel` event, not an OS-level Escape keystroke. The active-save scenario holds an admitted save before execution and drains it after admission closes; it does not interrupt an executing SQLite transaction. See the [implemented shutdown contract](docs/plugins/application-integration-plan.md#implemented-fixture-shutdown-interface) for the separate plugin-free window, four exclusive commands and confirmation rules. Do not launch the native executable manually against real app data. The thin seed calls the fixture library and uses the shared registry migration path. Preseeding SQLite schema 3 is not publication or upgrade evidence. The current case preserves resource revision `3`, caller limit `9`, shared enablement revision `5` and Manual policy without a new backup. The unknown case must refuse schema 4 with the exact unsupported-version reason. Resource-policy reports require `strict-schema3-owned-startup` and `preseededSchema: 3`. The native report version and scratch ownership marker stay at `1`. Bounded backup safeguards use fixture limits of two retained attempts, 8 MiB per database and 16 MiB total evidence without pruning. Native tests cover those safeguards, both legacy upgrade paths and rollback of the full migration chain. Ready cases verify real frontend readiness and clean reopening. Expected startup refusals require exit code `1`, native `ok: false`, the exact expected refusal classification, awaited cleanup and retained scratch. Their runner PASS is not successful startup. These limits do not set production retention defaults. Fixture budgets are approved, not release defaults. See the [consolidated validation record](docs/plugins/change-log.md#consolidated-application-integration-design) for results.

The manual-only [Application Integration workflow](.github/workflows/application_integration.yml) configures Windows/Linux portable checks, including native planner parity and enablement report validation, and optional desktop jobs. Desktop jobs run the eight default scenarios and both enablement selectors as separate invocations. The `run_desktop` input defaults to true. Setting `run_desktop` false runs portable checks only and supplies no desktop PASS. Linux desktop jobs use Xvfb and D-Bus. The native Linux probe loads GTK/WebKitGTK 4.1, reads the runtime version and uses `gtk_init_check` to attempt a real display connection. Windows preflight checks `OpenInputDesktop` and installed-WebView2 registry observations through PowerShell under the Job Object launcher. Neither probe creates a WebView. Exit-`0`, validated negative probe reports with the expected platform-specific reason produce nonzero aggregate unavailable results, not PASS or a successful skip. Probe error `125`, malformed reports, supervisor errors and timeouts remain failed results. Current validators require all eight default scenarios; no retry, CSP relaxation or permission change is added. Windows uses a native Job Object launcher with atomic assignment before resume, kill-on-close containment, bounded output and process-tree cleanup. The runner snapshots, hashes and executes the launcher from invocation-owned artifacts, so subsequent builds cannot overwrite it. POSIX leader exit always triggers group termination and bounded live-process verification before scratch deletion; inert zombies do not block cleanup. See the [runner lifecycle](prototypes/application-integration/README.md#run-locally-or-through-the-manual-workflow). The earlier schema-1 baseline passed local macOS native, Node and packaged default/normal/faults validation. See the [current validation record](docs/plugins/change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for evidence and remaining limitations. The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed. This does not establish production or storage qualification. Earlier platform results remain separate historical evidence in the changelog. Portable and packaged tests do not establish storage qualification.

### Native registry checks

Run these commands from `src-tauri`:

```sh
cargo test --locked --lib enablement
cargo test --locked --lib command_resource_settings
cargo test --locked --lib command_resource
cargo test --locked --lib opening_upgrade_tests
cargo test --locked --lib migrations
cargo test --locked --lib recovery
cargo test --locked --lib plugin_registry::location
cargo test --locked --lib plugin_registry::generation
cargo test --locked --lib plugin_registry::selector
cargo test --locked --lib plugin_registry::publication_platform
cargo test --locked --lib plugin_registry::generation::publisher
cargo test --locked --lib plugin_registry::generation::publisher::crash_tests
cargo test --locked --lib plugin_registry::qualification_evidence
cargo test --locked --lib storage_lab
cargo test --locked --lib windows_conformance
cargo test --locked --lib plugin_registry::worker::lifecycle::publication_tests
cargo test --locked --lib plugin_registry::worker::lifecycle
cargo test --locked --lib plugin_registry::store::tests
cargo test --locked --lib plugin_registry::publication_probe
cargo test --locked --lib plugin_registry::worker::tests::probe_
cargo test --locked --lib
cargo check --locked --lib
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
```

The module-filtered test commands are focused subsets, not replacements for the full library suite. Registry source directories follow the existing Rust module hierarchy. File moves do not change the test filters above. See the [registry organization and source map](docs/plugins/context.md#native-registry-foundation). Owner-approved S1–S6 enablement persistence is implemented internally; local validation is recorded in the plugin changelog. Read [Rust caller setup, owned snapshots and write outcomes](docs/plugins/enablement-persistence-review.md#internal-rust-caller-setup-and-owned-results). Accepted ordinary no-ops now advance the shared enablement revision once, while resource-revision no-op behavior remains unchanged. Shared-revision exhaustion rejects even resource no-ops. The isolated fixture uses [current-schema startup and evidence checks](docs/plugins/application-integration-plan.md#registry-schema-status). The earlier schema-1 baseline passed local macOS native, Node and packaged default/normal/faults validation. See the [current validation record](docs/plugins/change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for evidence and remaining limitations. The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed. This does not establish production or storage qualification. Resource-settings sources cover typed limits/revisions, atomic resource operations, shared migration-backed initialization, explicit owned opening and current-schema restore. See the [source/test map and current validation status](docs/plugins/resource-settings-plan.md#source-and-validation-entry-points). Stage A passed local macOS native checks recorded in the [cumulative changelog](docs/plugins/change-log.md#resource-settings-persistence-and-distribution). The owner reported passing CI and app verification for the earlier baseline. Those results do not establish SQLite schema-3 coverage. Per-platform reports have not been independently reviewed. Selector tests cover the strict 64-byte codec and bounded, no-follow metadata reads. Publisher tests use `plugin_registry::generation::publisher`; their source is `src-tauri/src/plugin_registry/generation/publisher/tests.rs`. Platform tests cover candidate operations and production refusal. `plugin_registry::worker::lifecycle::publication_tests` covers native publication and retained failures on the SQLite thread. Location tests cover sibling-lock ownership without root initialization. Generation tests cover fresh directory/database creation, checked sealing and ownership retained on failure. The lifecycle module is `plugin_registry::worker::lifecycle`, with source in [`worker/lifecycle/mod.rs`](src-tauri/src/plugin_registry/worker/lifecycle/mod.rs). Its tests cover admission/draining, same-thread service replacement, old-handle and stale-revision rejection, sticky shutdown, recovery-only retention and owned-startup cancellation.

The test-only [cache-aware campaign](src-tauri/src/plugin_registry/generation/publisher/crash_tests.rs) exercises the actual publisher sequence against an abstract persistence model. It reconstructs 972 primary crash-state scenarios and includes missing-barrier negative controls. This is not native filesystem/device power-loss qualification. The [environment collector](src-tauri/src/plugin_registry/qualification_evidence.rs) observes the default temporary-fixture and repository filesystems without serializing their paths or volume identifiers. Its local report is `src-tauri/target/registry-qualification/storage-evidence-local.json`. CI uploads only its run-ID/attempt-specific report as a storage-evidence artifact, not qualification proof. See the [model assumptions and artifact limits](docs/plugins/registry-publication-investigation.md#cache-aware-model-and-environment-observations).

The [native storage lab](tooling/registry-lab/README.md) adds an inspection-first Linux scratch-device controller and an ignored, opt-in real-publisher workload. Implementation approval is not erasure approval. Do not invoke the ignored native entry manually. From the repository root, run its non-destructive safety tests with Python 3.11 or newer:

```sh
python3 -B -m unittest discover -s tooling/registry-lab -v
```

Those tests use fake inventories, memory streams, regular temporary files and fake workload processes. They do not mount or format devices. Native Registry CI runs this suite on Ubuntu with Python 3.12 and responds to lab-tooling changes. Native scratch-device execution stays outside CI and requires the guide's separate review and consent. One owner-approved UTM campaign completed and its exported logs, calibration and per-cut reports were reviewed. Normal first/replacement acknowledgment checks passed within the prefix model. Selector-file and final-root barrier omissions were detected; generation-directory and stable-parent omissions were masked. See the [native replay findings](docs/plugins/registry-publication-investigation.md#reviewed-native-replay-evidence). This is not a qualification result, and no platform is enabled.

The approved [Windows conformance fixture](docs/plugins/windows-registry-conformance-proposal.md) uses only owned temporary objects and supported Win32 operations. Its ordinary tests cover admission, bounded subprocesses, strict report schemas and cleanup policy without running the ignored Windows matrix. Native execution requires explicit opt-in, a matching executable-bound build record and non-elevated Windows/NTFS preflight. A reviewed owner-pasted report records successful preflight, all 20 cases and confirmed cleanup on Windows ARM64/fixed NTFS. It is `completed_observations_not_qualified`, not storage qualification. Write-access directory flushes succeeded; read-only flushes failed. Both rename APIs refused replacement with either tested open-reader sharing mode. See the [findings and limits](docs/plugins/registry-publication-investigation.md#decision-gate-and-bounded-follow-up) and [current Windows evidence](docs/plugins/windows-registry-conformance-proposal.md#current-windows-evidence). The JSON was not independently downloaded or hashed, and source/binary attribution remains cooperative. The owner separately reported 38 focused tests and one successful [token-only diagnostic](docs/plugins/windows-registry-conformance-proposal.md#optional-read-only-token-diagnostic). Latest corrected-source Windows full-library, check and Clippy results remain unconfirmed; matrix completion does not supply them. Preserve the original refusal and subsequent completed report. No retry or explicit cleanup is needed. Production preflight remains `Unavailable`, and Windows production candidates remain `Unsupported`.

The shared lifecycle and generation code is production-compiled but not connected to application startup. `Registry::open_owned` validates a supplied existing current-schema database beneath a leased root; it does not select or initialize a generation. Ordinary opening accepts only SQLite schema 3. For a valid schema-1 or schema-2 source, the host can call `Registry::open_owned_with_upgrade(lease, path, backup, limits, capacity)` with a fresh backup destination. It validates the source and the entire chain, creates one validated SQLite backup at the original version and applies all steps in one transaction. Opening current storage needs no backup. Unknown versions and mismatched definitions fail without reset. Direct restore requires a schema-3 backup. See [legacy staging and restore](docs/plugins/enablement-persistence-review.md#s5-use-the-shared-schema-and-migration-path).

Both openers preserve saved values and require `RegistryCapacity::with_observers(queue, lifecycle_reader_cap, validity_reader_cap)` with all three caps positive. There is no plain-`usize` overload or observation opt-out. Neither opener selects a generation. The shared `SelectedRegistry` adapter supplies strict selection for the isolated fixture, not normal application startup. Its ordinary and explicit `begin_with_upgrade` paths validate current storage or refuse unknown storage with separately awaited cleanup. `Registry::begin_owned` adds separate opening completion and cleanup ownership. Initial database-open failure does not retain a connection already closed by its helper. Read the [implemented invalidation and observation contract](docs/plugins/registry-implementation-review.md#lifecycle-invalidation-and-observation--current-implementation) before changing draining or result ordering. Maintenance request constructors are `cfg(test)` closures only. The consuming publisher and native candidates remain behind a qualification gate. Production maintenance adapters remain absent.

The owner-authorized [`publication_probe`](src-tauri/src/plugin_registry/publication_probe/mod.rs) harness is compiled only for tests. Cargo tests supply isolated temporary directories, limits and fixture inputs. No application entry point calls it. It shares checked sealing mechanics and exercises native selector candidates, faults and child-process boundaries. Test-only worker hooks retain a location lease before the startup await through actual worker cleanup. The prototype's leased-session cleanup thread is not adopted by the shared core.

The harness's 61-byte selector is private test data, not the implemented 64-byte production selector. Neither checksum authenticates data. Production `InitialRoot::claim` and `publish` always return `Unavailable` through preflight because no platform/storage configuration is qualified. Only `cfg(test)` bypasses exercise native publication candidates. Windows integrated publication deliberately returns an unsupported directory-barrier error before selector creation and returns no session. This unsupported barrier is a required cross-platform plugin-management and Part 4 gate, not permanent Windows exclusion. Separate Windows raw move tests include blocked sharing handles; passing them would not establish directory durability. Process-exit and successful barrier-call tests are not power-loss tests. See the [publication investigation](docs/plugins/registry-publication-investigation.md) for coverage and the [cumulative changelog](docs/plugins/change-log.md#native-registry-design) for recorded validation.

The new [Native Registry workflow](.github/workflows/native_registry.yml) is configured for stable Rust on `macos-15`, `windows-latest` and `ubuntu-24.04`. It runs `cargo fmt --check`, `cargo test --locked --lib` and `cargo clippy --locked --all-targets -- -D warnings`. It responds to native, lab-tooling and workflow changes and manual dispatch. The [plugin changelog](docs/plugins/change-log.md#native-registry-design) records verified per-platform results and outstanding failures. The gated selector, publisher, platform-candidate and publication-lifecycle implementation has verified passing formatting, library-test and Clippy results on all three platforms after the Windows import-guard correction. The cache-aware campaign, environment collector and artifact upload also passed three-platform CI after the Windows empty-lock-file fixture correction. The inspected reports provide environment observations, not durability proof; see the [storage findings](docs/plugins/registry-publication-investigation.md#inspected-ci-storage-observations). Later changes require their own validation. Minimum-macOS evidence is a separate requirement. These checks do not validate packaged startup, native authorization, management/public UI, external loading or production publication.

### Cross-engine browser smoke tests

Browser tests use Chromium and WebKit. Run these commands from the repository root:

```sh
pnpm test:smoke
pnpm test:smoke --project=webkit
pnpm test:components
pnpm test:tasks
pnpm test:plugins
pnpm test:plugin-profile
pnpm test:plugin-profile --project=webkit
pnpm test:word-processing
pnpm test:e2e
pnpm exec playwright show-report browser-report
```

The suites have different purposes:

| Command                | Coverage                                                                                                                                  |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `test:smoke`           | Startup, fonts, typing, selection, formatting, undo, menus, focus, visible page geometry, locale fallback and plugin management           |
| `test:components`      | Shared UI stories, keyboard and pointer interactions, and axe in Chromium and WebKit                                                      |
| `test:tasks`           | Shared task ownership, emitted worker modules, buffer transfers, cancellation and worker errors                                           |
| `test:plugins`         | Provider dependencies, removal/consent, presentation lifetimes and opt-in application assembly with project-filtered production bars/tabs |
| `test:plugin-profile`  | Independent fixture and portable SDK sample against shared runtime artifacts, CSS/assets, cancellation and verified-byte Blob workers     |
| `test:word-processing` | Public editor access, independent formatting, history, worker results, input rules, mapped decorations and behavior failures              |
| `test:e2e`             | The full app suite, including pagination, docking and stylesheet compatibility                                                            |

`test:smoke` includes the dedicated pagination-selection regressions.
They check carets through page creation and forward/reversed ranges through formatting, reflow and undo.

The smoke suite also tests [the desktop project workflow](docs/persistence/context.md#first-desktop-project-workflow) through the regular app route. These browser tests mock the desktop bridge. They do not run the native picker or write real project files. The Native Registry workflow's Rust library suite runs the native project storage tests.
The suite replaced the old starter `<h1>` test.

The task, plugin, runtime-profile and word-processing suites each build a separate small test application.
The main app e2e configuration excludes their test files.
Run their dedicated commands alongside app tests.
Browser Smoke CI runs the shared component Storybook suite and each dedicated suite for its selected engine. See the [shared component context](docs/components/context.md) for the story fixture and accessibility checks. The [runtime profile guide](docs/plugins/runtime-profile.md) explains generated artifacts, the immutable fixture server and the limits of browser prefetch verification. Both independently built plugins use ordinary `context.tasks.worker({ module: URL, ... })` requests. The trusted fixture host supplies snapshot-bound verified-byte sources. Browser cases cover URL ownership, cancellation during loading, posting/transfer timing and Blob Worker cleanup. Production native byte-source and profile integration remain pending.

Tests check that content fits and is preserved.
They do not require identical page breaks across browser engines.
Use real-browser tests for DOM layout; jsdom has no layout engine.

### What CI does and does not verify

Browser Smoke, Browser Performance, Unit Test/Lint, and Native Registry run automatically on push, not on a separate pull request event. Native Registry runs only when its path filters match. Browser Smoke, Browser Performance, and Native Registry can also be run manually.

Browser Smoke CI uses:

| Operating system | Engine   |
| ---------------- | -------- |
| Windows          | Chromium |
| macOS 15         | WebKit   |
| Linux            | WebKit   |

These represent the engine families used by Tauri's WebView2, WKWebView and WebKitGTK runtimes.
They are not tests of those installed runtimes themselves.
Firefox/Gecko is outside the Tauri matrix.

Failures retain traces, screenshots and an HTML report.
The tests run against built frontend code.
They do not verify Tauri IPC, production asset protocols, packaged-app startup or macOS 13.3 specifically.
Before release, test the packaged app on each supported platform, including the oldest supported macOS.

For every change, report which checks passed, failed or could not run.
Do not present an old test result as validation of a new change.
