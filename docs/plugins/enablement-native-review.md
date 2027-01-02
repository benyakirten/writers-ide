# Native enablement bridge: distributed fixture review

## Status and scope

**Owner-approved B1–B9; bounded fixture implemented.** The owner approved the decisions and bounded fixture implementation with “Yes.” P1–P7, S1–S6 and L1–L7 remain approved. The decisions below concern the native bridge, not a change to those policies. Earlier schema-1 native, Node and packaged campaigns passed locally on macOS. One intermittent normal-campaign timeout remains unresolved. These results do not establish production readiness. The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed. These results do not establish packaged coverage for SQLite schema 2 or 3. See [implementation status and caller setup](#implementation-status-and-caller-setup).

The approved scope is a new enablement campaign in the **existing isolated application-integration fixture**. It uses a plugin-free manager, two actual workspace WebViews, real registry storage and the real component host. It does not change normal application startup, publish packages, load external code or grant plugin-native authority.

The shared registry and current fixture inputs use SQLite schema 3. The [unknown-opening case](application-integration-plan.md#fixture-schema-opening-scenarios) requires refusal of schema 4. The [private bundled storage APIs](enablement-bundled-durable-review.md) are separate from this artifact-targeted broker and have no production callers.

Existing settings, upgrade, replacement and shutdown campaigns remain supported. Their recorded results do not validate the new campaign. The default app, immutable manifest fixture and in-process 3A fixture remain separate.

## Integration boundaries

The registry already supplies coherent enablement reads, opaque service-bound stamps, atomic selected-artifact choice batches and retry-policy storage. The 3A owner supplies long-lived hosts, setup/publication observations, Retry history and safety stops. Neither is an existing distributed adapter.

The existing resource-settings campaigns serve an inert verified resource and register fixed workspace components directly. The separate enablement campaigns use selected fixture artifacts, complete manifests and a trusted static runtime mapping. Their results are not interchangeable.

The fixture already checks the actual calling WebView, fixed entry, native role and document-lifetime session. Settings attachments, exact delivery acknowledgements and native-owned save receipts are useful precedents. They are not complete enablement membership, consent or execution records.

The [approved management policy](context.md#native-request-identity-and-token-enforcement) requires Rust to compute and retain review plans. The current manager build audit also excludes lifecycle/plugin-host dependencies. B1 preserves both boundaries.

## Approved decisions

### B1. Native planning and coordination; manager displays retained plans

**Recommendation:** add a private native enablement broker and a bounded pure Rust planning module. Rust computes the request's choices, required-provider edits, cascade impact, blockers and ordered instance targets. Retain the existing TypeScript planner as the independent reference for parity tests, not an IPC authority.

The native planner must preserve the approved P/L semantics: raw inheritance, unopened registrations, exact instance Retry allowances, no automatic setup-exception retry, active-provider publication loss, provider-first starts, dependent-first stops and no widening into unrelated instances. Reuse the existing Rust static resolver; do not duplicate SemVer resolution in the new planner.

The manager submits a semantic request and receives an opaque native review ID with the full bounded display plan. Confirmation submits that ID and the required consent, never an authoritative edit list or a caller-selected instance population. The broker binds the review to the actual manager document, service, catalog and complete capture.

The manager remains plugin-free. Do not relax its graph audit to import the TypeScript planner or execution owner. Workspace runtime modules remain unavailable to manager/probe/recovery entries. The native planner introduces duplicated planning implementation, so shared input cases and normalized-result parity are required, including failure and boundary cases.

Native planning also permits event-driven prerequisite reconciliation while the manager UI is absent. It does not authorize user-choice changes or explicit Retry without management action. The manager's disappearance retires unconfirmed reviews, not admitted work or workspace-local safety enforcement.

This preserves the existing Rust-owned management direction. Moving planning into the manager would avoid a port, but would change that approved boundary and the build audit. It is not recommended for this slice.

### B2. Exact selected fixture artifacts and trusted static implementations

**Recommendation:** prepare a closed, developer-owned input registry containing at most four packages, eight components and four registrations, with actual accepted/selected records matching fixed verified package files. Preparation is fixture seeding, not production acceptance or a publication-qualification bypass.

On service creation:

1. Read the complete durable enablement slice.
2. Acquire retained package bytes against the fixture's trusted integrity records.
3. Match canonical package identity, exact artifact ID, full version and file-set fingerprint against the selected database facts.
4. Invoke the real manifest parser and resolver for precisely that selected set and explicit supported profiles.
5. Check declaration/component/scope/effective-native-requirement consistency against registry rows.
6. Bind each workspace's compiled trusted entry table to that exact catalog identity, component and entry path.

Missing or mismatched implementations remain blocked. Never substitute a callback merely because package/component/path strings match another release. Native requirements, declared styles and static/profile exclusions remain blocked; native context groups stay null.

The fixture seed, catalog projection and Rust planner preserve `project.content.read` with resource `project`. Manifest version 1 allows up to four distinct pairs in each package or component list. The parser combines both lists, removes overlap and sorts the result. It rejects any application component with a direct or inherited project requirement. A mixed-scope package must declare content reads on project components only.

The private catalog keeps `schemaVersion: 1`. The parity suite compares Rust and TypeScript previews for file-only, content-only, mixed and four-pair declarations. It also checks rejection of duplicates, excess entries, wrong resources, unknown operations and application-scoped content. A stored approval cannot supply a missing native service. The planner blocks the whole component rather than dropping a requirement.

Verified manifest bytes do not prove that the compiled callback was loaded from those bytes. The campaign uses explicit trusted static imports and must report that limitation. There is no external loader or verified production executable-delivery claim.

Keep selected artifacts, registration population and descriptor graph fixed for this broker lifetime. Artifact or registration replacement ends the session through controlled teardown; it does not hot-rebind descriptors. Choices, policy, resource limits, supported fixture prerequisite transitions and opening membership can change through the broker.

The native-to-planner mapping is explicit. Canonical package IDs and component local IDs identify catalog declarations; numeric database IDs remain native edit targets. Application `None` means Unconfigured, project override `None` means Inherit, and every expanded project pair remains present. Preserve these raw values in `EnablementEdit.expected`. Map retry policy directly. The returned scope blocker supplies the scope-review gate; an acknowledgement is not permission to ignore it or advance a baseline. Use existing native permission-coverage rules, including inactive recovered approvals and denial precedence, for the permission gate. Native-service unavailability remains an additional unconditional fixture blocker. Keep broker-owned opaque project identity mappings; do not assume `PublicProjectId` already has a wire codec.

Closed seeds must deliberately establish reviewed baselines for runnable components and retain separate unreviewed cases. Startup does not silently acknowledge initial scope review.

Retain the existing fixture integrity limits: sixteen files, 4,096 bytes per file and 65,536 total bytes per package. This deliberately admits smaller fixtures than the manifest parser's maximum input. Exceeding those limits rejects startup; do not enlarge them implicitly.

### B3. Route all live fixture writes through one native admission owner

**Recommendation:** enforce exclusive writer routing in the enablement campaign rather than add a general registry commit observer now. The broker privately owns the write-capable registry handle. Other live fixture owners receive restricted read/operation facades, not independent setter clones.

Route choice, policy and resource-settings writes through the same native write reservation. Introduce an internal settings-owner construction seam for a broker-controlled write executor. In enablement mode, the settings owner still owns reads, resource snapshot distribution, conflict readback and service-validity watching, but its actual resource setter requires an opaque broker-issued write permit. The fixture exposes only the broker-routed operation facade; no independently usable enablement-mode settings setter escapes it. Existing campaign construction retains its current default executor. This is a change to the internal settings execution contract, not a wrapper around the Tauri command alone. Include existing command handlers, native campaign drivers and delayed, already-admitted resource saves. An accepted resource no-op still invalidates the shared enablement revision even if its resource-specific revision does not change.

Before admitting an external write, retire affected unconfirmed reviews. After its confirmed result, reacquire durable state and schedule one coalesced reconciliation. A failed or conflicting attempt does not pretend a commit occurred. Unknown outcomes suspend starts and follow B7.

A resource wire receipt, broker write permit and SQLite-worker admission are distinct. Reserve the permit atomically with a new resource receipt in enablement mode. A duplicate uses that existing permit; delayed execution must not obtain fresh authorization after manager closure or shutdown. Finish all earlier admitted writes before constructing or confirming a review that depends on their final state. Do not hold a mutex across a SQLite await, WebView call, channel send or foreign destructor. Use one bounded native state-transition owner and tagged completion messages.

This exclusive-routing invariant is specific to the new campaign. Existing campaigns retain their established operation capacities and semantics. Tests must cover every enablement-mode writer path, including settings no-ops and native drivers. Raw source SQL remains closed preparation only. Intentional denied old-service probes remain negative tests, not supported bypass writers.

A shared revision alone does not distribute changes. Resource-settings notifications omit successful same-resource-revision no-ops and cannot serve as enablement invalidation. If independent live writers must be supported later, approve a general committed-revision observation contract first.

### B4. Separate native membership from transport health

**Recommendation:** Rust owns membership before a workspace may start managed components. Enforce at most two workspace members, not merely two hardcoded campaign windows. Keep distinct service, document, attachment, opening and activation identities.

Register an actual workspace document as initializing before its first attachment. Missing or expired transport leaves that member visible as unavailable. It does not prove its activations stopped. Only native-confirmed lifetime termination removes membership. Navigation/session revocation alone must not be reported as successful runtime cleanup; close or otherwise confirm the old lifetime ended.

For project openings, Rust validates the supplied persistent registration against the current fixed source. The workspace creates and retains the genuine host-issued reference. It reports that reference's opaque opening ID under its own document/attachment. Rust records a bounded association; no serialized record can recreate a host reference. All later local operations must resolve the exact retained reference.

Opening admission is broker-controlled. Reopening creates a fresh opening identity and never receives old results or Retry allowances. Selected-project changes affect visibility, not targets. Members include nonselected openings in complete capture.

A live execution owner may explicitly reattach while its document survives. Preserve its host, slots, activation identities, failure history and safety obligations. Require a new attachment, complete current observations and healthy recorder before permitting starts. Reattachment is not reconstruction or automatic Retry.

On lease expiry, the trusted local adapter closes supported start and command-admission gates synchronously when it next runs. It may still perform safety stops and teardown. A frozen WebView remains stale; no lease interrupts arbitrary JavaScript or retracts delivered effects. This is cooperative trusted application coordination, not plugin isolation or native credential revocation.

### B5. Complete acquisition and short confirmation preparation

**Recommendation:** one broker capture includes the durable slice/stamp, exact catalog identity, all native members/openings and each owner's complete current runtime/history/publication observation. Reject incomplete, stale, unhealthy or excessive capture. Never turn a subset into `complete: true` or infer Inherit from missing data.

Each owner advances its generation synchronously for planning-relevant transitions, including changes away and back. Preserve 3A's blockage/manual-Retry history and activation-bound safety-stop latches before coalescing delivery. Status marked `planningCurrent: false` cannot prepare or authorize starts.

Native database identities, native revisions and native generation/sequence counters cross IPC as canonical strings or native-issued opaque identities. Never convert signed-64-bit values to JavaScript numbers. Native stamps remain Rust objects. Frontend attachment/plan IDs reference bounded native records; they do not reconstruct stamps.

Add one narrow native-only stamp-provenance comparison between two captured `EnablementStamp` values, covering association pointer identity and revision. Keep construction and association private. This lets the broker compare a retained read with a fresh read, including for no-write Retry. Revision-string comparison alone is insufficient. Retain the exact registry handle and check its existing synchronous service-validity latch as well as watching invalidation.

Acquire observations with capture-and-validate, not a claim that asynchronous immutable reads are atomic together. Exclude live writes during final acquisition, validate durable/membership/owner generations, and issue the review only if the complete tuple remains consistent. Acquisition and preparation are bounded; changed capture fails rather than retrying forever.

Do not hold a distributed fence while the user reads. On confirmation:

1. Authorize the actual bound manager and retained review.
2. Reserve the single explicit-action lane; leave liveness and safety capacity available.
3. Ask every exact member to prepare within the common preparation deadline.
4. Each owner finishes its entered synchronous operation, validates exact targets and generation, and closes local new-start/opening admission before sending its preparation ACK.
5. Re-read durable state and validate the native stamp, catalog, membership and all preparation records.
6. Reject changes, missing peers or expired preparation. Present a new review for the original target rather than silently accepting equivalent-looking final values.

A prepare record is action/attachment/generation-bound and expires locally. It cannot be revived by a delayed apply message. Safety stops and genuine closes remain possible and invalidate local preparation. New windows/openings cannot join during the action.

### B6. Explicit broker admission cutoff; no distributed atomicity claim

**Recommendation:** define **native broker action admission** as the cutoff. Under serialized native state, validate the known service/membership/preparation records, reserve completion and payload capacity, consume the review, and accept ownership of exactly one action. Refusal before that point is known-not-admitted.

Broker admission is not SQLite-worker admission or a commit promise. The owned task must then reach ordinary native execution/validation or a recorded known refusal. A worker-queue refusal commits nothing. The registry still checks the original stamp and before-values at actual transaction execution.

Once broker-admitted, manager closure, invoke cancellation, participant departure or normal shutdown cannot cancel the owned write. Preserve the original service handle across awaits. Do not obtain whichever service is current when completion arrives. Finish the native operation even if no frontend remains to receive its result.

Distributed preparation cannot freeze OS closure, arbitrary JavaScript or asynchronous notifications. A local safety/close event may happen before broker admission but reach Rust afterward. The guarantee is the broker's serialized decision over received preparation/invalidation records, not a physically simultaneous snapshot of every process.

Keep the prepared graph fixed and prohibit new starts/openings. Unavoidable local changes can shrink the reviewed execution or invalidate it, not widen it. If invalidation is processed before admission, refuse and require new review. If discovered afterward, retain any confirmed save, mark affected runtime work departed/unfinished and suppress its remaining captured starts. Never manufacture rollback or execute against an invalidated fence. The manager must display this saved-but-not-fully-applied outcome.

After a confirmed write, send an exact bounded execution envelope only to surviving prepared owners. Reuse the 3A owner/host behavior and parity-tested planner semantics, not the concrete fake-source coordinator wholesale. Rust owns all selection and replanning. Workspace-local execution guards only restrict the retained native envelope: exact identities, confirmed source generation, Retry allowance, setup latch, active required providers, current publication, fence validity and at-most-once attempts. These guards may suppress work, never add starts, provider retries, choice edits or cascade authority. Expected provider-first callback progress is handled locally within that envelope; external changes return observations to Rust for a separate planning decision. Do not call the TypeScript planner as an execution authority in the workspace. Preserve the original reviewed start/consent envelope while checking current gates. Stop dependent-first and start provider-first per host. Expected owned progress is not external invalidation. External changes abandon remaining captured starts; ordinary Automatic recheck is a separate action with no inherited Retry bypass.

A choice request whose semantic plan has zero choice deltas still uses a nonempty native batch: include its requested target's exact raw before/desired value as a storage-level no-op edit. It advances the shared revision under S2. Compare semantic planner parity separately from this storage translation. Never submit an empty batch. Retry performs no choice write but still needs complete capture, preparation, admission and a retained operation result. Policy changes use the stamped native policy setter, then a distinct fresh permitted prerequisite recheck. Manual affects return after blockage, not safety-stop enforcement. Native planning supports those rechecks without an open manager.

Safety stops remain workspace-local and may run while native execution/delivery is pending. Use last confirmed intent and current authoritative local prerequisite transitions; do not apply a pending choice or policy early. A successful send is not confirmation that a participant applied anything.

### B7. Native-owned receipts and separate applied acknowledgements

**Recommendation:** retain three independent dimensions:

| Dimension                  | States                                                                                                               |
| -------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| Admission                  | Not admitted, native-owned admitted action                                                                           |
| Durable operation          | Not needed, confirmed saved, conflict, known failed/refused, transaction outcome unknown, completion outcome unknown |
| Runtime per exact instance | Unchanged, started, stopped, blocked, own setup failed, departed, unfinished                                         |

Use one native-issued review ID and a session-qualified consecutive action sequence for confirmation. Reserve the request identity and immutable payload together. Repeating the same ID/payload waits for or returns the same retained action, never a new save or repeated setup. A different payload for that ID rejects. Revalidate the actual manager caller on every query or duplicate. Pending actions are never evicted.

Unconfirmed reviews expire. Refresh automatically for the original target when the manager regains attention or encounters expiry. Disable confirmation while rebuilding. An expiry-triggered Confirm may continue only after Rust establishes the same original target and complete effects with fresh provenance and preparation. Other stale revisions or changed effects require renewed review. Rebuilding is not consent.

Manager disappearance does not cancel admitted completion. A new manager lifetime cannot confirm an old unconfirmed review or reuse another session's action sequence. It may acquire read-only current operation summaries through a new actual-manager handshake; these do not grant permission to replay an old action.

An applied ACK must match the service, native document lifetime, attachment, action, delivery sequence, target saved revision and exact instance set. It reports processing and terminal observations, not that all Enabled instances are active. The native saved/conflict/failed configuration result becomes deliverable and queryable as soon as its transaction outcome is known. Do not hold configuration completion until runtime ACKs or the reporting deadline. Runtime status remains a separate pending dimension.

A status-delivery ACK only releases transport retention. A preparation ACK establishes a local fence. Keep these three ACK kinds distinct from resource-settings ACKs.

Allow one execution delivery and one latest ordinary status per member. Coalesce ordinary status, never consent, explicit Retry or an unresolved action. Duplicate execution delivery must be answered from the owner's bounded current-action completion record or current observation; it cannot rerun setup to reconstruct a response. After that execution record expires, report unfinished and reacquire rather than replay.

At application deadline, record saved plus unfinished/stale for missing members. Do not claim rollback, cleanup or setup failure. A detached/frozen owner remains a member until its actual lifetime ends. Its old ACK cannot discharge a replacement owner's obligation.

For transaction uncertainty, the registry is invalidated: no same-service reread or starts; controlled recovery is required. Lost native completion is a different category and does not alone prove store poisoning. A lost manager response queries the retained receipt. After receipt expiry, current state can be read but cannot prove whether the earlier operation committed. Do not create exactly-once guarantees across process restart or retention expiry.

### B8. Independent wire, retention and liveness budgets

**Recommendation:** use a new versioned enablement protocol. Do not enlarge the settings endpoint's 4 KiB parser or treat the native 2 MiB logical field cap as an encoded IPC cap.

| Resource                                                          | Proposed fixture cap                                          |
| ----------------------------------------------------------------- | ------------------------------------------------------------- |
| Manager / workspace members / openings per member                 | 1 / 2 / 2                                                     |
| Packages / components / registrations / potential instances       | 4 / 8 / 4 / 32 total, 16 per member                           |
| Choice edits                                                      | 40                                                            |
| Outstanding complete review / explicit action / coalesced recheck | 1 each                                                        |
| Review lifetime                                                   | 60 seconds                                                    |
| Complete acquisition / confirmation preparation                   | 5 seconds each, no unbounded internal retry                   |
| Per-action runtime reporting deadline                             | 10 seconds; expiration means unfinished, not cancellation     |
| Active enablement attachments                                     | 1 per workspace document                                      |
| Retained attachments, including draining ones                     | 8                                                             |
| Completed action receipts                                         | 32, up to 10 minutes; oldest completed may expire earlier     |
| Control request                                                   | 4 KiB encoded UTF-8 including envelope                        |
| Catalog / durable wire projection / owner observation             | 2 MiB / 4 MiB / 1 MiB per owner                               |
| Complete encoded capture / display review / operation result      | 8 MiB / 1 MiB / 256 KiB                                       |
| Retained encoded payload, including reserved capacity             | 32 MiB across broker/captures/reviews/receipts/outbound state |
| Renewal cadence / response deadline / liveness lease              | 10 / 5 / 30 seconds                                           |

Existing registry population/payload, catalog field, native integrity and workspace history bounds remain in force. New encoded caps can reject otherwise valid count/field inputs, especially heavily escaped strings. This is an additional explicit fixture restriction. Never truncate records or omit a member to fit.

Check raw encoded length before DTO/JSON graph decoding on each receiving side. Initial IPC string allocation and platform buffering happen outside that check; do not claim the parser prevents all transport allocation. Bound nesting, collection counts and individual fields during decoding, before collecting them. Reject duplicate/unknown fields and malformed revisions. Outbound serialization must stop at its cap, including the envelope, rather than allocate an unlimited string and inspect it afterward.

Charge aggregate reservations before starting acquisition or admitting a receipt. Retained copies count separately unless they share the exact immutable allocation. The 32 MiB encoded accounting is not a total heap/RSS promise. Avoid retaining raw exceptions or unbounded diagnostic strings. Native internal causes stay outside manager-facing errors.

Keep renewal, preparation responses, completion queries, closure and safety traffic outside the occupied ordinary action slot. Bound those entrypoints independently; a full result budget must not prevent stop or release. Reuse existing bounded invoke/admission patterns, with at most sixteen concurrent lightweight control waiters. Oversized preflight inputs, plans and execution envelopes fail before effects. Runtime reporting is produced after callbacks and can fail after effects. If runtime reporting itself cannot fit, retain a small unfinished result rather than guessing applied state.

### B9. Lifecycle ownership, campaign proof and production gates

**Recommendation:** give the broker an awaited lifetime under the existing fixture's real application owner, not under its shutdown-status controller. Close new reviews/actions/openings first, retire unconfirmed preparations, suppress starts, and keep safety/teardown available.

Drain broker-admitted native writes before closing the settings/registry services they need. Finish runtime-report waiting at its bounded deadline with departed/unfinished outcomes; successful database shutdown must not depend on a frozen WebView acknowledging cleanup. Drain native completion/transport tasks, then the registry worker, then release location ownership. Native-owned cleanup failure remains visibly incomplete.

Service replacement requires controlled retirement and draining. New service/document/attachment/catalog identities never inherit old stamps, Retry allowances or execution deliveries. A transport-only reattachment of the same healthy surviving document preserves its local history under B4. Do not silently recreate hosts to recover an ACK.

Reuse the plugin-free shutdown window and separate explicit Force quit warning. No automatic force timer, rollback claim or silent abandonment of admitted writes is added. Forced termination records incomplete evidence under existing policy.

Add the exclusive native/runner selector `--enablement=normal|faults` with matching seed and report `campaign: 'enablement'` and `scenario: 'normal' | 'faults'`. Reject combinations with existing shutdown, upgrade or replacement modes before seeding/opening. Each scenario uses a separate owned disposable invocation. Native dispatch and runner validation must require this discriminator, run identity and the scenario's exact required evidence; an existing settings report cannot count as PASS. Cap the encoded campaign report at 1 MiB independently of operation results. The normal scenario requires provenance, review/save, per-owner application, reopen persistence, Retry, policy and preservation stages. The faults scenario requires each injected refusal/uncertainty to match its expected typed outcome and cleanup evidence; an expected failed operation is not a successful operation. The argument-free runner uses eight default campaigns: two resource-policy, four shutdown and current/unknown schema-opening cases. It must prove actual manager/two-workspace/probe separation, real selected-artifact catalog provenance, saved choices across controlled reopen, default/override behavior, optional-provider return, exact Retry, content/undo/placement preservation and unchanged healthy activations.

Fault cases must include frozen/unattached members, preparation expiry, source/live ABA, resource no-op invalidation, manager destruction after admission, participant close on each side of the broker cutoff, late ACKs, duplicate confirmations/deliveries, lost terminal setup history, uncertain transactions, expired receipts, full budgets, and shutdown/replacement. Denial probes must reject workspace/probe attempts to review, confirm or write settings. Manager source/emitted graphs must still exclude runtime and executable entries.

Require native unit/parity tests, portable transport/build checks and production-built multi-WebView campaigns before calling this fixture integrated. Local macOS results alone do not establish Windows/Linux behavior or storage durability. Publication qualification, production enablement, native credentials and external loading remain separate gates.

## Operation and participant state model

These approved rules complete B3–B9. They are implementation requirements, not claims that every path already satisfies them.

### Owned operation lifecycle

| State           | Native obligation and permitted transition                                                                                                                                                                     |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Capturing       | Reserve bounded capture work independently of the invoke future; acquire once and validate. Success produces a review; failure/manager loss/shutdown releases capacity.                                        |
| Review          | No participant fence. Retain one bounded native plan; expiry disables confirmation. Replacement review retires the old ID.                                                                                     |
| Preparing       | Native-owned pre-admission task owns the lane, byte reservations and all remote release obligations. Refusal/cancellation cannot leak them.                                                                    |
| Admitted        | Broker has consumed review and retained an operation/permit. Execute native validation/write or record a known refusal. Caller loss cannot cancel it.                                                          |
| Durable-known   | Release the configuration outcome immediately. Conflict/refusal/rollback sends idempotent release; confirmed save may dispatch the retained execution envelope.                                                |
| Runtime-pending | Wait independently for exact reports, departures or deadline. No other start pass overlaps it.                                                                                                                 |
| Terminal        | Freeze the historical receipt. Release the lane and detailed execution waiting; later observations update current status, not that receipt. Unsettled local owners remain unavailable for another preparation. |

Capturing/preparing tasks are native-owned and bounded too. Manager lifetime loss before admission cancels them, sends idempotent releases and suppresses late prepare ACKs. Shutdown wins against later admission under the same serialized state owner. Drain their completion/release tasks without requiring a frozen peer to answer. Cleanup completion means native-owned reservations/tasks released; missing peer cleanup remains stale, not falsely acknowledged.

Reserve a small terminal record and durable-outcome storage before admission, in addition to the maximum accepted payload reservation. It must survive serialization/transport/report failure after effects. The fallback records the known durable outcome and unfinished runtime application with bounded reason codes. Never convert a confirmed save to a pre-effect refusal because a later result is too large. Receipts become completed and evictable only when the durable outcome is known (or explicitly unknown) and runtime reporting is terminal, including deadline expiry. Expiry never evicts pending native writes.

### Participant fence lifecycle

An attached healthy owner is Idle. `Prepare` transitions it to Prepared after checking its expected generation, exact targets and action identity. It closes controlled start/open admission synchronously before ACK. The owner starts one monotonic **five-second fence deadline on receipt of Prepare**. The broker independently starts its five-second common preparation deadline when sending preparation. No clock synchronization is assumed; broker acceptance must satisfy its own deadline and the owner must still satisfy its local fence.

Apply is valid only for the exact still-Prepared identity. It transitions to Executing and **does not extend the local fence deadline**. Check the deadline and all local gates before each next lifecycle operation and after every callback. This deliberately favors safe refusal: a write that commits after the fence expires produces saved-but-unfinished, not a revived fence or replay. A synchronous callback cannot be forcibly interrupted; after it returns, expiration suppresses subsequent starts.

Refusal, conflict, rollback or explicit release transitions Prepared to Needs-refresh. Local expiry, source invalidation, close or attachment loss also retires preparation/execution authority and enters Needs-refresh. Repeated release is harmless. A lost release cannot keep a usable fence alive: local expiry closes it. An expired fence never automatically restores starts/open admission.

Native runtime waiting ends ten seconds after execution dispatch. This bounds native waiting, not callback duration. A timeout does not free an entered local operation or prove cleanup. The member remains unavailable for new preparation until that operation returns and a fresh complete observation establishes a safe state. Late first delivery must still pass the unextended local fence; after expiry it cannot execute. A native deadline cannot cause an already-entered callback to stop or undo effects.

A fresh synchronization, while no local operation is entered, may return Needs-refresh to Idle. It reacquires confirmed durable/catalog/source generation and reports current history/health. It does not execute the retired action. New Automatic reconciliation, if policy permits, is a different no-write pass; explicit Retry allowances are never inherited.

### Source gate and serial execution

For a confirmed owned save, use one atomic **Advance-and-apply** transition at each prepared owner. It names the original action/fence, unchanged service/catalog, prepared source generation and durable revision, confirmed successor generation/revision, and the exact saved choice/policy update. The broker advances source provenance on commit but does not send that action's prepared owners an ordinary invalidation for its own update. The owner accepts Advance-and-apply only if the original fence is still valid, its pre-save gate still matches and no unrelated invalidation intervened. It updates confirmed intent and the source gate together without extending the deadline or widening the envelope. Policy uses this transition without starts. Retry/automatic passes have no owned source advance. Duplicate delivery checks its retained identity/result before attempting this transition again. A newer unrelated invalidation, missing history or expired fence rejects it and leaves saved-but-unfinished. Other source writers still use ordinary invalidation.

The broker maintains a monotonic source generation bound to its exact service/catalog. It advances or retires it before external writer admission, on confirmed durable refresh and on service invalidity/uncertainty. Check the registry's synchronous validity latch before admission and before dispatch; retain one bounded validity watcher so idle invalidation closes broker admission without waiting for another request.

Execution envelopes and local source gates bind source generation as well as action/attachment/fence identities. A received newer invalidation retires older local execution authority immediately. Delayed delivery cannot provide instantaneous cross-process revocation; the short unextended fence bounds when further starts can be admitted, and per-callback checks restrict work already locally known stale. Stop-only safety remains independent.

Do not admit another source writer while an execution pass is runtime-pending. A resource save may be refused Busy before its receipt/permit is accepted, but an earlier accepted save retains its entitlement and must finish before preparing dependent work. Release the broker lane after terminal reporting; a still-unsettled owner cannot prepare a later pass. No healthy owner is permitted to overlap two local lifecycle executions.

Automatic reconciliation shares the same lane and participant preparation rules. Give each pass a distinct native execution identity, fresh complete capture and a no-write durable outcome. There is one pending dirty flag, not a queue. It may run only after the prior explicit/write/runtime obligation is terminal and required owners can prepare. While a write is unresolved, allow safety stops only. External source/prerequisite/publication invalidation sets dirty; ordinary ACKs and expected pass progress do not perpetually reschedule it. No pass automatically retries setup exceptions or carries an earlier Retry bypass. Completion uncertainty suspends starts for the service session until controlled retirement/drain and explicit recovered attachment; a current read alone never proves the historical outcome.

### Replay protection and reattachment

Maintain constant-space sequence high-water marks in addition to retained details. The broker scopes manager action sequences to the manager document/service. Look up an existing action before requiring its already-consumed review. Same sequence/payload returns that action; absent records at or below high-water return expired and can never become writes again. Reject sequence gaps and checked-counter exhaustion.

Allocate execution sequences separately for each targeted document, while explicit and automatic passes use that document's same sequence space. Each workspace retains a broker-service/document-scoped execution high-water mark across transport reattachment. Explicit and automatic passes share this sequence space; neither can erase the other's replay marker. Accept a new preparation only at the next expected sequence. Keep one current immutable preparation/execution record. Exact duplicate messages use that record; older discarded records return expired/stale without setup. Retire the sequence even if preparation expires before execution. Detailed-result eviction does not restore executability. Current observation is not a reconstructed historical action result.

A missed preparation cannot leave a permanent sequence hole. Rust retains each document's issued high-water and a contiguous retired-through marker independently of detailed receipt retention. Before issuing another preparation, synchronize skipped/retired identities with an explicit authenticated `Retire-through` transition on the current attachment. This is not an ordinary gap-bearing Prepare. It binds the exact service/document, synchronization challenge, expected local high-water and native retired-through marker. Rust may retire an identity only after its preparation/action authority is terminal or cancelled; this does not assert an entered callback completed.

The owner may acknowledge retirement only while no local lifecycle operation is entered and after reconciling its current record/history. It advances high-water to the agreed retired-through value, permanently rejects delayed Prepare/Apply identities at or below it and preserves setup history. Native acceptance of a new retirement ACK keeps the member unavailable until a complete observation has a generation newer than the generation at ACK acceptance. Replaying a pre-ACK observation cannot restore availability. Duplicate ACKs are idempotent and do not establish another generation barrier. The operation is idempotent; no per-sequence tombstone list is needed. A release arriving before Prepare is completed through this same retirement/synchronization rule. Retained high-water/retired-through state survives detailed receipt expiry. If an operation is still entered or the reported owner state cannot be reconciled with native issued/current records, keep the owner unavailable instead of skipping it. Never reuse a missed sequence for a new payload.

On reattachment, retire all authority from the old attachment. Exchange the retained current execution identity, whether an operation remains entered, local terminal status, high-water and a complete healthy observation. The broker reconciles its pending record or already-terminal receipt with these facts. New observations may refresh current status; they are not the old attachment's applied ACK and do not rewrite a terminal unfinished receipt. Old apply messages remain rejected. Only after reconciliation and local quiescence may a newly identified pass prepare. Missing required history or a failed recorder cannot be repaired by pretending a fresh attachment erased it.

For expired-review refresh, retain at most one read-only expired review/request summary within the existing review slot for up to ten minutes. Automatic rebuilding preserves the original target. Continue an expiry-triggered Confirm only if complete effects and planning provenance remain unchanged apart from TTL; source/live ABA still requires renewed review. If the old summary is gone, present the new review and require confirmation instead of claiming equality.

### Opening membership handshake

Reserve an opening ticket natively before asking the workspace to create a reference. Each workspace has at most two tickets, including incomplete/failed cleanup. Ticket IDs and per-document structural sequence/high-water state prevent reopening an expired operation identity. Structural changes share admission exclusion with action execution.

Track Initializing, Live, Closing and Cleanup-failed. The owner records its exact genuine reference/slot set before reporting Live. A lost reply can query/repeat the same ticket operation; it cannot open another reference. Initializing tickets expire after ten seconds into cleanup-required state, not free capacity.

Closing remains visible until the genuine reference is closed and every ticket-owned definition is removed. A failed half-step retains the ticket, capacity and cleanup obligation. Retry checks the host's exact `projectReference()` and already-completed cleanup, preserving 3A behavior. A clean abort/release must establish no surviving reference or owned definitions. Native-confirmed document termination ends its frontend membership, but does not claim prior effects were undone.

Reattachment reports incomplete tickets too. Unknown/unassociated live references make the member incomplete and require explicit cleanup; do not adopt them as approved registrations or omit them from capture. Initializing/Closing/Cleanup-failed members cannot supply complete review facts. A late opening reply cannot revive a retired ticket.

### Essential traffic and initial deadlines

Use separate admission classes: at most sixteen status/result query waiters globally and four establishment/capture waiters, with one in flight per caller/endpoint. Preparation/application ACK, renewal, close and release are immediate bounded validation/update operations, not users of those waiting slots. Each attachment has at most one pending ACK of each distinct kind and one outstanding renewal; duplicates are idempotently checked. Action/capture work has its own one-slot reservation. This prevents waiting queries from starving essential lifecycle traffic.

Require initial attachment/first complete observation within ten seconds, and ordinary state-delivery acknowledgement within ten seconds. The common preparation fence remains five seconds. Failure retires that attachment and leaves its native member stale rather than removing membership. Large live/application reports use their explicitly capped data-message class; the 4 KiB control ACK references the retained report identity/sequence and cannot silently carry an oversized full instance set. Validate exact sets against the retained bounded report.

## Implementation order

1. Define bounded native DTOs, pure planner and cross-language parity vectors.
2. Prepare exact closed fixture artifacts/catalogs and implement broker read/admission/receipt ownership.
3. Add role-specific IPC, workspace observation/preparation/reconciliation adapters and manager display/confirmation.
4. Integrate exclusive writer routing, liveness, reattachment, shutdown and replacement.
5. Run the new native/portable/packaged campaign and all affected existing regressions. Update the same topic changelog entry with verified results and limitations.

B1–B9 and bounded fixture implementation are approved. Any new architecture/API uncertainty discovered during implementation must return for review.

## Implementation status and caller setup

The isolated fixture now has a Rust planner, selected-artifact catalog, native broker and role-specific frontend adapters. The manager submits semantic requests to Rust. It imports neither the reference TypeScript planner nor the runtime owner. Workspaces retain real hosts and project references. Guarded resource settings require a broker-issued permit. Normal startup and the legacy campaigns do not use this enablement broker.

The bounded fixture and its two packaged campaigns are implemented. The normal campaign requires thirteen stages. The faults campaign requires eighteen stages, including actual transaction/completion uncertainty and controlled shutdown/service replacement. The earlier schema-1 baseline passed local macOS native, Node and packaged validation. Both enablement campaigns passed with awaited cleanup. Earlier results remain separate evidence for their tested snapshots. Scoped aggregate encoded accounting, native cutoff gates, completed-receipt expiry and full ordinary-budget refusal are covered. Native errors retain typed uncertainty at their origin. These results do not establish production readiness. The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed. These results do not establish packaged coverage for SQLite schema 2 or 3. The [changelog](change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) records validation separately from prior stages.

### Current validation limitations

One normal-campaign run timed out late after the final durable policy write. Its failure evidence is retained. Follow-up found and deterministically reproduced a lost-wakeup defect in the broker's validity watcher. Replacing the notification after checking shutdown state could miss the final broadcasts and strand the drain. The watcher now arms notification before checking state and rechecks state whenever notification completes. Regression tests fail with the previous implementation and pass with the fix. Three subsequent normal campaigns and one faults campaign passed with awaited cleanup. The original uninstrumented timeout cannot be attributed conclusively to this defect. Its evidence remains distinct from the verified watcher fix. No timeout increase, campaign retry or assertion relaxation was added. See the [historical schema-1 validation record](change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for exact evidence.

The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed. These results do not establish packaged coverage for SQLite schema 2 or 3. Local macOS results do not qualify production integration, native authorization or storage durability.

### Approved typed native uncertainty

The owner approved typed uncertainty at the error's origin. The shared internal registry now returns `RegistryError::OutcomeUnknown(UnknownOutcome)`. Its `kind` is an `OutcomeUncertainty`: `Transaction`, `Completion`, or `Publication`. `Transaction` identifies an unestablished commit/rollback outcome. `Completion` identifies lost delivery or unexpected operation termination. `Publication` preserves the separate active-generation selection uncertainty used by the existing gated publisher.

Registry implementations construct these errors with `transaction_unknown(message)`, `completion_unknown(message)`, or `publication_unknown(message)` at the point where the outcome becomes unknown. The diagnostic remains private native data. Error display text and existing frontend codes are unchanged. The settings coordinator forwards a received reason unchanged. Losing its own task's completion produces `Completion`, even if a write committed before that loss.

The broker selects `transaction-outcome-unknown` or `completion-outcome-unknown` from the retained reason, not the current validity latch or diagnostic text. Publication is outside broker choice/settings writes and retains the existing generic `outcome-unknown` fallback. All unknown outcomes still suspend broker starts. A later unrelated invalidation cannot change the historical category. This tag does not establish the unknown result, authorize replay, or change transaction poisoning and controlled-recovery rules.

### Encoded accounting and capacity handoffs

The broker accounts for retained payloads and reserved construction capacity under the approved 32 MiB limit. `enablement_wire::encoded_len` counts the exact serialized UTF-8 bytes without allocating a serialized copy. `encode` still stops at the receiving message's cap. Neither operation measures total heap use or platform IPC buffering.

Retained state includes both catalog projection allocations, observations, prepared targets/reports, review data and receipt capacity. Separate copies count separately. Shared immutable allocations may be conservatively charged more than once. Each receipt reserves its full 256 KiB result capacity plus request and metadata space before its sequence is accepted. Pending writes cannot lose their terminal/fallback capacity to another request.

Native work uses scoped `WorkBudget` reservations. Catalog capture and snapshot construction reserve their 8 MiB ceilings before acquisition/copying. They reduce the reservation to measured retained bytes afterward. Planning reserves a conservative workspace allowance based on the actual encoded snapshot. It covers normalization, bounded per-context/instance copies, escaped identity keys and output construction. The allowance is 512 snapshot-sized units plus 2 MiB. This is an admission bound, not a claim that the planner always allocates that amount. The reviewed graph has at most 32 contexts and 32 instances. This deliberately generous allowance covers repeated copies rather than relying on count limits alone. A capture that fits its individual wire cap can still be refused by aggregate admission.

Execution reserves 6 MiB of temporary construction capacity before preparation. Prepared records and applied reports also count in retained state. A consumed review and its byte reservation stay together in the native task owner. Cleanup drops the review before releasing its reservation. Catalog adoption transfers the same immutable allocation from task reservation to retained-state accounting under the broker lock. Caller abandonment cannot release an admitted task's capacity early.

Incoming data reserves capacity before DTO decoding. Observation/report replacement checks prospective retained growth before storing it. If an applied report cannot fit after a save, the native task retains the saved outcome and finishes that member as unfinished. Terminal report construction has a separate scoped reservation. If that reservation is unavailable, completion uses the already-reserved small receipt without copying full reports.

Ordinary work cannot consume the final 320 KiB. Sixteen immediate lifecycle requests each have up to 16 KiB of reserved capacity. A further 64 KiB remains available for bounded stop, invalidation and release delivery. These are subdivisions of the existing 32 MiB cap, not additional budget. Normal response and input guards release capacity on return, refusal or cancellation. Essential traffic has its own sixteen-entry admission class and does not wait behind an occupied action lane. Native tests cover exact boundaries, refusal before sequence consumption/write, retained observation faults, saved-but-unfinished reporting and renewal/stop under a full ordinary budget. The packaged ordinary-budget exhaustion probe is implemented. It passed in the current-baseline macOS faults campaign. The packaged campaign also checks real transaction/completion uncertainty and controlled shutdown/service replacement.

### Native-only campaign fault controls

Only the isolated `--enablement=faults` composition calls `EnablementBroker::start_faults`. Ordinary broker construction leaves these controls disabled. There is no IPC command to arm a fault, age a receipt or fill the broker's budget. Plugins and the manager receive none of these native objects.

The native campaign may arm one `BeforeAdmission` or `AfterAdmission` gate. It binds to the next explicit action that reaches that exact point. Automatic passes do not consume it. The campaign waits for the native action identity before destroying a real WebView. Admission, source writes and runtime reporting still use the existing broker paths. The gate does not extend either preparation or local execution fences. It releases on ticket drop, shutdown, or its four-second bound. Forced release is explicit evidence and does not count as a successfully controlled cutoff probe.

Receipt ageing is restricted to completed receipts while the action lane is idle. It changes the native completion age and invokes the normal expiry path. Action high-water remains intact. The campaign then makes real manager result and duplicate-confirmation requests. Both must return `result-expired` without a new write or setup attempt.

The budget probe retains a real work reservation that fills ordinary capacity. A manager review must be refused before sequence consumption. Workspace renewal must still succeed through reserved essential capacity. The reservation releases through its normal scoped owner. The campaign checks native durable facts before and after the refusal.

Five new evidence groups check participant closure on both sides of admission, manager destruction after admission, receipt expiry and full budgets. Each closed label is recreated only after native destruction is confirmed. It receives a new session, attachment, host and genuine opening references. A replacement manager cannot confirm the old review. The runner has structural validators and negative tests for these evidence groups. This helper validates only those five groups. Aggregate faults PASS additionally requires the uncertainty and replacement evidence described below.

### Approved shared-native fault adapter and replacement routing

The remaining uncertainty tests need a real native failure source. The packaged fixture cannot call the registry's `cfg(test)` worker hooks. Returning a constructed `OutcomeUnknown` from the settings executor would not prove transaction poisoning or loss of a real committed operation's completion.

The owner approved a narrowly typed worker fault adapter compiled only into the isolated fixture and native tests. Its native owner can arm one real deferred-constraint commit failure or one dropped write-completion delivery. The broker reserves its existing exclusive lane before arming the worker. The adapter binds the exact service, write kind and durable stamp. It exposes no SQL, arbitrary callback or IPC entry. Normal application builds exclude the adapter. Existing display text, uncertainty tags, source invalidation and admitted-write rules remain unchanged.

The owner also approved controlled replacement of the enablement command route through a stable native router, following the existing `HostRouter` pattern. Each command retains its captured broker across awaits. Replacement requires retiring and draining the exact old broker/settings/registry, confirming old WebView destruction, and reopening the owned disposable registry before installing new service/document identities. There is no automatic recovery loop or production startup change.

These approved additions change a shared internal native test contract and fixture routing ownership. Their implementation and local packaged validation are complete. The uncertainty and shutdown/replacement stages use genuine manager invocations rather than fabricated responses or headless substitutes. Detailed validation results belong in the changelog.

The prototype's Cargo manifest enables `registry-worker-faults`. The main application's manifest does not define or enable that feature. Shared native unit tests can also compile the adapter through `cfg(test)`. A native campaign ticket selects the next explicit saved action. The broker binds the worker fault only after obtaining its exclusive lane and admitting that action. The worker consumes it only for the exact service, write kind and durable stamp. Dropping an unadmitted worker guard cancels the arm; an admitted operation retains its fault independently. Reads and no-write passes do not consume it.

A deferred foreign-key constraint makes the real SQLite commit fail. Existing store recovery invalidates the registry and reports transaction uncertainty. The completion probe executes the actual write and drops its response. This reports completion uncertainty without falsely invalidating the registry store. Both outcomes suspend broker starts. Queries and duplicate confirmations return the original terminal receipt without replaying setup or the write.

`EnablementRouter` is stable Tauri state. Each command captures one broker before awaiting. Three replacement rounds drain the exact broker, settings and registry in order, then confirm native destruction of every old document. Lifetime tracking is independent of authorization revocation. Only then does the campaign open the disposable registry and install fresh services, sessions, attachments and opening references. A scoped native transition prevents the automatic last-window exit from permanently stopping replacement routing. Explicit exit decisions remain stopping decisions. Failure resets the scope and preserves cleanup ownership.

The fresh service rejects old service/document authority. Its read establishes current durable facts, not a resolved historical outcome. The controlled fault expectations separately verify rollback after the injected commit failure and a committed successor after dropped completion. A final fresh explicit action proves recovered admission. `validateEnablementFaults` checks these bindings, ordered cleanup, identity changes, replay refusals and durable revisions before the runner can report faults PASS.

### Run the fixture

Use the toolchain and native dependency setup in the [fixture README](../../prototypes/application-integration/README.md#prepare-dependencies-and-native-builds). Run from the repository root with Node 26 on `PATH`:

```sh
node prototypes/application-integration/build.mjs
cargo check --offline --locked --all-targets --manifest-path prototypes/application-integration/src-tauri/Cargo.toml
cargo test --offline --locked --lib enablement --manifest-path prototypes/application-integration/src-tauri/Cargo.toml
cargo build --offline --locked --bin enablement_planner_probe --manifest-path prototypes/application-integration/src-tauri/Cargo.toml
node --test prototypes/application-integration/enablement-parity.test.mjs prototypes/application-integration/enablement-runner.test.mjs
node prototypes/application-integration/run.mjs --enablement=normal
node prototypes/application-integration/run.mjs --enablement=faults
```

The parity suite compiles the TypeScript reference through `parity/reference.mjs`. That builder explicitly selects the standalone fixture `tsconfig.json`; disabling Vite config discovery alone does not disable TypeScript config discovery. A regression builds the real planner from a temporary source copy whose root config extends unavailable `$app/tsconfig`. The copy has no generated SvelteKit files, locale runtime or linked dependencies. No app build or SvelteKit sync is needed for this reference build.

The runner builds and launches the packaged fixture against owned disposable data. Each selector creates a separate invocation. Do not combine selectors or run frontend rebuilds concurrently with native compilation: Tauri embeds the generated assets during compilation. Both selectors require their complete native evidence and successful awaited cleanup. Missing or malformed fault evidence fails the run even when individual probes succeeded. The argument-free runner has eight default campaigns. Separate enablement selectors retain 13 normal and 18 faults stages. See the [historical schema-1 validation record](change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for current macOS evidence and retained failures.

### Native ownership and frontend calls

`enablement_campaign.rs` opens the fixture registry, creates `SettingsWriteAuthority`, starts `SettingsOwner::start_guarded`, then starts `EnablementBroker`. It registers actual workspace documents before attachment. Native window termination informs the broker. Shutdown awaits the broker, checks `cleanup_succeeded()`, then drains settings and the registry before releasing location ownership. Returning from a drain wait alone does not prove cleanup succeeded.

The private Tauri `enablement_control` command receives the actual `WebviewWindow`, a JSON-string `payload`, and a required `Channel<String>`. It validates the actual role and fixed URL. Frontend `enablement-wire.mjs` supplies a real event channel for workspace attachment and an inert control channel for other invokes. Successful replies and event messages are JSON strings; adapters check encoded length before decoding them. The envelope binds `version: 1`, the handshake's document `session`, the broker `service`, and an `operation`. Only attachment may omit the service. Native counters remain canonical decimal strings.

The manager obtains an opaque review with `review` or `policyReview`, confirms that retained identity with a consecutive action sequence, and queries `result` without resubmitting effects. Workspace adapters send complete observations, prepare ACKs, application reports and retirement ACKs. The local five-second execution deadline is not extended by Apply. After a lost preparation ACK, the workspace reports its local high-water and reacquires a synchronization challenge before acknowledging retirement. Initial attachment health and post-action refresh are separate native facts.

### New implementation entry points

- `prototypes/application-integration/src-tauri/src/enablement_planner.rs` and `enablement-parity.test.mjs`: native planning and independent TypeScript parity.
- `prototypes/application-integration/src-tauri/src/enablement_catalog.rs` and `enablement-packages/fixture/`: selected registry/artifact validation and closed seed inputs.
- `prototypes/application-integration/src-tauri/src/enablement_broker.rs`, `enablement_broker_operations.rs`, `enablement_broker_participants.rs` and `enablement_wire.rs`: native admission, observations, receipts, fences and bounded protocol.
- `prototypes/application-integration/src-tauri/src/enablement_campaign.rs`, `enablement_campaign_driver.rs`, `enablement_campaign_lifecycle.rs` and `enablement_campaign_replacement.rs`: fixture composition, owned service rounds and campaign evidence.
- `prototypes/application-integration/src-tauri/src/enablement_router.rs` and `enablement_router_tests.rs`: captured command routes and controlled replacement lifetime.
- `src-tauri/src/plugin_registry/worker/faults.rs` and `worker/fault_tests.rs`: fixture/test-only typed worker faults and actual SQLite/completion regressions.
- `prototypes/application-integration/frontend/enablement-manager.mjs`, `enablement-workspace.mjs` and `enablement-owner.mjs`: separate manager display, real workspace adapter and restrictive local execution guards.
- `src-tauri/src/plugin_registry/command_resource_settings/mod.rs`: guarded resource-save execution seam. Existing unguarded fixture construction retains its prior semantics.

## Source entry points

Paths are relative to the repository root. The implementation map below separates new fixture code from its existing foundations.

- `src-tauri/src/plugin_registry/enablement_model.rs`, `store/enablement.rs` and `worker/enablement_tests.rs`: durable projection, opaque stamps, batches, policy and lifetime tests.
- `src-tauri/src/plugin_registry/store/mod.rs`, `worker/mod.rs`, `worker/lifecycle/observation.rs` and `worker/lifecycle/mod.rs`: mutation revision, queue admission and service invalidation. There is no ordinary-commit observer.
- `src/lib/plugins/enablement/planner/planner.ts`, `model.ts` and planner/capture tests: reference semantics for native parity.
- `src/lib/plugins/enablement/live/enablement-live.ts`, `enablement-live-window.ts` and `enablement-live.test.ts`: in-process owner behavior to preserve, not a remote adapter already in place.
- `packages-js/plugins/host/command-component-host.ts` and `component-setup-observation.test.ts`: setup recorder health, publication observations and genuine references.
- `src-tauri/src/plugin_manifest/` and `tooling/manifest-runtime/src/lib.rs`: parser/resolver and trusted producer pattern; its fixed catalog must not substitute for registry-selected provenance.
- `prototypes/application-integration/src-tauri/src/commands.rs`, `policy.rs`, `transport.rs`, `windows.rs`, `router.rs` and `wire.rs`: actual-caller, lifetime, native completion, attachment and bounded-message patterns.
- `prototypes/application-integration/src-tauri/src/seed_modules.rs`, `upgrade_data.rs`, `resources.rs` and `campaign.rs`: current seed/resource scope and campaign ownership.
- `prototypes/application-integration/build.mjs`, `frontend/workspace.mjs` and `frontend/workspace-transport.mjs`: plugin-free graph audit, existing direct host setup and synchronous lease gates.
- `prototypes/application-integration/src-tauri/src/shutdown.rs`, `shutdown_campaign.rs` and `replacement.rs`: status-controller limits, native drain and replacement semantics.
