# Stage 5D: project content in the desktop app

**Approved direction: D1–D5. Desktop integration is not implemented.** The [first coordinator tests](#stage-5d1-coordinator-tests) implement L1–L3 in the Rust library only. The goal is to let an official bundled plugin count the entire manuscript, including unloaded chapters and accepted edits that Git has not recorded yet. The writer should not have to save, update files or wait for the count.

The [packaged counter](word-count-packaged-measurement.md#packaged-manuscript-results) used a synthetic grant and separate test documents. The [authorization tests](content-authorization-review.md) used installed packages and a disposable registry. The [concurrency tests](content-concurrency-review.md) used generated content and controlled scheduling. None of these paths authorizes the desktop app to deliver a chapter to a plugin.

## D1. Give the application one Rust owner for plugin services

**Recommendation:** start one coordinator from the [normal desktop entry point](../../src-tauri/src/lib.rs). Keep the [local project session](../../src-tauri/src/local_project/mod.rs) responsible for writing and history. A plugin must not open its own project or registry. Separate owners per window would make it possible to miss a denial or exceed process limits.

- The coordinator owns the [registry lifetime](application-integration-plan.md#application-startup-and-ownership). One permission coordinator orders all changes that can affect access. Apply restrictions immediately, even if saving a denial fails. Keep that restriction through reload and reopen in the same session. Expand access only after durable success and a consistent reread. An unknown transaction outcome invalidates credentials and requires recovery. A registry health signal alone cannot detect a changed grant.
- Share request accounting and snapshot limits across the process. Give each project opening its own content service and writer-priority queue. Rotate among admitted readers. Bound each subscriber's pending changes independently. A slow subscriber must not hold up the writer or other readers. Share immutable baseline data, not credentials, pending requests or a cache of chapter bodies.
- Keep app-owned editing available if registry ownership, initialization or recovery prevents startup. Explain the blocker. Withhold affected starts and management writes. Do not silently migrate the [session-only bundled features](enablement-application-review.md).

**Production blocker:** no storage target is qualified for [first creation or publication](registry-implementation-review.md). Acquire the location lease before inspecting the registry. Open only the strictly selected generation. A missing root means initialization is blocked. Do not seed a fixture database, search for another generation or store approvals elsewhere.

**Check:** simulate unavailable storage, a failed denial and an uncertain write. Verify editing remains available, old requests cannot deliver results and recovery never restores an old credential.

## D2. Bind work to one project opening

**Recommendation:** distinguish the durable registration that can retain approvals from the temporary opening that can use them. Validating the [approved project location](implementation-plan.md#local-project-registration) is a prerequisite for project-specific authority. Neither the project title, the ID in `project.json` nor a path alone proves identity. Review directory replacement, aliases, platform encodings and explicit relinking before relying on this check.

1. **Open or create.** After the writer opens the project, assign a fresh Rust opening identity. Bind the current editor document to it. Keep analysis unavailable until registration, registry state, component eligibility and permissions are verified. A copy at another location needs a new registration. Never transfer a registration to a detected replacement directory automatically.
2. **Review Close.** Let the [workspace](../../src/lib/editor/local-project/LocalProjectWorkspace.svelte) handle composition, pending operations and any history failure prompt. A cancelled prompt is not a committed close. Resume only if the opening and authority are still valid.
3. **Commit Close.** Stop new analysis, revoke opening credentials and suppress late replies before frontend teardown. Cancel pending captures and reads. Preserve the writer's ordered recording and close checks. Drain work that still needs the opening before releasing it. Keep resource charges until worker and private storage cleanup finish. If Close fails, retain the editor. Require reconciliation and fresh attachment before restarting analysis.
4. **Reopen.** Recheck durable decisions. Never reuse a credential, snapshot, notification, cached count or outstanding reply, even at the same revision.
5. **Quit.** Route window Close, app Exit and explicit exit completion through the same shutdown decision. Preserve the writer's right to stop exit. Once writing is settled, stop global admission, drain requests and settings writes, finish registry cleanup including pending open attempts, then release the location lease and exit. An empty project slot alone is not enough to exit.

**Check:** cancel a prompt, fail a close, reopen the same project and quit with no project. Repeat with a stalled editor, an active Git read and pending registry startup. Verify late completions cannot target a new opening or release ownership early.

## D3. Capture accepted edits without changing recording

**Recommendation:** use one workspace adapter for the [editor capture state](../../src/lib/editor/local-project/capture-state.ts). Today the desktop workspace does not connect that state in ordinary use. It supports one observer. Let Rust distribute bounded changes to authorized subscribers instead of installing one editor observer per plugin.

1. Track accepted authored edits and outline changes, excluding provisional composition and pagination artifacts. Keep changes submitted for recording until their confirmation arrives. The editor can clear dirty flags before Git replies, so dirty chapters alone are insufficient.
2. Order the short capture with recording, Undo, Redo and Visit revision. Pin the confirmed active revision and outline, not the revision last published to ordinary files. Freeze the pending changes against that position for `live`. Include replacements and removals. For `recorded`, use only the confirmed position. Reject mismatched or expired replies. Never hold the project mutex while waiting for the editor.
3. Release project ordering before transferring bodies or counting. Read unchanged chapters on demand from the pin. Review and extract the private [pinned reader](../../src-tauri/src/local_project/storage/pinned.rs) separately from its test harness. Ordinary chapter commands compete for the writer's nonblocking lock. Do not use them for scans. Never mount unloaded chapters, force a commit, create an Undo item or update ordinary files.
4. Keep each scan on its original snapshot. Reuse a count only for the same opening, mode, chapter and unchanged body version. A rename need not reread a body. A missed change summary requires checking the full outline and versions again. Release snapshots promptly.
5. Rust rechecks authority and position before delivery. The workspace also checks its current editor generation for the requested mode before displaying a total. Invalidate stale totals when edits or history transitions make them obsolete. A notification may arrive after a result. If recording becomes uncertain, suppress current totals and block new captures in both modes until reconciled. A failed ordinary file update alone does not invalidate known history.

**Check:** compare incremental results with an independent recount. Include an unloaded chapter, two overlapping edits with only one confirmed, chapter removal, composition, history moves and a late reply after revocation. Verify analysis leaves Git and ordinary files unchanged and writing never waits for a scan.

## D4. Reuse Tauri without sharing management authority

**Recommendation:** compose one normal invoke handler with the [existing application commands](../../src-tauri/src/local_project/mod.rs). Do not install a second handler that can replace the first. Preserve separate benchmark and verification entry points. Use the [three private plugin routes](native-ipc-review.md#1-route-by-responsibility):

- `plugin_activation` attaches and ends an activation. The host awaits native attachment, calls the plugin's synchronous setup callback and waits for native confirmation before publishing contributions or starting dependents. Hold setup requests until confirmation. Abandon failed setup. Keep the no-native path synchronous.
- `plugin_request` accepts only typed operations authorized for that activation and opening. Content access does not grant file access, history browsing, writes or arbitrary Rust calls.
- `plugin_control` handles cancellation, acknowledgement and disposal even when reads have filled the queue.

Rust targets the enrolled editor for a bounded capture exchange. Accept a reply only for the expected document, opening and outstanding capture. It supplies data, not permission. This is an app-only exchange, not a general plugin route. Do not expose fixture writer, diagnostic or result commands.

Bind calls to the actual WebView, role and current document lifetime. Invalidate bindings on navigation, reload or destruction. Only the separate [plugin-free management WebView](native-services-plan.md#trusted-management-window) may confirm a Rust-prepared review by its current review ID. Recheck the plan and caller at confirmation. Workspace Settings may request a review, not approve it.

**Check:** test raw invocations from the wrong role, replay, document replacement, failed setup and cancellation at capacity. Audit [capabilities](../../src-tauri/capabilities/default.json), built-in commands, events, navigation and [content security policy](../../src-tauri/tauri.conf.json). A window label or token cannot identify a script in shared JavaScript. A valid draft reply cannot prove the text is truthful. Browser networking can transmit readable content. Keep external loading blocked.

## D5. Start with an opt-in bundled word counter

**Recommendation:** make the counter a project component, initially disabled. Enabling it requests a start, not a grant. Require `project.content.read` for `project` under the same [permission rules](native-permission-review.md) as future packages. Preserve Secure and Trust mode behavior and denial precedence. Official status gives no extra access.

Use the existing frontend host for trusted bundled code. Schedule counting through managed tasks and move expensive work to a worker. This avoids another WebView and a second host lifecycle. A dedicated consumer WebView, as in the fixture, would separate the consumer document but needs additional transport, startup and cleanup. A worker protects responsiveness, not secrets. Neither option replaces the trusted management window or settles isolation for external code.

**Catalog blocker:** the [durable descriptor](../../src/lib/plugins/bundled/bundled-catalog.json) covers only Editor and Basic Menu. Both are application components without native permissions. It is not the full workspace UI catalog. The [bundled registry read](enablement-bundled-durable-review.md#next-contract-checkpoint-coherent-acquisition-and-catalog-agreement) returns choices and retry policy. The installed-package read requires accepted artifacts. Neither supplies a bundled project component with verified grants.

Review an explicit catalog transition and a consistent registry read for bundled identity, declarations, project choices, scope acknowledgements and effective permissions. Preserve both existing identities, one-time defaults and saved choices. Require the app and Rust descriptors to agree. Do not invent an installation, artifact ID or publication receipt. Recognizing a permission in registry schema 3 does not solve this problem.

**Check:** verify upgrades preserve choices and create no grants. Verify disabled, denied, revoked and mismatched components cannot read. Compare live and recorded counts on real projects only after separate approval. The [fixture counting rule](word-count-review.md#wc3-count-incrementally-using-a-fixed-test-rule) is not a production language policy.

## Approval and execution order

Approval of D1–D5 covers the architecture only. It does not authorize implementation, a database migration, desktop wiring, packaging or launches. Request separate approval for each step:

1. **[Stage 5D.1](#stage-5d1-coordinator-tests) is implemented in tests.** The internal coordinator exercises readiness loss, admission, cancellation, failed Close, reopen and shutdown. Normal startup and production storage are unchanged.
2. **Resolve durable authority:** follow the [approved Stage 5D.2 bundled transition design](bundled-content-review.md). Review upgrade tests, project location matching and production registry qualification separately. Require evidence for each supported storage target before enabling creation there.
3. **Connect trusted callers:** review management and recovery, document enrollment, the command inventory, exact capture messages, subscription delivery and shutdown ordering. Test the editor adapter and pinned reads before registering live routes.
4. **Integrate the counter:** agree on the author-facing content API, worker budgets, counting rules, result freshness contract and display location. Verify the official component uses the same restricted service without test credentials.
5. **Verify rollout:** separately approve packaged tests for authorization, failure recovery, real Git contention, concurrent readers, typing latency, memory on the 8 GB baseline and cleanup. Set production limits from evidence. External loading and executable backend components each need their own security review.

## Stage 5D.1: coordinator tests

**L1–L3 are approved and implemented in Rust tests only.** The [coordinator tests](../../src-tauri/src/plugin_native/coordinator/tests.rs) check whether the host can prevent stale delivery without releasing resources too soon. They vary the order in which the writer, registry and workers finish.

### Scope and ownership

The [test coordinator](../../src-tauri/src/plugin_native/coordinator/mod.rs) uses the existing [activation gate](../../src-tauri/src/plugin_native/activation/mod.rs) and [request owner](../../src-tauri/src/plugin_native/requests/mod.rs). A confirmed content activation can reserve a capture or chapter read. The host checks cancellation before dispatch. A worker can release its dependency on the opening before its private cleanup finishes. The request remains charged until final cleanup. The host checks delivery at that point.

The model has one process, one writer slot, one reader at a time and successive openings. Tests supply permission records separately from registry readiness. They advance [startup and shutdown](../../src-tauri/src/plugin_native/coordinator/shutdown.rs), settings, writer and worker completions explicitly. They use synthetic work, not chapter text. The [registry tests](content-authorization-review.md) verify durable decisions separately.

### Decisions for this slice

- **L1. Admission and invalidation.** Serialize lifecycle changes with admission and final delivery. Require a ready service, current opening, enrolled document and valid activation. On loss of registry authority, stop protected work across the process. On document loss, retire its bindings. Reject late success even if readiness returns. Recovery requires fresh attachment. Keep cancellation and cleanup available while ordinary admission is closed.
- **L2. Writer handoff.** Treat a prompt as reversible. Cancellation cannot undo an independent revocation. At committed Close, reject new work and invalidate the opening before requesting cancellation. Allow writer recording to finish independently. Require writer success and completion of opening-dependent work before reporting the opening released. On writer failure, retain the editor and keep analysis blocked until explicit reconciliation and fresh attachment. Do not make the coordinator decide whether a draft can be discarded.
- **L3. Cleanup and exit.** Match each completion to its owning attempt or work item. A cancellation request is not a completion. Keep reservations until the corresponding cleanup finishes. After writer clearance, make shutdown irreversible and idempotent. Drain protected work and settings results, then await registry or [opening-attempt cleanup](application-integration-plan.md#opening-failure-and-cleanup). Release location ownership last. A late successful startup must be drained, not promoted to Ready. Report cleanup failure separately from the original error. Never mark failed cleanup as a clean exit.

### Tested sequences

| Controlled sequence                                                                                              | Expected observation                                                                       |
| ---------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| Startup blocked, settings unavailable or ready without permission                                                | No protected admission. The writer can still operate.                                      |
| Invalidate before dispatch, during work or between completion and delivery                                       | No stale success. A new activation cannot inherit old requests.                            |
| Cancel a Close prompt with and without an intervening denial                                                     | Only still-authorized work can continue.                                                   |
| Commit Close with a stalled capture and a running read. Complete the writer first, then repeat in reverse order. | No late delivery. Release waits for both prerequisites. Independent cleanup stays charged. |
| Fail Close, reconcile and reopen at the same revision                                                            | The draft remains available. Old handles and duplicate cleanup cannot affect new work.     |
| Quit twice with no project while startup or a settings result is pending                                         | One drain sequence. No return to Ready. No premature lease release.                        |
| Fail startup and delay or fail its cleanup                                                                       | Preserve both outcomes. Neither a timeout nor a dropped handle proves completion.          |

Separate cases verify that replacing the editor document requires enrollment and fresh attachment. Dropping a task or supplying a different opening's completion does not release the original reservation.

Run the focused tests from the repository root:

```sh
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib plugin_native::coordinator
```

These tests verify ordering, not actual Git recording, draft retention, database cleanup or WebView delivery. They do not exercise production commands, storage creation, migrations or the SDK. No desktop launch is needed.
