# Application enablement integration: approved session contracts

## Status and purpose

**The owner approved all A–D contracts. The bundled, session-only implementation is part of the current application. Earlier full unit pipeline, browser smoke and word-processing runs passed locally. Current T1–T2 validation is narrower; see [validation status](#approval-and-validation-status). The owner confirmed the local macOS packaged walkthrough and passing CI. Individual remote job artifacts were not independently reviewed. Other packaged-platform checks remain unverified.** Editor integration, Basic Menu, Project Outline, and Revision History start enabled in the desktop workspace. Project File Update Scheduler starts disabled. Insert Elements is only registered in the browser comparison for the legacy chapter editor. This is not full production enablement or durable integration.

The [native bridge guide](enablement-native-review.md) describes the completed isolated fixture. This application slice does not enable production registry storage, native plugin authority or external loading.

## Current application

The normal Svelte route acquires `BundledApplicationSession` through a singleton lease in browser `onMount`. The session registers bundled components and starts Editor integration before Basic Menu. Project Outline has no dependency on either one. `BundledPluginManager.svelte` receives only the reviewed `BundledPluginManagement` facade. Choices are not loaded from the native registry.

The route also registers the ProseMirror view and creates its tab. The editor remains app-owned. Stopping formatting or its provider must not destroy the manuscript, selection or undo history. Basic Menu owns formatting keyboard shortcuts through an activation-owned `wordProcessingApi.registerBehavior` registration in both frontend and legacy wrappers. It reads the existing dynamic shortcut service. Formatting actions remain feature-owned. The editor keeps Enter/splitParagraph, undo/redo and the base keymap. Disabling Basic Menu or Editor integration removes formatting shortcuts without disabling typing, deletion or history. Re-enabling installs one handler, not an additional copy.

Managed behavior hooks cannot call editing APIs synchronously. The shortcut hook consumes a configured formatting key and schedules `runCommand` after the hook returns. It retains only the exact target and cancellation signal. Changed state or deactivation discards queued work. The formatting plugin has its own unique ProseMirror key, separate from baseline shortcuts. No generic editor formatting fallback or public SDK change is introduced.

The default Tauri window is 1200 × 800 and resizable.

The application component host uses the real bar/tab registries, shared cooperative work queue and application locale adapter. Feature entries receive the existing SDK `FrontendContext`, with both native service groups null. Both toolbar orientations use the qualified placement identity defined below. The legacy `PluginContext`, host and feature factories remain available for opt-in legacy examples and fixtures. No public SDK contract changed.

Planning and execution share source-neutral internal boundaries. The application uses `BundledSessionSource`, not the fault-injectable fixture source. The strict legacy fixture DTO and capture still require exact artifact provenance. Native DTOs, wire formats and Rust parity inputs remain unchanged.

## Approved session boundaries

- Use the real application route and workspace, not another isolated fixture.
- Use static imports for trusted bundled features. Do not add installation or external loading.
- Keep the components application-scoped. Project Outline stays visible in the desktop workspace while enabled. It shows no chapter rows or chapter actions without an open project. Its **Project** menu uses the same app-owned Open and Close commands as **File**. The browser comparison registers Insert Elements for the legacy chapter editor. These components do not register a project with the plugin host.
- Keep the ProseMirror view, content, history, schema and pagination app-owned. Do not remount the editor on feature toggles.
- Preserve existing initial feature availability. Disclose that enablement choices reset on reload.
- Manage through reviewed actions, not raw host activation buttons. Show intent, blockers and runtime outcomes separately.
- Preserve dependent intent during provider disable. Require explicit Retry after setup failure. Keep safety stops independent.
- Retain definitions and stable placement identities during ordinary toggles. Use qualified placement IDs, not privileged legacy aliases.
- Define an application session source and owner. Do not ship fixture controls or manufacture native artifact provenance.
- Do not add native management IPC, credentials, registry initialization, persisted retry-policy control, package-wide controls or cross-window coordination.

Host and manager adaptation form one bounded deliverable. Do not switch the app to a host that its manager cannot control.

## Native storage boundary

The production registry publisher refuses initialization and publication because no platform/storage configuration is qualified. The native fixture uses an explicitly seeded disposable registry, not the production first-run path.

This slice leaves that gate unchanged. Session choices use memory only. They do not use localStorage, another settings store or fixture seeding. Later durable integration needs its own approved initialization, recovery, caller and transport design.

## Approved and implemented contracts

Groups A–D describe the current implementation and its required acceptance checks. Implementation does not establish that those checks have passed.

### A. Bundled catalog and identities

The bundled catalog uses the package/component identities in the [package design](package-api-proposal.md#2-a-package-containing-basic-menu):

| Feature            | Package ID                     | Component ID | Version | Scope       |
| ------------------ | ------------------------------ | ------------ | ------- | ----------- |
| Editor integration | `@writers-ide/word-processing` | `editor`     | `0.1.0` | Application |
| Basic Menu         | `@writers-ide/basic-menu`      | `toolbar`    | `0.1.0` | Application |
| Project Outline    | `@writers-ide/project-outline` | `outline`    | `0.1.0` | Application |
| Insert Elements    | `@writers-ide/insert-elements` | `elements`   | `0.1.0` | Application |

These identify hosted features. They do not imply installed npm packages or independently delivered artifacts. Keep explicit bundled versions, rather than reading library versions at runtime. Display the provider as **Editor integration** with this description: “Lets plugins work with the document editor. Disabling this stops dependent plugins, but leaves your document open and editable.” Package, component, legacy provider and API identities remain unchanged.

Basic Menu declares one required dependency, alias `editor`, on the Editor integration component. It requests the existing `writers-ide.word-processing` API, major `1`, with provider version range `>=0.1.0 <1.0.0`. Its activation uses alias-based lookup. Editor integration publishes connection-scoped facades through that same API. Formatting rules stay in Basic Menu. Its only contribution capability is `contributions.toolbar`; the provider needs no contribution capability. Neither requests native services.

`src/lib/plugins/bundled/bundled-catalog.json` is the fixed two-component descriptor used by TypeScript and the native `bundled_catalog.rs` validator. It supplies structural data, not executable code or transport authentication. `createBundledCatalog()` validates it and adds the frontend-only project tools for the active workspace. Trusted static imports bind the entries. The desktop session captures the catalog once. It adds Project Outline, Revision History, and Project File Update Scheduler. The browser comparison can add Insert Elements. The native catalog, storage, and planner are unchanged. See the [T1–T2 native catalog contract](enablement-bundled-durable-review.md#t2-one-application-owned-structural-catalog-descriptor).

Setup failure leaves Enabled intent visible and requires Retry. The session does not fall back to the legacy host.

The session owns the private [Project Outline presentation slot](../../src/lib/editor/local-project/outline/project-outline.svelte.ts). The plugin registers a dockable toolbar for the lifetime of its activation. The workspace supplies chapter IDs, titles, and the current chapter through the private slot. The toolbar requests actions, which the workspace checks and applies. It receives no native capabilities and cannot access the editor instance or Save through this slot. Ending the activation removes the live controls and preserves the placement. The editor remains mounted. [Insert Elements](../../src/lib/editor/local-project/insert-elements/insert-elements.svelte.ts) uses another slot with the same lifetime. The toolbar requests edits by action name. The mounted project editor checks the request and runs it against the current selection. Neither slot is a public extension API. In desktop projects, another private slot supplies the dockable Revision History plugin with the current project and the visit action. The plugin owns the graph, not Undo, Redo, or the revision store. The Settings dialog puts project options under **General** and this bundled manager under **Plugins**. It does not replace the plugin-free management window planned for external permissions.

Record provenance as bundled imports with an opaque catalog-lifetime identity. Do not assign artifact IDs, SHA-256 fingerprints, verified-resource URLs or native stamps. The package design's independently packaged, project-scoped example remains future work. This slice uses the approved application scope and existing global editor sources.

### B. Shared planning, session source and ownership

**Implemented: source-neutral internal planning and execution boundaries.** Generic `PlanningSnapshot` and `PlanningCatalog` feed the shared planner and live coordinator. `enablement-core.ts` supplies the fixed bundled capture and coordinator configuration. There is one dependency, cascade and exact-Retry algorithm. Strict fixture capture does not accept invented artifacts.

The shared planning input contains validated component declarations, resolved dependency bindings, choices, prerequisites and runtime/setup facts. `PlanningSnapshot` accepts either the strict legacy `EnablementSnapshot` or `BundledPlanningSnapshot`. The bundled form carries `provenance: { kind: 'bundled', catalog }`. Both forms bind source review identity. Existing fixture capture continues to validate full artifact facts without changing its DTO. Those facts remain part of fixture review comparison. A separate bundled capture validates the fixed catalog and session facts without artifact fields. Existing fixture/native DTOs, Rust parity inputs and wire formats remain unchanged. No new public SDK API is needed.

The generic coordinator shares reviewed execution: freshness checks, one action lane, ordered starts/stops, setup history, safety stops and retained cleanup. The fixture source remains a separate adapter with its fault controls. Application imports must not reach that source, its simulated barriers or native-fixture seed code. Static registration uses the existing component descriptors and application assembly, not the manifest fixture's loading/provenance path.

The application session source has these private responsibilities:

- Read a complete immutable snapshot of the catalog's choices and its session revision.
- Notify its owner after an accepted change.
- Atomically compare an expected source identity/revision and all expected old choices, then apply a reviewed choice batch. Reject a stale batch without changes.
- Close admission when the session ends. It has no policy setter, projects, overrides, delayed-write controls or uncertain durable-write states.

An accepted nonempty choice batch advances the source revision once. Retry without choice changes does not write choices. Runtime and setup transitions advance a separate live generation. Reviews bind the exact session, immutable catalog, source revision, live generation and target activation/slot identities. Changes away and back invalidate a review. Revision exhaustion closes admission; counters never wrap.

`BundledApplicationSession` is the browser-side owner for the mounted workspace. It owns the source, component host, structural slots, setup observations and manager subscription. Opening or closing the manager does not create or stop the session. No frontend session is created during server rendering. No project or cross-window owner is introduced.

Session lifetime ends on workspace teardown or document reload. Closing admission invalidates outstanding reviews first. Finish any admitted action, stop consumers before providers, then dispose presentation adapters and owned subscriptions. Keep failed cleanup owned and visible; do not claim released capacity or construct a replacement owner over it. Teardown is idempotent. A same-document remount waits for successful old-owner cleanup before acquiring the singleton workspace. If cleanup fails, show an unavailable state instead of starting another host. Development changes to the catalog/session implementation require a full document reload, not replacement of live feature definitions through HMR. Reload does not promise preservation of the current sample manuscript; feature toggles do.

### Internal close preparation

The separately approved [close-safety contract](enablement-bundled-durable-review.md#bounded-close-safety-implementation-contract) has a first implemented [reversible session-preparation slice](enablement-bundled-durable-review.md#implemented-first-slice-reversible-session-preparation). A trusted workspace owner can call `session.prepareClose()` and retain its frozen handle. The handle's `settled` promise waits for admitted plugin work and fresh observation. The session caches a frozen wrapper per core handle in a `WeakMap`. Duplicate calls retain wrapper identity and the core `settled` promise. Its `resume()` rechecks session availability before releasing only that current preparation after another fresh capture. A retained handle cannot bypass delayed cleanup failure to release preparation or restart automatic work. Core stale-handle rules are unchanged. Shutdown and unavailable ownership cannot be reversed. The owner must observe settlement rejection; cancellation or shutdown can invalidate unfinished settlement.

Preparation retires unconfirmed review and blocks new managed actions and automatic starts. Already-confirmed work may finish, and stop-only safety continues. Preparation does not dispose the host, change choices or release the singleton lease. The manager facade has no access to it. The normal route does not call it yet. It is not editor freezing, native document-loss consent or a safe window-close implementation. Later native integration must authenticate cancellation and fence release before resuming.

The separate [owner-approved discard fence](enablement-bundled-durable-review.md#approved-and-implemented-exact-fence-contract) is now implemented internally. Input, composition and pagination remain live before confirmation. Cancel resumes session admission only. Confirmation irreversibly blocks later roots, pins membership/mounts and cancels pagination jobs. Ordinary startup does not invoke it. The default-off [Ubuntu pre-acceptance Discard mode](enablement-bundled-durable-review.md#ubuntu-pre-acceptance-discard-verification) uses it without accepting close or releasing the session.

Physical editor cleanup is owned through a private promise callback. The session passes `ownCleanup` through `bundled-catalog.ts` to the default-source `createWordProcessingFrontendEntry`. Provider disposal registers `finishCleanup()`, which awaits the fenced service's real `whenCleanupSettled()` result and retains synchronous disposal failure too. If both fail, it aggregates the errors. `context.own` callbacks and service `dispose()` remain synchronous. The public SDK is unchanged.

The session observes promises immediately, removes settled tracking records and retains the first cleanup failure across disable/reactivation. Failure makes management unavailable, refuses new management/preparation calls and notifies the current manager subscriber. A throwing subscriber releases its capacity. Shutdown retains one promise, awaits coordinator shutdown and all pending physical removals even after assembly disposal fails, then closes the source. Host and physical-cleanup failures are aggregated if both occur. The singleton lease permits no replacement while cleanup is pending or after rejection. Real-manager integration tests verify held-gate waiting, state/mount preservation and an actual `updateState` failure that prevents replacement. Native host-completion evidence still needs native wiring; the normal route does not invoke discard confirmation.

### C. Manager, results and placement

`BundledPluginManager` uses the private reviewed `BundledPluginManagement` contract, not raw host activation. The session owner supplies immutable status, review, confirm, cancel-review and subscription operations. The manager never receives source mutation or host registration methods. Feature wrappers use the SDK's existing frontend context and shared lifecycle helpers. The public SDK is unchanged.

Show this notice: **“Plugin choices apply only to this session. Reloading restores the defaults.”** Show each component's Enabled/Disabled intent separately from Active, Inactive, Blocked or Setup failed runtime status. Show dependency blockers and presentation-adapter errors separately.

Supported actions are Enable, Disable and exact-instance Retry. Each action first produces a fresh coordinator preview. By default, the panel displays it for confirmation. The owner approved an additional **Apply routine changes without confirmation** checkbox. It is unchecked by default. When checked, the panel immediately confirms previews that require no dependency consent. The same freshness and failure checks still apply. Enabling a disabled required provider or stopping dependent features always displays the review and requires explicit consent. Stale or refused actions are reported without automatic replay. The route keeps this UI preference across panel closure, but it resets when the workspace session ends or the document reloads. It changes no source choice, review generation, retry policy or native setting. Confirming a provider disable explicitly consents to stopping Basic Menu too. Keep the menu's Enabled choice, so re-enabling a healthy provider can restore it. Enabling the menu while its provider is Disabled proposes enabling both choices and discloses that change. Optional dependencies never enable providers.

Use automatic recovery from prerequisite blockage for components whose own setup has not failed. A component's setup failure always needs explicit Retry. Retrying a consumer must not implicitly retry a failed provider. Do not expose a retry-policy selector in this slice. This fixed session policy is not a persisted preference.

Allow one action at a time. Refuse stale or foreign review confirmation and offer a fresh review; never silently confirm a replacement preview. Closing the dialog discards an unconfirmed review. An already admitted action continues under the session owner. Reopening shows its result. Keep the existing dialog label, keyboard dismissal and launcher-focus restoration.

Report choice application and runtime application separately. Choice results are Updated for this session, Not needed or Refused. Runtime results identify unchanged, started, stopped, blocked, setup-failed or unfinished components. A setup failure after a choice update does not roll back intent. Observation or cleanup failure closes unsafe admission and remains visible. Independent stop-only safety remains available; do not invent a successful runtime result from stored intent.

Keep the local toolbar contribution ID `basic-menu`. Derive its workspace identity through the existing placement helper from the tuple `["@writers-ide/basic-menu", "toolbar", "toolbar", "basic-menu", null]`. The tuple identifies package, component, contribution kind, local ID and application scope. Both horizontal and vertical defaults use the same qualified identity. Do not use activation IDs or a legacy alias for workspace placement.

Retain horizontal cost `2` and vertical cost `1`. Ordinary disable removes live props and activation contexts, but retains placement and costs. Re-enable restores the toolbar at its current location, including after docking or floating it. Release owned placement metadata only after successful final cleanup. Do not move the app-owned ProseMirror view into either component.

### D. Bounds and acceptance

The implemented application limits are deliberately limited to this slice:

| Owned resource                           | Limit                                           |
| ---------------------------------------- | ----------------------------------------------- |
| Bundled packages/components              | Exactly 2 packages and 2 components             |
| Live workspace owners                    | 1                                               |
| Registered structural slots              | 2, including disabled, blocked and failed slots |
| Project registrations/openings/overrides | 0                                               |
| Retained reviews / admitted actions      | 1 each                                          |
| Retained completed action results        | 1, with at most 2 component outcomes            |
| Manager subscriptions                    | 1, released when the manager unmounts           |
| Toolbar placement identities             | 1, shared across orientations                   |

Keep only current setup/blockage facts per slot and current adapter-error status for the owned placement. Do not add an unbounded action or error history. Existing command/task resource limits remain unchanged. These counts bound application coordination records, not total browser heap or arbitrary work by trusted JavaScript. Do not adopt the fixture's larger package/window/project limits as app defaults. Reject incomplete, unexpected or excessive input instead of truncating it.

Acceptance requires tests of the actual route and default singleton workspace:

- Startup activates the default-enabled features through the session host and keeps the editor app-owned. Project Outline stays docked when a project opens or closes. Desktop Settings does not list Insert Elements.
- Reviewed menu/provider disable and enable preserve dependent intent and disclose cascade/provider changes.
- Choice updates remain distinct from setup/publication failures. Exact Retry does not restart healthy unrelated instances or retry failed providers implicitly.
- Stale, foreign and changes-away-and-back reviews are refused. Closing the manager does not cancel an admitted action.
- Real typing, selection, formatting and keyboard undo/redo survive feature toggles without editor remount. Formatting shortcuts stop when Basic Menu or its provider stops and resume once on re-enable.
- Docking/floating and orientation changes preserve qualified placement and costs through disable/re-enable.
- Dialog keyboard behavior and launcher focus work in Chromium and WebKit.
- The routine-confirmation checkbox is off by default. It skips routine Enable/Disable/Retry confirmation without bypassing provider/dependent consent or freshness checks. Closing the panel preserves the preference; reload clears it.
- Reload restores initial Enabled choices and makes no persistence claim.
- Teardown, failed initialization, observation failure and failed cleanup preserve ownership and prevent overlapping sessions.
- Application dependency/build checks exclude fixture controls and fabricated artifact provenance.

Use unit tests for source atomicity, review freshness, failure paths and owner lifetime. Use browser tests for real workspace behavior and geometry. Inject faults through test-owned assembly seams, not application controls. Keep existing planner, host, native-parity and fixture suites as regression coverage for the extraction. Run frontend checking, lint, unit tests, browser smoke tests and a normal build. Packaged smoke verification remains necessary for application changes; it does not qualify native storage.

## Approval and validation status

The owner approved A–D together, including the shared internal refactoring and bundled session-only deliverable. Basic Menu's bundled declaration and initial choice are both Enabled. A–D do not authorize production durable integration, external packaging/loading, native permissions or broader project/window integration. Separate [N1–N6 approval](enablement-bundled-durable-review.md) covers the internal bundled storage APIs and the ownership table introduced in SQLite schema 2. The [current schema-3 registry](enablement-persistence-review.md#s5-use-the-shared-schema-and-migration-path) preserves that table. Its content permission entry grants no native access to this session. T1–T2 now add internal coherent choices/policy acquisition and shared structural metadata. See the [acquisition/catalog contracts](enablement-bundled-durable-review.md#next-contract-checkpoint-coherent-acquisition-and-catalog-agreement). No production management IPC, native planner adapter, registry startup or shutdown behavior is wired. This application still uses session-only choices.

Earlier provider wording, window defaults, shortcut ownership and [page-aware Backspace](../pagination/context.md#paragraph-continuity-history-and-indexes) changes passed the full unit pipeline and 46 Chromium/WebKit smoke cases, including the later CI test-setup corrections. The wider word-processing browser suite passed 52 cases. Normal frontend builds pass. The macOS debug bundle was rebuilt after these changes, and the owner confirmed the packaged walkthrough.

Earlier local validation includes the full unit pipeline, actual-workspace Chromium/WebKit smoke coverage, dedicated component/live/manifest browser regressions, native planner parity and a normal frontend build with a fixture-import audit. A debug macOS app bundle also builds successfully. Current `pnpm check` reports the existing `Modal.svelte:4` generic-props error, the unchanged `e2e/pagination-selection.test.ts:147` `KeyboardEvent` listener error and five DnD warnings. It reports no errors in changed T1–T2 files. The default full e2e command also collects two dedicated manifest-fixture cases against the wrong server; those cases pass under their dedicated configuration. The owner confirmed packaged startup, typing, Active/Enabled status, the session notice, routine-confirmation behavior, provider wording, larger window, shortcut lifetime, Backspace improvements and undo in the rebuilt macOS debug app. This is owner-reported manual verification. After the cross-platform smoke-test corrections, the owner confirmed that all CI passes. Individual remote job artifacts were not independently reviewed. Windows/Linux packaged verification and minimum-macOS coverage also remain unverified. See the [merged implementation entry](change-log.md#production-application-integration) for exact results and limitations.

For the current T1–T2 working tree, the owner reports 78 focused frontend tests and 45 focused native tests passing. The full unit pipeline, main native library suite and fixture all-target suite each timed out after 120 seconds during parallel validation. No failures were reported before timeout, but these runs are incomplete. All-target Clippy and formatting passed separately for both native crates. The normal frontend build passed. These results do not replace the earlier browser or packaged records or establish new packaged coverage. See the [current bundled validation entry](change-log.md#durable-bundled-plugin-planning). This documentation pass did not rerun those checks.

## Source entry points

- [`src/routes/+page.svelte`](../../src/routes/+page.svelte): current startup, app-owned view registration and manager dialog.
- [`application-plugin-host.ts`](../../src/lib/plugins/legacy/application-plugin-host.ts) and [`PluginManager.svelte`](../../src/lib/plugins/legacy/PluginManager.svelte): legacy application host and manager contract.
- [`application-component-host.svelte.ts`](../../src/lib/plugins/host/application-component-host.svelte.ts): real-registry component assembly and qualified presentation IDs.
- [`command-component-model.ts`](../../packages-js/plugins/host/command-component-model.ts) and [`command-component-host.ts`](../../packages-js/plugins/host/command-component-host.ts): static descriptors, lifecycle and placement identity construction.
- [`model.ts`](../../src/lib/plugins/enablement/planner/model.ts), [`snapshot.ts`](../../src/lib/plugins/enablement/planner/snapshot.ts) and [`planner.ts`](../../src/lib/plugins/enablement/planner/planner.ts): strict fixture inputs and planning algorithms.
- [`enablement-live.ts`](../../src/lib/plugins/enablement/live/enablement-live.ts), [`enablement-live-window.ts`](../../src/lib/plugins/enablement/live/enablement-live-window.ts) and [`enablement-live-source.ts`](../../src/lib/plugins/enablement/live/enablement-live-source.ts): shared generic coordinator, logical-window ownership and separate fixture-only test source.
- [`word-processing.svelte.ts`](../../src/lib/editor/prosemirror/word-processing.svelte.ts), [`basic/menu.ts`](../../src/lib/editor/prosemirror/menu/basic/menu.ts) and [`basic/scope-formatting-service.ts`](../../src/lib/editor/prosemirror/menu/basic/scope-formatting-service.ts): bundled feature wrappers and formatting lifetime.
- [`HorizontalBaseBar.svelte`](../../src/lib/editor/bars/HorizontalBaseBar.svelte) and [`VerticalBaseBar.svelte`](../../src/lib/editor/bars/VerticalBaseBar.svelte): qualified toolbar placement defaults.
- [`publication_platform/mod.rs`](../../src-tauri/src/plugin_registry/publication_platform/mod.rs) and [`generation/publisher/mod.rs`](../../src-tauri/src/plugin_registry/generation/publisher/mod.rs): unchanged production publication gate.

- [`enablement-core.ts`](../../src/lib/plugins/enablement/core/enablement-core.ts), [`enablement-core-catalog.ts`](../../src/lib/plugins/enablement/core/enablement-core-catalog.ts), [`enablement-core-snapshot.ts`](../../src/lib/plugins/enablement/core/enablement-core-snapshot.ts) and [`enablement-source-contract.ts`](../../src/lib/plugins/enablement/enablement-source-contract.ts): private source-neutral boundaries and fixed bundled capture. [`enablement-core.test.ts`](../../src/lib/plugins/enablement/core/enablement-core.test.ts) covers bundled provenance, bounds and shared behavior.
- [`bundled-catalog.json`](../../src/lib/plugins/bundled/bundled-catalog.json), [`bundled-catalog.ts`](../../src/lib/plugins/bundled/bundled-catalog.ts), [`bundled-identities.ts`](../../src/lib/plugins/bundled/bundled-identities.ts) and [`bundled-catalog.svelte.test.ts`](../../src/lib/plugins/bundled/bundled-catalog.svelte.test.ts): shared build-time structure, actual `createBundledCatalog()` graph/callback agreement, static frontend entries and qualified placement. [`bundled_catalog.rs`](../../src-tauri/src/plugin_registry/bundled_catalog.rs) validates the same descriptor natively.
- [`bundled-session-source.ts`](../../src/lib/plugins/bundled/bundled-session-source.ts) and [`bundled-session-source.test.ts`](../../src/lib/plugins/bundled/bundled-session-source.test.ts): atomic session choices, revisions and closure.
- [`bundled-application-session.ts`](../../src/lib/plugins/bundled/bundled-application-session.ts) and [`bundled-application-session.svelte.test.ts`](../../src/lib/plugins/bundled/bundled-application-session.svelte.test.ts): singleton lease, reviewed facade, startup and cleanup ownership.
- [`bundled-management.ts`](../../src/lib/plugins/bundled/bundled-management.ts), [`BundledPluginManager.svelte`](../../src/lib/plugins/bundled/BundledPluginManager.svelte) and [`BundledPluginManager.svelte.test.ts`](../../src/lib/plugins/bundled/BundledPluginManager.svelte.test.ts): private management contract and reviewed UI.
- [`application-component-host.svelte.test.ts`](../../src/lib/plugins/host/application-component-host.svelte.test.ts) and [`e2e/plugin-manager.test.ts`](../../e2e/plugin-manager.test.ts): adapter cleanup regressions and actual-route browser acceptance. These links identify coverage, not passing results.
