# Internal component APIs and command dispatcher

The internal component harness connects provider APIs and typed application commands to one activation lifetime. The dispatcher executes a typed application command on behalf of a component. It checks a declared dependency, validates and copies data, accounts for resources and tracks cancellation. This guide is for contributors connecting host services, not plugin authors installing packages. Read the [shared command contract](command-contract.md) for author-facing declarations and examples.

## Implementation boundary

[`command-dispatcher.ts`](../../packages-js/plugins/dispatch/command-dispatcher.ts) is an internal module. It has no package export. It is connected to the default bundled session through the component assembly, not to the opt-in legacy host. Tests can supply trusted dependency declarations, provider registrations and lifetime signals directly. The [component lifecycle harness](#component-lifecycle-harness) now constructs these bindings from host-selected component descriptors.

The dispatcher implements execution and availability. The internal harness adds synchronous activation, API/command publication checks, provider connections and required-consumer lifecycle planning. The harness also implements in-memory project references, selection and independent leases. Neither module implements manifest-to-runtime assembly, the application's project UI/persistence, external loading, native authorization, production saved-settings loading/distribution or a settings menu. Internal native resource persistence is implemented separately in Stage A; see its [validation scope](resource-settings-plan.md#source-and-validation-entry-points). Creating a dispatcher or harness does not grant permission to run external code.

## Internal application assembly

[`createApplicationComponentHost`](../../src/lib/plugins/host/application-component-host.svelte.ts) assembles `CommandComponentHost<SveltePresentation>` with the application's real bar and tab registries. It is an internal application import, not an SDK host export. The default app uses it through the [bundled session assembly](enablement-application-review.md). The legacy host remains available for opt-in examples. The assembly is also exercised by the separate [application browser fixture](../../e2e/fixtures/plugins/ApplicationFixture.svelte).

Application composition code can import it from `$lib/plugins/host/application-component-host.svelte`. Create one assembly for the workspace lifetime before registering trusted, application-selected component descriptors. The returned object supplies `host`, `bars`, `views`, a reactive `errors` getter and `dispose()`. Use `host.register(descriptor)` and `host.activate(slotId)` for those descriptors. Host code explicitly opens/selects in-memory projects and creates toolbar placements or tab records; registration alone does not create them. Do not use this helper to import arbitrary external modules.

By default, `bars` and `views` are the shared `BarItemRegistry` and `TabStateRegistry` instances. Options can supply other registries. The host uses the application's shared `workQueue` unless an explicit queue is supplied. `createApplicationLocale` reads the real `LocaleManager`; its supported English (`en`) and French (`fr`) locales both use `ltr` direction. The assembly owns this locale adapter and its presentation subscription. The embedding workspace must call `dispose()` at teardown. Disposal revokes host activations, removes owned live registry entries, releases visibility ownership and disposes the locale adapter. It does not dispose the shared queue or delete layout/tab records. Ordinary disablement retains owned placement/cost metadata. Successful final cleanup releases that retention. Failed cleanup keeps ownership for retry rather than reporting released capacity.

Adapter failures appear in `errors` as host-only records containing placement ID, runtime ID, contribution kind and the original error. They are not plugin diagnostics, persisted records or native authority. Cleanup removes a registry entry only if it is still the same object registered by this adapter. A foreign replacement is not removed.

Stage B adds optional `resourceSettingsClient` injection. Trusted composition code creates a client around one workspace ledger and explicitly calls `client.attach(service)` with an internal read/subscription service. The assembly uses `client.ledger`; it does not create or attach the service. Supplying both `ledger` and `resourceSettingsClient` is rejected. Admission stays paused until the client applies a valid initial snapshot. Updates preserve the ledger, counters, activations and admitted-call limits. The service/client boundary has no settings setter. Without this option, defaults and explicit ledger injection are unchanged.

Disposing the assembly or its `host` disposes the opted-in client after host teardown and adapter/locale cleanup. Rejected reentrant disposal leaves the attachment intact. The fixture owner closes the coordinator separately. See [complete setup, calling behavior and lifetime](resource-settings-plan.md#internal-fixture-setup-and-lifetime), including disconnects, explicit reattachment and fixture-only bounds.

The assembly does not implement external imports, a loader, manifest-to-runtime integration, native services, production saved-settings loading/distribution, persistent project registration or layout persistence. The separate [internal Rust settings coordinator](resource-settings-plan.md#internal-rust-coordinator-and-remaining-production-integration) is approved and implemented over a real injected `RegistryHandle`. It is not connected to this assembly or the TypeScript fixture. Internal registry lifecycle observers and the native settings validity watcher are implemented. They add no frontend/source adapter or production IPC/window notifications. Production IPC, startup, settings UI and registry-backed runtime settings integration remain absent.

## What the host supplies

`createCommandDispatcher(options)` creates an independent dispatcher for one workspace window. Options can supply a reservation ledger, a monotonic clock, a metadata diagnostic observer and an explicit raw-error inspection observer. Without a ledger, it creates one with the approved defaults. No diagnostic storage or logging UI is created.

The host calls `createInvoker(source)` when constructing a consumer's activation or connection services. The source contains:

- The actual consumer component-instance ID and lifetime signal. A project connection should use a signal that also ends when that connection closes.
- Exact dependency-alias and command-alias declarations. Each declaration identifies the provider's local command ID and contract ID/major.
- A resolver for each declaration. It returns the current provider binding, or `undefined` when unavailable.
- A binding-change subscription. The host notifies after replacement or removal, even when the replacement is also available.

A provider binding contains the actual provider instance ID, provider lifetime signal, registration lifetime signal and command registration. Keep its object identity stable for that registration and connection. Return a new object when either changes. The dispatcher uses identity changes to revoke old in-flight calls; it does not redirect them to a replacement.

These inputs come from host-owned state, not from plugin-supplied instance IDs or arbitrary global command names. Instance IDs support accounting and attribution, not authentication of arbitrary frontend code. The host must still enforce manifest declarations and select the appropriate project/window instance.

## Availability

The returned object implements the SDK's `CommandInvoker` contract. `isAvailable()` resolves only a declared alias pair and exact contract. It checks current provider/registration lifetime and compatibility, not payload validity or spare capacity.

`subscribeAvailability()` delivers the initial boolean and later changes. The returned disposer ends the subscription early. Consumer or dispatcher teardown removes its binding and abort listeners. Listener failures are isolated and reported without changing other invocations. Failed subscription setup rolls back the dispatcher's own registrations.

No lookup installs or enables a provider. Availability is not a reservation. A caller must still handle rejection from `execute()`.

## Execution sequence

`execute()` always returns a promise, including for invalid references and synchronous implementations.

1. Check caller revocation, then explicit cancellation.
2. Check declared aliases and contract identity/major.
3. Resolve the provider and check its registration. Recheck lifetime after host callbacks.
4. Admit the call against caller, provider and window limits. Reject excess capacity immediately; do not queue or run validators.
5. Inspect and retain arguments. Prepare a graph snapshot, reserve its independent copy and copy it before invoking the provider's argument schema.
6. Await argument validation and use its successful transformed value. Recheck lifetime, permitted data and resource limits before implementation execution.
7. Execute the provider's implementation with an invocation-owned cancellation signal. Await completion.
8. Inspect the raw result, validate/transform it with the provider's result schema and check the output. Reserve and copy it before delivery.
9. Settle once and release host reservations after work and cleanup finish.

The caller's contract reference identifies the contract. It does not replace the provider's validators. Both immediate and promise-based schema results are supported. Reported schema issues use `invalid-arguments` or `invalid-result`; unexpected validator or implementation exceptions use `execution-failed`.

## Copying and reservations

[`command-payload.ts`](../../packages-js/plugins/dispatch/command-payload.ts) supplies `prepareCommandPayload()`. Its inspection and copy use the same captured graph. Reserving one inspection and rescanning the sender for copying would allow proxy traps to change the copy's size between those operations.

[`command-reservations.ts`](../../packages-js/plugins/dispatch/command-reservations.ts) reserves the prepared inspection before allocation. The provisional reservation represents the independent copy, not the sender's allocation identities. After copying, the dispatcher replaces it with accounting for the copy's actual identities. It does not require capacity for a third representation during that replacement.

Arguments and results are independent boundary copies. Within a copy, repeated references and shared backing buffers remain shared. Typed arrays carry binary state only. See [supported values and binary semantics](command-contract.md#binary-arguments-and-results).

Reservations cover distinct retained representations. Mutable schema inputs are inspected again after asynchronous work before their previous receipts are replaced. This is checkpoint accounting, not continuous mutation tracking. A plugin or transform can allocate memory before the dispatcher sees it. The limits do not bound the entire JavaScript heap or preempt synchronous work.

The injected ledger's `updateLimits` method is already implemented and tested. Updates apply to new admissions. Existing calls retain their captured limits while continuing to contribute to shared counters. This implements the accounting behavior, not application-wide settings distribution or persistence.

The [approved distribution design](resource-settings-plan.md#window-delivery-and-application-internal-fixture-and-production-boundary) is modeled by Stage B's internal fake-source coordinator/client. Its client applies complete snapshots through `updateLimits` on the existing ledger, without replacing counters or dispatchers. Save success means a confirmed commit, not application in every window. A window may use older limits until delivery or detected association closure. [Stage A internal native persistence](resource-settings-plan.md#implementation-stages-and-acceptance) is implemented internally. It uses the existing registry service association and adds no distribution epoch. Stage B is authorized and implemented internally, including opt-in assembly integration. Its default 16 operations and 64 subscribers are fixture bounds, not approved production transport budgets. Production IPC, saved-settings loading, window transport and UI remain absent.

## Cancellation and cleanup

The invocation signal combines explicit cancellation, consumer/connection teardown, provider teardown, registration removal and dispatcher disposal. Batch teardown uses internal `markRevoked()` and `drainRevocations()` phases: affected pending outcomes become terminal before abort and diagnostic callbacks run. These phases do not release reservations for still-running work. Binding replacement also revokes the old invocation.

Cancellation rejects the public promise promptly and signals cooperative work. It does not start another phase or deliver a late result. Pending validators and implementations are still observed so late rejection does not become an unhandled promise rejection.

Capacity remains occupied until running work settles and cleanup drops its data. A never-settling operation can therefore retain capacity. Disposal revokes access; it does not prove that arbitrary JavaScript stopped. Completed edits or native effects do not roll back. One cancelled invocation does not abort unrelated calls or the provider's activation credential.

## Errors and diagnostics

Failures reject with `CommandInvocationError`, including its host-written message, approved code and opaque diagnostic ID. Unexpected plugin exceptions cannot select their public code or message by throwing an error with similar fields.

Ordinary diagnostics contain component-instance identities, command/contract identity, phase, timing and resource snapshots. They omit arguments, results and raw exception messages. The optional `inspectError` observer is an explicit host-only route for original exceptions. It is separate from ordinary metadata and has no console fallback or automatic persistence.

Observer failures are isolated. Observer-triggered teardown still ends invocation lifetime. Later failures may be diagnosed but cannot replace a settled outcome.

The dispatcher warns when a validator's initial synchronous call exceeds 16 ms. It records promise-based validation's total elapsed time separately. Neither measurement times out or rejects work. The initial measurement does not capture every synchronous segment after an asynchronous validator resumes.

## Component lifecycle harness

[`CommandComponentHost`](../../packages-js/plugins/host/command-component-host.ts) connects the dispatcher to a small component lifecycle for provider APIs and commands. It is internal test/implementation infrastructure, not the application's current bundled host or a public SDK constructor. [`command-component-model.ts`](../../packages-js/plugins/host/command-component-model.ts) contains descriptor capture and iterative dependency planning.

A host slot identifies a component instance that the host has already selected. For example, two project openings can have separate slots for the same component. Application assembly supplies that mapping from validated declarations. The harness now validates each project opening against its own live registry and enforces direct/selected-project scope rules. See the [project connection guide](project-connections.md).

Construct the harness with an explicit host-owned `locale` source implementing `PluginLocale`. The source provides the current UI language/direction and immediate/change subscriptions. No application locale is guessed. An optional `workQueue` supplies the embedding host's shared cooperative scheduler; otherwise the standalone harness creates one queue shared by its activations. Application assembly must pass the pagination queue when these components join the application's scheduling budget.

Host code calls `register(descriptor)` with a slot ID, explicit package/component/project-opening identity, declared APIs/commands, exact provider-slot dependencies, contribution capabilities and synchronous activation callback. The harness copies and freezes declaration data. It checks applicable identifier, list-size, duplicate and self-dependency rules. This is not parsing `manifest.toml`, matching package versions or selecting project scopes. Planning is iterative but synchronous and can scan the full slot catalogue. The harness does not yet provide catalogue budgets or cooperative scheduling.

### Activation and publication

Host code calls `activate(slotId)` to enable a registered component. The harness checks the complete required dependency closure before calling any activation function. Missing/incompatible providers and required cycles fail this check. Required providers activate first. Optional providers are never enabled by lookup or consumer activation. A failed component does not stop unrelated active siblings or already-successful providers.

Each activation gets a fresh host-generated instance ID. `CommandContext<Presentation>` aliases the SDK's `FrontendContext<Presentation>`. The harness calls the descriptor's activation callback with a frozen context containing:

- `identity`: frozen `ActivationIdentity` metadata. The host supplies package/component identity and a fixed project-opening ID or `null`; the harness adds a fresh activation ID.
- `apis`: alias-based `ComponentApis` for publication and live provider connections.
- `signal`: ends with this activation.
- `own(dispose)`: activation-owned, idempotent cleanup.
- `commands`: the dispatcher-backed consumer invoker.
- `tasks`: the existing activation-owned `TaskService` over the host's cooperative queue.
- `locale`: an activation-owned `PluginLocale` adapter over the host's UI locale source.
- `project` and `projects`: scope-correct project reference/connection services, described in the [project guide](project-connections.md#context-scope).
- `contributions`: the generic SDK toolbar, view and command registration methods.
- `native`: a frozen `{ projectFiles: null, externalLinks: null }` group.

This is a complete, typed `FrontendContext` with both native service groups unavailable. It grants no native authority. It preserves the project/application distinction: a fixed `project` with `projects: null`, or `project: null` with the independent project-connection service.

Every declared API and command must be published before setup succeeds. API factories are staged alongside commands, so a missing publication rolls back both kinds. Catching an invalid API publication still fails setup. Factories themselves run lazily when a consumer requests the API.

Command registration is allowed only during synchronous setup and requires `contributions.command`. Each declared command must be published exactly once, with the exact ID/contract/major. Undeclared, duplicate, mismatched or missing publications fail activation. Catching an invalid registration inside author code does not make setup valid. Registrations are staged and invisible to consumers until setup succeeds. Promise/thenable activation results are rejected and their late failures are observed. Later publication attempts are rejected.

A failed activation aborts its signal and publications, then releases owned cleanup in reverse order. The optional returned disposer is owned too. Cleanup errors do not prevent remaining cleanup. Retained old contexts never become current after reactivation. Their late `own()` cleanup runs immediately, and its failure cannot be attributed to a replacement activation.

### Private setup and publication observations

Trusted host assembly can supply `recordSetup?: (event: SetupObservation) => void` when constructing `CommandComponentHost`. `createApplicationComponentHost` forwards the same option. The host calls this recorder synchronously under its callback/mutation guards. It is internal coordination infrastructure, not a plugin context field or public SDK observer API.

Each frozen event has `{ slotId, attemptId, phase }`. `attemptId` is the fresh activation identity. `entered` occurs before context construction. `succeeded` follows publication validation. `failed` follows failed-setup cleanup. A required prerequisite that prevents the consumer from entering setup produces no consumer attempt. Coarse runtime status and diagnostic text cannot replace these records when maintaining Retry history.

A throwing or asynchronous recorder permanently makes `setupObservationHealthy` false. Recorder failure does not become a plugin setup exception, retain the recorder's raw error or roll back successful activation. The [live coordinator](enablement-live-review.md#l3-structured-setup-and-required-publication-observation) uses this health flag to refuse further actions and suppress starts when its observations are incomplete. Teardown remains available. If a wrapper drops terminal success by throwing before forwarding it, host activity does not authorize inventing a success observation. The live coordinator preserves the saved action result, reports affected runtime application as `unfinished`, and returns its last validated planning data with `planningCurrent: false` if current strict capture fails. That stale data is inspection-only and is never an execution fallback. See [snapshot freshness and observation faults](enablement-live-review.md#snapshot-freshness-and-observation-faults).

`unavailableRequiredPublications(slotId)` returns a frozen array of frozen `{ alias, providerSlot, activationId }` records. It examines exact instance-bound required edges whose compatible provider is currently active but lacks a requested API/command publication. It excludes optional, unavailable and selected-project bindings, as well as inactive/failed providers. `activationId` identifies the provider. This avoids treating a provider that has not started yet as missing publication and blocking a valid cold start.

`subscribeInvalidation(listener: () => void): Dispose` delivers an immediate synchronous callback and later mutation notifications without constructing a status snapshot before entering the listener. It rejects subscription after host disposal. Delivery uses the host's callback guards and exception isolation. The live owner reads `list()` and publication observations inside this callback, catches failures and latches unavailable state itself. This ensures that a failed initial or later snapshot cannot silently leave it accepting actions from stale observations. Dispose the subscription during owner teardown. The snapshot-bearing `subscribe()` remains available for other host callers.

`projectReference(openingId): ProjectReference | undefined` is a read-only host lookup. It returns the exact live host-issued object, not a copy or a newly opened project. It returns `undefined` after that opening is removed. Internal cleanup retries use it to distinguish a still-live project from host closure that completed before later cleanup failed. It grants no native authority and cannot revive an old reference.

The live window owner maps publication records to the planner's required per-instance `unavailableRequiredPublications: { alias, activationId }[]`. Missing publication is a distinct `required-publication` blocker. It can stop a consumer without stopping the provider. Retry cannot bypass it or silently restart a healthy provider. These observations change no plugin-author contract or native authority.

### Bindings and removal

Consumer invokers resolve exact slot/dependency/command identities. Registration bindings stay stable while live. Reactivation creates fresh bindings. Old consumer handles remain revoked; old pending calls cannot switch to new providers.

Optional command availability is per command. Removing command A does not hide a surviving command B or cancel B's pending calls merely because the consumer requests both through one dependency. Static compatibility still checks the dependency's declared requirements together.

`planDeactivation(slotId)` returns a frozen required-consumer-first plan. `deactivate` and `unregister` require explicit `{ cascade: true }` when active required consumers would also stop. Optional consumers remain active and receive availability changes.

An author can release its own command registration early. This is publication loss, not a user disable request. It revokes that registration and stops consumers that require the missing command, including their required dependents. It does not stop the provider or unrelated optional work. The command cannot be republished later in that activation.

The complete teardown plan is marked revoked before abort events or owned cleanup run. Both API facades and command invokers consult private activation state. AbortSignal flags and events still change sequentially; they are not an atomic batch. Pending dispatcher calls reject promptly, but unfinished implementation work still retains capacity until it settles. `dispose()` revokes the harness's activations and dispatcher without claiming to terminate arbitrary code.

### Unavailable optional targets

The internal descriptor also accepts an optional `binding: 'unavailable'` target. It retains `declaredBinding`, provider package/component identity, aliases and requested API/command contracts without inventing a slot. The [manifest integration owner](manifest-runtime-plan.md) uses it for statically incompatible edges or direct optional providers denied fixture admission.

Capture copies and freezes this metadata. An unavailable target must be optional. Its declared selected-project route still requires an application consumer. Registration does not demand a live provider or apply executable-target scope checks to this metadata-only target; those checks remain unchanged for compatible targets.

Lookup preserves consumer lifetime, declared-contract and wrong-route validation before returning unavailability. API lookup yields null, command availability is false, and execution uses the existing `unavailable` error code. Project leases cannot bypass the target by finding a live provider with matching contracts. These edges never participate as required activation or removal dependencies. Existing compatible optional targets retain normal provider-arrival behavior.

This is not new manifest syntax or an author-facing context field. The legacy host remains available for opt-in fixtures. Bundled session startup is covered in the [application review](enablement-application-review.md). The integration owner enforces fixture enablement before registration; the runtime host's inactive `disabled` status alone is not a user prohibition.

### Management and callback boundaries

`get` and `list` return frozen status snapshots. `subscribe` immediately delivers snapshots and returns an early disposer. Activation and cleanup failures use simple host-owned codes. This is not the production plugin-management UI or its persistence model.

Lifecycle changes during activation, notifications, diagnostics or cleanup are guarded. Callers must defer those changes until the callback returns. This includes disposing staged publications from an immediate availability callback. Ordinary direct disposal during setup is allowed, but leaves setup invalid because the promised publication is missing.

## UI contributions and workspace mounting

The internal harness accepts a presentation type, such as `CommandComponentHost<SveltePresentation>`. During synchronous activation, a component can call `context.contributions.toolbar(...)` or `view(...)`. Each call needs its corresponding capability. Toolbar contributions supply horizontal and vertical presentations with sizes from 1 to 3. View contributions supply one presentation. Registration does not mount a component or open a tab.

UI registrations stay private until activation succeeds. Failed setup publishes none. Invalid registration makes setup fail even if the author catches the exception. IDs are local to each contribution kind within an activation. Two components may both register `formatting`, and one component may use that ID for both a toolbar and a view. Disposers remove only their own registration and are idempotent. A disposed ID cannot be registered again during that activation.

Host code calls `presentations()` or `subscribePresentations(listener)` to receive frozen registration records. The subscription delivers the current records, then completed changes. A subscription created during a callback receives its initial notice after that callback returns. Exceptions and asynchronous rejections do not stop other observers. Lifecycle mutations from observers are rejected.

Each record contains:

- `id`: runtime identity built from activation ID, contribution kind and local ID.
- `placementId`: stable identity built from package, component, kind, local ID and project registration ID. Application contributions use a null project association.
- `identity` and `project`: the fixed activation and project-opening metadata.
- `kind` and `contribution`: the captured toolbar or view registration.
- `visible`: true for application UI, or when the contribution's project opening is selected.

The workspace owns placement and open-tab records separately from registrations. It mounts only visible presentations. Switching projects unmounts the previous project's UI without ending its activation, services or background tasks. Returning mounts fresh presentation instances. Component-local state resets. State that must survive belongs outside the presentation instance, usually in activation-owned state passed through props. Application UI remains mounted. Project closure ends the affected activations and removes their registrations.

Saved placement uses `placementId`, not the temporary runtime ID. Removing a registration must not delete placement or open-tab records. A restored registration can use those records again. This slice supplies identities and visibility, not persistent layout storage or a public open-view API.

The approved application policy uses one shared workspace and filters project-owned UI. The application adapter registers each stable placement as `component:${placementId}`. It retains project visibility ownership even after a contribution is disabled. This prevents a disabled view from appearing as an error tab in another project. Toolbar removal also retains declared capacity costs. Neither removal nor selection deletes placements or tab records.

`MainView` filters inactive tabs. Docked and floating bars filter inactive item controls and insertion gaps. A non-empty bar whose items are all invisible has no visible shell. Truly empty bars and disabled placeholders belonging to the selected project remain visible. Filtering preserves underlying IDs, insertion indexes and capacity costs. Hidden items therefore do not create spare capacity. Application presentations keep their registry object identity and do not remount on unrelated host snapshots. See the [docking rationale](../dnd/context.md#project-owned-visibility-in-the-shared-workspace).

The [presentation fixture](../../e2e/fixtures/plugins/PresentationsFixture.svelte) covers the presentation boundary. The [application fixture](../../e2e/fixtures/plugins/ApplicationFixture.svelte) opts into the assembly and uses production `MainView`, docked bars and floating bars. These render through the existing `PluginPresentation.svelte` boundary and inherit the surrounding tooltip tree; the adapter adds no duplicate renderer or tooltip provider. Browser coverage includes project switching, disabled placeholders, teardown/reactivation, stable application mounts and retained workspace records. Boundaries contain render/effect failures, not arbitrary event handlers or asynchronous JavaScript. Separate full per-project layouts remain a [deferred investigation](implementation-plan.md#deferred-work-and-future-candidates), not an implemented or promised feature.

## Managed tasks and UI locale

### Task ownership and continuations

The harness reuses `createTaskService` from `@writers-ide/tasks`; it does not implement another executor. Each activation owns a separate service, with its activation ID as owner metadata. Replacement keys are local to that service. Components in one host share a queue, but cancelling one component does not cancel peer work or dispose the queue.

Services are owned before the author activation callback runs. Setup may start a task and retain its handle for later state/UI use. Successful synchronous activation does not mean the task has completed. Failed activation cancels its tasks during rollback. Deactivation and host disposal also cancel owned work. Old contexts cannot submit new tasks, and late failures cannot be attributed to replacement activations. Status snapshots record a host-owned `task-failed` code, not the task's raw error contents. A task failure does not disable the component.

Choose `forEach` or `cooperative` for incremental main-thread work, `async` for asynchronous APIs, and `worker` for worker computation. Promises do not offload CPU work. Cooperative callbacks must remain short. Task handles expose `result: Promise<TaskOutcome<T>>`, which resolves to completed, cancelled or failed rather than rejecting. See the [task API](../../packages-js/tasks/README.md#exact-task-api).

A command or provider operation should pass its invocation/connection signal into its task options when work must end with that operation. Activation ownership alone does not cancel a task when one consumer connection or invocation ends. Authors must check cancellation before later effects and use fresh validated editor operations after computation. Neither cancellation nor rollback retracts completed effects or stops arbitrary asynchronous JavaScript.

The ordinary context exposes module-only `TaskService`, not the advanced factory contract. It rejects author `createWorker` options at runtime as well as in types. The task service's optional private `isLive()` callback reads the activation phase. The host marks the whole stop plan stopped before aborting signals in sequence. That private state suppresses pending result/error settlement, worker creation/application and stale diagnostics during the gap. Cleanup failures remain on `task.error` without reporting against a stopped or replacement activation. Already-completed outcomes are unchanged.

### Package-worker byte binding

The internal `CommandComponentHost` accepts optional host setup `workerModules(identity): WorkerModuleSource | null`. This is not an author API or descriptor field. The host calls it for each activation and captures its metadata under lifecycle callback guards. `WorkerModuleSource` contains `{ base: URL, files: readonly string[], read(path, signal): Uint8Array | PromiseLike<Uint8Array> }`. The base, files and read callback are captured once, not looked up from later project selection or mutable metadata.

The captured source builds an exact canonical URL-to-path map with per-segment filename encoding. It supports encoded filenames and host-controlled custom resource schemes. A requested URL must exactly name one listed file in that activation's source. Unknown and foreign URLs fail without fallback. Arbitrary remote, filesystem, data and Blob requests are not accepted. An HTTP resource is allowed only when the trusted host's exact package map owns it; scheme checks alone do not establish ownership. This is not network permission enforcement or frontend isolation.

The byte adapter must verify and return retained accepted bytes. The URL map itself does not verify integrity. The browser fixture supplies snapshot-bound reads through `resources.verify`; production authorized native sources are not wired. Missing sources produce failed task outcomes and never fall back to fetch.

Metadata getters, read callbacks and promise-like settlement run under lifecycle mutation guards. Delayed and nested thenables remain guarded, and resolution cycles fail. Liveness and cancellation are checked around asynchronous reads. A stale completion cannot create a worker after its activation stops. The task library owns the fresh Blob module Worker, listener cleanup, termination and URL revocation. See [worker task timing and cleanup](../../packages-js/tasks/README.md#bundled-one-shot-workers).

Explicit `createTaskService()` remains an advanced construction API returning `AdvancedTaskService`. It supports synchronous factory requests and module requests with a trusted loader. It does not automatically inherit this host's snapshot source or private lifetime. The legacy host still uses `PluginContext` with advanced tasks for opt-in examples. The default app uses `FrontendContext` with ordinary `TaskService`.

### Locale snapshots and subscriptions

[`component-locale.ts`](../../packages-js/plugins/host/component-locale.ts) implements the approved `context.locale.snapshot()` and `subscribe(listener)` methods. Snapshots are copied, frozen `{ languageTag, direction }` data for the application UI, not manuscript language. Plugins own translations and fallback messages. The adapter supplies no private generated application messages or locale-changing method.

Subscriptions deliver immediately and when the source language/direction changes. Their idempotent disposers support early release. Activation failure and teardown detach them. Methods reject after activation revocation, and no later source notice reaches the old listener. Source setup is guarded so teardown during immediate delivery cannot leak the returned source subscription.

Nested changes are drained after the current listener returns, rather than recursively invoking it. A notice during snapshot acquisition discards the potentially stale read and obtains current data again. Release during a source read prevents subsequent listener delivery. Equal snapshots are not delivered repeatedly.

Listener failures are isolated without unsubscribing. Promise rejections from asynchronous listeners are observed, but their completion is not awaited. Late failures after release/teardown are ignored. Live failures record a host-owned `locale-listener-failed` code without disabling the component or exposing the raw listener exception. Locale callbacks use the same lifecycle mutation guard as other host notifications.

## Alias-based provider connections

[`component-api-manager.ts`](../../packages-js/plugins/host/api/component-api-manager.ts) implements `context.apis.provide`, `get` and `subscribe` for the internal harness. [`component-api-declarations.ts`](../../packages-js/plugins/host/api/component-api-declarations.ts) captures host identity and API declarations. `provides` and dependency `apis` default to empty arrays. Each accepts at most 32 exact ID/major pairs. Multiple majors of one API are allowed; duplicate pairs are not.

A provider publishes each declared API factory once during synchronous activation. A consumer uses its dependency alias and shared `PluginApi` contract, not a provider's private slot ID. The host resolves that alias to an already-selected slot. Undeclared aliases or contracts fail. Declared optional absence returns `null` and never enables a provider.

For direct access, the first lookup caches a frozen facade per consumer activation, provider activation and API ID/major. Later direct lookups and subscriptions reuse it. Each project lease has its own independent cache and lifetime while retaining the actual consumer/provider activation metadata. The factory must finish synchronously with a plain method-only object. Facade methods may return promises. Returned objects and method-result promises are not recursively revoked or copied like command payloads.

### Connection metadata and ownership

The factory receives a frozen `ComponentApiConnection` with these members:

- `consumer` and `provider`: each endpoint's actual frozen `ActivationIdentity`. An application endpoint keeps `projectOpeningId: null`, even when its peer identifies a project opening.
- `consumerId`: an opaque runtime owner key. The harness uses the consumer activation ID. Do not parse it for package or project identity.
- `signal`: aborts when either endpoint ends.
- `own(dispose)`: connection-owned cleanup with reverse-order release, idempotent early disposal and immediate disposal after revocation.
- `guard(callback)`: preserves arguments and receiver while live, then suppresses future calls after revocation. It does not catch live callback errors or undo work.
- `reportError(error)`: records a provider-mediated failure against the exact live consumer activation. Reports after endpoint teardown cannot affect a replacement activation.

Ending either endpoint marks its cached connections dead. Batch teardown marks every planned endpoint and handle dead before dispatching author abort callbacks. Connection signals and owned cleanup then run before activation-owned cleanup. Old facades never become live after reactivation.

### Subscriptions and failures

API subscriptions deliver immediately and when provider availability changes. Disposing one subscription does not revoke the cached connection used by other lookups or subscriptions. Removing an optional command does not hide a surviving API requested through the same dependency.

Factory failures are attributed to the provider. Connection cleanup failures are also attributed to that provider's original activation. Resolution and listener failures are attributed to the consumer. These errors do not disable unrelated components. Internal status snapshots use host-owned codes rather than raw exception messages.

Listener failures do not unsubscribe. Promise rejections from asynchronous listeners are observed, and their reports cannot contaminate a replacement activation. A factory that subscribes to its own pending connection gets delivery only after construction succeeds. Failed construction cannot repeatedly retry itself in the same notification pass. A later explicit lookup or lifecycle notification can retry.

[`provider-facade.ts`](../../packages-js/plugins/providers/provider-facade.ts) is shared with the existing bundled host. It contains the method-only shape validation and top-level revocation wrapper. The extraction preserves the bundled host's existing facade behavior; it does not give that host alias-based contexts or endpoint metadata. The helper is internal and adds no SDK entry point.

## Validation entry points

- `packages-js/plugins/host/projects/component-project-*.test.ts`: host-issued references, exact routing, scope checks, independent leases, project closure/reopening and batch revocation. See the [project connection guide](project-connections.md).
- [`component-locale.test.ts`](../../packages-js/plugins/host/component-locale.test.ts): frozen snapshots, subscription ownership, failures, nested changes, stale reads and guarded notifications.
- [`component-worker-modules.test.ts`](../../packages-js/plugins/host/workers/component-worker-modules.test.ts): exact canonical URL ownership, encoded/custom-scheme paths, metadata capture, guarded reads and nested thenable settlement.
- [`component-tasks.test.ts`](../../packages-js/plugins/host/workers/component-tasks.test.ts) and [`component-tasks-continuations.test.ts`](../../packages-js/plugins/host/workers/component-tasks-continuations.test.ts): real task-service/queue ownership, cancellation, keys, rollback, stale handles, worker apply and API/command continuations. These run with the Svelte compiler in a Node test environment, using controlled animation frames and test workers; they are not packaged-worker or browser-layout evidence.
- `packages-js/plugins/host/api/component-api-*.test.ts`: API declarations, endpoint metadata, caching, connection ownership, mixed API/command rollback, subscription retries and batch revocation. [`provider-facade.test.ts`](../../packages-js/plugins/providers/provider-facade.test.ts) covers the shared facade helper. Existing bundled-provider tests verify extraction compatibility.
- [`command-component-host.test.ts`](../../packages-js/plugins/host/command-component-host.test.ts) and [`command-component-regressions.test.ts`](../../packages-js/plugins/host/command-component-regressions.test.ts): publication checks, required/optional activation, cascade consent, rollback, stale contexts, independent commands and guarded cleanup/notifications. [`command-component-fixture.ts`](../../packages-js/plugins/host/command-component-fixture.ts) contains shared test setup, not runtime discovery.
- [`command-dispatcher.test.ts`](../../packages-js/plugins/dispatch/command-dispatcher.test.ts): execution, schemas, availability, aliases, cancellation, replacement, reentrant callbacks, diagnostics, timing and copy-admission regressions.
- [`command-payload.test.ts`](../../packages-js/plugins/dispatch/command-payload.test.ts): permitted data, graph snapshots, independent copying, binary relationships and inspection limits.
- [`command-reservations.test.ts`](../../packages-js/plugins/dispatch/command-reservations.test.ts): capacity, retained representations, provisional copies, release and settings capture.

Run `pnpm --filter @writers-ide/plugins test` and `pnpm --filter @writers-ide/plugins check` from the repository root. Verified results belong in the [cumulative changelog](change-log.md). No standalone test establishes packaged-runtime, native authorization or full host integration.
