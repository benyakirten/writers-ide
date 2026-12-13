# Durable choices for bundled plugins: internal storage and integration review

## Status and goal

**Owner-approved N1–N6; implemented internally on this branch.** The owner approved using the existing registry, explicit bundled identities without fabricated artifacts, one-time defaults with preserved choices, and continued production startup/qualification gates. The current application uses the [approved session-only design](enablement-application-review.md). Editor integration and Basic Menu start Enabled on each document reload. The remaining application integration goal is to preserve their choices across application restarts. Native storage, the approved W8 internal protocol submodels and the pure bundled native planner are implemented. None is connected to that application session.

This internal implementation does not enable external packages, native plugin services or installation. It does not authorize a second preferences store or bypass the registry publication gate. The [plugin changelog](change-log.md#durable-bundled-plugin-planning) records planning status and validation.

## Current implementation and the missing connection

The browser owns `BundledApplicationSession`. It creates a fixed catalog, an in-memory choice source and a coordinator. The application route acquires a session lease when the workspace mounts. The editor, document and history remain application-owned.

The Rust registry already stores application choices and offers coherent reads and atomic writes. However, its enablement reads select accepted package artifacts. Its write targets require an exact selected artifact and its component declaration. Bundled static imports have neither accepted artifacts nor verified package-file provenance. They cannot use those APIs unchanged.

The existing `component_enablement_defaults` table holds bundled choices against stable component identities. `bundled_catalog_state` records exact ownership and completed initialization. The private ensure operation creates these identities without artifact acceptance. Installed-package operations remain artifact-targeted. A matching name alone never establishes bundled ownership.

The production Rust entry point has no registry lifecycle owner or enablement IPC. Opening an existing selected database is implemented internally. Production first creation and generation publication remain blocked because no platform/storage configuration is qualified. This is separate from the ordinary SQLite transaction contract.

## Decision 1: approved storage direction

Add explicit internal bundled operations in the existing registry. This keeps plugin choices under one storage owner and reuses its transaction, revision and recovery contracts. Bundled identity registration and validation are implemented under N1–N6. It does not resolve production first-run publication. Reuse the existing choice rows. Keep installed-package APIs strict. Do not fabricate artifacts, fingerprints or accepted installations for bundled code.

The owner also approved persisted bundled ownership and initialization metadata, reuse of the existing choice rows, and separate initialize/read/atomic-write responsibilities. Initialization must reject conflicting ownership and must not repair missing post-initialization choices. The owner approved the exact fields, signatures, no-op revision behavior and schema-2 upgrade policy below, including their bounded internal implementation. The schema change must use ordered migrations and update initialization, bounds, backup, restore and expected-schema validation together.

## Decision 2: identity and default semantics

**Approved direction:** recognize bundled identities explicitly, initialize the existing defaults once and preserve saved choices. The following policy details describe that direction. The native representation, ownership enforcement and initialization mechanisms are implemented as specified below. Frontend/native agreement remains a later integration contract:

- Rust recognizes only the two compiled application-scoped identities. The renderer cannot register arbitrary bundled identities through IPC.
- The frontend and native owner must agree on an explicit application catalog identity before activation or management. Package names and the current `0.1.0` labels alone do not prove that agreement.
- Reserve these identities for bundled implementations in this slice. Reject conflicting installed ownership rather than silently replacing an implementation or transferring permissions.
- On first successful configuration, initialize both missing choices to Enabled in one transaction. Preserve every saved explicit choice on subsequent startup.
- A missing choice after successful initialization is invalid state. The ownership singleton records successful initialization; validation never recreates a missing choice.
- Retain saved choices through application updates when the supported identities and scope remain unchanged. Do not key preferences by the application release number.
- Adding, removing, externally replacing or changing the scope of a bundled component requires a later catalog-transition contract. Unknown catalog state must not be guessed or reset.

This approval is not inherited from artifact selection or scope review. It is a separate approval of the bundled storage-and-identity direction. The persisted-metadata approach and atomic initialization semantics are approved. N1–N6 are approved and implemented internally. The internal W1–W8 protocol is also approved. Production caller wiring and live execution remain gated and unimplemented.

## Detailed native storage contract: approved and implemented

These APIs are private Rust methods on `RegistryHandle`, not Tauri commands. A trusted native caller first obtains an already-ready registry session with explicit limits and positive queue/observer capacities through the [owned opening contract](registry-implementation-review.md#application-lifecycle-owner). It retains the lifecycle owner and awaits shutdown. The SQLite worker executes the operations. Tests use disposable databases; normal application startup obtains no registry and calls none of these methods.

### N1. One fixed catalog and explicit ownership record

Use a compiled native enum `BundledComponent` with exactly `EditorIntegration` and `BasicMenu`. Map these variants to `@writers-ide/word-processing` / `editor` and `@writers-ide/basic-menu` / `toolbar`. Both are application-scoped and have no native requirements. Callers cannot supply arbitrary catalog declarations or override default values.

Use the exact catalog identity `writers-ide.bundled/1`. This identifies the supported structural contract, not an application release, artifact fingerprint or authentication credential. Preserve it across application updates that retain this contract. Frontend/native catalog agreement still needs a later integration contract; this string alone does not prove agreement.

The strict `bundled_catalog_state` table has these fields:

| Field                 | Constraint and meaning                                                                                              |
| --------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `singleton`           | Primary key; only value `1`.                                                                                        |
| `catalog_id`          | Nonempty text. Rust accepts only the supported catalog identity. Unknown values require recovery rather than reset. |
| `editor_component_id` | Required unique foreign key to `components(id)`, with restricted deletion.                                          |
| `menu_component_id`   | Required unique foreign key to `components(id)`, with restricted deletion; must differ from the editor key.         |

One row records both initialization and exact bundled membership. A per-component membership table is unnecessary for this fixed two-component slice. Generalizing the catalog later requires a separately reviewed schema/transition design.

Domain validation must check that both references resolve to the exact compiled package/local-component pairs and that both existing `component_enablement_defaults` rows are present. Reject extra components in either reserved package, installed version history/artifacts/installation state for those packages, and project overrides or scope/permission records for these bundled components. Do not create installed scope acknowledgements or permission records to make bundled components runnable.

Reserve the two package identities even before bundled initialization. Artifact acceptance must reject either reserved package. Audit other mutation paths so they cannot attach installed state, remove bundled membership or mutate its choices through an unrelated setter. Generic installed-package listing/read APIs retain their selected-artifact meaning; bundled state uses its own read.

### N2. Initialization and read operations

Call `handle.ensure_bundled_configuration().await` to obtain `Result<BundledConfigurationResult>`. The result owns `initialized: bool` and a complete `snapshot: BundledChoicesSnapshot`.

With no catalog row and no reserved package records, create both package/component identity pairs, both Enabled choices and the catalog row in one transaction. If either reserved package already exists without the catalog row, reject with `Conflict`; do not adopt those rows or reinterpret their history. If the catalog row exists, validate its complete state and preserve both choices. Missing choices or mismatched membership return `RecoveryRequired`, not automatic repair.

Treat ensure as an ordinary mutation request: every successful call, including validation of an existing configuration, advances the shared enablement revision once. It uses the existing transaction boundary and checked increment. `initialized` reports whether this call created the configuration, not whether its revision advanced. This preserves the registry's accepted-no-op rule; a future startup owner should call ensure before admitting management reviews.

Call `handle.read_bundled_choices().await` to obtain `Result<Option<BundledChoicesSnapshot>>`. A pristine unconfigured bundled catalog returns `None`. Conflicting reserved records or invalid initialized state return an error. Read both choices and their service-bound stamp together in one read transaction. Reads never initialize or advance the revision.

`BundledChoicesSnapshot` owns `namespace: [u8; 16]`, `catalog: BundledCatalogId`, `stamp: EnablementStamp`, `editor_enabled: bool` and `menu_enabled: bool`. `BundledCatalogId` has one supported variant for this slice, mapped to the persisted catalog identity above. It is not a caller-created artifact ID. Fixed fields avoid partial or duplicated snapshot rows.

### N3. Atomic choice updates

Call `handle.apply_bundled_choice_batch(stamp, edits).await` with an owned `EnablementStamp` and `Vec<BundledChoiceEdit>` to obtain `Result<BundledChoiceBatchResult>`. Each edit owns `component: BundledComponent`, `expected: bool` and `enabled: bool`. The result owns the new `stamp` and the submitted `edits`, retaining their original expected values. It is a confirmed save result, not a fresh snapshot or runtime result.

Require one or two edits, with no duplicate component. Reject an empty, duplicate or oversized batch before worker admission where possible, and validate again at the storage boundary. Reject unavailable services through existing lifecycle rules. Within one transaction, check the original stamp association/revision, complete supported bundled configuration and every expected value before changing either choice. A stale stamp or expected value returns `Conflict`. Unconfigured state also conflicts. Invalid persisted state returns `RecoveryRequired`.

Apply all changes or none. Recheck whole-registry bounds and advance the shared enablement revision once, including accepted no-op edits. Shared revision exhaustion returns `LimitExceeded` with no changes. Installed-artifact, resource-setting and other successful ordinary mutations continue to invalidate old bundled stamps through the existing shared revision.

This operation does not compute dependency consent or enable a provider implicitly. A later reviewed management owner must supply the complete authorized batch. It grants no native authority and starts no components.

### N4. Bounds and outcomes

The bundled population is exactly two packages and two components when configured, one catalog-state row, two application-choice rows and at most two edits per batch. These rows and stored catalog text count toward the existing whole-registry row/payload limits. Charge persisted text lengths before decoding or copying them. Validate exact membership rather than allocating arbitrary stored collections. Do not copy the fixture's four-package/eight-component caps as production defaults.

Reuse `EnablementStamp`, `EnablementRevision`, `RegistryError` and existing worker transaction/completion handling. `InvalidInput` covers malformed batches. `Conflict` covers stale reviews or conflicting preexisting identity ownership. `RecoveryRequired` covers unsupported or internally inconsistent persisted bundled state. Preserve transaction versus completion uncertainty at the origin. Admission limits and shutdown behavior remain the existing registry service contracts; no new background owner or unbounded queue is introduced.

### N5. Schema evolution, backup and restore

The unchanged schema-1 SQL is followed by `20261206065512_add_bundled_catalog_state.sql`, which adds schema 2. Fresh creation executes both migrations. The schema migration creates the metadata table but does not configure the bundled catalog or insert feature defaults. Explicit ensure performs that later operation.

Support schema-1 to schema-2 upgrade only through the existing backed-up upgrade path. Validate the recognized source before mutation, preserve the required non-overwriting SQLite-aware backup, apply transactional schema changes, and validate the target before readiness. Ordinary opening must not silently upgrade. A valid unconfigured schema-2 registry is allowed. Unknown versions remain refused without reset. This is a new supported compatibility step, not permission to open arbitrary older databases.

Current-schema backup/restore preserves the ownership row and both choices. Retain the existing namespace, allocation, Secure-mode and recovered-approval rules. Do not broaden restore to older-schema backups in this slice. Old binaries must reject schema 2 rather than discard its metadata. This expands migration/validation coverage but does not enable generation publication or production startup.

### N6. Internal acceptance and exclusions

The owner approved N1–N6 together and authorized their internal implementation. Native regression coverage includes fresh ensure, repeated ensure, reopen, all choice combinations, missing membership/choices, foreign identity references, conflicting installation history, reserved-name artifact rejection and bypass setter attempts. Coverage also includes exact and excessive batch sizes, late edit failure, stale/foreign stamps, no-op revisions, revision exhaustion, bounded validation, rollback, caller abandonment and uncertainty. Migration tests cover schema-1 backup/upgrade, fresh schema-2 equivalence, current-schema restore preservation and old/unknown-version refusal.

Use existing test-owned registry opening and bounded worker infrastructure. Add no production startup, IPC, frontend adapter, native planner change, policy toggle or external loading. N1–N6 approval covers this internal native storage implementation and its tests only. L1–L6 separately record approved production behavior. W1–W8 now approve the internal protocol and bounded submodels; production runtime wiring remains a separate gate. Multi-workspace expansion remains outside this first delivery.

## Production lifecycle proposal for review

**Status: L1–L6 behavior and W1–W8 internal protocol approved; bounded W8 submodels implemented without production integration.** The owner approved one native owner with one managed workspace initially, the existing manager dialog with explicit trusted-document authority, and editor startup independent of plugin storage. The owner also approved native-owned action completion, the failure-state distinctions below, saved recovery-policy integration, and the five-second exceptional-status threshold. This does not approve unspecified acquisition, wire, navigation or shutdown mechanisms. N1–N6 remain implemented internal storage operations. The normal application remains session-only.

### L1. One native owner and one managed workspace initially

**Approved direction:** one native application owner retains the registry session, location lease, management broker and shutdown responsibility. It exposes restricted operations, not the raw write-capable handle. The browser workspace retains its component host and app-owned editor. Opening the manager does not create another registry or host.

Enforce at most one managed workspace natively for this first delivery. Register the actual WebView/document lifetime before it can attach or start components. A frontend label and the browser's singleton lease are not an application-wide admission rule. Reject a second managed attachment explicitly. Do not close an existing document or silently create an independent session to accommodate it.

Another process that cannot obtain the registry location lease must not become a second writer. Explain the ownership conflict without deleting state or falling back to temporary preferences. Whether an additional unmanaged editor window is offered is outside this proposal; do not assume manuscript state can be safely shared or transferred.

Multi-workspace coordination remains future work. It needs explicit contracts for joins during reviews, unavailable peers, cross-window consent and committed-state distribution. The fixture's cap of two is not adopted as a product policy.

### L2. Explicit workspace-document management authority

**Approved direction for trusted bundled code only:** retain the current in-workspace manager dialog. Authorize narrow management requests from the actual native-registered workspace document. Native code checks the calling WebView, allowed entry and current document/attachment identity on every request. A supplied window name, copied review ID or frontend component reference is not authority.

This grants document-level callable authority. It cannot distinguish a genuine manager button from other JavaScript running in that same document. Native planning validates permitted effects, but cannot prove that a human clicked a control or that a consent boolean came from trusted UI. The restricted JavaScript management facade improves responsibility separation; it is not a security boundary against code in the same realm.

This approval does not extend workspace-document management authority to future external plugins. External loading requires a new authority review first. If management must be inaccessible to workspace plugin JavaScript, that review must establish a distinct caller boundary, such as a separate plugin-free management WebView. The current fixture demonstrates that separation; the in-workspace dialog does not provide it.

Current `src-tauri/capabilities/default.json` grants core and opener permissions to the main window. It does not implement plugin-management caller checks. Current CSP is also not plugin isolation. Neither configuration should be described as already providing this proposal's authority boundary.

### L3. Editor-independent startup and exact catalog agreement

**Approved direction:** render the app-owned editor independently of durable plugin startup. Show plugin initialization/status separately. The current route waits for the plugin-session lease before registering the editor tab and rendering `Editor`; preserving editor availability during storage failure requires changing that order. This must not create a second editor or remount the editor after plugin recovery.

For managed features, the future startup sequence is:

1. Obtain native lifecycle/location ownership and a ready registry through the approved selected-opening path. First creation and publication require qualified storage; fixture seeding is not a production path.
2. Ensure the bundled configuration once before accepting management reviews. Preserve the established no-op revision behavior.
3. Acquire both saved choices and the persisted blocked-activation policy coherently. The implemented T1 `read_bundled_management` operation returns both in one transaction under the same stamp; do not combine unrelated observations.
4. Establish exact frontend/native catalog agreement, then register the sole workspace and obtain complete local runtime observations.
5. Register both structural slots and reconcile the saved choices. Do not briefly start a saved-Disabled feature while waiting for native state.

Catalog agreement must cover the two exact package/component pairs, application scope, API/version compatibility, Basic Menu's required provider binding and supported compiled implementation mapping. `writers-ide.bundled/1` is the contract identity, not sufficient evidence by itself. Keep explicit bundled provenance; do not construct artifact-backed snapshots. T2 supplies the shared structural descriptor, and W8 implements its closed typed wire validation. A real startup handshake remains unconnected.

The browser-only development/test route also needs an explicit mode contract before integration. It must never present a memory source as saved native preferences. Do not silently use it as fallback when a packaged app's native startup fails.

### L4. Native-owned review, save and bounded execution

**Approved behavior:** Rust owns semantic planning, retained reviews and authorization to save. The manager submits Enable, Disable or exact-instance Retry requests, not an authoritative edit list. Use the existing planner semantics and parity coverage. The fixture's catalog translation and native planner capture currently require selected artifacts; a bundled adapter must be designed explicitly. Changing only the final save call is insufficient.

Each review binds the native service, exact bundled catalog, durable stamp, actual workspace document/attachment and live generation. Collect and revalidate a complete capture. Do not hold a transaction or execution restriction while the user reads. On confirmation, prepare the exact surviving owner, revalidate the capture and consume the retained review into one native-owned action. Changed state requires renewed review, not automatic confirmation of a replacement plan. Preserve the current stricter bundled manager behavior; do not inherit the fixture's expiry-refresh consent policy without separate approval.

After admission, dialog closure or a lost frontend response does not cancel an owned save. Use the original service handle and bounded retained receipts. An identical duplicate queries the same action; it must not create another write or repeat setup. Changed payloads reject. Receipts are not an exactly-once guarantee after process restart or expiry.

Translate the retained plan into the approved one-or-two-edit bundled batch. Retrying setup writes no choices. A semantic no-op choice request still needs the requested target's exact before/desired value as a nonempty storage-level edit, preserving accepted-no-op revision advancement.

After a confirmed save, deliver only the retained execution plan to the workspace. Local guards may suppress invalid work but may not widen the plan, retry another failed provider or invent extra choice changes. Preserve provider-first startup, dependent-first stopping, setup-failure Retry and local safety stops. A successful message send is not an applied result. Report admission, durable save and runtime application separately.

All permitted live writers must participate in one native admission/invalidation protocol. This includes successful no-op writes that advance the shared revision. Use explicit committed-state notifications and complete reacquisition; the shared revision is not a notification stream. New resource-settings writers cannot be added independently behind the broker.

Native stamps stay in Rust. Durable revisions and native sequence counters cross IPC as canonical decimal strings. Document, attachment, service and review identities remain distinct. W5 and W8 approve the DTOs, receipt retention, size/count budgets, preparation deadlines and liveness capacity. Exact Tauri command names and permissions remain a later wiring checkpoint. Do not copy fixture limits as production defaults.

### L5. Storage failure, reload and recovery without document loss

**Approved behavior:** when initial durable acquisition fails, keep the editor available but withhold managed feature startup and management writes. Display the reason and distinguish unavailable storage, ownership contention, incompatible state and recovery requirements. Do not reset choices, create a second store, silently switch to a temporary session or tell the user to reload as if that preserves writing.

After startup, distinguish a transport interruption from loss of the native service's validity. The approved behavior below applies only to the two trusted bundled features, whose native service groups are null. It is not a native permission-revocation policy for external plugins.

| Condition                                                        | Approved managed-feature behavior                                                                                                                                                                    | Recovery rule                                                                                                                                                                                                                                                         |
| ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Native channel disconnects; service validity is not established  | Keep already-active healthy features under their last confirmed intent. Mark status stale and block management, Retry and further activation starts. Supported local safety stops remain available.  | Reattach to the same surviving document/host, obtain current service and complete state, and retire stale reviews before restoring admission. Do not restart the host or repeat setup.                                                                                |
| Native service is invalidated, including transaction uncertainty | Block management and starts, and request dependent-first cleanup of managed features. Keep the editor alive. Failed or missing cleanup remains unfinished.                                           | No same-service reread. Require an explicitly reviewed fresh-service recovery procedure; do not destroy the editor or release failed cleanup ownership to make replacement possible.                                                                                  |
| Native write completion is unknown, without service invalidation | Do not label the choice saved or rolled back. Suspend further starts and management changes while resolving the outcome. Already-active healthy features may remain; local safety stops still apply. | Inspect the existing receipt if available, then acquire valid current state. Do not replay the write or setup. Resuming activation after an unresolved action requires a fresh explicit review. Completion uncertainty alone must not be reported as store poisoning. |
| Save is confirmed, but runtime acknowledgement is missing        | Report Saved plus runtime Unfinished. Do not turn this into an uncertain database write.                                                                                                             | Query the retained exact action/owner record. An observation may establish current state, but cannot justify rerunning setup to recreate an acknowledgement.                                                                                                          |

These rules are approved direction, not current application behavior. Known service invalidation takes precedence if conditions overlap. A healthy feature means its activation remains valid under current local host prerequisites; loss of a required provider/publication still triggers existing safety handling. Never automatically replay uncertain writes or setup callbacks.

The first delivery has no temporary-session fallback. Any future temporary mode would need explicit approval, separate state, clear unsaved-choice wording and recovery rules that cannot overwrite durable choices.

Distinguish channel reattachment within a surviving document, document reload and native service replacement. A reattachment does not create a new host or reset setup history. A new document cannot inherit old reviews, receipts as replay authority, preparation or Retry allowances. A missed heartbeat or cleanup acknowledgement does not prove the old native lifetime ended. Exact native lifetime evidence and navigation handling must be specified before permitting replacement starts.

The fixture revokes authority and blocks later navigation; its service replacement campaign destroys old WebViews. Neither mechanism can be copied as ordinary editor reload/recovery. Do not automatically destroy or reload the live workspace to recover plugin preferences. Manuscript persistence is not implemented. Any explicit reload/quit action must disclose its document-loss risk rather than claim recovery preserves the manuscript.

### L6. Shutdown ownership and policy scope

**Approved behavior:** native close/quit admission must first close new management work and unconfirmed reviews, retain and finish admitted saves, and request ordered workspace cleanup. Stop consumers before providers. Drain native transport/result obligations and any integrated settings owner, then await registry shutdown and release location ownership. No lock may remain held across frontend callbacks, channels or database awaits.

**Approved shutdown presentation:** routine cleanup should be invisible. After any required document-loss decision is resolved and close is accepted, hide the workspace promptly. Keep its WebView, JavaScript host and native owners alive for cleanup; hiding is not destruction. Destroy the window only after its owned cleanup completes. Keep the process alive as needed to drain native work. This approach is cross-platform, not a macOS-only capability.

Show a small plugin-free status window after five seconds of accepted shutdown cleanup, or immediately on failure. The timer starts when accepted close/quit cleanup begins, not while waiting for an unsaved-document decision. Five seconds is a visibility threshold, not a cleanup deadline. Routine completion needs no progress dialog or confirmation. Keep waiting is the default in exceptional status. Force quit requires a separate explicit warning about unfinished cleanup and possible document loss. There is no automatic force deadline. Failed cleanup remains owned rather than being hidden indefinitely or treated as complete.

The current Svelte teardown initiates asynchronous release but cannot make Tauri wait for it. A production shutdown owner needs a separate awaited protocol and reliable progress while the workspace is hidden. Hidden-WebView scheduling and native status-window behavior require packaged validation; do not assume hide guarantees that browser work keeps running normally. The fixture's plugin-free shutdown window is a useful model, not an already-integrated production UI.

Reopening during cleanup shows status rather than cancelling partially completed cleanup or constructing another workspace. Retain one reopen intent, not an unbounded queue. After successful cleanup, honor it by opening a fresh workspace and owner. Explicit Quit takes precedence over pending reopen intent. W6–W8 define native intent ordering, and the internal lifecycle model implements the staged races. Actual native routing remains unimplemented.

After the last window closes on macOS, finish cleanup and release the registry, plugin host and workspace. Keep only the application process available for a later open request; reopening creates a fresh workspace and owner. On Windows/Linux, exit after cleanup unless an accepted reopen intent requires a fresh workspace. Explicit Quit exits after cleanup on every platform. A close request is not a promise to keep the old manuscript in a hidden editor indefinitely. No tray icon or persistent background service is required. Forced process termination, operating-system shutdown and crashes can still interrupt work.

Plugin cleanup does not save the manuscript. Manuscript persistence is not implemented. Do not hide a window before resolving a required unsaved-document decision, and do not claim that background cleanup makes document loss safe.

For the first durable management delivery, honor the saved Automatic/Manual blocked-activation policy and include its reviewed management control. Route policy writes through the same native admission and review-invalidation owner as choices. Manual changes prerequisite recovery, not independent safety stops; setup exceptions still need explicit Retry. Exact acquisition, write routing and distribution contracts must be reviewed with L4. Do not ignore a persisted Manual value by hardcoding Automatic.

Keep the routine-confirmation checkbox session-only. It may skip display only for fresh routine plans without provider/dependent consent requirements; it cannot bypass native review. Command-resource settings UI and external/native plugin services remain separate work, but any integrated writer must obey L4's admission/invalidation contract.

### Review order and next implementation boundary

The owner approved L1–L6 behavior, including one workspace, native action ownership, the same-document authority limitation, editor-independent startup and failure handling. Shutdown hides first, surfaces status after five seconds or on failure, queues reopening behind cleanup, and follows the platform last-window rules above. T1–T2 coherent acquisition/catalog, the approved W8 bounded protocol submodels and the pure bundled planner are implemented. W1–W8 define internal identity, transport, capacity and lifetime contracts. Production drivers, actual lifetime evidence and runtime integration remain gated.

The separate [W1–W8 management protocol review](enablement-bundled-protocol-review.md) records the approved typed contract and implemented bounded submodels in [`src-tauri/src/plugin_management/`](../../src-tauri/src/plugin_management/). They cover typed IDs/counters and time, native capabilities/attachment/renewal, protected RAII capacity accounting, strict closed wire/catalog validation, single-lane receipts and typed lifecycle effects. Reconciliation rejects consumed reports unless execution delivery exists and the durable result is Saved or Not needed. The preceding W8 slice passed 83 focused model tests locally. The pure bundled planner now shares the unchanged private semantic core with the strict artifact fixture adapter. Its caller supplies coherent native choices/policy, fresh observations and current issued targets. It retains the original stamp and returns typed plan, work and write intent without performing effects. Choice no-ops retain a nonempty write batch; Retry never writes. Policy review has no runtime actions and requires separate reacquisition/recheck after saving. System rechecks cannot write or grant Retry. See the [planner contract and source map](enablement-bundled-protocol-review.md#implemented-first-slice-and-remaining-integration) and [cumulative validation record](change-log.md#durable-bundled-plugin-planning). An internal management owner now supplies request dispatch and an original-session registry driver. Its [renewal bootstrap and protected full-read contract](enablement-bundled-protocol-review.md#renewal-bootstrap-and-protected-full-reads) is approved and implemented. Attachment replies provide the initial renewal challenge. Full status/result reads share one protected 32 KiB reply slot. The protected reserve is 224 KiB within the unchanged 1 MiB total. No production broker, window driver or frontend document-mutation fence is implemented. `lib.rs` only declares the internal module; `run()` is unchanged. Limited local macOS smoke attempts are recorded below; no complete native platform campaign has passed. Production assembly and platform/storage qualification remain gates.

The [approved lifecycle fixture campaign](bundled-lifecycle-fixture-plan.md) implements the original smoke cases, the recovery/hidden-progress extension and the [six-case replacement foundation](bundled-lifecycle-fixture-plan.md#implemented-replacement-foundation-slice). The [approved exact replacement contract](bundled-lifecycle-fixture-plan.md#approved-exact-replacement-contract) defines fixture-only inert bootstrap, staged effects, per-label callbacks and per-lifetime proof. All Show callers now use the shared model's native-only `begin_show` transition from the approved Quit-race contract below. The production protocol is unchanged. See the [native/frontend contract](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/FRONTEND.md) and [commands with prerequisites](../../prototypes/application-integration/README.md#bundled-lifecycle-campaign).

The catalog marks **26 of 47 variants implemented**; 21 remain unimplemented and explicitly not-run. The original 24 variants have passing local macOS evidence across separate invocations. Smoke stays frozen at the original ten IDs. The latest approved sequence reran the six replacement-foundation cases, then ran the five L09 Quit-race cases. All 11 passed sequential exact-selector runs without runtime code changes or retries. Eight verified graceful exit code 0 and scratch removal. `l07-completion-loss`, `l07-destroy-during-create` and `l09-show-uncertain` verified expected-incomplete exit code 2 with retained scratch, not graceful cleanup. Native report assertions and supervisor process-tree cleanup were verified for all 11.

The latest 11 have desktop evidence for their tested pre-L10 source snapshot, not the current L10 implementation. They share one native/frontend source-hash pair, but have distinct rebuilt executable hashes; they are not one binary artifact. The older 13 results, including the coordinated manual switch-away case and expected-incomplete L05 cases, remain historical evidence with varying source hashes. Three earlier failed cases remain retained. This is not a single clean smoke aggregate, full-matrix PASS or common-source 24-variant run. The five-case desktop authorization is consumed and complete. No further execution is approved.

The six replacement-foundation cases have approved exact contracts and completed portable implementation. They are `l06-old-incarnation-replay`, `l07-completion-loss`, `l07-destroy-during-create`, `l08-reopen-frontend`, `l08-reopen-native` and `l09-before-create`. All six are automatic exact-ID cases. Four require graceful exit code 0. The two L07 creation-negative cases require expected-incomplete exit code 2 and scratch retention. **All six passed separately approved local macOS desktop runs.** The four graceful cases verified cleanup and scratch removal. The two L07 cases verified expected-incomplete termination with unfinished ownership and retained scratch, not successful cleanup. Native and JavaScript validators independently check multiple lifetimes. The report root and trace schemas are unchanged.

The [five-case Quit-race slice](bundled-lifecycle-fixture-plan.md#implemented-quit-race-slice) and its [exact contract](bundled-lifecycle-fixture-plan.md#approved-exact-quit-race-contract) are approved and implemented. The shared internal model adds `ReadyToShow` and native-only `begin_show`; native drivers use exact abort effects for never-shown candidates and fresh zero-generation consent after successful Show. The frontend acknowledges the empty document without initialization or starts. Cancellation retains the visible disabled child. All five passed in the latest approved local macOS sequence above. Portable integration checks, including L10, passed; see the [cumulative validation record](change-log.md#durable-bundled-plugin-planning). Production wiring, public SDK and permissions are unchanged.

The fixture uses no registry, real feature host or manuscript data. Qualification remains false, and the full selector cannot PASS. Renderer-crash triggering, actual creation refusal, platform-native Quit/Reopen, complete navigation evidence and minimum-version/architecture coverage remain gates. Planning the remaining 21 cases and further evidence review require an owner decision. Production integration, further execution, broader desktop campaigns, VM execution and new privileges remain separately gated. Manual reruns require coordination.

The [two-case L10 slice](bundled-lifecycle-fixture-plan.md#implemented-last-window-and-fixture-quit-slice) and its [exact contract](bundled-lifecycle-fixture-plan.md#approved-exact-last-window-and-fixture-quit-contract) are approved and implemented. The catalog includes `l10-last-window` and `l10-fixture-quit`. They add five seconds of macOS Idle observation between two native UI acknowledgements, separately attributed fixture Quit and exact one-shot permit finalization through status retirement. The approved assertion is `fixture-native-quit-intent`, not menu activation. The inspected public Tauri menu API has no portable activation method. Actual application-menu/Dock routes remain separate and unimplemented. Full portable integration checks for L10 passed; see the [cumulative validation record](change-log.md#durable-bundled-plugin-planning). The full main native library suite and main Clippy results remain prior evidence and were not rerun. Neither new case is approved for desktop execution or has been run on desktop. The original 24 results remain evidence for their tested pre-L10 snapshots. Smoke selection, production wiring, public APIs, permissions and qualification gates are unchanged.

## Next contract checkpoint: coherent acquisition and catalog agreement

**Status: owner-approved T1–T2; implemented internally on this branch.** These contracts address startup inputs. They add no management IPC, document registration, shutdown or production startup. W1–W8 separately approve message, retention and lifetime contracts; production drivers remain subsequent work. No schema change or migration is needed for T1–T2.

### T1. Read choices and recovery policy together

A trusted native caller uses `handle.read_bundled_management().await` on an already-ready, explicitly owned registry session. This private async operation returns `Result<Option<BundledManagementRead>>`. `BundledManagementRead` owns `choices: BundledChoicesSnapshot` and `blocked_activation_policy: BlockedActivationPolicy`. The stamp inside `choices` covers both values. Do not introduce a second stamp or revision for this read.

The worker must acquire namespace, complete bundled choices, catalog identity, shared revision and policy from one SQLite read transaction using the exact executing service association. Validate persisted settings, bundled domains and existing registry limits before returning data. A pristine unconfigured catalog returns `None`; invalid persisted state remains an error under existing invalidation rules. Reading performs no initialization, write, revision advancement or runtime reconciliation.

Keep the existing three bundled methods and their signatures unchanged. A future native startup owner calls ensure once, then obtains this complete read before preparing starts or reviews. An intervening write between ensure and read is allowed: the read returns the later coherent state. This operation must not materialize installed artifacts/projects merely to fetch policy or inherit the installed fixture's population caps. It returns only the fixed bundled data and one policy value.

Native storage and worker tests interleave choice and policy writes with acquisition and verify that the stamp matches both observed values. They cover foreign/reopened-service rejection, maximum revision values, unconfigured handling, invalid settings/policy failure, accepted-no-op invalidation and read-only behavior. A larger installed population verifies that this read does not inherit artifact projection caps. Reuse existing `BlockedActivationPolicy` and native stamped policy saving; add no setter or IPC in this slice.

### T2. One application-owned structural catalog descriptor

The checked-in build-time descriptor is [`src/lib/plugins/bundled-catalog.json`](../../src/lib/plugins/bundled-catalog.json). The frontend imports it and Rust compiles the same file with `include_str!`. This is not a plugin-supplied manifest or a runtime registration endpoint. It contains no callbacks, native paths, artifact IDs or credentials.

The descriptor covers `writers-ide.bundled/1`, both package/component pairs and their current versions, application scope, default choices, entry keys, supported bundled profile, contribution capabilities, declared API IDs/majors and Basic Menu's required `editor` provider binding/version range. It also records the currently empty styles/native permission requirements. Keep display labels and translations outside structural agreement, so presentation-only edits do not pretend to change implementation provenance.

The frontend retains explicit trusted static imports and a closed mapping from entry keys to their implementations. Rust validates the fixed descriptor against its two supported `BundledComponent` identities and the approved API/dependency contract. This is structural validation, not a new native planning API. Missing, extra, duplicate or incompatible entries reject; no parser fallback or default catalog is allowed. Frontend and native tests compare their actual catalog/entry mapping and fixed native contract to this descriptor. Reordering package/component rows does not change their identities. A matching descriptor describes host agreement, not proof that JavaScript is isolated or that callback bytes came from an accepted package.

The shared descriptor is the structural metadata source rather than two independently assembled catalogs. Native and frontend validation retain fixed semantic invariants, and the callback table remains explicit trusted code. Native validation is cached after a bounded parse with a 16 KiB source limit; this is a build-time descriptor bound, not a management wire budget. The fixture's native source fingerprint includes the descriptor, so compiled input changes affect its attribution. The exact handshake serialization and native document authority remain part of the transport contract; do not treat catalog agreement as caller authentication.

The owner approved T1–T2 and their bounded internal acquisition/catalog implementation and tests. T1–T2 alone do not authorize a new native planning API or production wiring. W1–W8 separately approve semantic request/reply fields, preparation and applied acknowledgements, bounded receipts, replay rejection and the lifecycle model. Actual native document/navigation evidence and integration remain unverified.

## Behavior to preserve and failure decisions to settle

The first durable delivery should preserve the current dependency and editor behavior. Disabling Editor integration keeps Basic Menu's Enabled intent but stops its activation. Re-enabling a healthy provider can restore the menu. Disabling either feature must not destroy the document, selection or undo history. Formatting shortcuts remain Basic Menu-owned.

A confirmed database commit means choices were saved, not that activation succeeded. Show durable and runtime outcomes separately. Setup exceptions require explicit Retry. Conflicts require renewed acquisition and review. An uncertain write must never be replayed automatically or presented as a confirmed rollback.

**Approved failure policy:** if durable state cannot be acquired safely, keep the app-owned editor available but withhold managed feature startup and management writes. Explain the failure. Do not silently reset choices, create another store or switch to session-only edits. This policy changes feature availability during storage failure. The approved first delivery has no temporary-session fallback.

Keep the routine-confirmation checkbox session-only unless separately approved. It is a UI preference, not an enablement choice. The persisted Automatic/Manual blocked-activation policy is separate. The approved first durable management delivery must honor that policy and include its management control. T1 implements coherent acquisition. Production write routing and distribution still need integration review. Session-only fixed Automatic behavior does not complete that requirement. Command-resource settings remain a separate integration item and must not become an independent writer that bypasses review invalidation.

## Delivery sequence and approval checkpoints

1. **Storage and identity direction — approved.** Use the existing registry with explicit bundled identities, one-time defaults and preserved choices. Persisted ownership/initialization metadata, existing choice rows and separate initialize/read/atomic-write responsibilities are also approved. The exact N1–N6 contract is approved and implemented internally.
2. **Bounded internal native model slice — approved and implemented.** N1–N6 specify the operation shapes, catalog representation, schema impact, transaction outcomes and budgets. Native tests use explicitly owned disposable databases. Do not wire normal startup or use fixture seeding as a production path.
3. **Production lifecycle behavior and internal protocol — approved; bounded submodels implemented.** L1–L6 and W1–W8 cover action completion, failure behavior, policy, messages, retention and lifecycle transitions. The pure models and bundled planner do not implement production drivers or establish native platform evidence. The bundled adapter and strict artifact fixture share the existing semantic core rather than a second activation algorithm.
4. **Complete storage qualification and startup prerequisites.** Obtain the evidence required by the existing publication contract before enabling first-run persistence. Windows work remains deferred but required; no platform is currently qualified.
5. **Implement and verify the real application integration after approval.** Read saved choices before activation, retain reviewed management and test restart behavior in packaged applications. Updating the session-only notice is part of this delivery, not planning.

Steps 2 and 3 can advance internally while qualification is incomplete if their specific contracts are approved. They must not be presented as shipped durable preferences. If the priority is immediate cross-platform persistence instead, the owner must explicitly review a different storage architecture and its guarantees before implementation.

## Acceptance plan

These requirements cover both the implemented storage slice and future application integration. Passing native tests does not establish live-management or packaged restart behavior. See the [cumulative validation record](change-log.md#durable-bundled-plugin-planning) for verified results:

- Fresh configuration establishes both defaults atomically. Reopening preserves explicit Disabled choices and performs no default overwrite.
- A saved provider disable preserves dependent intent across restart. The menu remains blocked until its provider becomes available.
- Malformed, missing, mismatched and conflicting catalog state refuses safely. No fabricated artifact or permission record is created.
- Stale service, revision and live-generation reviews reject, including changes away and back. Maximum revision values survive transport without precision loss.
- A late invalid edit rolls back the entire batch. Confirmed commits, conflicts, rollback, transaction uncertainty and completion uncertainty remain distinct.
- Startup does not activate saved-Disabled features. Save or runtime failures preserve the document and honest result reporting.
- Shutdown and replacement do not overlap owners or lose admitted work. Additional windows are either correctly coordinated or explicitly refused under the approved contract.
- Browser tests retain typing, formatting, placement, shortcut and undo assertions. Packaged restart tests establish persistence on qualified configurations.
- Unsupported storage is refused without deleting or replacing user state. Qualification evidence remains separate from unit, browser and process-restart tests.

## Source and contract entry points

- [`plugin_management/mod.rs`](../../src-tauri/src/plugin_management/mod.rs): internal protocol submodel entry point. The [implementation summary and focused test command](enablement-bundled-protocol-review.md#implemented-first-slice-and-remaining-integration) describe source ownership and remaining integration.

- [`planner/mod.rs`](../../src-tauri/src/plugin_management/planner/mod.rs), [`bundled.rs`](../../src-tauri/src/plugin_management/planner/bundled.rs), [`semantic.rs`](../../src-tauri/src/plugin_management/planner/semantic.rs), [`tests.rs`](../../src-tauri/src/plugin_management/planner/tests.rs) and [`parity_tests.rs`](../../src-tauri/src/plugin_management/planner/parity_tests.rs): typed native adapter, private shared semantics, capture and write-intent regressions, and opt-in independent TypeScript parity. The [focused commands](../../CONTRIBUTING.md#bundled-native-planner-checks) include both adapters and the Node reference runner.

- [`bundled-catalog.json`](../../src/lib/plugins/bundled-catalog.json), [`bundled-catalog.ts`](../../src/lib/plugins/bundled-catalog.ts), [`bundled-catalog.svelte.test.ts`](../../src/lib/plugins/bundled-catalog.svelte.test.ts) and [`bundled_catalog.rs`](../../src-tauri/src/plugin_registry/bundled_catalog.rs): shared structural descriptor, closed callback mapping and agreement/rejection tests. [`build.rs`](../../prototypes/application-integration/src-tauri/build.rs) includes the descriptor and exact extracted `planner/semantic.rs` source in native fixture source attribution.

- [`src/routes/+page.svelte`](../../src/routes/+page.svelte), [`bundled-management.ts`](../../src/lib/plugins/bundled-management.ts), [`tauri.conf.json`](../../src-tauri/tauri.conf.json) and [`capabilities/default.json`](../../src-tauri/capabilities/default.json): current startup ordering, same-document management and native configuration.
- [`enablement_broker_operations.rs`](../../prototypes/application-integration/src-tauri/src/enablement_broker_operations.rs), [`enablement_catalog.rs`](../../prototypes/application-integration/src-tauri/src/enablement_catalog.rs), [`enablement_commands.rs`](../../prototypes/application-integration/src-tauri/src/enablement_commands.rs) and [`enablement_router.rs`](../../prototypes/application-integration/src-tauri/src/enablement_router.rs): fixture review/admission, installed-artifact assumptions, caller checks and service routing. These are reference implementations, not the proposed production boundary.

- [`bundled_model.rs`](../../src-tauri/src/plugin_registry/bundled_model.rs), [`store/bundled.rs`](../../src-tauri/src/plugin_registry/store/bundled.rs) and [`store/bundled_tests.rs`](../../src-tauri/src/plugin_registry/store/bundled_tests.rs): fixed native catalog, operations and storage regressions.
- [`worker/mod.rs`](../../src-tauri/src/plugin_registry/worker/mod.rs) and [`worker/bundled_tests.rs`](../../src-tauri/src/plugin_registry/worker/bundled_tests.rs): async admission, draining and uncertainty regressions.
- [`20261206065512_add_bundled_catalog_state.sql`](../../src-tauri/src/plugin_registry/migrations/20261206065512_add_bundled_catalog_state.sql), [`migrations/schema2_tests.rs`](../../src-tauri/src/plugin_registry/migrations/schema2_tests.rs) and [`recovery/bundled_backup_tests.rs`](../../src-tauri/src/plugin_registry/recovery/bundled_backup_tests.rs): schema evolution, validation and backup regressions.

- [`bundled-application-session.ts`](../../src/lib/plugins/bundled-application-session.ts), [`bundled-session-source.ts`](../../src/lib/plugins/bundled-session-source.ts) and [`bundled-catalog.ts`](../../src/lib/plugins/bundled-catalog.ts): current frontend ownership, memory choices and catalog.
- [`enablement_model.rs`](../../src-tauri/src/plugin_registry/enablement_model.rs), [`store/enablement.rs`](../../src-tauri/src/plugin_registry/store/enablement.rs) and [`store/decisions.rs`](../../src-tauri/src/plugin_registry/store/decisions.rs): current artifact-targeted native operations.
- [`20261205122619_create_registry.sql`](../../src-tauri/src/plugin_registry/migrations/20261205122619_create_registry.sql): stable identities, artifact declarations and choice tables.
- [`src-tauri/src/lib.rs`](../../src-tauri/src/lib.rs): current native startup; no registry owner is connected.
- [Native consistency contract](enablement-persistence-review.md): coherent reads, selected-artifact batches, revisions and uncertainty.
- [Native fixture review](enablement-native-review.md): tested broker, capture and live-coordination boundaries; not production caller approval.
- [Publication qualification](registry-publication-investigation.md#approved-platform-and-storage-contract): first-run publication requirements that this implementation leaves unchanged.
