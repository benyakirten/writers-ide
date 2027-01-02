# Stage 5C: concurrent project content readers

**Proposal for owner review.** Decisions M1–M5 would authorize a Rust test experiment only. They do not change desktop behavior, the SDK, permissions, the Tauri protocol or production limits. No packaging or launch is part of this proposal.

**Question:** Can a project-wide counter, a reader checking one chapter and a slow change listener use the same opening without delaying the writer, leaking authority or displaying an outdated result as current?

The [Stage 5B tests](content-authorization-review.md) check a reader against saved decisions. Their second activation belongs to a different project. The [packaged counter](word-count-packaged-measurement.md#packaged-manuscript-results) used one consumer and a synthetic grant. Neither case shows how independent components compete within one project. The [existing Rust notification model](../../src-tauri/src/plugin_native/fixture/content/notices.rs) combines changes but does not exercise registry-backed delivery.

## M1. Share the opening, not authority

Extend the [test coordinator](../../prototypes/native-services/src-tauri/src/capture/authorization/mod.rs) with three distinct generated project components. Verify and select each package through the [registry fixture](../../prototypes/native-services/src-tauri/src/capture/registry_fixture.rs). Use the real resolver and save each decision separately. Keep the required provider as a dependency of the scanner only. Keep the second project for negative tests. Do not raise the [registry population limits](enablement-persistence-review.md#s1-add-one-complete-bounded-durable-read).

- The scanner reads a generated manuscript one chapter at a time. The short reader requests one chapter repeatedly. The listener can withhold a receipt while another component receives updates. These are scripted Rust clients, not executable plugins. Use both a shared window and separate windows. A separate window must not change the project opening under test.
- Rust owns one project order, editor source and capture exchange per opening. Keep the [one-exchange rule](content-transport-review.md#t2-pin-before-moving-text) through claim or cleanup. A competing capture gets `limit-exceeded` before another editor notice. Once claimed, a snapshot must not prevent another eligible capture. Fair chapter scheduling does not guarantee capture admission.
- Bind each request, subscription, snapshot and result to its own activation, document and exact opening. Match decisions by component, permission and coverage. The [Stage 5B restriction key](content-authorization-review.md#b4-order-live-restrictions-and-durable-decisions) can no longer assume one fixed reader. Preserve the identity of each unsaved restriction across reload and reopening. Recheck affected dependents, not every reader indiscriminately. Registry uncertainty still stops everyone.
- Reuse the [activation gate](../../src-tauri/src/plugin_native/activation/mod.rs), [capture owner](../../prototypes/native-services/src-tauri/src/capture/owner.rs) and [request accounting](../../src-tauri/src/plugin_native/requests/mod.rs). Move shared test state to the level that owns it. Do not give each reader a fresh process budget. Keep the packaged modes unchanged.

**Why not use three credentials for one component?** That could exercise request ordering but would miss decisions intended for one component, dependency loss and accidental cross-component cancellation.

## M2. Give writers priority and rotate admitted reads

Use one test worker for chapter reads per opening. This is a scheduling experiment, not a desktop thread count. Compare a first-in, first-out baseline with rotation by activation using the same requests, capacity and writer events. Both should start immediately when there is no contention. Prefer rotation because multiple requests from a scanner should not buy it extra turns.

1. Check authority, setup, snapshot ownership, chapter membership and expiry. Reserve the full call, read and byte allowances before retaining a waiting chapter request. Refuse excess demand immediately. Keep no uncharged queue, automatic retry or extra copy of a waiting body. Use the earlier of the original 30-second read deadline and snapshot expiry.
2. Keep requests in arrival order within each activation. While a chapter runs, keep its activation out of the ready list. When the chapter finishes, put that activation at the tail if it still has work. Each other activation joins the tail once when it becomes ready. Remember this order across writer pauses. Skip empty or stopped readers. Do not spend a turn on a cancelled request. Never let immediate dispatch bypass older eligible work.
3. When a recording or history move is pending or active, start no further chapter work on that opening. A running operation may finish. The writer does not wait for a reader, callback or acknowledgement. Release project ordering after the short pin step. Never hold the owner lock during editor, storage or worker waits. Other openings remain eligible within shared limits.
4. Recheck service validity, credential lifetime, opening, snapshot, cancellation and the original deadline before dispatch, resume and delivery. A read resumes on its original pin, never the latest revision. Process cancellation, disposal, expiry, revocation and Close even while the writer is stalled or capacity is full. Remove waiting work promptly. Keep running work charged until it and its storage cleanup stop.

**Progress test:** with a stable set of `N` continuously eligible, admitted activations, each must get a turn within `N` chapter dispatches. Test with an older scanner backlog as well as alternating arrivals. For example, if the scanner has a second chapter waiting when the short reader arrives during its first read, run the short reader next. Count dispatches, not elapsed seconds. A long chapter can still take longer than a short one. Continuous writing may cause expiry. Never delay a writer to rescue a scan.

**Admission is separate.** A scanner can exhaust the window before another request arrives. The refused caller has no position in the rotation. Test and report those refusals separately. Reserving a slot per plugin would reduce usable capacity and cannot cover an arbitrary number of plugins. Do not promise starvation-free admission or fairness between packages with different numbers of activations.

The [packaged priority path](word-count-ipc-review.md#stage-4c14-evidence) holds one unreserved wait for its single counter. Do not multiply that exception across plugins. Charging waits in this experiment trades some throughput for a bound on all accepted work.

## M3. Bound memory and share only immutable source data

Keep the tightest [request limits](native-ipc-review.md#w3-starting-budgets), [content limits](project-content-review.md#c5-bound-lifetime-and-work) and [upload limits](content-transport-review.md). Count setup and retained state across all participating owners. Check these limits before growing a collection or starting work.

| Resource                                      | Per activation | Per window | Per process |
| --------------------------------------------- | -------------: | ---------: | ----------: |
| Admitted calls, including setup waits         |              8 |         32 |          64 |
| Read slots                                    |              2 |          4 |           8 |
| Reserved read bytes                           |         32 MiB |     32 MiB |      64 MiB |
| Effective simultaneous full read reservations |              2 |          2 |           4 |
| Subscriptions, including setup                |              4 |         16 |          32 |
| Snapshots, including setup                    |              2 |          4 |           8 |
| Retained outlines and pending bodies          |         16 MiB |     32 MiB |      64 MiB |

A chapter reply is limited to 8 MiB, but the [shared accounting](../../src-tauri/src/plugin_native/requests/budget.rs) reserves a full 16 MiB read. Two such reservations fill a window. Use different windows to test three admitted readers or a scanner with two requests plus a short reader. Test shared-window refusal separately. Charge staged input to the editor window, not each consumer: 8 MiB per editor window and 16 MiB per process. Preserve the 10-second setup deadline through claim and the original 60-second snapshot lifetime.

**Recommended sharing boundary:** allow independent captures to reference the same immutable generated source bytes already held by the [baseline](../../prototypes/native-services/src-tauri/src/capture/data/mod.rs). Each capture still freezes its own outline, mode, history position and accepted edits. Charge the full retained cost to each snapshot even if the allocation is shared. Validate access separately on every delivery. Never share handles, mutable buffers, credentials, subscription state, result records or a private Git reader. Never use a plugin-supplied version as a cache key.

Count duplicate source reads and bytes across independent scans before considering a shared in-flight read or cache. Those optimizations would need separate rules for identity, last-reader cancellation, eviction and retained data after revocation. Do not implement them in this stage. Prefer avoiding unnecessary reads using the counter's existing per-chapter version checks. Do not infer peak memory or 8 GB suitability from encoded byte counters.

## M4. Deliver bounded changes independently

Exercise the [approved content changes](project-content-review.md#c4-notify-without-streaming-the-manuscript) through a Rust test recipient. Reuse the [index delivery ordering](native-ipc-review.md#bounded-index-delivery), not its newest-status-only replacement rule. Model notice, take and acknowledgement as private test operations. No new wire messages or JavaScript callbacks.

- Register before observing the initial version in project order. The initial full refresh has `outlineChanged: true` and `changedChapterIds: null`. Reserve setup through initial receipt, with the 10-second deadline. Buffer and acknowledge that receipt before waiting for setup success. Deliver the initial callback before reporting subscription success. Do not let a later update overtake it.
- Keep one outstanding delivery and one combined pending summary per registration. Use a fresh host-owned delivery identity. Recheck the caller, activation, opening and grant before releasing data. A take consumes only that delivery. A stale, duplicate, premature or foreign acknowledgement cannot release the next one. Take and acknowledgement use reserved capacity, not another ordinary call.
- Combine chapter IDs by union, preserve any outline change and carry the newest opaque version in project order. Never sort versions. Include added, removed and edited IDs. A rename alone may have an empty set. Above 256 IDs or 16 KiB encoded, use `null` for a full refresh. Once unknown, stay unknown until delivery. Never include titles or chapter text. Bound the summary while combining, not after collecting an entire edit stream.
- For later updates, acknowledge after the simulated synchronous listener returns or fails. Do not wait for analysis. A stalled recipient retains only its bounded state. Do not expire an idle subscription or resend notices. Test failed delivery, disposal, abort, reload, revocation and Close independently. No late callback can restart a stopped reader. A real blocked JavaScript thread remains outside this model.

For example, if a subscriber is still handling chapter 1 when chapter 2 changes and chapter 3 is removed, its next notice must include 2 and 3 and flag the outline change. Another subscriber may already have processed both updates. Neither should hold up a recording.

## M5. Check freshness at publication and prove cleanup

A coherent snapshot can be old. A delayed notice cannot tell a plugin whether a result is still current. Model a **host-owned current display** in Rust, not a public display API. A result shown only as belonging to an older snapshot is a separate presentation choice. No plugin may turn a self-reported version into a claim of freshness.

- Bind a test result to the activation, opening, document, mode, capture attempt and host generation at the pin. Use the [existing completion pattern](word-count-ipc-review.md#p4-deliver-a-result-after-disposal-without-reviving-a-handle): at most one small pending result record per reader, no retained body, no renewed expiry and no new reads after disposal. Consume it once. Drop incomplete, failed, cancelled, expired or unauthorized work. Ordinary disposal without a completed analysis is not publication.
- Compare the binding and current state in the same turn that displays the result. Invalidate an already displayed value synchronously on the next relevant change or loss of authority. An older attempt cannot replace a newer one. A valid result for one reader cannot update another reader's display. This tests ordering, not the correctness of arbitrary plugin calculations.
- Advance live freshness on accepted authored changes, including edits still being recorded. Exclude provisional composition, layout, caret movement and ordinary file updates. Recording identical live text does not invalidate live results. Hide recorded values during recording. Advance recorded freshness on confirmed revision transitions. Hide both during navigation. An applied Undo, Redo or visit invalidates both even on a return to the same text or commit. A body digest is not a generation.
- Follow [recording uncertainty rules](project-content-review.md#c3-keep-capture-consistent-across-recording-and-undo). Suppress current display and refuse new captures in both modes while history is uncertain. An already coherent authorized snapshot may still be read until stopped or expired. Reopening requires new bindings and an initial full refresh. Never use ordinary project files to fill a gap.

### Execution and evidence

Implement in order after approval. Use deterministic clocks, explicit barriers and generated data. Keep test cases small except for a scripted 100-chapter scan and a burst of 10,000 changes. Record counts, wait time and worker time separately. Do not log credentials, project paths, text or raw messages.

| Step | Required evidence                                                                                                                                                                                                                                                                                                                              |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| M1   | Three independently approved components share one opening. Wrong-project and foreign controls fail. A failed denial, provider loss or reload affects only the appropriate readers. Lost registry authority stops all.                                                                                                                          |
| M2   | Compare dispatch traces for both policies. Cover scanner backlog, short reads, repeated writes, cancellation before wake-up and expiry. Prove that writer operations never wait on the reader queue.                                                                                                                                           |
| M3   | Exercise each reachable limit and the tighter byte limits. Include competing file reservations, multiple claimed snapshots, oversized staging and retained data. Use extra test openings for process saturation, not extra permission pairs. Closing one handle cannot invalidate another. All charges drain after worker and storage cleanup. |
| M4   | Hold one acknowledgement across the burst. Verify exact unions below the threshold, full refresh above it, bounded memory accounting and independent progress. Inject changes during setup and stale acknowledgements after disposal.                                                                                                          |
| M5   | Edit between completion and display without delivering a notice. Exercise Undo back to identical text, delayed replies, revocation, a stalled editor and Close during work. Reject stale results and verify zero outstanding work at shutdown.                                                                                                 |

Run focused offline, locked Rust tests, then the shared library and [native-services regressions](../../prototypes/native-services/README.md#check-without-launching). Report what was simulated. No production capacity decision follows from this experiment. Real Git contention, renderer delivery, process memory on an 8 GB machine, desktop integration and any public presentation contract require separate review.
