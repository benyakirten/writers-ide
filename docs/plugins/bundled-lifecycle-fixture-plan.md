# Bundled lifecycle fixture: approved design and implementation status

## Status and decision

**Design, lab bounds and fixture implementation are approved. The original 24 variants have passing local macOS evidence across separate invocations.** The latest approved sequence reran the six replacement-foundation cases, then ran the five L09 Quit-race cases. All 11 passed sequential exact-selector runs without runtime code changes or retries. Eight verified graceful exit code 0 and scratch removal. `l07-completion-loss`, `l07-destroy-during-create` and `l09-show-uncertain` verified expected-incomplete exit code 2 with retained scratch, not graceful cleanup. Native report assertions and supervisor process-tree cleanup were verified for all 11.

The latest 11 have desktop evidence for their tested pre-L10 source snapshot, not the current L10 implementation. They share one native/frontend source-hash pair, but have distinct rebuilt executable hashes; they are not one binary artifact. The older 13 results, including the coordinated manual switch-away case and expected-incomplete L05 cases, remain historical evidence with varying source hashes. Three earlier failed cases remain retained. This is not a single clean smoke aggregate, full 47-variant matrix PASS or common-source 24-variant run. Qualification remains false. The five-case desktop authorization is consumed and complete. No further execution, production integration, VM execution, new privileges or changes to normal application behavior are approved.

The [management protocol](enablement-bundled-protocol-review.md#w6-close-hidden-cleanup-and-reopen-state-machine) already approves the close, cleanup, Quit and Reopen behavior. The internal management owner and its real-registry tests are implemented. They do not prove that real Tauri windows provide the evidence those rules need.

The approved assembly is a separate, opt-in lifecycle campaign inside the existing application-integration prototype. Existing campaigns and the argument-free default are unchanged. The local macOS smoke authorization does not extend to full desktop campaigns or other targets. Further manual execution needs coordination. The full matrix below remains required; the implemented smoke subset does not complete it.

The shared catalog contains **47 variants**. The original ten-variant smoke subset is unchanged. The approved three-case extension is implemented in native code, fixture pages and portable validators, including the manual readiness notification. The exact six-case replacement, five-case Quit-race and [two-case L10 contracts](#approved-exact-last-window-and-fixture-quit-contract) below are approved and implemented. Full portable integration checks for L10 passed; see the [cumulative validation record](change-log.md#durable-bundled-plugin-planning). Neither new case is approved for desktop execution or has been run on desktop. All five Quit-race cases passed in the latest approved local macOS sequence above. Portable integration checks, including L10, passed; see the [cumulative validation record](change-log.md#durable-bundled-plugin-planning). The catalog marks **26 variants implemented**; **21 remain unimplemented and explicitly not-run**. All six replacement-foundation variants passed separately approved sequential local macOS exact-selector runs without runtime code changes or retries. The automatic `l02-lost-reply` and `l04-hidden` cases were separately approved and passed local macOS desktop validation. The manual `l04-other-application` case was then separately approved and passed a coordinated local run. The original 13 variants have prior passing local evidence across invocations, not one full-matrix or common-source qualification run. Together with the latest 11 results, there are now 24 distinct passing variants across invocations. Only the latest 11 share a tested pre-L10 source snapshot; they do not validate the current L10 implementation. This is not a single clean smoke aggregate, full-matrix PASS or common-source run. Three earlier failed cases remain retained. Smoke IDs remain `l01-cancel`, `l01-stale`, `l01-window-control`, `l03-fast`, `l05-failure`, `l05-pending`, `l05-stall`, `l06-front`, `l06-native` and `l06-destroy`. Physical close in `l01-window-control` and Keep waiting during the CPU stall in `l05-stall` require manual actions. The full selector cannot PASS while required variants remain not-run. Reports retain `registryUsed:false`, `realHostCleanup:false` and `qualification:false`.

## Purpose and limits

The campaign tests native lifecycle hooks, hidden browser progress, independent shutdown presentation and exact window ownership. It must establish these facts before production window integration:

- Close and exit requests can be vetoed before the native callback returns.
- Required document-loss decisions finish while the workspace remains visible.
- Accepted cleanup can progress while its workspace is hidden.
- A status window is usable without a responsive workspace document.
- Frontend cleanup, native drain and exact window destruction remain separate evidence.
- Reopen waits for cleanup, and explicit Quit takes precedence at replacement boundaries.
- Unapproved navigation cannot replace the document or obtain fresh management authority.

This fixture is deliberately plugin-free. It tests awaited synthetic frontend cleanup and a native asynchronous sentinel, not real plugin-host disposal, SQLite shutdown or location-lease release. Its report must disclose those limits. It must not report `registryDrained: true`, real-host cleanup success or production qualification. The later frontend/transport integration must test those actual obligations separately.

No manuscript files, installed packages, real app-data paths, external resource loading, native plugin services or storage publication participate. No database is opened or seeded. A fixture timeout never changes the production cleanup policy.

## Approved assembly

The implementation uses the existing [packaged runner and platform preflight](../../prototypes/application-integration/README.md#packaged-campaign) for artifact selection, process containment and owned report directories. Its exclusive selectors are `--lifecycle=smoke`, `--lifecycle=all` or `--lifecycle=<exact-id>`. Smoke selects the ten implemented variants, including both manual variants. Do not combine selectors or add lifecycle runs to existing CI jobs without separate approval. See the [fixture commands and manual steps](../../prototypes/application-integration/README.md#bundled-lifecycle-campaign) for prerequisites. Local macOS smoke execution was authorized, and all ten implemented variants have passing evidence across separate invocations. The approved three-case extension and its manual readiness notification are implemented. The six replacement-foundation cases also have completed approved implementation and passed separately approved sequential local macOS exact-selector runs without runtime code changes or retries. Further expansion or desktop execution is not automatically approved. Coordinate manual steps for any rerun. Full desktop campaigns remain separately gated.

The [native/frontend contract](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/FRONTEND.md) defines the fixed pages, native caller checks, closed messages, manual flags and evidence ordering. The frontend and native driver implement that fixture-only contract. They do not implement the production document-loss adapter.

The campaign has two fixed-entry documents:

1. **Disposable workspace.** A plain textarea contains generated test text. An application-owned generation counter records fixture edits. A loss-decision panel offers Cancel or Discard test text and close. There is no Save control because this fixture has no manuscript persistence. Acceptance closes the fixture's mutation gate and checks the exact generation.
2. **Shutdown status.** A separate plugin-free document offers Keep waiting and the warning/confirmation steps for Force quit. Its native authority is distinct from workspace authority. It cannot accept document loss, report workspace cleanup or assert native destruction.

Audit both import graphs. Neither may import feature plugins, the component host, the production editor or the existing settings/enablement workspace. The textarea gate tests only the fixture document. It does not validate ProseMirror transactions, composition, commands or the future production mutation fence.

Reuse the shared [`Lifecycle` model](../../src-tauri/src/plugin_management/lifecycle/mod.rs), not a second close algorithm. A thin fixture driver translates real native events and authenticated application reports into model inputs. It executes window effects outside serialized state transitions. Native close/exit hooks veto synchronously before passing intent to that driver. No lock spans a browser callback, window API or asynchronous wait.

Reserve a fresh document/incarnation and unique native label before every creation. Install global lifetime tracking before creating any window. Keep uncertain creations registered. A fixed URL or a label lookup alone is not document identity. Never reuse a label within the invocation.

The driver owns two cleanup barriers:

- Await a fixed consumer cleanup callback, then a fixed provider cleanup callback in the disposable frontend. These callbacks use controlled asynchronous work and explicit completion reports.
- Separately await an owned native asynchronous sentinel. Its completion certifies only that sentinel, not a registry, settings owner or operating-system resource outside this fixture.

Only then request destruction and wait for the exact native `Destroyed` observation. Sending an effect, an empty Active list, `pagehide`, a successful destroy request or heartbeat loss cannot complete any missing barrier.

## Real hooks and controlled faults

Every recorded stimulus has an origin. Keep these classes separate:

- **Native observation:** an actual platform callback or a checked native API observation, bound to its registered incarnation.
- **Application report:** authenticated evidence from one of the two fixed documents.
- **Fixture failpoint:** a native test gate that delays, drops or fails one named boundary.
- **Operator action:** a person uses an actual window control, application menu or Dock action.

A native failpoint may exercise missing evidence. It cannot manufacture a successful native observation. In particular, suppressing a creation completion after a real window is built is a delivery-loss test, not proof that Tauri itself returned an ambiguous builder error.

Use explicit barriers to place races before Create, Admit and Show. Do not rely on sleeps winning a race. Injected replay of a previously observed old-incarnation event is labelled a replay test; it is not reported as a naturally delayed OS event.

The source review must identify native Quit entry points. Test the fixture's explicit native Quit menu item and platform-native Quit routes separately. Do not classify `ExitRequested.code == None`, last-window count or a frontend string as explicit Quit. If the locked APIs cannot distinguish a required route, record an unresolved platform gate and request a decision. Do not introduce a platform-specific hook or change the product contract by assumption.

## Cases and required outcomes

Each independent variant runs in a fresh contained process. The twelve rows are case families, not a promise that all fault variants can safely share one process. All listed variants are required where the platform applicability rules below say they apply. These family IDs describe the full required matrix. Exact selectable variant IDs and implementation/manual flags are fixed in [`lifecycle-cases.json`](../../prototypes/application-integration/lifecycle-cases.json). The ten smoke IDs have prior desktop evidence. The three-case extension, six-case replacement foundation and five-case Quit-race slice below are implemented. The original 24 variants have local macOS desktop evidence across separate invocations, not one full-matrix or common-source run. The latest 11 share a tested pre-L10 source snapshot; the older 13 results have varying source hashes. The two [implemented L10 cases](#implemented-last-window-and-fixture-quit-slice) have no desktop authorization or evidence, and their full portable integration checks passed; see the [cumulative validation record](change-log.md#durable-bundled-plugin-planning). The remaining 21 variants are unimplemented and explicitly not-run and cannot contribute passing evidence.

| ID                                               | Stimulus and variants                                                                                                                                                                                                                            | Required evidence and success criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| L01 — Visible loss decision                      | Use native `close()` and, separately, the actual window close control with dirty test text. Cancel once. In another run, edit after an earlier generation was captured and submit that stale acceptance.                                         | The native callback records a synchronous veto. No hide, cleanup, destruction or process exit occurs while awaiting a decision. Cancel preserves text and the same document. Stale acceptance fails; only an exact newly fenced generation can accept. Fresh capture is required before management admission resumes.                                                                                                                                                                                                  |
| L02 — Accepted close and lost reply              | Accept an exact fenced generation. Suppress only the acceptance reply, then query retained close status. Submit duplicate acceptance and a later Cancel.                                                                                         | Exactly one cleanup attempt is owned. Hide follows native acceptance, not a request send. Status resolves the retained acceptance without accepting again. The mutation gate is not automatically reopened. Duplicate acceptance cannot dispose twice, and Cancel cannot undo accepted cleanup.                                                                                                                                                                                                                        |
| L03 — Fast hidden cleanup                        | Start fixed asynchronous frontend cleanup, accept close and hide. Complete both frontend callbacks and the native sentinel promptly.                                                                                                             | Frontend completion is observed after confirmed native hiding. Consumer finishes before provider. Native drain follows frontend completion, then destruction is requested and confirmed. If cleanup finishes before five native seconds, no exceptional status window is created. No automatic unhide is used.                                                                                                                                                                                                         |
| L04 — Slow hidden progress                       | Keep the accepted cleanup attempt alive for a 60-second hidden interval. Exercise a passive frontend timer continuation and a separately awaited IPC continuation. Switch to another application during the manual variant.                      | Workspace visibility stays false. Status is not requested before five native seconds unless failure or Reopen occurs. At the threshold, status creation is requested without workspace JavaScript driving it. Both continuation probes produce their exact bound reports while hidden. Record actual latency and focus/visibility observations. No heartbeat, script evaluation or extra probe traffic may be used to wake the workspace. Missing progress fails the tested configuration; it is not silently retried. |
| L05 — Failed cleanup and independent status      | Fail one awaited frontend cleanup callback. Separately leave a cleanup promise pending. Separately stall the workspace JavaScript thread for at most 15 seconds while native cleanup remains pending.                                            | Failure immediately requests status, even before five seconds. Pending cleanup never becomes successful by time. The actual status UI remains responsive during the CPU-stall interval; Keep waiting reaches native code and returns the same attempt. No workspace response may be required to create or operate status. A shared browser-process stall that blocks status fails this capability check.                                                                                                               |
| L06 — Separate barriers and exact destruction    | Hold frontend completion, native sentinel completion and native destruction delivery in turn. Also replay an old-incarnation destruction observation after a replacement has been registered.                                                    | Each held barrier independently blocks the next stage. `destroy()` returning success is recorded as a request result, not destruction. Replacement is refused until all three required barriers hold. An old tag cannot release a current registration. No report turns missing cleanup into success because the window disappeared.                                                                                                                                                                                   |
| L07 — Creation failure and uncertainty           | Exercise an actual creation refusal if the platform provides a reproducible safe one. Separately build a real hidden window and suppress its creation-completion delivery. Deliver destruction during creation in a controlled variant.          | The incarnation was registered before creation. A failed or missing creation result does not free uncertain ownership, start another workspace, grant starts or show a replacement. Destruction during creation cannot be missed. Synthetic delivery loss and actual API errors have distinct report origins. A platform-specific partial-creation failure remains unverified unless actually observed.                                                                                                                |
| L08 — Reopen during cleanup                      | Submit several native Reopen intents while frontend cleanup or native drain is held. Release barriers, confirm destruction and complete replacement.                                                                                             | One pending Reopen intent is retained. Status is requested immediately. No second workspace or host starts during cleanup. Exactly one fresh incarnation is created after successful barriers. Reopen never cancels accepted disposal. On Windows/Linux this uses a fixture-native action and does not establish a production open-intent source.                                                                                                                                                                      |
| L09 — Quit races with replacement                | At explicit driver barriers, request native Quit before Create, during creation, before Admit and before Show. Also request Quit while Show completion is pending, then test successful and uncertain Show outcomes.                             | Intent is checked before each effect executes. An unshown replacement gets no managed-start permission. A created replacement retains ownership until exact destruction. If Show actually exposes new writing, obtain a fresh visible loss decision for that document; the predecessor's consent cannot destroy it. Uncertain Show retains ownership and blocks another replacement.                                                                                                                                   |
| L10 — Last-window and explicit Quit behavior     | Close the last workspace normally. Separately use explicit native Quit. On macOS, also use Dock Reopen while cleanup is hidden and after entering Idle, and exercise Dock/application-menu Quit.                                                 | macOS normal close reaches Idle with no workspace or cleanup owners; the process can accept a later native Reopen. Windows/Linux normal close exits unless a Reopen intent won. Explicit Quit exits on every platform. The final programmatic exit consumes its exact one-shot permit and does not start a second shutdown. Actual native routes and fixture-native Quit intents are reported separately.                                                                                                              |
| L11 — Controlled initial document and navigation | Attempt reload before and after attachment, same-URL document replacement, redirect, history restoration, iframe navigation, popup and same-document fragment/history changes. Keep a text and document-instance sentinel.                       | Only the controlled initial workspace document may attach. Unconsented document replacement fails the document-preservation gate even if the replacement receives no authority. URL equality, a reused initialization script or page-load callbacks cannot mint a new lifetime. Same-document changes may be allowed only when survival is established. If a portable hook cannot distinguish frames or replacement, record the limitation rather than assuming safety.                                                |
| L12 — Unexpected loss and explicit Force         | Destroy the exact workspace natively before frontend cleanup. In separate runs, prepare Force before acceptance, cancel it, let a token expire after 30 native seconds, try a stale token and confirm one live warning from the status document. | Unexpected destruction retains missing frontend/native obligations and blocks normal replacement. Force is refused before document-loss acceptance and for foreign callers, stale attempts, cancelled warnings or expired tokens. A valid confirmation produces incomplete termination, never graceful cleanup or rollback. A process exit is not cleanup evidence. Actual renderer-crash detection is a separate required evidence gap described below.                                                               |

### Important interpretation rules

Five seconds is a visibility threshold, not a deadline for cleanup. A native scheduling delay may make the status window appear later. Record the threshold decision, creation and visible-ready times separately. Approved lab tolerances are below; they do not relax production behavior or promise real-time UI scheduling.

Hidden progress is evidence only for the recorded OS, browser engine, scheduling configuration and 60-second interval. It does not establish indefinite progress, behavior during sleep or all resource-pressure conditions. Do not add automatic unhide, periodic script evaluation or platform throttling changes to make a case pass. A throttling setting would need a separate reviewed configuration and its own report.

The L05 CPU-stall test is different from an unresolved promise. It must block actual workspace JavaScript for the bounded interval. Native watchdog and status processing must remain independent. Do not report a stalled promise as evidence that the status window survives a synchronous renderer stall.

## Renderer crash and navigation evidence gaps

Unexpected native destruction is directly testable without killing an arbitrary browser process. It is not a renderer-crash test. A real renderer-crash case requires an ownership-safe, engine-specific trigger and an observable signal in the locked dependency versions. Review that mechanism before implementing it. Do not terminate processes by browser name or assume every shared engine helper belongs exclusively to this fixture.

If no safe trigger or reliable lifetime signal is available, keep that portion of W7 unverified. A simulated transport disconnect or native `DocumentUncertain` input tests fail-closed handling only. It cannot satisfy the actual renderer-crash gate. Record this distinction in the aggregate report and block a claim of complete platform lifecycle qualification.

Navigation callbacks also require source review against the locked Tauri/Wry versions. The existing fixed-URL guard is useful code, not proof that every reload, frame or redirect is visible before document loss. A discovered gap returns to owner review. This campaign cannot approve automatic editor destruction or reload as a recovery shortcut.

## Approved laboratory bounds and supervision

These are laboratory bounds. W5 protocol limits and the application's no-automatic-force policy remain unchanged.

| Resource                      | Approved laboratory limit                                                                                                                                                                   |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Concurrent campaign processes | 1; do not run it alongside another disposable desktop campaign                                                                                                                              |
| Live windows                  | One current or reserved replacement workspace, plus one status window; never two admitted workspaces                                                                                        |
| Document data                 | At most 4 KiB generated text; no user-file reads, manuscript saves or registry initialization                                                                                               |
| Passive hidden interval       | 60 seconds; record actual elapsed time                                                                                                                                                      |
| Synchronous workspace stall   | At most 15 seconds, once per process                                                                                                                                                        |
| Native scheduling target      | Request due status on the next native scheduler tick; tick interval at most 100 ms                                                                                                          |
| Visibility observation bound  | Record failure if hide or due status does not become natively visible/hidden as applicable within 5 seconds of its request; no artificial tolerance for showing status before its threshold |
| Case deadline                 | 120 seconds after readiness and explicit arming; fixed setup bound of 30 seconds after process launch                                                                                       |
| Supervisor cleanup grace      | 10 seconds after case failure/exit; use existing process-tree containment and live-process verification                                                                                     |
| Report and trace              | At most 256 KiB JSON per variant and aggregate index; separate trace of at most 512 entries per variant, each at most 2 KiB encoded; overflow fails rather than dropping evidence           |
| Combined process output       | At most 4 MiB per variant process; preserve the failure reason when the bound is reached                                                                                                    |
| Repeat policy                 | One attempt per invocation, no automatic retry; later reruns have new IDs and retain earlier failures                                                                                       |

Allow at most 48 variant processes, sequentially, for the twelve families. The catalog fixes 47 exact IDs and their platform applicability. Changes to that matrix require review before desktop execution. Never reset a failed live lifecycle owner to run another variant. Normal completion releases the previous process before the next starts; expected incomplete termination follows the separate rule below. A Force confirmation is terminal for its variant.

The full platform invocation has its own 32-minute watchdog, excluding an explicitly separate build step. The per-variant setup, case and cleanup bounds do not extend that aggregate limit. Reaching either deadline fails the invocation and identifies all unrun required variants. A run may not pass merely because its implemented subset finished.

The supervisor may terminate a failed test process tree after the lab deadline. That is test containment, not the application's Force quit action. Deadline termination fails the case and never proves graceful cleanup. Some negative variants intentionally retain failed or uncertain ownership. Their predefined expected disposition may use an explicit runner stop only after all required negative assertions have been recorded. That disposition must be labelled expected incomplete termination, not graceful release, native Force confirmation or successful destruction of each WebView. An unsolicited stop, deadline expiry or missing final evidence never qualifies. Never act on an unrelated application or process. No Accessibility, administrator or OS-termination privileges are requested by this plan.

## Report and pass rules

The implemented closed native schema is `writers-ide.bundled-lifecycle/1`; the aggregate schema is `writers-ide.bundled-lifecycle-run/1`. Existing integration, shutdown, resource and enablement reports cannot satisfy this campaign. The validator checks catalog membership, bound assertions, origins, ordering, source hashes and expected termination. The aggregate retains not-run variants rather than turning the implemented subset into full-matrix success.

Retain:

- Invocation and case IDs, tested commit and dirty-source attribution, binary/frontend hashes and the exact shared lifecycle source inputs.
- OS build, architecture, Tauri/Wry dependency identity, browser-engine version when available, desktop backend and relevant scheduling configuration. An unavailable engine version is explicit, not fabricated.
- Whether each stimulus was an actual native callback, application report, native failpoint or operator action.
- Native monotonic sequence/time, service/document/incarnation, cleanup attempt, generation/fence and replacement-stage binding for each observation.
- Separate frontend-sentinel completion, native-sentinel completion, destroy-request return, actual destruction and process exit. Disclose that real host/registry cleanup was not exercised.
- Required assertions, observed timings, unresolved platform gates, bounded errors and supervisor cleanup outcome.

Use canonical decimal strings for native sequence counters and elapsed milliseconds, consistent with the shared scalar contract. The aggregate index references bounded per-variant evidence by relative path and hash rather than embedding all traces.

Frontend times and visibility reports are useful observations. They are not native destruction evidence. Native timestamps on received application reports establish receipt order, not a simultaneous lock across processes.

A case passes only when all its applicable assertions have direct evidence and its predefined termination disposition is verified. Normal cases require actual graceful completion and process-tree cleanup. A valid Force test, or a predefined negative variant stopped after proving retained ownership, can pass its expected-outcome assertion while reporting `gracefulCleanupComplete: false`. It must never be presented as graceful shutdown success. The schema fixes which variants may have that disposition; a validator cannot excuse an ordinary failed run by relabelling it afterward. Any missing callback, unexplained exit, budget overflow, wrong incarnation, duplicate/missing case, stale binary, timeout or supervisor cleanup failure makes the case fail.

Use distinct failed, unavailable and not-run results. Missing desktop prerequisites are unavailable with a nonzero runner result. An omitted manual step is not-run, not PASS. Platform-inapplicable variants are fixed in the schema: Dock actions apply only to macOS, and normal last-window termination expectations differ as stated in L10. They are not discretionary skips. Unverified crash or native Quit routing remains visible as a qualification blocker even if the implemented subset passes.

Keep logs and final evidence outside disposable scratch. Preserve failed scratch until ownership-safe cleanup is explicitly chosen. Do not log personal paths, manuscript content or secrets. Generated text is not user content.

## Platform coverage and execution order

1. **Portable infrastructure implemented.** Checks cover report validation, missing/reordered/forged evidence, strict case selection, bounded fault gates, process cleanup and both frontend import graphs. See the [cumulative validation record](change-log.md#durable-bundled-plugin-planning) for current passing portable results and their limits. Portable checks are not desktop evidence.
2. **Current local macOS evidence.** The original 24 variants have passing evidence across separate invocations. The original ten-case smoke set is unchanged. The latest approved sequence reran the six replacement-foundation cases, then ran the five L09 cases, without runtime code changes or retries. All 11 passed with verified native assertions and supervisor process-tree cleanup. Eight exited gracefully with code 0 and scratch removal. The two L07 cases and `l09-show-uncertain` verified expected-incomplete code 2 and retained scratch, not graceful cleanup. Only these 11 share a tested pre-L10 source snapshot; they do not validate the current L10 tree. They share one native/frontend source-hash pair but have distinct rebuilt executable hashes. The older 13 results are historical, and their source hashes vary. Three earlier failed cases remain retained. This is not a single clean smoke aggregate, full-matrix PASS or common-source 24-variant run. The five-case authorization is consumed and complete; no further execution is approved. Planning the remaining 21 cases and further evidence review require an owner decision. No automatic implementation or execution expansion is approved. Manual reruns require coordination. Do not run the entire application's deferred suites as part of this fixture.
3. **Complete current macOS matrix.** Run all cases and required native-action/manual variants. Use the actual close control, application-menu Quit and Dock Quit/Reopen. Programmatic `close()` and a fixture-native menu item do not replace those checks.
4. **Windows and Linux matrices.** Use the existing desktop preflight and containment. Windows requires a real interactive desktop and WebView2. Linux initially uses the runner's X11/D-Bus/WebKitGTK configuration; Xvfb results do not establish Wayland behavior. Use actual window controls and any required native application menu route. No tray or second-instance forwarding design is adopted.
5. **Minimum-version and architecture gaps.** macOS 13.3 remains a required target, not implied by a current macOS result. Record ARM64 versus x64 guest results separately. Do not substitute ARM64 VM evidence for the GitHub x64 matrix or treat a build-only CI job as a desktop campaign.

Missing access to a required target is reported honestly. It does not justify raising the minimum OS, relaxing the lifecycle rules or silently omitting a required route. Setup changes, VM execution, new permissions and implementation of platform-specific hooks need their own applicable approval.

## Implemented accepted-close recovery and sustained hidden progress

**Three-case scope, exact contract and manual readiness notification approved and implemented. All three desktop cases passed separate approved local runs.** Retained reports also contain passing evidence for the original ten smoke variants. Three failed case results remain retained. The evidence spans different source baselines and does not form one clean smoke aggregate PASS.

These three implemented catalog variants cover accepted-close recovery and hidden progress:

| Variant                 | Gap addressed                                                                                                                     | Required result                                                                                                                                                                                                                                                                                 |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `l02-lost-reply`        | The native owner can accept close even when the workspace does not receive its reply. Retrying blindly could start cleanup twice. | Suppress only the acceptance reply after native acceptance. Read the retained close state for the same document, generation and attempt. Duplicate acceptance and a late Cancel must not start another cleanup or reopen editing. Complete one cleanup attempt normally.                        |
| `l04-hidden`            | Short cleanup and a stalled renderer do not prove that ordinary asynchronous cleanup can progress while hidden for a minute.      | Keep accepted cleanup alive for at least 60 seconds. Observe one passive frontend timer and one awaited IPC continuation while the workspace remains hidden. The native scheduler requests status after five seconds. Complete the existing frontend, native and destruction barriers normally. |
| `l04-other-application` | The automated hidden check does not cover a person switching to another application.                                              | Use the same bounded probes, with an explicit manual start. The person switches to another application during the hidden interval and reports the action. Keep that operator report separate from native visibility and focus observations.                                                     |

### Approved fixture contract additions

These additions are private to the prototype. They change neither the production management protocol nor the public plugin SDK.

- Add a read-only workspace close-status operation. Bind the request and reply to the existing document, generation and attempt. Return a closed, bounded representation of retained decision and cleanup state. Reading status must not accept a decision, resume editing or issue cleanup again.
- Add fixed reports for the timer and IPC continuation. The frontend may report only its own continuation completion. It cannot assert native visibility, drain or destruction. The native driver records receipt times and checks the existing cleanup binding independently.
- Add one variant-specific failpoint that withholds the acceptance reply after native acceptance. Defer delivery of the already-issued cleanup effect until the recovery assertions have been observed, so the document cannot disappear before it queries status. Retain the pending cleanup obligation throughout. Do not suppress the real close callback, acceptance transition or hiding evidence.
- Schedule the hidden probes once. Do not poll, evaluate scripts, unhide the workspace or change browser throttling to make progress. One delayed channel completion is the intended IPC probe, not proof that a passive browser timer ran.
- Start the manual variant only after an explicit operator action. Explain the switch-away step before arming it. Do not require Accessibility access or infer the foreground application from a missing heartbeat. Operator confirmation is not native proof of another application's identity.

Keep the existing two private Tauri command entry points and their role restrictions. The exact closed request/reply fields and evidence records below are approved. The status-readiness addition is also approved and implemented. Do not add an arbitrary event, script or native-action endpoint.

### Approved exact private contract

**Approved and implemented in the working tree.** The following shapes extend only the existing `lifecycle_workspace` and `lifecycle_status` commands. Every request still has exactly `{document, generation, attempt, operation}`. Existing canonical counters, native caller checks, role/URL checks, attachment requirements and 4 KiB request/reply bounds remain in force. Every new operation requires the current non-null accepted attempt, except that read-only close status may inspect the current pending decision. Unknown fields, stale bindings and wrong roles reject.

| Operation object                                                                                 | Caller and allowed variants                          | Reply or effect                                                                                                                                                                  |
| ------------------------------------------------------------------------------------------------ | ---------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `{kind:"close-status"}`                                                                          | Workspace; `l02-lost-reply` only                     | A read-only `close-status` reply with the current tuple and the state projection below. No cleanup or editing permission is issued.                                              |
| `{kind:"close-recovery-observed", fenced:true}`                                                  | Workspace; `l02-lost-reply` only                     | Ordinary `close-recovery-observed` reply. Native code releases the single deferred cleanup effect only after the recovery checks below hold.                                     |
| `{kind:"hidden-ipc-start"}`                                                                      | Workspace; either L04 variant, after accepted hiding | Ordinary `hidden-ipc-started` reply. Native code schedules one delayed channel event, `hidden-ipc-complete`, for no earlier than 60 seconds after the native hidden observation. |
| `{kind:"hidden-probe-observed", probe:"timer"}` or `{kind:"hidden-probe-observed", probe:"ipc"}` | Workspace; either L04 variant                        | Ordinary `hidden-probe-observed` reply. Each probe is reported once, with the exact accepted tuple, only after its continuation runs.                                            |
| `{kind:"operator-switched-application"}`                                                         | Status; `l04-other-application` only                 | Ordinary `operator-switched-application` reply. Records an operator self-report, not native proof of another application's identity.                                             |

Ordinary replies and channel events keep exactly `{kind, document, attempt, generation}`. Only the `close-status` reply adds a required `state` object. Its exact fields are:

```ts
type FixtureCloseState = {
	outcome: 'awaiting' | 'cancelled' | 'accepted';
	acceptedGeneration: string | null;
	host: 'not-requested' | 'pending' | 'complete' | 'failed';
	drain: 'not-requested' | 'pending' | 'complete' | 'failed';
	destroyed: boolean;
};
```

This is a projection of the shared native lifecycle model, not a second state machine. Native code supplies the state in response to an authenticated read. The frontend validates every field before using it. `acceptedGeneration` is required and nullable; it equals the bound generation exactly when `outcome` is `accepted`. Neither a read nor a received `accepted` value grants authority to edit. Existing reply kinds retain their exact field sets; the parser must not admit an optional arbitrary payload on every event.

#### Lost acceptance reply and recovery sequence

1. The workspace fences its edit paths before sending the existing Accept operation. Native code validates visible acceptance, accepts through the shared model, hides the workspace and retains the issued cleanup effect without dispatching it yet.
2. A one-shot failpoint suppresses the successful acceptance reply. The invoke instead rejects with the fixed fixture-only reason `fixture-accept-reply-withheld`. The command completes within the existing five-second limit. This is injected reply-delivery unavailability, not a real transport failure or native refusal of acceptance. The frontend recognizes only this exact injected reason for this test; other errors fail the case. Native code does not trigger the general IPC-timeout fatal path.
3. The workspace makes its first close-status read. The result must show `accepted`, the exact accepted generation, pending host cleanup, native drain not requested and no destruction. The local mutation fence stays closed despite the lost reply.
4. An intentional duplicate Accept uses the same tuple. The adapter calls the shared model's idempotent path before requiring visibility again. It must return `accepted` with no new effects. A subsequent Cancel must reject through the model. First acceptance still requires a visible workspace and the exact fence; only a known accepted duplicate takes this path.
5. A second close-status read must show the same retained state. The frontend verifies its edit path remains fenced, then sends `close-recovery-observed` with `fenced:true`. Native code independently requires the two status reads, the empty duplicate effect list, late-Cancel refusal and unchanged attempt before delivering cleanup exactly once. No production mutation queue or automatic retry is added.
6. The existing consumer/provider callbacks, native sentinel and exact destruction observations complete normally. Every case-level assertion remains bound to the original cleanup attempt.

The catalog assertion is `duplicate-accept-idempotent-and-late-cancel-refused`. The shared model intentionally accepts duplicate acceptance without effects. The fixture preserves that behavior.

#### Hidden continuations and manual switching

Both L04 variants schedule a single 60-second browser timer when the accepted cleanup event arrives. The workspace also sends `hidden-ipc-start` once and awaits a promise resolved by the bound `hidden-ipc-complete` channel event. Its immediate command reply does not resolve that promise. This preserves the existing five-second command wait; no command invocation is held open for a minute.

The native delayed event is an asynchronous timer completion owned by the driver. Waiting for it must not occupy the serialized driver or block native status/close processing. The native driver checks that its completion is due and the accepted workspace remains hidden before sending it. It does not evaluate JavaScript or send periodic workspace messages. The frontend reports each actual continuation through `hidden-probe-observed`. Native receipt times must be at least 60 seconds after confirmed hiding. The timer and IPC reports may arrive in either order. The IPC report is refused unless the native completion event was sent. Duplicate starts, events or per-probe reports fail instead of creating additional wake-up traffic.

The manual variant sets `automatic:false`. Its visible decision panel explains the switch-away step before the operator starts the hidden interval with **Discard test text and close**. The person then switches to another application. After the hidden interval, the person returns to the status window and confirms **I switched to another application**. The confirmation is accepted only after both probe reports. Native code then sends one `hidden-check-released` channel event to the workspace. The workspace awaits that event before completing its consumer callback. The automated variant receives the same release event after both probe reports, without operator confirmation. This preserves the normal single cleanup chain.

Readiness retains the existing bounded case watchdog; the manual instructions must be given before launch, and the complete test must finish within its 120-second armed bound. Record real native focus callbacks separately when available. The manual assertion certifies the operator report and hidden observations, not continuous foreground identity for 60 seconds. A missed manual confirmation or missing continuation cannot PASS.

#### Required new evidence records

All records retain the existing exact document, generation and attempt binding. The validator must check these records and their order independently of the native assertion flags:

- Native failpoints: `accept-reply-withheld`, `cleanup-delivery-held` and `cleanup-delivery-released`. They identify controlled injection, not actual transport loss or a naturally delayed native callback.
- Native observations: `close-status-read` twice, `duplicate-accept-no-effects`, `late-cancel-refused`, `hidden-ipc-scheduled`, `hidden-ipc-completion-sent` and `hidden-check-released`. Close-status observations contain the same closed projection as the reply. A reply sent is not proof that the workspace received it.
- Application reports: `close-recovery-observed`, `hidden-timer-observed`, `hidden-ipc-observed` and `operator-switched-application`. The recovery report acknowledges the frontend's checked reads and closed local fence. The two hidden reports certify only their frontend continuations. The operator report remains explicitly labelled self-report in its detail.
- Existing native hiding, status reservation/creation/readiness, consumer/provider completion, native sentinel, destruction and terminal records remain required. Both L04 cases must prove status was requested no earlier than five seconds, both probe reports occurred after 60 hidden seconds, and no workspace show or unapproved probe traffic occurred during that interval.

The trace schema remains unchanged. Store the small closed close-status projection as canonical JSON in its existing bounded `detail` string and validate it strictly. Other new records use fixed detail strings. No text content, paths, arbitrary durations, callbacks or native evidence enter the request protocol. All three new cases retain predefined graceful termination; any failed or missing prerequisite blocks that result.

### Manual status readiness

The status page cannot observe the workspace's probe acknowledgements directly. A local status timer cannot prove that native code received both reports. The confirmation button therefore waits for an explicit native readiness event. This notification is approved and implemented.

Native code sends one `hidden-probes-ready` channel event to the registered status document after both bound probe reports have been validated. The event keeps exactly `{kind, document, attempt, generation}`. It targets only `l04-other-application`, uses the status document identity and current accepted tuple, and does not wake the hidden workspace. If probes finish before status attachment and Ready, retain the readiness condition and send once after status becomes ready. Do not replay or mint a new attempt.

The status frontend validates the exact tuple before enabling **I switched to another application**. It disables that button after use. Native code still independently checks both reports and the exact status caller before accepting confirmation. The event is a UI readiness notification, not a cleanup-completion claim or new authority. Record a native `hidden-probes-ready-sent` observation bound to the status document; its ordering is both probe reports, readiness notification, operator report, then release. Missing or forged readiness cannot produce a passing manual case.

This adds no command, request field, privilege or new timer. The notification is implemented with one-shot, exact-binding and ordering regressions. The current automatic cases do not need it. The automatic cases have passing local desktop evidence. The coordinated manual switch-away run also passed. Further execution remains separately gated.

### Bounds, validation and execution boundary

Retain the approved 60-second hidden interval, 120-second armed case deadline, five-second status threshold, report budgets and one-process limit. None is a production cleanup deadline. Keep default campaigns unchanged. Keep `--lifecycle=smoke` limited to its current ten variants unless a selector change is separately approved. These cases use their existing exact IDs; no new selector is needed.

Portable checks cover lost replies, duplicate requests, stale bindings, early probe completion, forged native evidence and missing or reordered continuations. Both frontend graphs are audited during the build. Focused native tests, formatting and Clippy also passed for this extension. A missing hidden continuation must fail rather than trigger a wake-up workaround or automatic retry.

After implementation checks, the owner separately approved the automated lost-reply and hidden-progress desktop cases. Both passed locally. The coordinated switch-away case was then separately approved and passed locally. These three passing runs establish limited local evidence, not platform qualification. The source baselines of the existing smoke results remain unchanged.

### Later work and decisions

Further work is grouped by responsibility. The six-case replacement foundation below is implemented. The remaining 21 variants are unimplemented.

1. **Creation and replacement:** actual creation refusal remains unimplemented. The six replacement-foundation cases and five additional L09 Quit/Show cases use the staged driver below. All 11 have passing evidence from the latest approved local macOS exact-selector sequence.
2. **Application lifetime:** the [implemented L10 slice](#implemented-last-window-and-fixture-quit-slice) covers last-window and fixture Quit behavior. It has no desktop evidence yet. Actual native Quit/Reopen routes remain unimplemented. The smoke fixture's terminal exit does not prove macOS Idle behavior or classify Dock/application-menu Quit.
3. **Document preservation:** L11 navigation and reload. Inspect the locked Tauri/Wry hooks before relying on their ability to prevent document replacement or distinguish frames.
4. **Unexpected loss and Force:** L12 native destruction and warning/token cases. These need explicit fixture-only Force operations and confirmation UI. Actual renderer crash still needs a separately reviewed ownership-safe trigger and reliable signal.

A full Windows/Linux matrix and minimum-macOS evidence remain separate platform steps. These implementations do not authorize their execution, new OS privileges, registry integration or real plugin-host cleanup.

## Implemented replacement foundation slice

**The exact six-case contract and implementation are approved. All six passed separately approved sequential local macOS exact-selector runs without runtime code changes or retries.** The catalog now marks 26 of 47 variants implemented; 21 remain unimplemented and explicitly not-run. The original 13 variants have prior passing local macOS evidence across separate invocations. The latest approved sequence reran these six, then ran the five L09 cases. All 11 passed, bringing the total to 24 distinct passing variants across invocations. Only these 11 share a tested pre-L10 source snapshot; the older 13 results remain historical. The 11 share one native/frontend source-hash pair but have distinct rebuilt executable hashes. The full evidence set is not a single clean smoke aggregate, full-matrix PASS or common-source run. Three earlier failed cases remain retained. Smoke remains frozen at its original ten IDs.

A replacement is a fresh workspace document created after its predecessor finishes cleanup and is actually destroyed. It is not a reload or reattachment of the old document. This fixture continues to use generated text and synthetic cleanup, not a real plugin host, registry or manuscript.

### Implemented six cases

| Variant                      | Purpose and required evidence                                                                                                                                                                                                                                                             | Predefined disposition |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| `l08-reopen-frontend`        | Hold frontend cleanup, submit repeated native-owned fixture Reopen intents and verify one retained intent plus immediate status. No replacement may be built before frontend cleanup, native drain and actual predecessor destruction complete. Then create and show one fresh workspace. | Graceful               |
| `l08-reopen-native`          | Repeat the Reopen check while native drain completion is held. Completed frontend cleanup alone cannot permit replacement.                                                                                                                                                                | Graceful               |
| `l06-old-incarnation-replay` | After a replacement becomes current, replay the predecessor's previously observed destruction evidence as an explicitly labelled injection. The old tag must not release, invalidate or stop the current workspace.                                                                       | Graceful               |
| `l07-completion-loss`        | Build one real hidden replacement, then suppress delivery of its creation completion to the model. Retain the reservation and native handle. No admission, showing or further replacement is allowed.                                                                                     | Expected-incomplete    |
| `l07-destroy-during-create`  | Register before building. Hold creation-completion delivery, destroy the exact hidden replacement and retain the actual native destruction observation while the model is still creating it. Missing obligations cannot become graceful completion.                                       | Expected-incomplete    |
| `l09-before-create`          | Hold the `ReplacementReady` boundary after predecessor release and before registering or building a replacement. Submit native-owned fixture Quit. Quit must cancel the pending Reopen and exit without building a new workspace.                                                         | Graceful               |

The two Reopen cases and the replay case must close their shown replacement through a fresh visible document-loss decision. The predecessor's acceptance cannot cover the new generated document. Both workspace lifetimes must have their own cleanup and destruction evidence before graceful test completion. Fixture automation may accept the new generated-text decision, but the decision and fence must be real, bound to the new document and recorded independently.

### Responsibility and lifecycle boundaries

Reuse the existing shared lifecycle model and its `ReplacementReady`, `CreateReplacement`, `AdmitReplacement`, `ShowReplacement` and destruction effects. Do not add a second replacement algorithm. The fixture driver retains bounded current/reserved workspace records and predecessor evidence. Starting a replacement does not overwrite the predecessor's proof.

Separate native registration/build from admission and showing. The native helper separates hidden creation from showing. A replacement remains hidden and unable to start workspace actions until its exact model stage permits them. Admission in this plugin-free fixture validates document readiness only; it is not a real host activation or native permission grant. Recheck current intent before executing each delayed effect, not only when enqueueing it.

A replacement document must attach using its own native-issued identity. It cannot inherit the old generation, attempt, channel or acceptance. Its initial page must not automatically edit generated content, request close or start cleanup before the driver allows that phase. The approved bootstrap messages and implemented phase gates are specified below. Keep the two existing private command entry points; do not add an arbitrary native-action operation.

Before creation, install global lifetime tracking and reserve a unique native label. Retain uncertain handles and registrations. A returned build error, missing model completion and actual native destruction are different observations. No lookup failure, successful `destroy()` return or expired test timer may stand in for the exact destruction callback.

Use explicit native test gates. Their Reopen and Quit stimuli are native-owned fixture injections, not evidence of Dock, application-menu or operating-system routing. They must be labelled as such. JSON cannot supply native intent or release a gate. For `l09-before-create`, place the gate before replacement registration; a Quit after registration belongs to the later during-creation tests and must not be relabelled as this case.

The controlled destruction-during-create case covers the interval before creation completion is delivered to the shared model. It does not claim that Tauri destroyed the window inside its builder before `build()` returned. Record actual build return, the withheld delivery and the later native destruction separately. Replaying old destruction is likewise a labelled replay of prior real evidence, not a newly observed delayed OS callback.

### Bounds and reporting

Keep at most one live or reserved workspace plus one status window. Build a replacement only after the predecessor's actual destruction. Permit at most one replacement per variant. Do not reset a failed lifecycle owner or reuse a native label to continue a case. Preserve the existing setup, armed-case, output and aggregate budgets unless source review identifies a concrete conflict that returns for approval.

The four graceful cases require cleanup of every created document and exact one-shot process exit evidence. The two negative creation cases retain unresolved ownership and scratch evidence, then use their predefined expected-incomplete test disposition. Their PASS must never certify graceful cleanup, production Force or database rollback.

The report distinguishes predecessor and replacement bindings. Per-lifetime cardinality checks reject duplicate cleanup, unregistered documents and arbitrary extra windows. Preserve exact proof requirements for the original 13 variants. The implemented contract below specifies bounded replacement evidence, bootstrap fields, gate identities and independent native/runner ordering checks.

Keep `--lifecycle=smoke` frozen at the original ten variants. These six use existing exact IDs and are all automatic. Portable state, transport and validator regressions cover early admission/showing, duplicate Reopen, stale tags, uncertain creation and forged destruction. The four graceful cases require exit code 0. The two creation-negative cases require expected-incomplete exit code 2 and scratch retention. Rebuild and audit the frontend before native compilation. The six exact-selector desktop runs were separately approved and passed. Their results do not authorize further execution or expansion.

### Approved exact replacement contract

**Approved and implemented, with passing portable checks and separately approved local macOS desktop results for all six cases.** This contract covers only the six selected variants. The two Tauri command entry points and report root/trace schemas remain unchanged. All Show callers now use the shared model's native-only `begin_show` transition defined by the [Quit-race contract](#approved-exact-quit-race-contract). The original 13 variants keep their existing bootstrap and proof rules. No new command grants Reopen, Quit, creation, showing or destruction authority to JSON.

#### Native lifetime records and callback attribution

Keep at most two workspace lifetime records per case: predecessor and replacement. Each record owns its native-issued service/document identity, unique label, channel, generation, optional current close tag, native handle and evidence ordinals. Native labels are exactly `lifecycle-workspace-<document>` or `lifecycle-status-<document>`, derived from the native-issued document ID, never a JSON label. Keep retired evidence until reporting ends. Native status records bind one particular accepted cleanup attempt; they are not a moving pointer to the latest workspace. Service IDs here identify fixture owner lifetimes. They do not mean a real registry service is opened.

Every native callback must capture its binding from the exact pre-registered label, then carry that identity through the serialized driver input. A callback cannot read the current workspace's generation or attempt later. Do not use the bridge's current global attempt/generation as evidence for another label. An old callback may be recorded for its own lifetime, but cannot mutate the replacement. Read/update registration state under its short lock; release it before recording evidence, invoking window APIs or delivering driver input. Queued-request rechecks release the registration mutex before checking native visibility. Visibility may dispatch to the UI thread, whose callbacks also need that mutex. A portable regression checks this lock ordering.

The model remains the owner of replacement transitions. The adapter may keep a reserved native handle and transport state, but those records cannot grant starts or bypass a model refusal. Recheck the exact stage and tag before executing each delayed effect. Revalidate queued frontend requests when the driver processes them as well as at IPC admission; destruction or revocation in between cannot leave a usable Ready or close request. No lock or serialized driver turn may wait for a frontend response.

#### Closed bootstrap and messages

For these six replacement-foundation variants and the five Quit-race variants, the frozen native configuration has exactly `{document, variant, role, automatic, bootstrap}`. `bootstrap` is one of `initial-workspace`, `replacement-workspace` or `status`, and must agree with the registered native purpose and role. All six variants are automatic. The original 13 variants retain their exact four-field configuration without an optional extension payload.

All requests still have exactly `{document, generation, attempt, operation}`. New replies/events retain exactly `{kind, document, attempt, generation}`. The 4 KiB bounds, canonical counters, closed parsers, actual WebView/URL identity checks and one-shot attachment remain unchanged.

| Message                                                             | Direction and binding                                                     | Meaning and limit                                                                                                                                                                                         |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Existing `{kind:"attach"}` with generation `"0"` and attempt `null` | Replacement workspace to native; actual reserved document only            | Installs that document's one channel. Replies `replacement-attached`. It does not grant editing or starts.                                                                                                |
| `{kind:"replacement-ready"}`                                        | Replacement workspace to native; generation `"0"`, attempt `null`         | Reports that the inert page and event sink are ready. Replies `replacement-ready` within the existing five-second command bound. Valid once; it cannot acknowledge native creation, admission or showing. |
| `replacement-start`                                                 | Native channel to replacement workspace; generation `"0"`, attempt `null` | Sent once after actual visible Show success, model ownership transfer and retirement of the predecessor's status window. Permits normal fixture initialization, not a real plugin activation.             |
| `replacement-status`                                                | Native channel to predecessor status; its original accepted tuple         | Makes the old status page read-only after predecessor ownership is released. It displays replacement progress and disables Keep waiting. It does not retarget authority to the replacement.               |

A replacement page starts with an empty, disabled textarea. Before `replacement-start`, it may only attach and send `replacement-ready`. It must not generate/edit document text, report Changed, request Close, accept/cancel a decision or run cleanup. Native code independently rejects those operations in the reserved phase. Native close callbacks still veto synchronously during bootstrap; they cannot bypass the phase gate or start another lifecycle before normal initialization is ready.

The frontend marks its replacement-ready request as in progress before sending it. If `replacement-start` arrives while that reply is pending, retain the event but do not initialize until the matching reply succeeds. Both events must bind the same registered document, null attempt and zero generation. Early, duplicate, foreign or stale events fail. A failed reply never enables starts.

After both the ready reply and start event, initialize generated text exactly once and use the existing Changed/Ready/Close flow. The first Changed advances that fresh document from generation zero to one. Its own Ready must not reset the original case watchdog. A shown replacement needs a new native-issued close request, attempt and fence before automatic fixture acceptance. No predecessor channel, tag or acceptance is reusable.

#### Exact build, admission and show sequence

1. Complete the predecessor's frontend/native obligations and observe its exact native destruction. Only then process its `ReplacementReady` effect. Keep its evidence intact.
2. Except in the pre-create Quit case, issue a fresh service and document, register the replacement in the model, and reserve its native label before the builder runs. Keep the exact returned `ReplacementTag`.
3. Build the fixed-entry page hidden. Record actual build return and checked hidden visibility separately. Do not call Show from the builder helper.
4. In the normal path, deliver native `Completion::Created` only after the builder actually returns successfully. Its `AdmitReplacement` effect may wait for the bound replacement-ready report without blocking the driver. A real builder error fails the case and retains uncertainty; it does not satisfy the controlled completion-loss variant. That report may arrive before creation completion; retain it but do not admit early.
5. Admission succeeds only when native creation was delivered, the model is Admitting the exact tag, the page attached and reported ready, and native visibility is still false. Deliver native `Completion::Admitted`. No application report is a substitute for this transition.
6. Recheck the Show effect and the exact hidden candidate in `ReadyToShow`. Call native-only `begin_show` and the real native Show API in the same serialized turn without yielding. Verify visibility and deliver native `Completion::Shown` for that tag. Unexpected failure or uncertain visibility retains ownership and fails this scoped case; it cannot become a passing graceful result.
7. After successful model ownership transfer, retire and revoke the predecessor status document and request its destruction. Await its exact native destruction before sending `replacement-start`. The model may already consider the new workspace current, but the fixture still grants no frontend initialization until status retirement finishes.
8. Run the replacement's independent generated-text decision and complete its own cleanup, drain and destruction. A new status document, if needed for that cleanup, must be fresh and bound to the new close attempt. If cleanup finishes before that status document is Ready, defer its retirement and finalization without blocking the driver. Resume on Ready or a scheduler tick; do not retire it before readiness or treat missing readiness as success.

The predecessor status window stays visible during uncertain replacement creation. After predecessor release it is read-only: the native role gate rejects its former control operations, even if the frontend has not yet received `replacement-status`. It can display the fixed message that old cleanup finished and replacement validation remains pending. It is not re-registered or authorized against the replacement. Negative creation tests retain that status and unresolved native ownership until their predefined test termination. This is a fixture presentation rule, not production recovery UI or a new Force route.

Permit at most two distinct status documents across a case, never more than one live or reserved at once. A second status can exist only after exact destruction of the first. The total lifetime-record bound is four documents: two workspaces and at most two status documents. Keep the existing two-live-window bound and report budgets.

#### Fixed native gate scripts

The scripts are selected solely by the catalog variant. They cannot be requested, parameterized or released through JSON. Fixed gate names are `predecessor-frontend`, `predecessor-native`, `before-replacement-registration` and `replacement-creation-delivery`. Use at most two gates per case, with at most one held at a time. They add no timer-based race or automatic retry.

- **Reopen setup:** use the existing frontend-completion delivery gate for `l08-reopen-frontend` and the other five variants except `l08-reopen-native`, which holds joined native-completion delivery. Record that these are held model barriers; they do not prove that a real host callback or native drain is still executing. Inject exactly three native-owned fixture Reopen intents while the selected barrier is held. Verify one retained Reopen and one status request. Wait for real status Ready and the retained-barrier observation before releasing the held completion.
- **Pre-create Quit:** in `l09-before-create`, hold the `ReplacementReady` effect before model registration of any replacement. After recording predecessor release and read-only status, inject one native-owned fixture Quit. It must consume the pending Reopen and issue the exact model exit permit without any replacement registration/build/admission/show. Record permit issuance, destroy the status window and await its actual callback, then consume that exact model permit once. Record consumption before the existing atomic laboratory terminal marker and programmatic exit. The supervisor still independently verifies exit code 0 and process-tree cleanup. This does not qualify an OS Quit route.
- **Lost creation delivery:** in `l07-completion-loss`, build one real hidden candidate but withhold `Completion::Created`. Observe that the model still owns a Creating reservation. A further fixture Reopen cannot reserve another candidate or grant starts. No admission or showing is permitted. End with the predefined expected-incomplete disposition only after those assertions are recorded.
- **Destruction before creation delivery:** in `l07-destroy-during-create`, withhold creation completion after the hidden build returns, request destruction of that exact candidate, and deliver its actual native destruction to the model while Creating. Await the actual callback; a successful request return is insufficient. Preserve the resulting uncertain replacement state and block starts/replacement. Do not deliver a later successful Created completion. End expected-incomplete, not graceful.
- **Old-event replay:** after the replacement is visibly current in `l06-old-incarnation-replay`, but before its start grant, inject the predecessor's previously recorded native destruction as a replay. Require the model to refuse the retired owner. Check before/after current owner, Open phase, starts permission and absent pending replacement; all must remain unchanged. The visible native candidate must remain the same. Only then grant initialization and continue normal new-document cleanup.

All intent and replay stimuli have `fixture-failpoint` origin. Their resulting native model observations are separate records. They are never labelled an operator action or new native OS callback.

#### Closed evidence details and per-lifetime proofs

Keep the existing report and trace field sets. Add only the fixed records below for the six variants. The two structured native binding records use canonical JSON in the existing bounded `detail` string, not arbitrary request data:

```ts
type FixtureCloseBinding = {
	service: string;
	document: string;
	request: string;
	attempt: string;
	fence: string;
	generation: string;
};
type WorkspaceRegistrationDetail = {
	service: string;
	predecessor: FixtureCloseBinding | null;
};
```

All five identity fields in `FixtureCloseBinding` are native-issued lowercase 32-hex strings; generation is the existing bounded canonical decimal string. Serialize keys in the displayed order. A `workspace-registered` native observation uses `WorkspaceRegistrationDetail`. The initial document has null predecessor; a replacement names the exact completed predecessor close binding. Its trace tuple is the new document, generation zero and null attempt. A `workspace-close-bound` native observation stores `FixtureCloseBinding` when issuing each fresh close decision. Its document, attempt and generation must equal its trace tuple, and its service must match that workspace registration. Replacement service/document and close request/attempt/fence identities must be fresh, not reused from the predecessor.

The other new records use fixed detail strings, except for gate names and the replay source described here:

| Record kind                                           | Origin               | Detail and binding                                                                                                           |
| ----------------------------------------------------- | -------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `replacement-build-returned-hidden`                   | `native-observation` | `native build returned; replacement visibility false`; replacement zero/null tuple                                           |
| `replacement-created-delivered`                       | `native-observation` | `actual creation success delivered to shared model`; replacement zero/null tuple                                             |
| `replacement-ready-observed`                          | `application-report` | `inert replacement page reports attached sink ready`; replacement zero/null tuple                                            |
| `replacement-admitted`                                | `native-observation` | `shared model admitted exact hidden replacement; no starts granted`; replacement zero/null tuple                             |
| `replacement-show-requested`                          | `native-observation` | `native Show requested after exact admission`; replacement zero/null tuple                                                   |
| `replacement-visible`                                 | `native-observation` | `native replacement visibility true after Show`; replacement zero/null tuple                                                 |
| `replacement-shown-delivered`                         | `native-observation` | `actual Show success delivered; replacement is current`; replacement zero/null tuple                                         |
| `replacement-start-granted`                           | `native-observation` | `one initialization grant after Show and predecessor status destruction`; replacement zero/null tuple                        |
| `status-readonly`                                     | `native-observation` | `predecessor released; status controls revoked without retargeting`; predecessor status document and original accepted tuple |
| `replacement-gate-held` / `replacement-gate-released` | `fixture-failpoint`  | One of the four fixed gate names; tuple for the lifetime owning that gate                                                    |
| `fixture-reopen-injected`                             | `fixture-failpoint`  | `fixed native Reopen stimulus; not an OS route`; predecessor accepted tuple, exactly three initial records                   |
| `reopen-coalesced`                                    | `native-observation` | `one retained Reopen; held barrier still blocks replacement`; predecessor accepted tuple                                     |
| `fixture-quit-injected`                               | `fixture-failpoint`  | `fixed native Quit before replacement registration; not an OS route`; predecessor accepted tuple                             |
| `model-exit-permit-issued`                            | `native-observation` | `shared model issued graceful exit permit after fixture Quit`; predecessor accepted tuple, pre-create Quit only              |
| `model-exit-permit-consumed`                          | `native-observation` | `exact shared-model exit permit consumed once after status retirement`; predecessor accepted tuple, pre-create Quit only     |
| `creation-delivery-withheld`                          | `fixture-failpoint`  | `actual hidden build retained; Created completion not delivered`; replacement zero/null tuple                                |
| `replacement-ownership-retained`                      | `native-observation` | `uncertain or incomplete creation retained; no admission, Show or starts`; replacement zero/null tuple                       |
| `old-destruction-replayed`                            | `fixture-failpoint`  | Canonical `{sourceSequence}` identifying the predecessor's original native-hook Destroyed record; predecessor accepted tuple |
| `old-destruction-rejected`                            | `native-observation` | `retired owner refused; current visible workspace unchanged`; replacement zero/null tuple                                    |

The completion-loss case's one additional Reopen uses `fixture-reopen-injected` with fixed detail `fixed Reopen after withheld creation; no new candidate allowed`. It must not be confused with the initial three records. The uncertain-ownership assertion checks the retained model/registration before and after it. For controlled candidate destruction, use the existing request/return/actual-destruction record kinds with the candidate's zero/null tuple. Those records do not create a close acceptance or certify frontend/native cleanup.

Native and Node validators must independently enforce the following:

- Exactly one initial workspace and at most one replacement registration. Every workspace record maps to one immutable service and one predecessor relation. Registered native labels remain unique.
- Exactly one close-binding record and one cleanup chain for every normally closed workspace. Gate-delayed completions are not duplicate work. No close-binding or start grant is permitted for a withheld creation candidate.
- Native creation success, page readiness and confirmed hidden visibility all precede admission. Actual Show and model ownership transfer precede starts; predecessor status destruction precedes the start grant. A generation-one Changed report follows that grant and acknowledges normal initialization.
- Both normal workspace lifetimes retain the existing independent frontend/native/destruction proof. No event from one lifetime completes the other's barrier. Every created status has its own destruction evidence for a graceful result.
- The replay source names a real predecessor native-hook record. The injection is not another native callback. Refusal occurs while the new workspace is current, before its first start grant, and cannot replace the replacement's later actual destruction.
- Creation-loss/destruction cases require predecessor graceful proof but retain candidate uncertainty. Validators reject candidate visibility and visible loss-decision evidence, as well as admission, Show, start grants or a close binding. Expected-incomplete exit code 2 and scratch retention cannot be relabelled graceful. The pre-create Quit case has no replacement registration and requires the model exit permit plus actual status retirement and process-tree cleanup.
- Original 13-variant proofs remain unchanged. Unknown replacement records in those cases cannot authorize extra documents or waive their one-lifetime cardinality. Qualification stays false.

The exact fixed detail for the additional Reopen keeps its cardinality separate from the initial Reopen count. `sourceSequence` is a canonical positive trace ordinal supplied by the native script, never by a frontend operation. Missing or malformed canonical details fail instead of being treated as diagnostic free text.

This contract adds `replacement-attached`, `replacement-ready` and `replacement-start` bootstrap reply/event kinds, one `replacement-ready` workspace request and the `replacement-status` read-only event. Existing command wait bounds stay unchanged. The original 120-second armed deadline covers both workspace lifetimes; child readiness does not restart it. The selected six are implemented and have passing portable checks. All six also passed separately approved sequential local macOS exact-selector runs. Further execution and expansion need separate decisions.

### Deferred cases and why

- **`l07-creation-refusal`:** no safe reproducible actual native creation refusal has been established. An injected error or withheld completion cannot satisfy that assertion.
- **The five additional L09 cases:** during-create, before-admit, before-show and both Show-outcome races are implemented in the [Quit-race slice](#implemented-quit-race-slice). All five passed in the latest approved local macOS sequence. That execution authorization is consumed and complete; no further run is approved. A successful or uncertain Show may expose a new document, so old consent cannot authorize its destruction.
- **L10 actual OS routes:** the [implemented automatic cases](#implemented-last-window-and-fixture-quit-slice) do not establish actual application-menu/Dock Quit or Dock Reopen. These routes remain separate evidence gates.
- **L11 navigation and L12 unexpected-loss/Force:** they need their own preservation, crash-trigger or warning/token contracts. They are not shortcuts for retiring uncertain replacement ownership.

The owner approved the exact six-case bootstrap, effect, status-retirement and evidence contract and its portable implementation. All six separately approved local macOS exact-selector runs passed. These approvals do not authorize production integration, new OS privileges, real plugin cleanup, further execution or a full-matrix claim.

## Implemented Quit-race slice

**The exact five-case contract and portable implementation are approved and implemented. All five passed separately approved sequential local macOS exact-selector runs after the six foundation reruns.** Four verified graceful exit code 0 and scratch removal. `l09-show-uncertain` verified expected-incomplete code 2 and retained scratch, not graceful cleanup. Native report assertions and supervisor process-tree cleanup were verified for all five. The latest 11 share one native/frontend source-hash pair but have distinct rebuilt executable hashes. The five-case desktop authorization is consumed and complete; no further execution is approved. The catalog marks 26 of 47 variants implemented; 21 remain unimplemented and explicitly not-run. The five L09 cases use existing exact IDs and preserve the original ten-case smoke selection. Full portable checks passed for the prior pre-L10 baseline; see the [cumulative validation record](change-log.md#durable-bundled-plugin-planning).

Quit can arrive before a replacement is created, while creation or admission is pending, or while Show has started but its completion has not reached the model. The required response depends on whether the replacement could have become visible. A never-shown inert candidate can be destroyed through native ownership rules. A shown document needs its own visible loss decision. An unresolved Show cannot be treated as either outcome by assumption.

### Implemented five cases

| Variant              | Native test boundary and expected result                                                                                                                                                                                                         | Existing disposition |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------- |
| `l09-during-create`  | Hold delivery of actual hidden-build completion, then inject Quit while the model is Creating. Deliver the real success. Quit must prevent admission, showing and starts; retain the candidate until requested destruction is actually observed. | Graceful             |
| `l09-before-admit`   | Hold the pending admission effect before it runs. Quit must abort the hidden candidate without granting admission or starts. Actual candidate and status destruction must precede exit.                                                          | Graceful             |
| `l09-before-show`    | Hold an admitted candidate before Show dispatch. Quit must abort without calling native Show or granting frontend starts. The shared model distinguishes readiness from Show dispatch.                                                           | Graceful             |
| `l09-show-success`   | Perform real Show, hold its completion delivery and inject Quit. Deliver the observed success. The now-visible replacement needs a fresh native close tag, fence and visible loss decision; predecessor consent cannot dispose it.               | Graceful             |
| `l09-show-uncertain` | Perform real Show and inject Quit while its completion is pending, then withhold completion delivery. Retain the unresolved replacement and block starts, destruction under old consent and another replacement.                                 | Expected-incomplete  |

The gates exercise controlled delivery boundaries. The during-create case does not claim that an OS Quit callback ran inside Tauri's builder. The Show cases do not claim a callback ran inside the native Show API. A successful Show with withheld completion is uncertainty at the model boundary, not proof that the native API returned an uncertain error. All stimuli remain native-owned fixture injections, not actual application-menu or Dock Quit evidence.

### Native Show readiness and dispatch

Successful admission enters `ReplacementStage::ReadyToShow` with `may_have_writing:false` and returns the pending `Effect::ShowReplacement`. The trusted native driver rechecks the exact candidate and calls `begin_show` immediately before real Show. This native-only transition enters `Showing` and sets `may_have_writing:true`. No frontend message can report that native Show started.

Quit before dispatch issues ordinary replacement destruction. Quit after dispatch conservatively retains ownership until the actual outcome arrives. This distinction lets `l09-before-show` prove its exact boundary without treating an undispatched effect as a potentially visible document. Its assertion is `unshown-replacement-not-started`: admission has succeeded, but neither Show dispatch nor frontend starts occurred.

The shared internal model is production-compiled but remains unconnected to production startup. Driver call sites and model tests use `begin_show`. The original 19 cases retain their observable behavior and strict proof requirements. No public plugin SDK, production startup wiring or native permissions change.

### Fresh consent without granting initialization

In the Show-success race, the model makes the replacement current but keeps starts disabled because Quit won. It emits `RequestCloseForShownReplacement`. The fixture's consent-only phase presents a fresh visible loss decision without sending the normal `replacement-start` initialization grant.

The approved consent-only visible phase is implemented for this automatic fixture case. The replacement stays empty and editing-disabled at its initial generation. Native code obtains a fresh close request, attempt and fence for that exact visible document. The page can present and acknowledge this decision without receiving permission to initialize generated content, edit or start plugins. The old status window must be retired before any status for the new decision can be created. Only the new document's exact accepted fence can permit its disposal.

The automatic test may accept disposal of the empty fixture document. It must still prove actual visibility, a fresh decision and independent cleanup/destruction. It does not test manuscript saving or preservation of new writing. A cancellation or missing acknowledgement cannot be treated as successful Quit or permission to reuse predecessor acceptance. The approved exact messages and cancellation handling are specified below and implemented in the native driver and frontend.

For the uncertain-Show case, withhold the model completion and grant neither normal initialization nor a consent-only decision by assumption. The native window may be visible, but ownership and the missing Show result remain retained. Its existing expected-incomplete test disposition ends the laboratory case without certifying graceful cleanup or production Force.

### Unchanged limits and validation boundary

Keep generated-only data, no registry or real plugin host, no Force controls, at most one live or reserved workspace and one status window, and one replacement per case. Preserve the existing report/output budgets and the single 120-second armed case deadline. Do not reset that deadline for another stage or new decision. All five catalog variants are automatic; no new desktop interaction or privilege is requested by this plan.

The approved contract below specifies the implemented native transition, replacement-stage states, consent-only messages, gate positions, permitted status operations and independently checked proof records. Portable regressions cover stale effects, Quit before/after Show dispatch, native visibility versus missing model completion, fresh zero-generation consent, missing/cancelled consent and destruction callback ordering. Original-case regressions remain required. Full portable checks passed for the prior pre-L10 baseline; see the [cumulative validation record](change-log.md#durable-bundled-plugin-planning). The approved local macOS desktop sequence is complete. Any further execution requires a separate owner decision. Production integration and expansion beyond these five cases remain outside this approval.

### Approved exact Quit-race contract

**Owner-approved and implemented.** The shared internal model has one new native-only transition. The fixture implements a consent-only event and acknowledgement for `l09-show-success`. The existing two Tauri command entry points, request envelope, report root and trace field sets remain unchanged. Original-case proofs stay strict. All five selected catalog rows are marked implemented. All five also have passing local macOS desktop evidence from the latest approved sequence. Its authorization is consumed and complete; it authorizes no further execution.

#### Native Show-dispatch method and states

The shared model includes `ReplacementStage::ReadyToShow`. A successful `Completion::Admitted` enters that stage with `may_have_writing:false`, and still returns the existing `Effect::ShowReplacement`. That effect is a pending instruction, not evidence that the native API ran.

This method belongs to the private `Lifecycle` model. The trusted native driver obtains the exact `ReplacementTag` from the effect and calls this method immediately before the real window API:

```rust
pub(crate) fn begin_show(&mut self, tag: &ReplacementTag) -> Result<()>;
```

`Result` uses the existing internal `ProtocolError` type. The method requires the exact current tag in `ReadyToShow`, a retained Reopen intent and no accepted Quit. It changes the stage to `Showing`, sets `may_have_writing:true`, clears any retained Force warning before exposure and returns success without effects. The existing warning invalidation on admission remains; a warning created during the intervening ready-to-show phase cannot survive dispatch. A wrong, stale, invalidated or repeated tag returns `Stale`; an otherwise inconsistent intent returns `Unavailable`. Refusal changes no state and grants no fallback permission. The method is not serialized and has no frontend operation.

| Model event                                 | Required result                                                                                                                         |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Quit while `ReadyToShow`                    | Clear Reopen, enter the normal replacement-destruction path, and issue `DestroyReplacement`. Do not wait for a Show that never started. |
| `begin_show` succeeds                       | Enter conservative `Showing`. Do not grant starts or change the current workspace yet.                                                  |
| Quit while `Showing`                        | Retain the replacement and wait for its actual completion, as today.                                                                    |
| `Completion::Shown` before `begin_show`     | Reject as stale, including a fabricated failure result.                                                                                 |
| Successful Shown after Quit                 | Make that exact document current with starts disabled and issue `RequestCloseForShownReplacement`.                                      |
| Failed Shown or invalidation after dispatch | Retain uncertainty and ownership. No old acceptance may destroy a potentially visible document.                                         |

The driver first verifies that the candidate is still registered, hidden and at the exact ready-to-show stage. It then calls `begin_show` and dispatches native Show in the same serialized turn, without a frontend wait or asynchronous yield between them. A Quit processed before the method aborts normally. An intent arriving after that boundary is conservatively handled as a started Show. This is an ordering rule, not a claim that CPU execution and operating-system callbacks are simultaneous.

All actual Show callers and model tests must use this method, including the six implemented replacement cases. Their existing trace shapes and observable behavior stay unchanged. The new five cases additionally record the dispatch boundary below. No adapter may call `Completion::Shown` instead of the method, change the model stage directly or claim a native API call it did not make.

#### Closed consent-only event and acknowledgement

The five new variants use the existing replacement five-key native configuration and its bootstrap enum. No new configuration field or frontend-selected mode is added. The other 19 variants keep their current configuration and wire shapes.

Only `l09-show-success` can receive the following native event. It uses the ordinary exact four-field event envelope:

```ts
type ReplacementConsentEvent = {
	kind: 'replacement-consent';
	document: string;
	attempt: string;
	generation: '0';
};
```

The document is the now-current visible replacement. Attempt is its fresh non-null native-issued close attempt, not the predecessor's or the bootstrap's null attempt. The native request/fence identities remain in the native close tag; JSON does not choose them.

The replacement is still empty, editing-disabled and without normal initialization permission. On this event it retains the exact decision tuple. If its earlier `replacement-ready` reply is pending, it waits for that successful reply before presenting or acknowledging the decision. Missing, duplicate, premature, foreign, stale or nonzero-generation events fail. A `replacement-start` grant is forbidden in this case.

After verifying that the document is empty, the frontend acknowledges through the existing workspace command. The request envelope remains exactly `{document, generation, attempt, operation}`. Generation is `"0"` and attempt is the new decision attempt. Its closed operation is:

```ts
type ReplacementConsentObserved = {
	kind: 'replacement-consent-observed';
	hash: string;
	sentinel: 'empty-replacement-document';
};
```

Hash is the lowercase SHA-256 of the empty document. Native code independently requires `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`. No text, path or initialization request is sent. Unknown or duplicate fields reject. Native code validates the actual current caller, exact close tag, visible window, consent-only phase and zero generation before accepting this one-shot report. It returns the ordinary `replacement-consent-observed` reply with that tuple. The acknowledgement neither mutates the document nor calls `document_changed` or `FreshCapture`.

Only after the acknowledgement succeeds may the automatic fixture send the existing `{kind:"accept", fenced:true}` operation. Existing accepted/cancelled replies retain their shapes. In the unaccepted consent-only phase, native code permits only the new acknowledgement and exact Accept/Cancel controls. Changed, normal Ready, Close, another replacement-ready, normal initialization and cleanup-completion reports are refused. No ordinary provider or editor work is granted.

#### Successful-Show decision and cleanup sequence

1. Complete and release the predecessor as in the replacement foundation. Reserve/build the candidate hidden, deliver Created, receive inert readiness, admit it and enter `ReadyToShow`.
2. Enter Show through `begin_show`, call real Show and observe visibility. Hold `Completion::Shown` delivery. Inject one native-only fixture Quit while the model remains `Showing`; it must retain ownership without issuing destruction.
3. For `l09-show-success`, deliver the observed Shown success. Require the model's current owner to become the replacement, starts to remain false and the exact `RequestCloseForShownReplacement` effect to be returned.
4. Retire the predecessor's read-only status and await its actual destruction. Split native adoption of the current child from the existing normal initialization grant. Adopt its native handle/channel and preserve all predecessor evidence, but send no `replacement-start` and initialize no text.
5. Native code creates a fresh child `CloseTag` at generation zero and calls `native_quit(Some(tag))`. Check native visibility again. Record its full `workspace-close-bound` and visible decision, then deliver `replacement-consent` for the resulting decision effect. This is a new native-issued decision, not replay of the predecessor's acceptance.
6. Receive and validate the empty-document acknowledgement, then exact fenced acceptance. Hide the new document only after that acceptance. Dispatch the existing consumer/provider cleanup callbacks for its new tuple, then separately await the native sentinel and exact native destruction.
7. Retire any new child status using the current late-Ready-safe path. Consume the exact child-bound model exit permit once, then use the existing atomic terminal report and programmatic exit path. The original case deadline covers every step.

The child close in this case originates from `RequestCloseForShownReplacement`, not a new observed native close-control callback. Do not manufacture a child `close-veto` record. Native validators instead require the exact model effect, fresh close binding, checked visibility and consent sequence. The predecessor still needs its existing real close-veto proof.

This is the only new graceful branch allowed to omit the child's normal generation-one Changed/Ready initialization records. It must substitute the complete zero-generation consent proof, not skip frontend evidence because the page is empty. The child's consumer/provider, native-sentinel and actual-destruction barriers remain mandatory.

#### Cancellation, refusal and missing evidence

The consent phase does not grant editing. The local close-decision fence and the bootstrap editing restriction remain separate. Acceptance closes the decision fence before invoking native code and never unlocks it merely because a reply is lost or rejected.

Cancel uses the existing operation with the new tuple. Native code calls the ordinary shared-model cancellation path and returns `cancelled` without hiding or destroying the child. The page clears the local decision but remains visible, empty and bootstrap-disabled. Do not fabricate `FreshCapture`, grant `replacement-start`, retry Quit or use predecessor acceptance to finish. The native owner and starts-paused condition remain retained.

Cancellation stops the automatic expected-success script. It cannot PASS `l09-show-success` or be relabelled as the expected-incomplete Show variant. The existing laboratory watchdog may later classify the run failed and contain its process tree. That containment is not production Force or consent-based document disposal. Portable cancellation regressions check the preserved document, held owner and absence of starts/destruction before containment. This defines the disposable fixture's unexpected-cancellation outcome, not the future production resume UI.

A missing acknowledgement, rejected Ready reply, unknown visibility or wrong binding also blocks acceptance, cleanup and a passing result. A lost acceptance reply retains the fence and native processing ownership; it never enables an automatic retry or editing. Ordinary cleanup events can proceed only for the exact accepted child tuple. No new native Force operation or recovery shortcut is introduced.

#### Fixed gates and abort behavior

Reuse the foundation's predecessor frontend-completion gate, fixed three Reopen injections and status-readiness check. Each new case adds one target gate, so the bound remains two gates per case and one held at a time. All five remain automatic.

| Gate name            | Exact held boundary and response to injected Quit                                                                                                                                  |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `quit-during-create` | Real hidden build has returned; Created completion has not reached the model. After Quit, deliver actual creation success and process its `DestroyReplacement`, never admission.   |
| `quit-before-admit`  | Created was delivered and the inert page is ready, but the admission effect has not executed. Quit aborts that candidate.                                                          |
| `quit-before-show`   | Admission succeeded and the model is `ReadyToShow`, but `begin_show` has not run. Quit aborts. Rechecking the queued Show must refuse it without native dispatch.                  |
| `quit-show-result`   | `begin_show` and real Show ran, visibility was observed, but Shown completion is pending. Inject Quit, then deliver success or withhold completion according to the exact variant. |

While a destruction abort is pending, retain the candidate registration and handle. Call real native destruction only for the model's exact `DestroyReplacement` effect and a candidate still verified hidden and never dispatched to Show. Record the request and return separately. Deliver actual native destruction to the model even if the callback occurs inside the API before its return. Status retirement and exact model exit-permit consumption follow only after the candidate reservation is released. A successful request result alone cannot clear it.

The first three cases require no child close decision or synthetic frontend cleanup because no Show/start or host-cleanup obligation was granted. Their graceful proof instead requires the predecessor's complete cleanup plus the candidate's authorized abort and actual destruction. A visible or initialized candidate cannot use that exception.

For `l09-show-uncertain`, leave Shown completion undelivered after real visibility and Quit. The model remains `Showing` with the reservation retained. A further native fixture Reopen must issue no effects or second candidate. Do not grant starts, issue consent by assumption, destroy under predecessor consent or consume a graceful exit permit. Record retained ownership and use only the catalog's expected-incomplete exit code 2 with scratch retention. The failpoint tests withheld completion, not an actual native API error. Unexpected candidate destruction fails this scoped case rather than satisfying its missing-outcome proof.

#### New evidence records and independent proof requirements

Keep existing native/application/failpoint origins, exact trace tuples and canonical binding records. Add these fixed details only in the five new variants:

| Kind                                | Origin               | Detail and binding                                                                                                      |
| ----------------------------------- | -------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `replacement-show-ready`            | `native-observation` | `admission complete; native Show not dispatched`; child zero/null tuple                                                 |
| `replacement-show-dispatch-started` | `native-observation` | `native-only begin_show succeeded; Show may expose document`; child zero/null tuple                                     |
| `replacement-show-dispatch-refused` | `native-observation` | `pending Show refused after native Quit; no Show dispatched`; child zero/null tuple, before-show case only              |
| `show-completion-held`              | `fixture-failpoint`  | `actual native Show observed; model completion held`; child zero/null tuple                                             |
| `show-completion-withheld`          | `fixture-failpoint`  | `actual Show completion not delivered; model outcome unresolved`; child zero/null tuple, uncertain case only            |
| `quit-race-retained`                | `native-observation` | `Quit retained unresolved Show; no starts, disposal or new replacement`; child zero/null tuple                          |
| `replacement-abort-requested`       | `native-observation` | `shared model requested destruction of never-shown candidate`; child zero/null tuple                                    |
| `replacement-abort-delivered`       | `native-observation` | `exact native candidate destruction delivered; reservation released`; child zero/null tuple                             |
| `replacement-consent-issued`        | `native-observation` | `fresh visible decision issued without initialization permission`; new child close tuple at generation zero             |
| `replacement-consent-observed`      | `application-report` | Canonical `{hash,sentinel}` JSON in that key order, with the exact empty hash and fixed sentinel; new child close tuple |
| `replacement-consent-cancelled`     | `application-report` | `consent-only decision cancelled; visible bootstrap retained`; new child close tuple, failed cancellation path only     |

Two additional fixed observations use the child zero/null tuple:

- `shown-quit-close-requested`, origin `native-observation`, detail `shared model requested a fresh close for shown replacement`. Emit it when the exact `RequestCloseForShownReplacement` effect is received, before predecessor status retirement, fresh close binding or consent. It proves the decision source without inventing a native close callback.
- `quit-race-reopen-refused`, origin `native-observation`, detail `Reopen refused while Quit retains unresolved Show`. Emit it only in Show-uncertain, after its extra Reopen produces no effects or new candidate.

Record cardinalities are exact for a passing case:

- `replacement-show-ready`: one in before-show and both Show cases; zero in during-create and before-admit.
- `replacement-show-dispatch-started` and `show-completion-held`: one each in both Show cases; zero otherwise.
- `replacement-show-dispatch-refused`: one in before-show; zero otherwise.
- `replacement-abort-requested` and `replacement-abort-delivered`: one each in the first three cases; zero in both Show cases.
- `quit-race-retained`: one immediately after the initial Quit in both Show cases; zero otherwise. The uncertain case's extra Reopen does not duplicate it.
- `shown-quit-close-requested`, `replacement-consent-issued` and `replacement-consent-observed`: one each in Show-success; zero otherwise.
- `replacement-consent-cancelled`: zero for any PASS. It belongs only to the failed cancellation path.
- `show-completion-withheld` and `quit-race-reopen-refused`: one each in Show-uncertain; zero otherwise.

Reuse `replacement-gate-held` and `replacement-gate-released` with the four new fixed gate names. Reuse `fixture-quit-injected` with exactly `fixed native Quit at <gate>; not an OS route`, replacing `<gate>` with the selected fixed gate name. This is not a caller-supplied string. Use exactly one Quit stimulus. The uncertain case adds one `fixture-reopen-injected` with fixed detail `fixed Reopen after withheld Show; no new candidate allowed`. Keep it distinct from the initial three Reopen records.

Reuse actual `replacement-show-requested`, `replacement-visible` and `replacement-shown-delivered` where their real actions occur. The new Show-ready/dispatch records are not added to the original 19 traces; those callers still must use `begin_show`. Existing record details remain unchanged. Reuse native `model-exit-permit-issued` and `model-exit-permit-consumed` with the exact accepted tag owning final exit: predecessor for the first three abort cases, child for Show-success. Both include actual status retirement before consumption. The uncertain case has no model exit-permit record.

Both native and Node validators must independently enforce:

- Original per-label binding, fresh owner lineage, unique status lifetimes, budgets and destruction ordering. A callback from an aborted or retired candidate cannot release a different owner.
- The exact target gate, one native Quit stimulus and the required state/effect order. Before-show proof includes successful admission but no Show dispatch; its assertion is `unshown-replacement-not-started`.
- No `replacement-start`, normal child Changed/Ready, generated-text initialization or managed starts in any of these five cases. No candidate Show at all in the first three cases. Their abort exception requires exact authorized candidate destruction and complete predecessor proof.
- Show-success requires actual Show dispatch and visibility, a model-requested fresh child decision, predecessor status destruction, the empty-document acknowledgement, new fenced acceptance and every child cleanup/destruction barrier. The child decision may not be attributed to a fabricated close callback.
- Show-uncertain requires actual observed Show, withheld model completion and retained ownership without candidate destruction, fresh consent, starts, another candidate or graceful permit. Its code 2 result and retained scratch cannot satisfy a graceful case.
- A cancellation record, missing consent acknowledgement, stale generation or borrowed predecessor acceptance prevents a successful Show-success proof. Original 19 proofs remain strict; consent-only exceptions apply solely to this exact new case.

Implementation includes direct native/model call-site updates and focused regressions for the shared management models, fixture, frontend and validators. Build the static frontend before native compilation. The 120-second armed deadline, report schemas, capacities, no-automatic-Force rule and original smoke selection remain unchanged. Full portable checks passed for the prior pre-L10 baseline; see the [cumulative validation record](change-log.md#durable-bundled-plugin-planning). The separately approved desktop sequence reran all six replacement-foundation cases, then ran these five L09 cases. All 11 passed without runtime code changes or retries. That authorization is consumed and complete; this contract authorizes no further desktop run.

## Implemented last-window and fixture Quit slice

**Exact contract and portable implementation approved and implemented.** The owner approved `l10-last-window` and `l10-fixture-quit`, including the `fixture-native-quit-intent` assertion. Both catalog rows are implemented. Full portable integration checks for L10 passed; see the [cumulative validation record](change-log.md#durable-bundled-plugin-planning). The full main native library suite and main Clippy results remain prior evidence and were not rerun. Neither new case is approved for desktop execution or has been run on desktop. The original 24 cases retain their prior evidence, and smoke selection is unchanged.

The 21 remaining unimplemented catalog variants fall into these groups:

| Group                                    | Count | Required proof and main constraint                                                                                                                                                                                                             |
| ---------------------------------------- | ----- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Actual creation refusal (`L07`)          | 1     | Observe a real safe native creation refusal. Withheld completion is already covered and cannot substitute for it.                                                                                                                              |
| Actual Quit/Reopen routes (`L10`)        | 4     | Actual application Quit and macOS Dock Quit/Reopen remain separate from the implemented automatic cases. All four require an operator.                                                                                                         |
| Navigation and document lifetime (`L11`) | 8     | Check reload, document replacement, redirects, history restoration, frames, popups and same-document changes. Review locked native hooks before deciding that a rejected caller also preserved the document.                                   |
| Unexpected destruction (`L12`)           | 1     | Destroy the exact owned workspace before cleanup and retain missing obligations. This is not renderer-crash evidence.                                                                                                                          |
| Force controls (`L12`)                   | 6     | Verify pre-acceptance and foreign-caller refusal, cancellation, expiry, stale tokens and one explicit manual confirmation. Exact native authority and warning contracts need review before extending the fixture's current no-Force interface. |
| Actual renderer crash (`L12`)            | 1     | Establish an ownership-safe trigger and a reliable engine-specific signal. Do not kill shared browser processes by name.                                                                                                                       |

### Approved two-case scope

The implemented scope is `l10-last-window` and `l10-fixture-quit`. Both existing catalog IDs are automatic and require graceful termination. Together they check the difference between closing the final workspace and explicitly quitting the application, without combining that work with platform-menu attribution, navigation or Force authority.

- **`l10-last-window`:** after ordinary accepted close, require all frontend/native cleanup and actual workspace destruction. On macOS, prove that the model reached Idle and that the process remains alive without a live workspace, replacement reservation or status window. On Windows/Linux, require the model's normal exact exit permit instead. The isolated fixture opens no registry, so it cannot certify real registry release.
- **`l10-fixture-quit`:** exercise an explicitly attributed fixture-native Quit route, require a visible loss decision and normal cleanup, then verify the exact one-shot model permit through final process exit. Do not infer explicit Quit from `ExitRequested` or relabel a scripted stimulus as operator activity. This case does not prove application-menu or Dock Quit.

The private `platform_driver.rs` adapter handles Idle observation and retained-permit finalization only for these two cases. It preserves the original 24 cases' behavior and proof requirements. Status retirement retains the exact permit until all actual destruction barriers complete. The shared lifecycle model API is unchanged.

### Approved exact last-window and fixture-Quit contract

**Approved and implemented in the isolated fixture.** Both exact IDs are automatic, with required graceful exit code 0. Add no frontend Quit operation, Force control, registry, plugin host, public SDK change, production startup wiring or new dependency. Native and aggregate report root schemas and existing message envelopes remain unchanged. The original 24 cases keep their current observable behavior, trace shapes and proof requirements. Both catalog rows are implemented. The remaining 21 rows are unimplemented and explicitly not-run.

#### Automatic Quit stimulus and its evidence limit

Source inspection used locked Tauri 2.12.5 and Muda 0.20.0. Tauri's `menu/normal.rs` exposes construction, identity and property operations, not an activation method. Its `menu/mod.rs` wrapper keeps the underlying Muda item private. Muda's `snapshot.rs` provides an activation callback that sends a menu event, but there is no public Tauri bridge to obtain that snapshot for the installed item. `MenuEvent::send` is private in Muda. These findings do not establish that platform-specific native activation is impossible. They establish that the inspected public wrapper offers no portable automatic activation of the existing item.

The automatic case exercises the same native Quit-intent dispatcher used by the custom menu, without claiming that its OS menu callback ran. Its approved catalog assertion is **`fixture-native-quit-intent`**. The ID, automatic flag, platforms, graceful disposition and other two assertions are unchanged. Actual application-menu and Dock cases retain their separate requirements and remain unimplemented.

The private native intent source has exactly two variants: `MenuCallback` and `FixtureScript`. The existing menu callback supplies only `MenuCallback`. The two new fixed scripts supply only `FixtureScript`. Both enter one trusted native dispatcher. No JSON operation, frontend event, caller-selected menu ID or serialized source tag can invoke it. Preserve the existing operator-action record for a real custom-menu callback; record scripted input separately as `fixture-failpoint`. A manually clicked menu during an automatic case is unexpected interference and fails that case instead of satisfying its scripted proof.

This uses no platform pointer access, private dependency internals, forged menu events, Accessibility permissions, input simulation or replacement of Muda's process-global event handler. Shared-dispatcher coverage is not actual menu-callback coverage.

#### Readiness and visible Quit sequence

Both cases use the ordinary initial workspace: attach at generation zero, initialize bounded generated text, report Changed at generation one, then complete Ready. Keep the existing four-field configuration, workspace/status commands and decision/cleanup messages. Do not use replacement bootstrap or consent-only generation-zero messages.

For `l10-last-window`, keep the existing ordinary frontend Close after successful Ready. It must reach the native close callback, synchronous veto and fresh visible decision. Accept only the exact fenced tuple. Preserve hide, awaited consumer/provider callbacks, joined native sentinel and actual workspace destruction.

For `l10-fixture-quit`, suppress that automatic frontend Close only for this exact ID. Once native has processed Ready, queue one fixed script for a later native driver turn. The dispatcher rechecks the same current owner, successful readiness, generation one, no existing decision or cleanup, native visibility and an attached authenticated workspace sink. Native code then issues the fresh close tag through `native_quit(Some(tag))` and delivers the ordinary visible decision. The frontend automatically accepts it through its existing mutation fence, but only after its matching Ready reply succeeds. A normal decision event arriving while that reply is pending is retained with its exact tuple; it does not start acceptance early. A failed, mismatched or missing reply grants no fallback, and a duplicate/foreign retained decision fails. This readiness guard is confined to the new fixture-Quit case and uses existing wire shapes. The fixed script cannot run twice or fall back to frontend Close. Missing or failed Ready, unknown visibility, a prior decision, cancellation or any foreign input blocks success. Do not fabricate a `close-veto` record for a decision originating from the Quit dispatcher.

In either case, cancellation preserves ordinary model semantics and the generated document. It stops this automatic expected-success script. Do not automatically close again, retry Quit, or turn cancellation into expected-incomplete PASS. Lost/rejected acceptance replies do not reopen editing or authorize disposal outside the exact accepted tuple.

#### macOS Idle observation and later test-ending Quit

Only `l10-last-window` on macOS enters this phase. After the model returns the exact `EnterIdle` tag, do not finish the report or install a bridge exit permit. Retire any status using the existing late-Ready-safe path and await its actual destruction. Retain the released workspace's close tag solely for evidence and the later exact exit permit; no live document authority survives.

Before starting the observation, require model phase Idle, no current owner, no replacement reservation, starts disabled, no pending driver cleanup or finalization, and every workspace/status registration either destroyed and revoked or absent. The stable `Manager::webview_windows()` enumeration must be empty. This fixture constructs only managed WebView windows; do not broaden that check into a claim about arbitrary OS windows or enable Tauri's unstable window API. Destroyed evidence records may remain within the existing bounded ledger; an empty record collection is not required. Retained historical handles and close records are not live workspace owners. The fixture never opened a registry and must not claim real registry release.

The implemented duration is **at least 5,000 native monotonic milliseconds**, measured between two acknowledged UI-thread observations. This is a finite liveness observation, not a production timeout or the five-second cleanup-status threshold. Do not create a window, unhide anything, poll workspace JavaScript or add a heartbeat to keep the application alive.

The driver schedules one UI-thread observation with `run_on_main_thread`. Its native callback obtains the stable managed-WebView-window enumeration and returns a bounded internal observation to the driver. The private completion carries exactly the released `CloseTag`, an `IdleProbe` enum (`Start` or `Complete`) and an `empty: bool`. It carries no frontend-selected identity, window labels or arbitrary text. The driver tracks one matching pending probe; foreign, duplicate, reversed or unsolicited completions fail. The probe captures emptiness, not a new ownership decision. Before recording each successful observation, recheck the exact released tag, Idle model state, ledger and absence of live windows. After the first acknowledgement, native scheduler ticks keep checking the model/ledger without sending frontend work. At or after 5,000 milliseconds, schedule one final UI observation and require its acknowledgement. There is at most one observation pending. Each has a five-second native response bound inside the unchanged overall case deadline; no synchronous wait may hold the registrations mutex or block the UI thread. Unknown enumeration, a missing acknowledgement, an unexpected new owner/window or an unexpected permit fails the case. Ticks do not fabricate intermediate UI observations.

After the final acknowledgement, inject exactly one separately attributed fixture Quit through the native dispatcher. Require `native_quit(None)` to return one graceful Exit permit bound to the already released close tag, with no new decision, status or workspace. Normal last-window close reached Idle; this later fixture Quit ends the laboratory run. Never describe it as an automatic macOS last-window exit or an actual OS Quit route.

On Windows/Linux, `l10-last-window` instead requires the model's normal graceful Exit effect after release. No Idle record, observation timer or scripted Quit is allowed. `l10-fixture-quit` requires explicit Quit to reach Exit directly on every platform; entering Idle in that case fails.

#### Exit permit, terminal report and native callback ordering

The shared-model API is unchanged. For these two cases, retain the exact `ExitPermit` returned by `Effect::Exit`. Require `unfinished_cleanup:false`, the correct accepted close tag, no current/replacement owner and no duplicate permit. Record issuance, then finish any required status retirement without consuming the permit early. A successful destruction request cannot substitute for an actual callback. Resumed finalization retains the original permit rather than relying on an optional argument supplied by a later event.

After all workspace and status destruction barriers, consume that exact model permit once. Record successful model consumption before the terminal marker. A foreign or already-consumed permit cannot authorize exit; portable tests must check repeat consumption returns false. Do not call it again merely to generate a runtime proof record. Missing permission fails without graceful PASS.

Use the existing atomic terminal-report path, but give these two cases an exact terminal detail that identifies model-authorized exit rather than the legacy generic laboratory-stop wording. The shared bridge code-0 slot remains unavailable until the terminal report has been committed successfully. Only then arm it once and call `app.exit(0)`. A report failure must not arm graceful exit. Do not overwrite a pending slot or use a missing code as explicit Quit. The existing native ExitRequested handler takes a matching code-0 slot once; a second callback without fresh permission is vetoed and is never a new Quit request.

The bounded report ends before the final ExitRequested callback. Therefore its model-permit records are not evidence that the callback has already consumed the bridge slot. Native tests must exercise callback matching, one-time slot consumption and duplicate/foreign-code veto. Desktop success additionally requires the supervisor's actual exit-code and process-tree checks. The implementation adds no post-terminal record, supplementary output frame or fabricated callback observation. Preserve that evidence limit in documentation.

#### Exact new records and independent proofs

Use the existing trace fields. Each new record binds the initial workspace document and generation one. Records after the visible decision use its non-null accepted close attempt. The pre-decision fixture Quit stimulus and dispatch records instead use a null attempt. No new service, document, attempt or generation is minted after successful cleanup.

| Kind                                 | Origin               | Exact detail and cardinality                                                                                                                                                                                       |
| ------------------------------------ | -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `fixture-quit-scripted`              | `fixture-failpoint`  | `fixed native Quit through shared dispatcher; no menu callback claimed`; once in fixture-Quit on every platform, or once after completed Idle observation in macOS last-window; zero in Windows/Linux last-window. |
| `fixture-quit-dispatched`            | `native-observation` | `shared native Quit dispatcher accepted fixed fixture source`; once after the matching script record.                                                                                                              |
| `platform-idle-entered`              | `native-observation` | `shared model entered Idle after final workspace cleanup`; once only in macOS last-window, before the first UI observation.                                                                                        |
| `platform-idle-observation-start`    | `native-observation` | `native UI acknowledgement: no live windows; released owner remains Idle`; once only in macOS last-window, after any status destruction.                                                                           |
| `platform-idle-observation-complete` | `native-observation` | `native UI acknowledgement: no live windows; Idle retained for at least 5000 ms`; once only in macOS last-window, at least 5,000 trace milliseconds after start and before the script.                             |
| `platform-exit-permit-issued`        | `native-observation` | `exact graceful model exit permit retained for finalization`; once, with the full canonical close-binding JSON in a separate existing `workspace-close-bound` record.                                              |
| `platform-exit-permit-consumed`      | `native-observation` | `exact graceful model exit permit consumed once after all native destruction`; once after issuance and every required workspace/status destruction observation.                                                    |

The existing `test-termination-permit` record remains last. Its exact detail for these two cases is `fixture requests code 0 only after exact graceful model permit consumption`. It records the pre-exit authorization boundary, not an actual OS event. Reuse existing generated-text hash, readiness, visible decision, acceptance, hiding and cleanup records with their existing details. Add the existing canonical `workspace-close-bound` record for the initial close tag in these two cases only; do not add any of these records to the original 24 traces.

Both native and Node validators independently enforce the complete initial workspace cleanup, exact tag/tuple lineage, native visibility before decision/acceptance, fixed-source cardinality and ordering, no replacement or starts, exact status destruction, and exit-permit records before terminal closure. Require exactly one workspace lifetime. A status window is optional under ordinary timing; if one exists, it must have its own exact readiness and destruction proof before permit consumption. No extra status may be created during Idle observation.

- `last-workspace-cleanup-complete` requires all separate cleanup barriers, actual destruction and no retained live workspace.
- `platform-idle-or-exit` requires the complete five-second Idle observation and later scripted test-ending Quit on macOS, or direct model Exit without a script on Windows/Linux.
- `fixture-native-quit-intent` requires the fixed script and shared dispatcher before the new visible decision, with no frontend Close or fabricated native close callback. It does not prove menu activation.
- `explicit-quit-exits` requires the scripted Quit, exact accepted generation, complete cleanup and direct Exit on every platform, never Idle.
- `exact-one-shot-exit-permit` requires exact issuance/consumption and terminal ordering. Actual code-0 process exit and process-tree cleanup remain separate supervisor requirements. It makes no post-terminal callback-observation claim.

Missing/reordered/duplicate records, unexpected operator-menu activity, wrong-platform Idle behavior, premature test exit, reused consent, a changed generation, missing actual destruction or any normal-start grant fails. Neither case can be relabelled expected-incomplete. The runner retains failed scratch and stops rather than retrying.

#### Implemented scope and validation boundary

Only these two cases and the required private adapters are added. Both catalog rows are implemented with matching native/frontend scripts and independent native and Node validators. The approved assertion is `fixture-native-quit-intent`; all other flags and original smoke IDs are unchanged. Production code continues sharing the existing pure lifecycle model without changing its API or normal startup wiring. Full portable integration checks for L10 passed; see the [cumulative validation record](change-log.md#durable-bundled-plugin-planning). The full main native library suite and main Clippy results remain prior evidence and were not rerun. Neither L10 case is approved for desktop execution or has been run on desktop.

Portable tests must cover the five-second boundary and delayed/missing UI acknowledgements with an injected monotonic clock, no live-window/model ownership regressions, both status destruction callback orderings, status Ready arriving late, a foreign/repeated intent, failed readiness, lost acceptance replies, cancellation, permit retention through status retirement, foreign/repeated permit consumption, terminal-write failure, one-time bridge exit matching and forged/reordered/missing report evidence. Run the original 24-case portable regressions. Build static frontend before native compilation. All existing capacity, setup, 120-second armed-case, process-containment and no-automatic-Force limits remain unchanged. Desktop execution, exact selectors and regression reruns require a later separate approval.

## Approval boundary and remaining decisions

The owner approved the two L10 cases, their [exact last-window and fixture-Quit contract](#approved-exact-last-window-and-fixture-quit-contract), the `fixture-native-quit-intent` assertion and portable implementation. They are implemented. Full portable integration checks for L10 passed; see the [cumulative validation record](change-log.md#durable-bundled-plugin-planning). The full main native library suite and main Clippy results remain prior evidence and were not rerun. Neither case is approved for desktop execution or has been run on desktop.

The owner approved the five L09 cases, their [exact contract](#approved-exact-quit-race-contract) and portable implementation, now implemented. All five passed the separately approved local macOS desktop sequence after the six replacement-foundation reruns. That desktop authorization is consumed and complete. No further execution is approved.

Full portable integration passed: the static frontend build, combined Node checks, fixture all-target native suite, focused shared lifecycle suite, fixture all-target Clippy with warnings denied, and both Cargo formatting checks. The full main native library suite and main Clippy passed previously and were not rerun. See the [cumulative validation record](change-log.md#durable-bundled-plugin-planning) for the cumulative results. These checks provide no desktop authorization or evidence.

The owner approved the plugin-free assembly, full matrix, evidence rules, laboratory capacities and supervision design, and fixture implementation. Native, frontend and runner infrastructure and the ten-variant smoke subset are implemented. The exact three-case extension and its manual readiness notification are implemented. The owner also approved the exact six-case replacement contract and the five-case Quit-race contract and their portable implementation, now implemented. The five Quit-race cases also have passing local macOS desktop evidence from the latest approved sequence. Full portable checks passed for the prior tested baseline; see the [cumulative validation record](change-log.md#durable-bundled-plugin-planning). The catalog marks 26 of 47 variants implemented. The other 21 remain planned and explicitly not-run.

The original 24 variants have passing local macOS evidence across separate invocations. The latest 11 share a tested pre-L10 source snapshot: six replacement-foundation reruns followed by five L09 cases, all sequential without runtime code changes or retries. Eight verified graceful code 0 and scratch removal. The two L07 creation-negative cases and `l09-show-uncertain` verified expected-incomplete code 2 with unfinished ownership and retained scratch. Native report assertions and supervisor process-tree cleanup were verified for all 11. They share one native/frontend source-hash pair but have distinct rebuilt executable hashes, not one binary artifact. The older 13 results, including expected-incomplete L05 results, remain historical evidence with varying source hashes. This is not a single clean smoke aggregate, full 47-variant matrix PASS or common-source run. Three earlier failed cases remain retained, and source hashes vary across the complete evidence set. Qualification remains false. Planning the remaining 21 variants and further evidence review require an owner decision. Broader platform validation still needs separate approval. Further execution and expansion are not automatically approved. The [cumulative validation record](change-log.md#durable-bundled-plugin-planning) records retained failures, passing exact runs and fixture-only fixes. Failed scratch and evidence remain retained; no automatic retry or campaign expansion is authorized. Full desktop campaigns, other platform targets and VM execution still need separate approval. Production integration and new privileges remain outside this approval. Actual native OS Quit/Reopen, actual creation refusal, renderer-crash triggering, complete navigation evidence, minimum-version/architecture coverage and broader platform/storage qualification remain unresolved gates. A platform limitation or new authority/lifetime mechanism must return for review rather than be hidden by an always-successful adapter.

## Source entry points

- [`Lifecycle` and driver requirements](../../src-tauri/src/plugin_management/lifecycle/README.md): shared state/effect contracts and missing native evidence.
- [`owner/`](../../src-tauri/src/plugin_management/owner/): implemented registry-backed owner; not the subject of this plugin-free campaign.
- [`enablement_campaign_windows.rs`](../../prototypes/application-integration/src-tauri/src/enablement_campaign_windows.rs): existing before-creation lifetime tracking and actual destruction callbacks. Its labels and artifact-host roles are not the lifecycle fixture contract.
- [`enablement_campaign_lifecycle.rs`](../../prototypes/application-integration/src-tauri/src/enablement_campaign_lifecycle.rs): existing drain/replacement mechanics. Its native cleanup result does not prove awaited frontend-host cleanup.
- [`shutdown.rs`](../../prototypes/application-integration/src-tauri/src/shutdown.rs) and [`shutdown_window.rs`](../../prototypes/application-integration/src-tauri/src/shutdown_window.rs): current independent status pattern. Its two-second threshold is not the approved bundled five-second threshold.
- [`campaign.rs`](../../prototypes/application-integration/src-tauri/src/campaign.rs) and [`enablement_campaign.rs`](../../prototypes/application-integration/src-tauri/src/enablement_campaign.rs): existing exit interception, not proof that every explicit Quit route is distinguished.
- [`replacement.rs`](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/replacement.rs): closed replacement-foundation and Quit-race IDs, gate names, evidence constants and canonical binding details. [`replacement_driver.rs`](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/replacement_driver.rs) executes staged effects. [`replacement_assertions.rs`](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/replacement_assertions.rs) checks native per-lifetime proof. [`replacement_driver_tests.rs`](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/replacement_driver_tests.rs) and [`replacement_tests.rs`](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/replacement_tests.rs) cover portable regressions. [`quit_race_tests.rs`](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/quit_race_tests.rs) adds the five-case regressions.
- [`platform_driver.rs`](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/platform_driver.rs): private L10 Quit dispatch, acknowledged Idle observation and retained-permit finalization. [`platform_assertions.rs`](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/platform_assertions.rs) supplies native proofs. [`platform_driver_tests.rs`](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/platform_driver_tests.rs) and the L10 regressions in [`assertion_tests.rs`](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/assertion_tests.rs) cover driver and validator behavior.
- [`run.mjs`](../../prototypes/application-integration/run.mjs), [`platform.mjs`](../../prototypes/application-integration/platform.mjs) and [fixture README](../../prototypes/application-integration/README.md): shared artifact and supervision infrastructure. [`lifecycle-runner.mjs`](../../prototypes/application-integration/lifecycle-runner.mjs), [`lifecycle-report.mjs`](../../prototypes/application-integration/lifecycle-report.mjs) and [`lifecycle_fixture/`](../../prototypes/application-integration/src-tauri/src/lifecycle_fixture/) implement the separate campaign.
