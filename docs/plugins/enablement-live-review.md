# Opt-in live enablement: internal execution fixture

## Status and purpose

**Owner-approved L1–L7; stage 3A implemented internally.** The owner approved these decisions and bounded implementation with “Yes.” [P1–P7](enablement-plan.md) and [S1–S6](enablement-persistence-review.md) remain approved and implemented. This guide describes the private in-process execution contracts, not a plugin-author API or production manager.

The pure planner describes choice and runtime impact. The live coordinator applies reviewed changes through long-lived real component hosts. Its explicit fake source saves choices **to memory only**. Rust durable storage remains a separate implementation with separate tests. This in-process fixture has no enablement bridge between them; the separate 3B fixture supplies the native integration.

Stage **3B**, native and real multi-WebView integration, has [approved contracts and an implemented bounded fixture](enablement-native-review.md#implementation-status-and-caller-setup). Registry-backed startup, external loading, native authorization and package-wide controls are excluded from these fixtures. The separate [bundled application slice](enablement-application-review.md) now reuses the generic coordinator with a real session source; its validation and remaining limits are recorded in the linked application review. Two logical windows in one JavaScript process are not two native windows. Browser controls and workspace-preservation coverage have a separate fixture; their validation must be recorded separately from unit results in the [cumulative changelog](change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning).

## Internal caller setup and inputs

A trusted repository fixture owner imports `EnablementLiveCoordinator` from `src/lib/plugins/enablement/live/enablement-live.ts` and `EnablementLiveSource` directly from `src/lib/plugins/enablement/live/enablement-live-source.ts`. The coordinator uses the private `EnablementSource` contract in `enablement-source-contract.ts`; it does not import or re-export the test source. Plugins receive neither object. The owner retains raw hosts only for fixture inspection. Management controls use the coordinator, not raw host activation.

Construct `new EnablementLiveSource(snapshot, caseId)` first. `snapshot` is the complete [planner input](enablement-plan.md#internal-fixture-setup-and-complete-snapshot), except that `windows` and `instances` must both be empty arrays. Supply every other field: `complete`, source association/revision, validated catalog, matching exact artifacts, all registrations including unopened ones, complete application choices, explicit project overrides, complete prerequisite contexts and retry policy. The source validates, copies and freezes the input. It owns no live references. The coordinator supplies windows and observations from its hosts.

Use real declaration/resolution data through the [manifest catalog setup](manifest-runtime-plan.md#setup-and-validation-commands). Tests also use bounded synthetic graphs. Neither data source authenticates executable entries. Supply trusted entries explicitly as `{ packageId, componentId, entry, implementation }`, where `implementation.activate` is the synchronous frontend entry callback. The entry path must match the catalog. There is no dynamic import or entry discovery.

`new EnablementLiveCoordinator<Presentation>({ source, entries, createAssembly })` subscribes before its first source read. It copies entry records and captures each activation function with its original implementation receiver. Later replacement of `implementation.activate` does not change the captured callback or its `this` value. The construction callback is:

```ts
createAssembly({ windowId, recordSetup, diagnostics });
```

The coordinator calls it once for each logical window. It must return a `ManifestAssemblyBridge<Presentation>`: `{ host, dispose }`, optionally with adapter `errors`. Create a separate real host and workspace registries for each window. Pass `recordSetup` into the host's construction options. `createApplicationComponentHost` forwards this option to `CommandComponentHost`. The bridge disposer releases the assembly's resources. Do not dispose a surviving window between choice actions.

The coordinator currently supplies a no-op `diagnostics` callback. Its snapshot does not aggregate command, task or workspace-adapter diagnostics. Those remain separately owned observations, not setup-failure history. For executable assembly examples, see the [browser fixture setup](../../e2e/fixtures/enablement-live/README.md) and `e2e/fixtures/enablement-live/runtime.svelte.ts`. The core test construction is in `src/lib/plugins/enablement/live/enablement-live.test.ts`.

### Coordinator operations

| Method                                                              | Contract                                                                                                                                                                                                                     |
| ------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `openWindow(id, name): void`                                        | Creates one logical window and its application slots. Rejects duplicate IDs, excess capacity, Busy or unavailable state. Both strings must be nonblank, well-formed Unicode and at most 256 UTF-8 bytes.                     |
| `openProject(windowId, projectId): ProjectReference`                | Opens a supplied persistent registration in that window. Returns the genuine host-issued reference. A registration can open once per window.                                                                                 |
| `closeProject(windowId, openingId): void`                           | Closes the exact opening and unregisters its definitions. A close requested during a synchronous host operation is deferred until it returns.                                                                                |
| `closeWindow(windowId): void`                                       | Tears down that window's openings and host. It is also deferred when called during a host operation.                                                                                                                         |
| `selectProject(windowId, openingId \| null): void`                  | Changes visibility, not planning targets or activation identity. It rejects lifecycle reentry and closed coordination.                                                                                                       |
| `review(request): EnablementPreview`                                | Captures current complete state and retains one issued review. Uses the planner's application-choice, project-choice, retry or recheck request shapes. A newer review retires the previous one.                              |
| `confirm(preview, { consent }): Promise<EnablementLiveResult>`      | Requires the exact retained preview object and fresh source/live generations. Requires `consent: true` for dependency edits or cascade impact. Consumes the review on action admission.                                      |
| `setPolicy('automatic' \| 'manual'): Promise<EnablementLiveResult>` | Admits a policy-only source write. Retires the current review. A successful write schedules a fresh prerequisite recheck; it does not restart healthy instances.                                                             |
| `recheck(): void`                                                   | Latches current prerequisite loss and schedules one coalesced recheck. It does not write choices or return an action result. It rejects after closure.                                                                       |
| `snapshot(): EnablementLiveSnapshot`                                | Returns frozen `{ planning, planningCurrent, pending, unavailable, closed, result }`. Check `planningCurrent` before displaying planning data as current. `result` is the latest explicit-action result or null.             |
| `subscribe(listener): () => void`                                   | Allows one panel subscriber. Delivers the initial snapshot synchronously, then coalesces later delivery in a microtask. Initial callback failure throws and detaches; later failure detaches. Unsubscribe on panel teardown. |
| `shutdown(): Promise<void>`                                         | Closes admission immediately, retires reviews and the panel listener, awaits admitted source work, tears down hosts and releases the source subscription. Repeated calls return the same promise.                            |

Opening a window or project schedules reconciliation. It does not guarantee that every enabled component is active when the opening method returns. Use status observations for that distinction. New openings/windows reject while an explicit action is pending; closes remain possible. Reopening always creates fresh references and slots.

### Reversible application-owned preparation

The shared coordinator now implements the separately authorized [first close-safety slice](enablement-bundled-durable-review.md#implemented-first-slice-reversible-session-preparation). `prepareClose()` is an internal owner operation, not part of the manager or plugin SDK. It returns one frozen handle with a `settled` promise and `resume()` method. Duplicate requests reuse the handle. Preparation closes new action and automatic-start admission without disposal. Admitted work may finish its authorized execution. Observation, rechecks and stop-only safety remain live; recovery starts wait until resume.

The caller must handle settlement failure. Settlement waits for pending admitted work and refreshes validated observations. Resume also refreshes observation and safety, releases only its current gate and schedules fresh reconciliation even if no earlier event marked work dirty. Resuming before settlement completes invalidates that settlement but does not cancel the admitted action. Stale handles reject. Shutdown, capture failure and unavailable owners cannot be reversed by resume. No native consent, editor mutation fence or window-close protection is supplied by this operation.

### Snapshot freshness and observation faults

`EnablementLiveSnapshot.planningCurrent` is a required boolean. When true, `planning` was captured and strictly validated for that snapshot call. This does **not** guarantee availability: source retirement, failed observation or other admission guards can still make `unavailable` true.

When `planningCurrent` is false, `planning` is the **last successfully validated snapshot and is explicitly stale**. The coordinator sets `unavailable: true`, retires review and closes admission. Management UI must label these planning records as stale, not present them as current runtime status. The retained capture is bounded to one snapshot and is only for inspection. The fault is one latched internal marker, not an accumulating error log or retained raw exception. Execution never falls back to stale planning. A later valid capture does not clear the latched coordination fault or reopen admission.

For example, a host setup recorder wrapper can throw on `succeeded` before forwarding that record to the live owner. The host may remain active while the owner's setup history lacks success. The coordinator must not fabricate a success record to make strict capture pass. It retains the last validated planning data, reports unavailable state and preserves the action result instead of letting capture failure escape through status delivery. Already-latched safety stops and explicit teardown remain available; stale planning is not used to infer new execution work.

### Management example

This helper belongs in trusted fixture management code beside the live tests. The fixture has already constructed the source and coordinator as described above and opened its logical windows. A panel supplies a catalog component identity and registered project ID. The helper creates a preview only. The panel displays `changes`, blockers, starts/stops and wider dependency impact before it calls confirmation.

```ts
import type { EnablementLiveCoordinator } from './enablement-live';
import type { ManifestRuntimeIdentity } from '../../manifest/manifest-runtime-catalog';

function reviewProjectChoice<Presentation>(
	coordinator: EnablementLiveCoordinator<Presentation>,
	component: ManifestRuntimeIdentity,
	projectId: string,
) {
	return coordinator.review({
		kind: 'project-choice',
		component,
		projectId,
		choice: 'enabled',
	});
}
```

After the user confirms the displayed impact, the panel calls `await coordinator.confirm(preview, { consent: true })` with that original object. It must handle synchronous admission errors as well as promise completion. A copied preview is invalid. A stale review needs a new preview and renewed confirmation; do not silently accept changed impact.

For explicit Retry, use `review({ kind: 'retry', instance })` followed by the same confirmation flow. `instance` contains `packageId`, `componentId`, `projectId`, `windowId` and `openingId` from the current observation. Application instances use null project/opening IDs. Do not use the selected project to reconstruct a target. Retry writes no choices.

Panel teardown calls the subscription disposer, not coordinator shutdown. The enclosing fixture owner eventually awaits `coordinator.shutdown()`. A panel disappearing does not cancel an admitted write.

## Approved current contracts

All L1–L7 decisions below are owner-approved and implemented within stage 3A. L7 implements the separation from native integration; it does not mean the native bridge is implemented.

### L1. In-process coordination and the explicit fake source

`EnablementLiveSource` owns one fixed catalog and registration set. `read(): EnablementSnapshot` returns its immutable capture. `available` reports whether its session still admits writes. `subscribe(listener)` admits one synchronous change listener and returns its disposer. The coordinator owns that subscription; the panel subscribes to the coordinator instead.

The private source writer is `admit(expected, owner, changes = [], policy?)`. `expected` is the source's `{ association, revision }`; `owner` is the coordinator's action object. `changes` are planner `EnablementChoiceChange` records. Admission returns either `{ accepted: false }` or `{ accepted: true, completion: Promise<LiveWriteResult> }`. The source copies the edits and stamp before yielding. It checks the stamp at actual atomic execution, not only admission. Successful execution, including a no-op, advances its safe-integer revision before synchronous notification. Source events are `{ owner: object | null, replaced: boolean }`. They identify owned progress without treating arbitrary external changes as part of the reviewed action.

Fixture drivers use these source methods directly. Management controls must use the coordinator for choice and policy changes.

| Method                                     | Fixture behavior                                                                                                                                                                              |
| ------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `setPrerequisites(target, blockers): void` | Replaces gates for one supplied context. Validates the resulting complete snapshot, advances source revision and notifies synchronously, even for equal gates. Does not write choices.        |
| `nextWrite(control): void`                 | Copies controls for the next `admit()` call. Rejects while a write is pending. A later call before admission replaces the previous controls. Admission consumes the controls even if refused. |
| `replace(): void`                          | Retires write availability and emits `{ owner: null, replaced: true }`. Does not install a new source or cancel admitted work.                                                                |

`LiveWriteControl` accepts optional `execution` and `delivery` promises, `outcome` and `refuse`. `refuse: true` rejects admission without starting a write. `execution` delays the atomic stamp check and memory mutation. `delivery` delays completion after execution; a successful memory change and its source notification can already be visible while delivery is held. The coordinator retains its action lane through both delays. Releasing delivery before execution does not skip the execution barrier.

`outcome` is `saved-to-memory`, `conflict`, `rolled-back` or `unknown`. Only `saved-to-memory` applies the captured edits and policy. A stale stamp overrides the requested outcome with conflict; source retirement overrides it with unknown. A rejected barrier or execution error also returns unknown and retires availability. These controls simulate outcomes. They do not prove SQLite rollback or native commit behavior. There is no timer, cancellation operation or automatic replay.

`replace()` marks this source unavailable; it does not install a replacement snapshot. The fixture owner must release held barriers, await old coordinator shutdown and construct a new source/coordinator session. Catalog updates also require a new session. There is no supported bypass writer or polling-based change discovery. The source is a trusted test tool, not a public mutation validator or native authorization boundary.

### L2. Stable owners and structural slots

Every potential component/window/opening instance reserves a structural slot. Reserved, registered and active are distinct. Capacity counts reserved instances, including disabled and blocked ones. Structurally admissible descriptors register independently of saved intent. Disabled descriptors remain registered but inactive. Ordinary toggles do not unregister or recreate healthy hosts.

Static/profile blockers, missing matching trusted entries, declared native requirements and styles prevent registration. Supplied scope-review, permission and entry-availability facts also gate activation. Native groups remain null. A component requiring `project.content.read` cannot start, even with stored approval or a separate file-read permission. The coordinator checks the required instance closure before starting anything. Raw `host.activate()` is not a supported management route.

Compatible optional edges retain their exact provider slot association even when it is inactive or unregistered. A later provider activation can become available without restarting the consumer. Stopping the provider revokes existing connections and pending calls. Statically incompatible edges remain unavailable; descriptors do not retarget existing invokers or leases. Project leases remain bound to their original opening.

Project closure unregisters project-owned definitions. Window shutdown releases all definitions. Healthy activation IDs, contexts, tasks, command accounting and unrelated leases survive toggles elsewhere. A stopped component receives a fresh activation on restart. Preserving its document or undo requires activation-independent document ownership.

A logical window is retained by the coordinator before observation and registration initialize. If initialization or initial status capture fails, starts and new actions fail closed. Cleanup is attempted, but failed cleanup retains the owner and reserved capacity for explicit `closeWindow()` retry.

Project cleanup retains one obligation per opening until both project closure and definition removal succeed. Closing another opening does not clear that obligation or restore admission. On retry, `host.projectReference(openingId)` returns the exact still-live reference, or `undefined` if host closure already completed. The owner checks identity rather than reconstructing a reference or repeating completed closure. An observation fault remains latched even after cleanup succeeds.

Successful owner disposal is idempotent. Reentrant window-close requests are deduplicated, so callbacks cannot dispose a bridge twice or turn completed cleanup into a false failure. A failed cleanup still retains ownership; it must not claim released capacity.

### L3. Structured setup and required-publication observation

The private host constructor accepts `recordSetup?: (event: SetupObservation) => void`. Events are frozen `{ slotId, attemptId, phase }` records. `phase` is `entered`, `succeeded` or `failed`. `attemptId` is the newly allocated activation identity. Entry is recorded before context creation. Terminal recording follows successful publication validation or failed-setup cleanup. A prerequisite obstruction that prevents setup is not the consumer's own failed attempt.

Recording is synchronous under host callback/mutation guards. A throwing or asynchronous recorder permanently sets `host.setupObservationHealthy` to false. Its exception is not retained or reclassified as a plugin setup failure. The entered host operation completes under normal lifecycle semantics; a lost success observation does not roll back successful setup. The coordinator suppresses further starts and refuses new actions through its health checks. Closure and shutdown remain available. If the missing record makes a complete capture invalid, the [snapshot freshness contract](#snapshot-freshness-and-observation-faults) applies. An active host is not evidence that its success observation reached the owner.

The window owner uses `host.subscribeInvalidation(listener: () => void): Dispose`, not the snapshot-bearing `subscribe()`. The host invokes the listener immediately and after mutations without first building a status snapshot. The owner reads `list()` and required publications inside its own guarded observation callback. A failed read, including the initial read, permanently marks that owner unavailable and invalidates review before another action can start. Host delivery isolates callback exceptions, so the owner must retain this failure state itself. The subscription disposer releases observation during owner teardown.

`host.unavailableRequiredPublications(slotId)` returns a frozen array of `{ alias, providerSlot, activationId }`. It reports only required instance-bound edges whose exact compatible provider is active but lacks a required declared API/command publication. Optional, statically unavailable and selected-project edges are excluded. Inactive or failed providers are not missing-publication observations.

The window owner maps this to each planner instance's **required** `unavailableRequiredPublications: { alias, activationId }[]`. Supply `[]` when none are missing. Capture validates unique aliases against resolved required edges and the exact active provider in the same window/opening. The planner emits `{ code: 'required-publication', alias, provider }`, where `provider` is the provider context target. The observation is a planning fact and becomes stale when that provider activation ends.

Required publication loss can stop consumers while the provider stays active. Retry cannot bypass that blocker or implicitly restart the healthy provider. In this fixed fixture, an explicit reviewed disable/re-enable can create a fresh provider activation. Absence before a cold provider start is not itself a publication blocker. A reviewed provider re-enable can include eligible enabled dependents in its start envelope. After provider setup succeeds, each dependent is checked against the new activation and current publications; old publication loss does not prevent recovery. Publications are checked again immediately before consumer setup.

History retains one current record per potential instance: prior prerequisite blockage, own setup outcome, attempt identity and any exact-activation stop obligation. Choice toggles, policy changes and panel remounts do not erase failure history. Explicit Retry bypasses eligible setup/manual latches only for the selected instance and its required-provider closure. It does not erase history before a real attempt or bypass Disabled intent, hard gates or publication loss. Unused bypasses expire with the action. Successful terminal setup clears blockage history. Automatic events never retry setup failures.

Starts run provider-first, one slot at a time. Each slot gets at most one setup attempt in an action. If a provider fails, consumers are re-observed and blocked without calling a host activation that would retry the provider implicitly. Unrelated eligible starts may continue. Later task, renderer and adapter errors remain diagnostics, not invented setup failures.

### L4. Review freshness and action admission

The coordinator captures the fixed catalog, source records and every logical owner/opening into one complete planner snapshot. Its planning revision is a separate safe-integer generation, not the fake-source revision. It retains both source stamp and owner generations with the issued review. Synchronous relevant changes advance provenance before coalesced panel delivery. Changes away and back therefore invalidate review. Generation exhaustion closes action admission rather than wrapping.

One outstanding review is retained. Confirmation requires its exact object, current source stamp, coordinator generation, owner generations and unchanged planner comparison. Copies, foreign reviews and retired objects reject. Dependency/cascade consent is explicit. Review alone has no lifecycle effect and holds no action lane while the user reads.

The race cutoff is source write admission. The coordinator installs its action token before calling the source. It retains the lane through completion and reconciliation. An unavailable owner cannot disappear from the reviewed set. New windows/openings cannot join mid-action. A close before admission invalidates review; a close afterward cannot cancel accepted source work. Reconciliation reacquires surviving exact instances. Reopened instances never inherit departed targets or Retry allowance.

Relevant prerequisite/publication transitions synchronously latch blockage for confirmed Enabled intent. Active invalid instances retain a stop obligation bound to their activation, even if the prerequisite is restored before a scheduled pass. That obligation is never transferred to a new activation. Labels, selected-project visibility and unrelated diagnostics are not targeting inputs.

### L5. Separate write and runtime outcomes

`EnablementLiveResult` contains two independent dimensions:

| Field                 | Exact values                                                                           |
| --------------------- | -------------------------------------------------------------------------------------- |
| `write`               | `not-needed`, `refused`, `saved-to-memory`, `conflict`, `rolled-back`, `unknown`       |
| `instances[].outcome` | `unchanged`, `started`, `stopped`, `blocked`, `setup-failed`, `departed`, `unfinished` |

Each instance result includes the full instance target. Before returning, reconciliation checks the captured targets again. A target removed by a later callback reports `departed`, even if it started earlier in that action. A surviving target that started and then stopped reports `stopped`. A replacement opening never inherits the old result. `setup-failed` means its own setup failed. `unfinished` does not establish rollback or an unknown source write. A successful memory write stays saved if activation fails. It also stays saved if terminal setup observation fails: confirmation returns `write: 'saved-to-memory'` with affected runtime outcomes `unfinished`, rather than losing the result or inventing setup success. A host activation that succeeded remains active unless an independently latched safety stop or explicit teardown stops it. Reconciliation completion does not mean every Enabled instance is active. Retry/recheck retain the no-write distinction. A policy write changes policy only; eligible restarts are considered by a later fresh recheck.

Stops run dependent-first and starts provider-first within each host. The coordinator rechecks identity, intent, history, publication and required closure before each operation and after callbacks. It never widens the captured start envelope. Expected owned progress does not invalidate its own remaining work. Unexpected external changes abandon remaining starts. A later automatic pass has no inherited Retry bypass or user-choice cascade consent.

The coordinator owns completion independently of the panel's promise. Conflicts, refusal and rollback do not silently retry a draft. Unknown outcomes retire execution availability and require a new explicitly recovered session. There is no durable receipt store or exactly-once guarantee. Observe current state after lost delivery; do not replay setup just to recreate a UI result.

### L6. One bounded action lane and stop-only safety

Explicit confirmation, Retry and policy save share one action lane. Concurrent explicit actions reject as Busy; consent-bearing actions are not queued. Notifications coalesce into one dirty recheck flag. Work runs outside entered synchronous host callbacks. Owned reconciliation changes update provenance without creating a self-sustaining retry loop.

Prerequisite or required-publication loss stops invalid active instances and their required dependents, even under Manual policy. While source execution or delivery is held, a stop-only safety pass can run after the current host operation. It cannot start components, write choices or admit another explicit action. It uses last confirmed intent and current prerequisite facts, not early pending choice/policy effects. Restoration does not erase latched safety stops. User-requested provider-disable cascades still require reviewed consent.

| Resource                                                   | Internal fixture cap                                           |
| ---------------------------------------------------------- | -------------------------------------------------------------- |
| Packages / component declarations / registrations          | 4 / 8 / 4                                                      |
| Logical windows / concurrent openings per window           | 2 / 2                                                          |
| Potential instances                                        | 16 per window, 32 overall                                      |
| Source choice edits per admission                          | 40                                                             |
| Source session / fixed catalog / outstanding review        | 1 each                                                         |
| Admitted action / pending recheck / latest explicit result | 1 each                                                         |
| Source subscriber / panel subscriber                       | 1 each                                                         |
| Host setup recorder / host invalidation observer           | 1 each per host                                                |
| Current history / stop obligation                          | 1 each per potential instance                                  |
| Pending panel notification                                 | 1 microtask, latest state                                      |
| Missing-required-publication entries                       | 64 unique aliases per instance, validated against declarations |

The planner/catalog retain their strict field/count checks and catalog parser's 2 MiB encoded limit. These are not production budgets. There is **no separately enforced serialized aggregate live-snapshot or result byte budget**. Instance result arrays are bounded by the 32 potential instances. The fixed registrations bound retained placement identities; slot counters advance over reopen churn rather than reusing old identities. No unbounded attempt/event log or raw recorder-error retention is added.

A held fake write can remain pending indefinitely until the driver releases it. Shutdown waits for it; there is no forced interruption. Successful shutdown means coordinator/host teardown completed, not that arbitrary plugin asynchronous JavaScript was forcibly stopped. Existing revocation and command-accounting lifetimes still apply. Failed fixture-owned cleanup remains an error, not proof of capacity release.

The browser test panel is application-owned fixture UI, not a security-isolated or plugin-free native manager. Real-browser preservation checks require independent workspace registries and activation-independent content ownership. Unit tests cannot prove browser geometry or undo preservation.

### L7. Native bridge remains separately gated

3A adds no enablement IPC and changes no isolated native integration protocol. S1–S6 tests remain the evidence for real durable storage. The owner separately approved [B1–B9 native-bridge contracts](enablement-native-review.md), including the operation/participant state model. The separate bounded 3B fixture is now implemented. It covers these responsibilities:

- Actual-caller management roles, plugin-free fixed entries, document-lifetime attachments and native-owned review records.
- Retaining opaque native stamps in Rust. Frontend review/action IDs need bounded transport contracts; never convert the signed-64-bit native revision into a planner number.
- Complete acquisition of verified catalog data, durable state and all actual windows/openings. Unavailable participants must not disappear from impact.
- Short distributed preparation at confirmation, save admission as cutoff and real-window departure afterward. Do not hold a barrier while the user reads.
- General registry commit invalidation or enforced routing of every relevant writer. Resource-settings notifications alone are insufficient.
- Native-owned completion, separate saved/applied acknowledgements, stale attachment rejection and result expiry/retention.
- Independent encoded/aggregate byte limits, operation/subscriber caps, deadlines, leases, shutdown and recovery.

A native stamp cannot certify live consent by itself. SQLite commits and JavaScript lifecycle effects are not one transaction. Separate B1–B9 approval covers the bounded distributed fixture, not production rollout.

The [approved shared-native fault adapter and stable replacement router](enablement-native-review.md#approved-shared-native-fault-adapter-and-replacement-routing) are implemented in that separate fixture. The prototype enables the adapter through a fixture-only Cargo feature; normal production builds exclude it. The earlier schema-1 normal and faults campaigns passed locally on macOS. They include real transaction/completion uncertainty and three controlled replacement rounds. See the [validation record](change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for exact results. This does not add native behavior to 3A or establish production readiness. The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed. These results do not establish packaged coverage for SQLite schema 2 or 3. Production registry startup, native credentials and external loading remain gated. The separate [bundled application slice](enablement-application-review.md) is session-only.

## Browser fixture and preservation scope

The [dedicated fixture](../../e2e/fixtures/enablement-live/README.md) builds a small browser application. `playwright.enablement-live.config.ts` runs `e2e/plugin-enablement-live.test.ts` in Chromium and WebKit. One browser page contains two logical window owners. Each uses a real `createApplicationComponentHost` with separately injected `BarItemRegistry` and `TabStateRegistry` instances. They are not separate pages, native windows or WebViews.

The catalog is a synthetic required/optional dependency graph. Browser setup does not invoke the Rust producer or change the immutable manifest-to-runtime mapping. The core live suite separately tests a real Rust catalog handoff. Neither path connects live choices to the durable Rust registry.

The controls exercise reviewed dependency changes and consent, cross-owner cascade, unopened registration choices, optional-provider arrival/removal, setup failure and exact-instance Retry, Automatic/Manual policy, and independent execution/delivery delays. Preservation checks cover retained workspace placement/cost metadata, unrelated activation identities, project visibility, real ProseMirror typing, selection, bold formatting and undo across disable/re-enable. The fixture owns document state and history outside component activations. This demonstrates that explicit ownership pattern, not preservation by arbitrary plugin-local state or the full singleton application workbench. It does not validate pagination, native IPC or actual multi-WebView coordination.

Run from the repository root with Node 26 on `PATH`:

```sh
pnpm test:enablement-live:build
pnpm test:enablement-live
pnpm test:enablement-live --project=webkit
```

The build command only builds the fixture. The browser command builds and serves it through the dedicated configuration. Use the dedicated command, not the default application server. The default `playwright.config.ts` excludes `plugin-enablement-live.test.ts`; run the dedicated suite explicitly alongside app e2e. See [contributor checks](../../CONTRIBUTING.md#internal-live-enablement-checks) for the combined validation entry points.

## Source, tests and validation scope

Paths are relative to the repository root:

- `src/lib/plugins/enablement/live/enablement-live.ts`: private coordinator, review/admission, reconciliation, safety passes, panel status and awaited shutdown.
- `src/lib/plugins/enablement/live/enablement-live-source.ts`: explicit in-memory source, atomic fake writes and driver barriers.
- `src/lib/plugins/enablement/live/enablement-live-window.ts`: reserved slots, genuine project references, dynamic optional routing and instance history.
- `src/lib/plugins/enablement/live/enablement-live.test.ts`: real-host live tests, synthetic graphs and real Rust catalog handoff.
- `src/lib/plugins/enablement/planner/model.ts`, `snapshot.ts`, `planner.ts` and their two test files: complete input, publication validation, pure impact and provenance.
- `packages-js/plugins/host/command-component-host.ts` and `component-setup-observation.test.ts`: synchronous setup recording, failure health and required-publication observation.
- `src/lib/plugins/host/application-component-host.svelte.ts`: real workspace assembly and recorder forwarding. `manifest-component-assembly.ts` retains the separate immutable-choice fixture.
- `e2e/fixtures/enablement-live/`, `e2e/plugin-enablement-live.test.ts` and `playwright.enablement-live.config.ts`: synthetic-graph browser controls, independent registries and activation-independent document/history ownership.
- `src-tauri/src/plugin_registry/enablement_model.rs`, `store/enablement.rs` and `worker/enablement_tests.rs`: separate real durable contracts, not exercised by fake writes.

Run focused checks from the repository root with Node 26 on `PATH`. Real catalog generation needs the [locked producer dependencies](manifest-runtime-plan.md#setup-and-validation-commands):

```sh
pnpm exec vitest run src/lib/plugins/enablement/live/enablement-live.test.ts src/lib/plugins/enablement/planner/planner.test.ts src/lib/plugins/enablement/planner/snapshot.test.ts
pnpm --filter @writers-ide/plugins test
pnpm --filter @writers-ide/plugins check
```

These commands are entry points, not claims of newly observed results. See the [cumulative validation record](change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for observed runs. Final local validation passed the 150 focused tests, full unit pipeline, repeated Chromium/WebKit live suite, fixture Svelte check and repository lint after the terminal-observation and stale-status UI updates. The latest known whole-app check still has its existing Modal error and five DnD warnings. Browser fixture execution, broad application checks and native/multi-WebView validation are distinct evidence. Passing fake-source tests cannot establish native persistence, production authorization or supported-platform qualification.
