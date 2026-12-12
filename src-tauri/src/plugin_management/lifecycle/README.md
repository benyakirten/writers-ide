# Close, cleanup and reopen model

This directory implements the approved W6–W8 lifecycle model in Rust. It is internal and transport-independent. The [protocol review](../../../../docs/plugins/enablement-bundled-protocol-review.md#w6-close-hidden-cleanup-and-reopen-state-machine) describes the approved behavior. The review records owner approval of W8 and the implemented bounded internal slice.

`Lifecycle` owns serialized state transitions. It uses the parent module's typed IDs, checked counters and injected monotonic `Clock`. It returns typed `Effect` values. It does not execute effects. `Completion` and `NativeEvidence` are host-call types, not deserializable protocol messages. The wire module remains responsible for transport validation. This model does not register Tauri commands, open a registry or change normal application startup.

## State and evidence

A native close request pauses new management actions and retires unconfirmed reviews. The editor stays visible while the app-owned document-loss adapter obtains consent. Acceptance requires the exact owner, request, attempt, fence and document generation. The adapter must hold the matching mutation fence before reporting acceptance. A changed generation requires a new decision. Cancellation releases only that request's fence. Starts remain paused until a fresh capture arrives, and invalidation can keep them paused.

Acceptance owns cleanup even if its response is lost. `close_status` queries the retained request without accepting it again. A timeout does not unlock the document. Repeated acceptance or close requests do not dispatch another disposal.

Graceful release requires three independent facts:

1. The application reports awaited, dependent-first host cleanup for the exact accepted tuple.
2. The native driver reports successful drain for that tuple. This includes admitted saves and result delivery obligations, settings shutdown, registry shutdown and location release.
3. A native hook confirms destruction of the exact registered incarnation.

The model requests native drain after host cleanup. It requests destruction after drain. A successful destruction request is not destruction evidence. Unexpected destruction preserves missing cleanup and drain obligations. Failed barriers retain ownership. Time never converts failure or missing evidence into success.

Cleanup requests hide immediately after acceptance. Independent status is requested after five seconds, or immediately on failure or Reopen. The five-second interval is not a force deadline. Status registration is a native-only operation. Force requires an accepted close, the registered status caller and the exact live warning token and version. The token expires after 30 seconds. Keep waiting and Cancel force revoke it. Force reports unfinished termination without marking any missing barrier complete.

## Replacement and Quit races

Reopen coalesces one intent. Accepted Quit clears that intent and cannot be downgraded by Reopen. macOS enters Idle after graceful last-workspace cleanup. Windows and Linux request exit unless reopening. Explicit Quit requests exit on every platform. A native programmatic-exit callback must consume the exact one-shot `ExitPermit`; it must not infer Quit from an exit code or window count.

`ReplacementReady` asks the native driver to reserve a fresh incarnation. Before calling `register_replacement`, the driver must issue fresh service/document identities and install lifetime tracking. Creation remains hidden and mutation-fenced. Admission does not authorize component starts. Only a successful Show completion makes the replacement current. Create, Admit and Show progression each rechecks intent. All replacement completions bind the predecessor's cleanup tuple and the replacement's owner and initial generation.

Quit during creation waits for its outcome before requesting destruction. Quit during admission prevents Show. Both paths retain the registration until native destruction is confirmed. Partial or uncertain creation retains the registration and blocks another creation. It does not claim successful cleanup or automatically retry.

A dispatched Show may already have exposed new writing. Quit racing that effect waits for its result. If Show succeeds, `RequestCloseForShownReplacement` asks the native issuer to call `native_quit` with a fresh close tuple for the new document. The new editor needs its own loss decision. Failed or uncertain Show retains ownership and does not allow Force under the predecessor's acceptance. A driver must not report successful Show when it cannot establish the new document's identity and visibility.

Once a replacement is shown, the predecessor's close record is retired. Its completions and native destruction events cannot release the replacement. `owner()` describes the current workspace owner. `replacement()` separately exposes an in-progress native reservation, including uncertain creation.

## Driver requirements and remaining gates

The native adapter must veto user close and exit callbacks synchronously, before requesting model transitions. Actual Close, Quit and Reopen intent must come from native hooks. Only native code may report creation outcomes, native drain, registry invalidation, document uncertainty or destruction. Workspace transport can report only authenticated application evidence such as a close decision or host cleanup ACK.

Effects are instructions to a serialized driver, not transferable authorization. The driver must discard stale work and check current model state before performing a delayed effect. In particular, an old Admit or Show effect must not run after Quit has invalidated its stage. A created or admitted replacement has no start permission. Native labels must remain unique across incarnations. The native issuer, not parsing an ID, provides identity freshness and caller authority.

Production document-loss adaptation, editor mutation fencing, controlled loading/navigation and window-driver integration remain unimplemented. The separate [approved fixture plan](../../../../docs/plugins/bundled-lifecycle-fixture-plan.md) defines the next native checks. Its lab design and implementation are approved. The ten-case smoke infrastructure is implemented in the prototype. The approved three-case recovery/hidden-progress extension also has native, frontend and portable-validator code. Its approved [status-readiness notification](../../../../docs/plugins/bundled-lifecycle-fixture-plan.md#manual-status-readiness) is implemented, including the manual confirmation path. The approved six-case replacement foundation is also implemented with portable checks only. The catalog marks 19 of 47 variants implemented; 28 remain unimplemented and explicitly not-run. The original 13 variants have prior passing local macOS evidence across separate invocations, including the coordinated manual switch-away case. The six new cases have no desktop execution approval or evidence; no launch occurred for this addition. The fixture driver executes shared model effects with a generated-text gate, synthetic consumer/provider callbacks and a native sentinel. It opens no registry and does not certify real host cleanup or manuscript preservation. Its reports retain `qualification:false`, and the full selector cannot PASS. See the [native/frontend contract](../../../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/FRONTEND.md) and [commands with prerequisites](../../../../prototypes/application-integration/README.md#bundled-lifecycle-campaign).

Local macOS smoke execution was approved and attempted. All ten implemented smoke variants have passing local macOS evidence across separate invocations. L05 results verify expected-incomplete exit code 2 and process-tree cleanup while retaining unfinished ownership; they are not graceful cleanup. Earlier failures remain retained, and source hashes vary across fixes. This is not a single clean smoke aggregate or full 47-variant matrix PASS. The [approved six-case contract](../../../../docs/plugins/bundled-lifecycle-fixture-plan.md#approved-exact-replacement-contract) preserves the model API. The fixture now attributes native callbacks per registered label, rechecks queued requests, separates hidden creation/readiness/admission/Show/start, and validates each lifetime independently. Predecessor status becomes read-only and must actually be destroyed before child starts. At most two workspace and two status records are retained, with at most one live or reserved window of each role. Child readiness does not restart the 120-second case deadline. Actual creation refusal and later Show races remain unimplemented. Further execution and expansion remain separately gated; manual reruns require coordination. Physical close and CPU-stall Keep waiting require coordinated manual actions. Full desktop campaigns, VM execution and new privileges remain gated. The stall run supplies bounded local evidence that status became ready and acknowledged Keep waiting during the workspace stall. It does not qualify all hidden-progress conditions, native hooks or platform configurations. Renderer-crash triggering, native Quit routing, complete navigation evidence and minimum-target coverage remain gates. The model intentionally has no recovery shortcut for an uncertain Show or an unresolved failed barrier. Such states retain ownership rather than manufacture consent or completion.

## Focused validation

Run from the repository root:

```sh
cargo test --manifest-path src-tauri/Cargo.toml plugin_management::lifecycle
```

The command selects lifecycle tests in the application crate without enabling application integration. Verified focused model results are recorded in the [cumulative changelog](../../../../docs/plugins/change-log.md#durable-bundled-plugin-planning). Tests simulate effect completion. They cover generation and fence mismatch, cancellation versus acceptance, response loss, missing barriers, failure retention, force expiry and role checks, stale owners and attempts, counter exhaustion, platform finalization and Quit races at replacement stages. These tests are not evidence about real native hooks, hidden WebViews or database durability.
