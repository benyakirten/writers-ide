# Bundled management protocol: approved internal contract

## Status and boundary

**W1–W8 and the owner reply/renewal adjustments approved; internal models, bundled planner and registry-backed management owner implemented.** The owner approved the native admission cutoff, separate save/runtime outcomes, in-memory receipts, duplicate handling and reconnect without setup replay. The owner also approved the W5 capacities, payload reservations, retention periods and timer semantics. The owner also approved W6–W7's close acceptance, controlled document replacement, separate cleanup/drain/destruction evidence and intent rechecks. W8 also approves the typed frames, ID encodings and bounded implementation described below. Native platform hooks remain unverified. The [durable bundled review](enablement-bundled-durable-review.md) records implemented N1–N6 storage and T1–T2 acquisition/catalog contracts. Its L1–L6 product behavior is approved. This document records the approved messages, retention and lifetime rules. Pure submodels implement part of that contract; they do not connect storage to the running application.

A WebView is the embedded browser that runs the workspace document. An action receipt is a native-owned record of request admission, durable outcome and runtime outcome; it is not proof of exactly-once execution after restart.

Scope is one native-managed workspace, Editor integration and Basic Menu, and the saved Automatic/Manual recovery policy. The manager remains in the trusted workspace document. A separate plugin-free shutdown-status document has only shutdown authority. This does not authorize external packages, native plugin services, project registrations, resource-settings management or a second managed workspace.

The implementation includes transport-independent native submodels with an injected monotonic clock and native-only caller/evidence types. An internal management owner now joins them to the planner and a real registry driver. Its [renewal bootstrap and protected full-read contract](#renewal-bootstrap-and-protected-full-reads) is approved and implemented. Encoded deliveries are polled by a caller, not sent through a production event sink. Actual Tauri command registration, window hooks and normal startup remain a later gated integration. No first-run publication or fixture seeding shortcut is permitted.

## W1. Native ownership and planning boundary

Put management coordination in an internal host module separate from registry storage. The registry continues to own transactions, stamps and durable validation. The management owner retains the exact registry session/handle, native workspace registration, complete live observations, reviews, action receipts and shutdown state. It owns tasks admitted through its boundary even if their requesting future is dropped.

Use one serialized state-transition owner. It may reserve work and process tagged completion messages, but must not hold a mutex across database awaits, channel sends, browser callbacks or foreign-resource destruction. Every asynchronous completion binds its original owner/service and checks whether its attempt remains current.

The existing pure Rust planning semantics now live unchanged in a source-neutral private core. The strict artifact fixture adapter remains separate. The bundled adapter uses the validated shared descriptor and a coherent `read_bundled_management` result. It invents no artifacts and does not weaken installed-package capture. The TypeScript planner remains an independent parity reference. This adds no public SDK API.

All choice and policy writes use this owner's single explicit-action lane. Another live write-capable registry handle must not escape the application assembly. Automatic prerequisite rechecks also use the owner, but cannot change choices or grant explicit Retry. Resource settings stay out of this slice; adding their write route later requires joining this same invalidation boundary.

## W2. Caller and identity contracts

Native registration reserves the sole workspace slot before creating a WebView. It assigns an immutable incarnation identity and installs lifetime tracking before the document can attach. The transport adapter supplies a native-only caller context for each operation. The payload cannot choose its caller role, window identity or native destruction evidence.

Keep these identities separate:

| Identity              | Lifetime and purpose                                                                                                              |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| Service               | One exact ready registry/management owner; replacement gets a fresh identity.                                                     |
| Document/incarnation  | One native-registered managed document in one WebView-window incarnation.                                                         |
| Attachment            | One event-channel association within that surviving document; reconnect replaces it, not the host.                                |
| Instance target       | A native-issued handle for the exact observed component instance/activation context shown in status. Retry must bind this handle. |
| Review                | One retained native capture and semantic plan; not an editable list of database operations.                                       |
| Action sequence       | Consecutive request identity within a service/document lifetime, retained across channel reconnects.                              |
| Delivery sequence     | Ordering of native messages, separate from action identity and durable revision.                                                  |
| Cleanup attempt/fence | One accepted close/quit cleanup, including the obligation that delayed execution cannot restart components.                       |

Also retain a native execution sequence for all runtime work, including startup and automatic rechecks. It is distinct from the client action sequence and event delivery sequence. The workspace retains its execution high-water mark and current consumed-action record across transport reattachment.

Use native-issued opaque IDs as random 128-bit values encoded as 32 lowercase hexadecimal characters. They identify native records; possession alone does not replace actual-caller checks. Native stamps never cross transport. Revisions, generations and sequence counters use canonical decimal strings in `0..=i64::MAX`; no JavaScript-number conversion or counter wrap is allowed.

For this first delivery, use one managed document per native window incarnation. Channel reconnection can reuse a surviving document and its host. A new document cannot obtain old review/preparation/Retry authority through a handshake at the same URL. Native destruction or uncertain creation keeps separate records from transport health and host cleanup.

## W3. Request and event families

The approved transport contract uses one workspace request entry with a strict UTF-8 JSON payload and a separately supplied event channel for attachment. The transport-independent dispatcher receives the actual native caller outside this payload. This is a private application protocol, not a plugin-author API.

The initial attach payload contains protocol `version: 1`, `operation.kind: 'attach'` and the complete structural catalog descriptor. Native code compares typed structure against the compiled descriptor, not JSON property order or display labels. Subsequent requests contain `version`, `service`, `document`, `attachment` and a tagged `operation`. Reject unknown, missing, duplicate and malformed fields before admitting work. A document-provided identity cannot authorize another native document.

| Operation family | Inputs and meaning                                                                                                                                                                                                   |
| ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Attach           | Actual registered caller, supported descriptor and event channel. Returns the current native identities, coherent saved choices/policy, and the next action sequence. Does not itself authorize frontend activation. |
| Observe          | Current identities, local generation, confirmed source revision, recorder health, entered-work state and exact observations for both fixed component slots. No project/opening population is accepted.               |
| Review           | Enable/Disable of one component, exact-instance Retry, or Automatic/Manual policy change. Rust derives provider edits, consent and runtime effects. The caller supplies no authoritative edit list.                  |
| Confirm          | Retained review ID, next action sequence and explicit dependency-consent boolean. Reserve the exact payload/result identity before asynchronous preparation.                                                         |
| Cancel review    | Retained review ID. Closing the dialog retires an unconfirmed review, not an already-admitted save.                                                                                                                  |
| Result/status    | Query an action sequence or current bounded status. Neither operation replays a write or setup callback.                                                                                                             |
| Preparation ACK  | Exact action, fence, local generation and accepted/refused preparation. It closes local new-start admission, not database admission.                                                                                 |
| Applied ACK      | Exact action/delivery, saved revision and per-instance outcomes. It reports processing, not universal Active status.                                                                                                 |
| Status ACK       | Exact delivery sequence; releases ordinary status retention only. It is not a preparation or applied ACK.                                                                                                            |
| Renew/reattach   | Prove the current actual caller and event association. Restore coordination only after complete capture; do not create another host or reset setup history.                                                          |

Add three explicit control operations. `resultAck` names the client action sequence and exact result version received; it acknowledges result delivery, not runtime processing. `reconcileAction` supplies the current attachment, retained action identity, local consumed-execution record and fresh observation after reconnect. Native `releasePreparation` names the exact execution sequence/action/fence being released. Release is idempotent and cannot reopen starts while shutdown, invalidation or another stronger gate remains closed. Retired execution high-water marks prevent delayed preparation messages from re-establishing a released fence.

Component targets use only the two compiled identities. An observation preserves existing activation ID, Active/Inactive/Failed state, blocked/setup history and missing required-publication facts. It cannot invent an instance from an Enabled choice. Local observation generations advance for planning-relevant changes, including changes away and back. Native code binds observations to the registered document; frontend window labels are not authoritative.

Native event families are saved-state/status, prepare, execute, retire/cleanup, service-unavailable and close-progress. Every event binds its exact service/document/attachment and delivery sequence. Prepared execution also binds action, fence, expected generation and confirmed source revision. Reordered, duplicate or stale events must not authorize new work.

The plugin-free shutdown document uses a separate entry/permission set: connect/read cleanup status, choose Keep waiting, prepare/cancel Force quit, and confirm Force quit. It cannot review choices, submit observations or invoke component execution. A workspace cannot gain this role by sending a role field. W8 defines the internal DTOs. Exact Tauri command identifiers and permissions remain part of later integration review; no commands are registered here.

## W4. Complete capture, confirmation and receipts

After T1 acquisition and catalog agreement, the workspace registers both structural slots without activating them. Native code obtains complete inactive/current observations, then computes a startup plan. Saved-Disabled features never receive a startup envelope. Reconnect preserves genuine current host observations rather than manufacturing a fresh inactive host.

Startup and Automatic-policy prerequisite rechecks are native-owned system actions. They use the same single execution lane, complete capture, preparation, native admission and exact execution envelopes as explicit actions, but consume no user review or client action sequence. Each gets a native action ID and execution sequence. They save no choices, carry no explicit Retry allowance and never retry setup exceptions. Retain only the current system-work record and one coalesced pending-recheck flag. An explicit action cannot overlap system execution; Busy is a refusal to overlap, not an implicit queued mutation. Current status reports system results without creating a client receipt history.

A review binds the exact service, catalog, stamp, document/attachment, complete local generation and target-instance handles. Do not hold a distributed restriction while the user reads it. On Confirm, reserve one request record and action lane, then ask the exact workspace to prepare. Finish entered synchronous managed operations and close local new-start admission before acknowledging preparation. Ordinary app-owned editing need not be stopped for a plugin-choice review.

Reacquire durable state and validate the preparation/capture tuple. If it changed, refuse and require a new review. Refusal, cancellation and preparation expiry release that exact preparation. Local expiry may also release its restriction if no stronger gate applies, but never authorizes the old plan. Expiry does not silently renew consent. The routine-confirmation checkbox can skip displaying only a fresh plan without provider/dependent consent requirements; it does not bypass native review or confirmation checks.

Define native action admission as the point where the owner consumes the valid review and preparation, reserves result capacity and takes ownership of exactly one operation. Earlier refusal is known-not-admitted. After admission, close, disconnect or invoke cancellation cannot cancel the owned save. Worker admission/commit remain separate: queue refusal is a known failure, and the registry still validates the original stamp and before-values at execution.

Preparation validity is checked and consumed at native action admission. Expiry afterward cannot cancel an owned queued save. Runtime application still requires a valid matching local fence; expiry may produce Saved/runtime-Unfinished rather than a rollback or replay.

Store the three dimensions separately: admission, durable result, and per-instance runtime result. Publish a known durable outcome without waiting for a runtime ACK. A late local change can suppress reviewed work, never widen it. Distributed preparation describes the owner's serialized decision over received evidence; it is not a physically simultaneous lock on JavaScript and SQLite.

An identical Confirm with the same action sequence and retained payload returns the existing request/result. A changed payload rejects. If preparation is refused or cancelled before admission, retain that terminal refusal under the reserved sequence too; a duplicate must not restart preparation as a new action. Closing the manager before admission cancels that unconfirmed request. Once admitted, it only closes presentation.

Reconnect never reissues old start authority merely to recover an Applied ACK. The surviving workspace retains its consumed-execution record under service/document/action identity, not the old attachment. After authenticating a replacement channel, native code asks for reconciliation of that exact record. The workspace replies through the new attachment with its retained result and current observations. Native code rejects late old-attachment frames, but accepts properly bound new-channel evidence for the original action. If the local record is missing or cannot establish processing, report Unfinished and reacquire; never rerun setup to reconstruct a result. New native service or document lifetimes cannot use this reattachment path.

A receipt becomes completed only after its durable dimension is terminal and its runtime result is terminal, including an honestly finalized Unfinished outcome. A missing runtime ACK does not by itself discharge the separate execution obligation or make the host current. Keep unresolved execution ownership independently, and block fresh actions until complete reconciliation establishes safe current state. A result version advances when either reported dimension changes. Only `resultAck` of the latest complete version makes a receipt eligible for early retirement; ordinary status ACKs and Applied ACKs do not substitute.

Retry performs no choice write. A choice request with zero semantic deltas still translates its requested target into a nonempty no-op bundled edit. Policy change uses the existing stamped policy setter, followed by a distinct permitted prerequisite recheck; it never automatically retries setup exceptions.

## W5. Approved bounds and timing

**Approved concurrency behavior:** one shared lifecycle-execution lane, with explicit Busy refusal before admission rather than an automatic mutation queue. The manager should disable conflicting controls and show progress; native admission still handles double-clicks, delayed messages and internal startup/recheck races. This lane does not serialize ordinary editing or consume reserved status/cleanup capacity. The intended user-action entry is the manager facade, but native authority remains document-level for trusted bundled code, not component isolation.

The owner approved the capacity and timing values below. They are testable bounds for the fixed two-component protocol, not inherited fixture defaults or qualified performance results. Final DTOs and ID representations must fit these reservations; changing the bounds requires renewed review:

| Resource                                               | Approved bound and rationale                                                                                                                                                                                    |
| ------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Managed workspaces/components                          | 1 workspace, exactly 2 component slots, no projects/openings.                                                                                                                                                   |
| Active explicit action / retained review / preparation | 1 each; refuse conflicting work rather than queue another mutation.                                                                                                                                             |
| Completed action receipts                              | 8, plus the current pending action. Enough for short UI response loss without an unbounded history.                                                                                                             |
| Ordinary status / execution delivery                   | One latest ordinary status and one owned execution record. Coalesce status, never an unresolved action.                                                                                                         |
| In-flight calls                                        | 4 ordinary calls and 8 reserved lifecycle/control calls. One of the eight control calls may hold the shared full status/result reply slot. A full ordinary lane cannot consume all cleanup/ACK capacity.        |
| Control request bytes                                  | 4 KiB UTF-8, including the envelope. Current fixed semantic requests and compact descriptor fit this bound.                                                                                                     |
| Observation/applied-report bytes                       | 16 KiB with exactly two bounded instance records.                                                                                                                                                               |
| Reply/event bytes                                      | 32 KiB, enforced during serialization.                                                                                                                                                                          |
| Retained review/receipt bytes                          | 16 KiB per record; reserve capacity before capture/admission.                                                                                                                                                   |
| Aggregate owned protocol payload                       | 1 MiB, charging retained/queued encoded and decoded representations separately; reserve 224 KiB for lifecycle/control/terminal progress and the shared full-read reply. This is not total browser or Rust heap. |
| Diagnostic text                                        | At most 512 UTF-8 bytes for each of at most three human-readable diagnostics: one global and one per component. Blockers use bounded typed codes. Never truncate semantic fields.                               |
| Unconfirmed review lifetime                            | 5 minutes, with immediate invalidation on changed capture or dialog cancellation. Expiry requires renewed review.                                                                                               |
| Completed receipt retention                            | At most 10 minutes. When the eight slots fill, retire the oldest acknowledged completed record first. Never evict pending work; if remaining capacity is full, refuse before admitting a new action.            |
| Preparation lifetime                                   | 5 seconds from request. Expiry before native admission refuses; expiry afterward cannot cancel an owned save. Expired execution fences cannot authorize starts.                                                 |
| Coordination renewal                                   | Request renewal every 5 seconds while managed coordination is live; permission to start expires after 20 seconds without valid renewal. Cleanup ownership does not expire.                                      |
| Exceptional shutdown status                            | The approved 5-second visibility threshold, or immediate failure/reopen presentation. Not a force deadline.                                                                                                     |
| Force confirmation                                     | One native-issued token, bound to the exact cleanup attempt and warning, valid for 30 seconds. Expiry requires fresh warning/confirmation.                                                                      |

Receipt expiry never evicts a pending native operation or unresolved execution record. A completed result may expire without delivery acknowledgement, but its sequence stays retired and queries report Expired. Eight unacknowledged completed receipts may temporarily refuse new actions until acknowledgement or expiry; lifecycle and reconciliation capacity remain available.

Retain the highest reserved action sequence for the native document lifetime even after a completed receipt is retired. An older absent record returns Expired, not permission to execute again. A new action must use the next sequence. A query that currently sees no reservation is not proof that a delayed Confirm can never arrive; only a retained terminal refusal or cancellation establishes that request's known-not-admitted result. Exhaustion closes new action admission without forcing exit or wrapping counters.

Use native monotonic time and an injected clock for tests. Frontend timeouts cannot declare native death or release cleanup ownership. A lease reply must bind the exact renewal request; delayed/duplicate replies cannot extend local start permission. Before each supported start, the local guard checks its conservative request-based deadline. A frozen or entered JavaScript callback is not forcibly interrupted. Lease expiry blocks management/new starts, not healthy bundled features or local safety stops under L5.

Closed DTOs permit exactly two instance records, at most eight typed blocker codes per component, at most two choice deltas and no project/file arrays. IDs have their fixed encoded lengths and numeric strings are at most 19 ASCII digits. JSON depth is capped at 12 and record fields at 24. Small control replies/events are at most 4 KiB. Full workspace status/result replies may reach 32 KiB through one shared protected slot. Ordinary replies may also reach 32 KiB. Human-readable diagnostics are bounded separately from semantic fields.

Use this conservative simultaneous payload reservation for the approved 1 MiB budget:

| Reservation                                                                                                           | KiB |
| --------------------------------------------------------------------------------------------------------------------- | --: |
| Four ordinary calls: 16 KiB encoded request + 16 KiB decoded payload + 32 KiB reply in both representations, per call | 384 |
| Eight control calls: 4 KiB request and reply, each in both representations                                            | 128 |
| Extra reservation for one shared protected full status/result reply, 32 KiB in each representation                    |  64 |
| Eight completed receipts, charging all retained representations within 16 KiB each                                    | 128 |
| Pending receipt and retained review, 16 KiB each                                                                      |  32 |
| Pinned capture and latest observation, 32 KiB each                                                                    |  64 |
| Latest status and execution envelope, 64 KiB each for both representations                                            | 128 |
| Current native execution ownership record                                                                             |  16 |
| Reserved terminal/cleanup progress records                                                                            |  32 |
| Total                                                                                                                 | 976 |

This table is the native owner's payload budget; the surviving workspace's one local consumed-execution record has its own 16 KiB limit and must not become an action-history cache. The control-call, full-read and terminal reservations together occupy the dedicated 224 KiB reserve. The full-read reservation supplements one of the eight existing control-call reservations; it does not add a ninth call. Ordinary work cannot borrow it. The remaining headroom is not an extra queue. Charge each owned representation once, transfer reservations with ownership, and release them only when that representation is dropped. Decoded charges cover scalar/text payload; fixed collection/record counts bound container overhead separately. They are not a total process-memory estimate. Reject any concrete DTO or phase that cannot fit these reservations before admission rather than promising delivery after capacity is consumed. Validate worst-case escaping and every maximum DTO in tests; the accounting is an approved contract, not measured evidence.

Strict preflight must bound payload bytes and collection counts before expensive copies. Reject excess or incomplete records instead of truncating them. Tauri may allocate its outer invoke envelope before application validation; the protocol budget is not a claim about that framework allocation or arbitrary trusted JavaScript memory.

## W6. Close, hidden cleanup and reopen state machine

The approved native model states are Open, Awaiting document decision, Closing, Finalizing, Cleanup failed, and Idle/Exiting. One current close request and cleanup attempt exist. Quit intent can upgrade Close; it cannot be downgraded by Reopen.

Native close/exit callbacks veto synchronously and request a state transition. An asynchronously delivered veto is too late. Before acceptance, keep the editor visible and permit cancellation. Retire unconfirmed management reviews and pause new action admission, while admitted saves remain owned. Cancellation restores eligible admission only after fresh capture; old reviews remain retired.

The app-owned document-loss adapter binds acceptance to the current editor change generation and close-request identity. Immediately before sending acceptance, it must close document mutation admission and revalidate that generation. If it changed, obtain a new decision rather than hiding under stale consent. This defines a boundary, not a document persistence format or automatic manuscript save. Exact editor mutation fencing needs verification before runtime integration.

The native owner serializes acceptance against cancellation. A confirmed cancellation/rejection while still Awaiting document decision releases that exact document fence if no stronger gate applies. If acceptance won, a later Cancel cannot undo partially admitted cleanup. A lost acceptance reply leaves the outcome unknown: query the retained close request through reserved control capacity, and do not automatically unlock editing or issue another acceptance. While ownership is uncertain, keep the editor visible with an honest close-status warning. A timeout is not permission to release a fence that accepted shutdown may already own.

Quit received during cleanup must use the existing accepted document-loss decision only if it still covers the same fenced document state. If no valid acceptance exists, or a newly shown document has new writing, resolve its applicable loss decision while visible. The shutdown status window cannot bypass that requirement by issuing a Force token for an unaccepted close.

Accepted cleanup starts the five-second visibility clock, requests hide, closes all new managed starts, finishes admitted save obligations and requests dependent-first host cleanup. Delayed execution envelopes cannot cross the shutdown fence. Repeated cleanup requests for the same attempt return the same owned work, not a second disposal. Hide failure is surfaced; it never authorizes premature destruction.

Host cleanup ACK, native drain completion and native destruction are separate evidence. A cleanup ACK must match the current document/attempt/fence and mean awaited host resource cleanup completed. A message send, empty Active list, `pagehide`, or channel release is insufficient. Then drain native result/settings obligations, shut down the registry and release location ownership. Only after successful owned cleanup request window destruction and await the exact native destruction confirmation before replacement.

At five seconds, failure or Reopen, show independent plugin-free status. Reopen coalesces one intent and waits for successful cleanup. Explicit accepted Quit clears that intent. Before creating, admitting or showing a fresh workspace, check the current intent again. A Quit racing with a pending creation must not grant new starts. Once a new document is shown, its own loss-decision rules apply; do not blindly destroy new writing because an older close completed.

After finalization, macOS enters Idle with no registry/workspace owner unless reopening. Windows/Linux exit unless reopening. Explicit Quit exits on all platforms. Use a native one-shot final-exit permit so the resulting programmatic exit is not mistaken for a new user request. Do not infer explicit Quit merely from Tauri exit code absence or the number of windows.

Force confirmation allows incomplete termination only after the independent warning step. Report unfinished cleanup, not success or rollback. There is no automatic force deadline. OS termination and crashes remain outside graceful completion guarantees.

## W7. Evidence and platform integration gates

A transport-independent model may accept trusted native lifecycle events through non-serializable host calls. Ordinary workspace JSON must never assert that its native incarnation was destroyed. Register the incarnation before creation and retain uncertain partial creations fail-closed. Use a unique native label per incarnation or an equivalently verified binding; late destruction for an old label cannot retire a replacement.

A successful `destroy()` request, page-load callback, navigation callback or heartbeat loss is not confirmed native destruction. Unexpected destruction also does not prove host cleanup succeeded or a save rolled back. Retain that unfinished evidence and native drain obligations. Normal replacement requires the approved cleanup/destruction barriers; force/crash handling must not manufacture them.

For the first managed delivery, allow only controlled initial document loading in a native incarnation. Deny later document-replacing navigation without automatically destroying the editor. Same-document navigation may be allowed only after it is reliably distinguished. An explicit reload needs document-loss consent and a controlled replacement procedure. If the native adapter cannot establish that the original document survived, suspend management and replacement starts rather than minting a new host at the same URL.

Before production Tauri wiring, run targeted platform checks for:

- Native destruction notifications, partial window creation, delayed events and label reuse.
- Initial navigation, reload, redirects, frames, history restoration and renderer crashes. The portable URL callback does not itself provide a document identity or portable main-frame context.
- Hidden cleanup/IPC progress on WKWebView including macOS 13.3, WebView2 and WebKitGTK. Available background-throttling controls do not establish progress on every supported target. No timer workaround or automatic unhide is adopted here.
- Reliable native explicit-Quit entry points versus last-window exit, programmatic final exit and OS termination.
- macOS Dock reopen while windows are hidden and after entering Idle; Windows/Linux open-intent sources without assuming a tray or second-process forwarding service.
- A usable independent status window when workspace JavaScript is stalled, including token expiry and failed cleanup retention.

These checks are integration gates, not completed evidence. If a target cannot meet an approved behavior, present the limitation and options before changing the contract. Do not hide a platform limitation behind an always-successful test adapter.

The [approved lifecycle fixture campaign](bundled-lifecycle-fixture-plan.md) implements the original smoke cases, the recovery/hidden-progress extension and the [six-case replacement foundation](bundled-lifecycle-fixture-plan.md#implemented-replacement-foundation-slice). The [approved exact replacement contract](bundled-lifecycle-fixture-plan.md#approved-exact-replacement-contract) adds fixture-only inert bootstrap, staged effects, per-label callbacks and per-lifetime proof without changing the shared lifecycle model or production protocol. See the [native/frontend contract](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/FRONTEND.md) and [commands with prerequisites](../../prototypes/application-integration/README.md#bundled-lifecycle-campaign).

The catalog marks **19 of 47 variants implemented**; 28 remain unimplemented and explicitly not-run. Smoke stays frozen at the original ten IDs. The original 13 variants have prior passing local macOS evidence across separate invocations, including the coordinated manual switch-away case. Earlier failures remain retained, and source hashes vary. This is not a single clean smoke aggregate, full-matrix PASS or common-source qualification run. L05 results verify expected-incomplete termination, not graceful cleanup.

The six replacement-foundation cases have approved exact contracts and completed portable implementation. They are `l06-old-incarnation-replay`, `l07-completion-loss`, `l07-destroy-during-create`, `l08-reopen-frontend`, `l08-reopen-native` and `l09-before-create`. All six are automatic exact-ID cases. Four require graceful exit code 0. The two L07 creation-negative cases require expected-incomplete exit code 2 and scratch retention. **These six have no desktop execution approval or evidence. No desktop launch occurred for this addition.** Native and JavaScript validators independently check multiple lifetimes. The report root and trace schemas are unchanged.

The fixture uses no registry, real feature host or manuscript data. Qualification remains false, and the full selector cannot PASS. Renderer-crash triggering, actual creation refusal, later Show races, platform-native Quit/Reopen, complete navigation evidence and minimum-version/architecture coverage remain gates. Production integration, broader desktop campaigns, VM execution and new privileges remain separately gated. Manual reruns require coordination.

## W8. Typed contract and first implementation slice

**Status: owner-approved and implemented as bounded internal submodels.** W8's typed frames, ID representations and first implementation scope are approved. Actual native hooks, hidden execution and platform behavior remain unverified; model approval is not platform evidence.

### Scalar and envelope types

Use a distinct Rust newtype for each native-issued ID role in W2, represented on the wire by exactly 32 lowercase hexadecimal characters. A valid encoding is not a valid caller or an issued record. Newtype construction from JSON must never mint native authority. The same encoding may be used for action/fence identifiers, but their types remain distinct.

Use a checked `Counter` with canonical nonnegative decimal serialization through `i64::MAX`, rejecting leading zeros, signs, fractions and numeric JSON values. New client action sequences start at 1; high-water marks can be 0. Counter exhaustion refuses new work, not cleanup or exit. Local host activation IDs are a separate bounded opaque UTF-8 string, at most 128 bytes, not native-issued IDs. Do not parse the host's current `command-component-activation-…` spelling as an authorization rule.

Use camelCase field names and lower-camel-case operation tags. Result, reason and lifecycle-state enum strings use lower-kebab-case. The fixed component enum serializes as `editor-integration` or `basic-menu`; it maps to the exact package/component pairs in the shared descriptor, not new package identities. Policy remains `automatic` or `manual`.

Initial attachment is `{ version: 1, operation: { kind: 'attach', catalog } }`, with an independently supplied event sink and actual native caller. `catalog` uses the closed shared descriptor type from T2. Bound frames have exactly `{ version, service, document, attachment, operation }`. Actual native caller/role is never a JSON field. Reattachment names the surviving service/document through a trusted native caller and replaces only its event association; it must not reconstruct a host from serialized data.

### Workspace operation fields

The following table supplies fields inside the operation, in addition to `kind`. All listed fields are required unless explicitly nullable. Unknown fields reject. This is an approved internal protocol, not registered Tauri commands.

| Kind              | Fields                                                                                                                                                                                                               |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `observe`         | `observation` as defined below.                                                                                                                                                                                      |
| `review`          | `request`: one of `{ kind: 'choice', component, enabled }`, `{ kind: 'retry', target }`, or `{ kind: 'policy', policy }`. `enabled` is boolean. `target` is the native-issued exact-instance handle from status.     |
| `confirm`         | `review`, `sequence`, `consent` boolean. The retained review supplies effects and freshness; no edit list is accepted.                                                                                               |
| `cancelReview`    | `review`. It may cancel that review's unadmitted preparation, never its admitted operation.                                                                                                                          |
| `result`          | `sequence`.                                                                                                                                                                                                          |
| `resultAck`       | `sequence`, `resultVersion`.                                                                                                                                                                                         |
| `status`          | No additional fields.                                                                                                                                                                                                |
| `prepareAck`      | `action`, `executionSequence`, `fence`, `generation`, `accepted` boolean.                                                                                                                                            |
| `applied`         | `action`, `executionSequence`, `deliverySequence`, `fence`, `sourceRevision`, `report`.                                                                                                                              |
| `statusAck`       | `deliverySequence`.                                                                                                                                                                                                  |
| `renew`           | `challenge`, `requestSequence`; only the exact outstanding renewal can extend start permission.                                                                                                                      |
| `reconcileAction` | `action`, `executionSequence`, nullable `consumed` record, current `observation`. A missing record cannot authorize re-execution.                                                                                    |
| `closeDecision`   | `request`, `decision: 'accept'` and `documentGeneration`, or `request` and `decision: 'cancel'`. Accept is sent only after the app-owned adapter resolves document loss and holds the required local mutation fence. |
| `closeStatus`     | `request`. This resolves lost close-acceptance responses without retrying acceptance.                                                                                                                                |
| `cleanupAck`      | `attempt`, `fence`, `documentGeneration`, `outcome: 'complete'` or `'failed'`, nullable bounded `diagnostic`. It is a trusted application report, not native destruction evidence.                                   |

A separate reconnect entry accepts `{ version, service, document, operation: { kind: 'reattach' } }` from the same native-registered surviving document plus a new event sink. It returns a fresh attachment and synchronization requirements. It grants neither component starts nor old review authority. The first attachment may be repeated after response loss only while the native registration is still initializing, before a live host has been registered. Live documents must use reattachment and their retained host.

`observation` has `generation`, `sourceRevision`, `planningCurrent`, `recorderHealthy`, `entered`, `executionHighwater`, nullable `ownedExecution: { action, executionSequence }`, and named `editorIntegration`/`basicMenu` instance records. Each instance has `status: 'inactive' | 'active' | 'failed'`, nullable local `activationId`, `history: { blocked, setup: 'not-run' | 'succeeded' | 'failed' }`, and its bounded `unavailableRequiredPublications` list. Only Basic Menu can report the fixed `editor` alias, with the exact provider activation ID. No arbitrary slot, window, project or dependency population is accepted.

An applied `report` has required `editorIntegration`, `basicMenu`, `complete` and `diagnostics` fields. A component outcome record contains `outcome` and nullable `activationId`. Its outcome is `unchanged`, `started`, `stopped`, `blocked`, `setup-failed`, `departed` or `unfinished`. The ID names the activation affected or attempted, not necessarily a currently active instance; Stopped may name an activation that has ended. Native validation compares it with the retained execution and current observations. Diagnostics have exactly three nullable text fields: `global`, `editorIntegration` and `basicMenu`, each subject to W5's byte bound. A consumed-execution record has `action`, `executionSequence` and `report`. A report cannot stand in for a complete current observation or discharge a different action.

### Replies, events and native-only evidence

Bound replies contain exactly `version`, `service`, `document`, `attachment` and `body`. Events additionally contain `deliverySequence`. A refused initial attach has only `version` and its refused `body`, because no ready service binding may exist. Matching header strings are correlation data, not new authority.

Use a closed reply enum: `attached`, `status`, `review`, `receipt`, `expired`, `notReserved`, `acknowledged`, `renewed`, `close`, and `refused`. `acknowledged` is the small control reply for a validated report/ACK that does not itself need a status snapshot. A `renewed` reply echoes `requestSequence` and supplies the next challenge and remaining lease duration; a delayed reply never resets the original request-based deadline. A `close` reply binds `request`, phase, nullable accepted document generation/cleanup attempt, bounded diagnostic and current Quit/Reopen intent. It is subject to the smaller control-reply cap. `refused` carries a typed reason such as Busy, Stale, Invalid input, Limit exceeded or Unavailable plus a bounded diagnostic. It does not invent a durable failure for an already-admitted action; that outcome belongs in its receipt. `notReserved` is only the observation described in W5, not a guarantee about delayed requests.

An attached body contains `saved`, named nullable `instanceTargets`, `highestReservedSequence`, nullable `nextSequence` and required native-issued `renewalChallenge`. Both initial attachment and reattachment supply a fresh challenge for that attachment. Attachment alone grants no start permission; complete synchronization and a matching renewal are still required. `saved` has exactly `revision`, `editorEnabled`, `menuEnabled` and `blockedActivationPolicy`; native stamps, registry namespaces and database keys remain native-only. The outer reply supplies service/document/attachment identities. Instance handles are absent until the relevant current host observation exists. A review reply contains its native ID, source/live versions, expiry duration and read-only semantic effects/required consent. Typed plan projections remain closed to two components and at most two choice edits. Final planner projection types must reuse the existing semantic fields, not accept arbitrary JSON plans from the frontend.

A receipt contains `sequence`, `resultVersion`, `admission`, `durable`, `runtime` and bounded diagnostics. Admission distinguishes Preparing, Admitted and terminal Not admitted. Durable distinguishes Not attempted, Not needed, Pending, Saved with revision, Conflict, Known failed and Unknown with transaction/completion kind. Runtime distinguishes Not attempted, Pending, Complete and Unfinished, with the exact component outcomes. Every state transition preserves the W4 cutoff and never rewrites a confirmed result because a later read or delivery failed.

Ordinary native events share service/document/attachment and delivery-sequence binding. Prepare/release/execute bind action, execution sequence, fence and expected generation. Execute also carries confirmed source revision, exact per-component work and Retry allowances. A Release cannot clear a stronger shutdown/invalidation gate. Native `Destroyed`, creation failure/uncertainty, actual Close/Quit/Reopen intent, registry invalidation and native-drain completion enter through typed non-serializable host events only.

The independent shutdown role uses typed Connect/Status/Keep waiting/Prepare force/Cancel force/Confirm force operations bound to its actual native registration and current cleanup attempt. Confirm force requires the exact live token and warning version. These operations cannot claim document-loss acceptance or native destruction. Exact Tauri command names and permission files are part of later wiring, not the internal model.

### Implemented first slice and remaining integration

[`src-tauri/src/plugin_management/`](../../src-tauri/src/plugin_management/) groups pure internal submodels separately from registry storage:

- [`primitives.rs`](../../src-tauri/src/plugin_management/primitives.rs) defines role-specific typed IDs, checked counters and the injected monotonic `Clock`.
- [`authority.rs`](../../src-tauri/src/plugin_management/authority.rs) models actual native caller capabilities outside JSON. Registration, attach, reconnect and challenge-bound renewal preserve document identity and the start lease. Parsed IDs cannot construct a caller capability. No actual WebView is registered by this slice.
- [`capacity.rs`](../../src-tauri/src/plugin_management/capacity.rs) implements owned reservations released on drop (RAII). It protects 224 KiB of the 1 MiB payload budget and separates four ordinary calls from eight lifecycle/control calls. One control call may retain a full status/result reply through the shared additional reservation. Accounting remains a submodel, not an assembled transport memory guarantee.
- [`wire/`](../../src-tauri/src/plugin_management/wire/) implements the closed typed codec and catalog validation. It rejects unknown, duplicate and missing fields, requires explicit nullable fields, and enforces depth, collection and byte caps. Encoded and decoded reservations remain separate.
- [`planner/`](../../src-tauri/src/plugin_management/planner/) implements the shared private semantic core and typed bundled adapter described below.
- [`receipts/`](../../src-tauri/src/plugin_management/receipts/) implements one explicit/system execution lane, retained review and preparation bookkeeping, the native admission cutoff and separate admission/durable/runtime dimensions. Result versions, exact-version ACKs, retention and retired sequences prevent replay. Unresolved execution remains pinned independently of completed receipt retention.
- [`lifecycle/`](../../src-tauri/src/plugin_management/lifecycle/) implements native-evidence transitions and typed effects for close decisions, cleanup, drain, destruction, staged replacement, Reopen and Quit. Completions bind the owner, attempt and relevant generations. Tests simulate effects; the models execute no effects.

Review found that reconciliation could accept a consumed-execution report before Execute had been issued. Reconciliation now requires a recorded execution delivery and a durable Saved or Not needed result before accepting that report. Four regression tests cover this correction. Missing evidence cannot manufacture processing or authorize setup replay.

The bundled planner is pure. Its native caller supplies a validated fixed `wire::Catalog`, a coherent `BundledManagementRead`, a fresh complete `wire::Observation` and current native-issued `InstanceTargets`. The retained `Capture` keeps the original service-bound `EnablementStamp`, observation and handles. `validate_current` compares that acquisition tuple with newly supplied current inputs. The adapter rejects stale, unhealthy, busy, incomplete or malformed inputs. It neither acquires registry state nor authenticates the caller that supplies issued handles.

`preview` returns `ReviewPlan` with typed `wire::Plan`, `wire::Work` and `WriteIntent`. Choice intent always contains a nonempty batch, even for an accepted no-op, so a later registry save can advance the shared revision. Required-provider edits stay in the same batch. Retry has no write intent and grants retry only within the exact requested instance's enabled required closure. Policy review describes only the policy write. It has no runtime actions; a later system recheck must acquire the saved policy and its new revision. `recheck` returns `SystemPlan` without a write intent or explicit Retry grant.

[`semantic.rs`](../../src-tauri/src/plugin_management/planner/semantic.rs) exposes only a private `pub(super)` entry point. Its `serde_json::Value` graphs are an internal representation constructed by adapters, not a public JSON input path. The fixture's [`enablement_planner.rs`](../../prototypes/application-integration/src-tauri/src/enablement_planner.rs) still performs strict snapshot/artifact capture and request validation before calling that same core. The fixture build script fingerprints the exact extracted semantic source to retain source attribution.

These models and the planner add no Tauri commands, real window hooks, production registry opening or frontend mutation fence. Existing N1–N6/T1–T2 storage APIs and normal application behavior remain unchanged. The internal owner below adds registry operations and request dispatch. Production event delivery and application assembly remain subsequent work under the approved responsibility boundary.

Model-test coverage includes the closed field shapes, maximum encoded/decoded reservations, duplicate/changed requests, receipt acknowledgement/expiry, released preparation, startup/system versus explicit execution ownership, stale/foreign completions, unknown outcomes, close cancellation/lost acceptance, distinct cleanup/drain/destruction evidence, and Close/Quit/Reopen races. No test adapter may turn missing evidence into success. The preceding W8 slice passed 83 focused model tests locally. The bundled adapter adds native input, capture, choice, Retry, policy and revision regressions. Independent TypeScript parity compares complete plan, ordered work and write-intent projections. Verified results and remaining integration checks are recorded in the [cumulative changelog](change-log.md#durable-bundled-plugin-planning). Full-suite validation remains deferred as requested.

Normal app startup, real Tauri commands, external loading and storage publication remain disabled until their separate contracts and evidence gates pass. The owner has deferred full-suite validation and pre-existing test/typecheck cleanup until the end; focused tests still accompany each implementation slice.

Run the focused model tests from the repository root:

```sh
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib plugin_management
```

For adapter, fixture and independent parity commands, see [bundled native planner checks](../../CONTRIBUTING.md#bundled-native-planner-checks). The Node parity runner explicitly invokes the ignored Rust reference-input test; an ordinary Cargo run does not execute it.

[`src-tauri/src/lib.rs`](../../src-tauri/src/lib.rs) only declares the internal module. `run()` and its registered commands are unchanged. The internal owner below is not a production-ready broker. No window driver, frontend document-mutation fence or production integration is implemented. No native platform campaign has run for this slice.

### Internal management owner

[`owner/`](../../src-tauri/src/plugin_management/owner/) joins the authority, capacity, planner, receipt and lifecycle models. A native assembly supplies an already-ready, configured `RegistrySession`, a running Tokio runtime handle, a cloneable monotonic clock, an `IdSource`, platform and service/document IDs. Production registry opening and first creation are not supplied here. The ID source must issue fresh random 128-bit values; tests use deterministic IDs.

The assembly calls `register_workspace` before creating the actual workspace. It retains the returned native capability and supplies it separately from request JSON. `attach` starts a coherent read. `poll` processes tagged database completions without awaiting a database operation or holding a mutex. `take_reply` and `take_event` transfer bounded encoded deliveries and their reservations to an external transport. Dropping a delivery is not an application ACK. Complete observations must be synchronized, and renewal must succeed, before managed start admission. The assembly explicitly requests startup or prerequisite rechecks.

Review and preparation reacquire the original registry service. Admission requires the retained stamp, observation, targets and generation to remain current. Choice and policy writes run in an owner-retained task. Caller, dialog or transport loss cannot cancel an admitted save. Preparation expiry before admission records a refusal and cannot issue a write from an old copied intent. Confirmed Saved outcomes remain reportable even if runtime processing is unfinished. Completion uncertainty alone does not poison the service. It blocks automatic rechecks until a fresh explicit action establishes recovery; the owner never replays the uncertain write.

Native close and shutdown methods return typed window/host effects. They do not execute those effects. Host cleanup, registry drain, other native obligations and exact window destruction remain separate evidence. `shutdown_registry` requires the existing cleanup attempt and finished management operations. Its task, tagged completion and terminal result remain owned when a waiter is cancelled. Successful registry shutdown proves only that registry obligation; an external native driver must still establish other drain obligations before reporting `NativeDrain` success. Control events can bypass a blocked, discarded ordinary status without delivering the older sequence afterward.

### Renewal bootstrap and protected full reads

**Approved and implemented.** Initial attachment and reattachment return the required `renewalChallenge` in the closed attached body. The workspace uses it for its next renewal request. Reconnection replaces the attachment and challenge, not the host or action history. Old attachment frames and old challenges cannot renew permission. A renewal still checks the exact request sequence and challenge, and returns the next challenge. Receiving an attachment reply does not establish synchronization or authorize starts.

Workspace `status` and `result` requests share one protected full-read slot. They retain the 4 KiB request cap and may return up to 32 KiB without truncating semantic fields or diagnostics. The slot uses one of the eight lifecycle/control call slots and an additional 64 KiB reservation for encoded and decoded reply representations. This raises the protected reserve to 224 KiB and the conservative simultaneous reservation total to 976 KiB. The overall limit stays 1 MiB. Other small control replies and all small control events remain capped at 4 KiB.

The reservation is acquired before typed request decoding. It follows the encoded reply into the caller's `Delivery` until that delivery is dropped. A second status or result request receives Busy while the slot is held; no read queue is created. Small cleanup and ACK calls can still use the remaining control-call slots when ordinary capacity is full. A result ACK acknowledges the receipt version; it does not release a still-owned transport delivery. Failed parsing, caller checks or encoding release the call and full-read reservations without changing receipt outcomes.

No production transport or desktop campaign is authorized by this internal implementation. Its source and focused checks are recorded in the [cumulative changelog](change-log.md#durable-bundled-plugin-planning).

## Source entry points

- [Durable storage, acquisition and approved behavior](enablement-bundled-durable-review.md).
- [`enablement_wire.rs`](../../prototypes/application-integration/src-tauri/src/enablement_wire.rs) and [`enablement_broker_operations.rs`](../../prototypes/application-integration/src-tauri/src/enablement_broker_operations.rs): fixture wire, capture, preparation and receipts; larger fixture limits and artifact assumptions are not adopted automatically.
- [`enablement_campaign_windows.rs`](../../prototypes/application-integration/src-tauri/src/enablement_campaign_windows.rs), [`commands.rs`](../../prototypes/application-integration/src-tauri/src/commands.rs) and [`policy.rs`](../../prototypes/application-integration/src-tauri/src/policy.rs): native registration, actual caller checks and lifetime tracking.
- [`enablement_campaign_lifecycle.rs`](../../prototypes/application-integration/src-tauri/src/enablement_campaign_lifecycle.rs), [`shutdown.rs`](../../prototypes/application-integration/src-tauri/src/shutdown.rs) and [`shutdown_window.rs`](../../prototypes/application-integration/src-tauri/src/shutdown_window.rs): fixture drain, replacement and independent shutdown presentation. These do not establish awaited production frontend cleanup.
- [`src-tauri/src/lib.rs`](../../src-tauri/src/lib.rs) and [`src/routes/+page.svelte`](../../src/routes/+page.svelte): current application entry points; no native management protocol is connected.
