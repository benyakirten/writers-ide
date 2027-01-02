# Stage 5C: concurrent project content readers

**M1–M5 are approved and implemented in Rust tests only.** Three independently authorized components can use one generated project opening. The tests compare chapter scheduling, exercise shared limits and check whether a result is still current before displaying it. They do not run plugin code, launch Tauri or change the desktop app, SDK, permission catalog or packaged modes.

The [packaged counter](word-count-packaged-measurement.md#packaged-manuscript-results) used one consumer and a synthetic grant. Its timings do not measure this experiment. The [concurrent tests](../../prototypes/native-services/src-tauri/src/capture/concurrent/tests.rs) use real registry decisions, generated chapter bodies, controlled time and explicit worker turns. They test ordering, not storage or renderer performance.

## M1. Share the opening, not authority

The [registry fixture](../../prototypes/native-services/src-tauri/src/capture/registry_fixture/setup.rs) verifies four packages, parses their manifests and resolves their dependencies. Three declare `project.content.read`. The fourth is a provider required only by the scanner. The [authorization group](../../prototypes/native-services/src-tauri/src/capture/authorization/group.rs) saves the three decisions independently through the [Stage 5B coordinator](content-authorization-review.md#b4-order-live-restrictions-and-durable-decisions). The second project registration has no matching project approvals.

- A scanner reads the manuscript. A short reader checks one chapter repeatedly. A listener can withhold a receipt. Each has its own activation, document, credential and opening binding. They can share a window or use different windows.
- The [test host](../../prototypes/native-services/src-tauri/src/capture/concurrent/mod.rs) owns one editor source, writer order, capture exchange and chapter scheduler per opening. The [one-exchange rule](content-transport-review.md#t2-pin-before-moving-text) lasts through claim or cleanup. A competing capture gets `limit-exceeded` before another editor notice. A claimed snapshot does not monopolize the editor. Revocation does not answer a stalled editor notice.
- A restriction identifies the component and coverage for the content permission. A failed denial survives reload and reopening. An unrelated save cannot clear it. Disabling the provider stops the scanner, not the other two components. Registry invalidation stops all activations. A copied request or snapshot ID does not transfer authority.

## M2. Give writers priority and rotate admitted reads

The [scheduler](../../prototypes/native-services/src-tauri/src/capture/concurrent/scheduler.rs) models one chapter worker per opening. The test driver controls admission, dispatch, worker completion and delivery separately. It can change permissions or start a recording between those steps. There is no desktop thread-count decision.

1. Check the confirmed activation, opening, snapshot ownership, chapter membership and expiry. Charge the call, read slot and full byte allowance before retaining a wait. Reject excess demand without a second queue or automatic retry. Use the earlier of the original 30-second deadline and snapshot expiry.
2. With rotation, keep requests in arrival order within each activation. A ready activation gets one place in the queue. While its chapter runs, it has no place in that queue. At completion it rejoins the tail if it still has work. Cancelled waits do not spend a turn. The comparison policy uses arrival order across all requests.
3. During a recording or history move, dispatch no new chapter work for that opening. An already dispatched operation may finish. A writer does not await a reader or notification. Other openings can progress within the shared limits. A resumed read uses its original pin. No wait extends a deadline.
4. Recheck authority and the original deadline at dispatch and delivery. Each host turn also retires stopped waits on other openings. Cancellation and disposal use control capacity independently of read admission. Keep running work charged until the worker returns and its retained data can be released.

**Observed ordering:** the scanner started one chapter and requested another. The short reader and a third reader then requested one each. The same writer pause occurred in both runs.

| Policy        | Dispatch order                               |
| ------------- | -------------------------------------------- |
| Arrival order | Scanner, scanner, short reader, third reader |
| Rotation      | Scanner, short reader, third reader, scanner |

With three continuously ready activations, each got one turn per round for ten rounds, including repeated writer pauses. The tests count turns and track queue time separately from worker time. The clocks are simulated. One long chapter can still take longer than a short one. Continuous writing may cause expiry.

**Fair turns do not guarantee admission.** A scanner can fill a window before another request arrives. A refused caller has no position in the rotation. Capture admission is separate too. This is not a fairness guarantee across packages with different numbers of activations. The [packaged priority path](word-count-ipc-review.md#stage-4c14-evidence) still holds one unreserved wait for its single counter. The multi-reader experiment charges every accepted wait instead.

## M3. Bound memory and share only immutable source data

The [request table](../../src-tauri/src/plugin_native/requests/budget.rs) is shared across openings during serialized host turns. A [snapshot pool](../../prototypes/native-services/src-tauri/src/capture/pool.rs) tracks setup, retained data and staged input. The tightest [request](native-ipc-review.md#w3-starting-budgets), [content](project-content-review.md#c5-bound-lifetime-and-work) and [upload](content-transport-review.md#t3-bound-the-editor-upload) limits apply. These are experimental limits, not production defaults.

| Resource                                      | Per activation | Per window | Per process |
| --------------------------------------------- | -------------: | ---------: | ----------: |
| Admitted calls, including setup waits         |              8 |         32 |          64 |
| Read slots                                    |              2 |          4 |           8 |
| Reserved read bytes                           |         32 MiB |     32 MiB |      64 MiB |
| Effective simultaneous full read reservations |              2 |          2 |           4 |
| Subscriptions, including setup                |              4 |         16 |          32 |
| Snapshots, including setup                    |              2 |          4 |           8 |
| Retained outlines and pending bodies          |         16 MiB |     32 MiB |      64 MiB |

A chapter reply is limited to 8 MiB. Each reservation still costs 16 MiB, like a saved file read. Two such reservations fill a window. Three simultaneous readers therefore need more than one window. Staged input is charged to the editor window, not each consumer: 8 MiB per editor window and 16 MiB per process. Setup has 10 seconds through claim. A successful snapshot lasts 60 seconds without renewal.

Independent captures can reference the same immutable [generated source bytes](../../prototypes/native-services/src-tauri/src/capture/data/mod.rs). Each capture freezes its own outline, mode, position and accepted edits. Each pays its full retained cost. Readers do not share handles, mutable buffers, credentials, notifications, result records or a private Git reader. The [owner tests](../../prototypes/native-services/src-tauri/src/capture/owner/tests.rs) check exact limits, refused reservations, continued access after another reader disposes and cleanup after a stopped worker returns.

**Repeated work:** one scan of 100 two-word chapters ran alongside 100 reads of chapter 1. Both readers progressed while a listener withheld acknowledgement. All 200 reads succeeded. Of these, 100 repeated the preceding encoded body for that chapter. The tests compare the repeated byte count with the short reader's replies. They keep one digest per chapter for measurement, not a body cache. This deliberately repetitive workload does not predict real cache savings. A shared cache or shared in-flight read still needs a decision about ownership, eviction and cancellation.

## M4. Deliver bounded changes independently

The [Rust delivery model](../../prototypes/native-services/src-tauri/src/capture/concurrent/notices.rs) uses the [content change rules](project-content-review.md#c4-notify-without-streaming-the-manuscript) and [index receipt ordering](native-ipc-review.md#bounded-index-delivery). It models a recipient in tests. It does not implement JavaScript callback delivery or new wire messages.

- Register before observing the initial version. The initial full refresh has `outlineChanged: true` and `changedChapterIds: null`. Charge setup through initial receipt, with the 10-second deadline. The test recipient buffers and acknowledges the initial change before reporting setup success. It processes that change before taking the next one.
- Each registration has one current delivery and at most one pending summary. A fresh host-owned identity binds each delivery. An authorized take consumes it once. Stale, duplicate, premature or foreign acknowledgements cannot release the next delivery. Take and acknowledgement need no additional ordinary call slot.
- Combine chapter IDs by union. Preserve any outline change and the newest version in project order. Never sort versions. A rename alone can have an empty set. Added, removed and edited IDs all invalidate earlier results. Above 256 IDs or 16 KiB encoded, use `null` for a full refresh. Once unknown, the pending set stays unknown until delivery. No titles or chapter text appear in notices.
- Later acknowledgements follow the simulated synchronous listener call, even on listener failure. A stalled recipient does not block writing or other registrations. Idle registrations do not expire or resend notices. Failed delivery, abort, disposal, reload, revocation and Close end the affected delivery.

The [delivery tests](../../prototypes/native-services/src-tauri/src/capture/concurrent/notices/tests.rs) hold one acknowledgement across 10,000 changes while another registration receives each update. They verify exact unions before overflow and one full refresh afterward. Separate integration tests use independently authorized components. A blocked JavaScript thread could still affect every listener in a real WebView.

## M5. Check freshness at publication and prove cleanup

A coherent snapshot can be old. A delayed notification cannot prove that a result is current. The [host display model](../../prototypes/native-services/src-tauri/src/capture/concurrent/publication.rs) checks the activation, opening, attempt, mode, original expiry and generation at publication. It uses the [existing completion pattern](word-count-ipc-review.md#p4-deliver-a-result-after-disposal-without-reviving-a-handle). Each reader can have one pending completion after disposal. It contains no body and cannot authorize a read. The host rejects incomplete, failed, cancelled, expired or superseded passes. It consumes a matching completion once.

The generated writer edits chapter 3. Accepted edits invalidate live display immediately. Recording an earlier edit preserves a later pending replacement. Recording identical live text does not invalidate live results. Recorded display is hidden during recording. A confirmed revision change invalidates recorded results. Navigation hides both modes. An applied move invalidates both even on a return to identical text. No digest or plugin-reported version can establish freshness.

The comparison and display update happen in one host turn. An edit after completion but before publication rejects the old result even without a notice. Under [recording uncertainty](project-content-review.md#c3-keep-capture-consistent-across-recording-and-undo), both displays are hidden and new captures fail. Existing coherent snapshots remain readable while authorized and retained. Reopening requires new bindings. The tests check release of request, snapshot and notification capacity after cancellation, stalled capture, Close and worker return.

### Execution and evidence

Run the [non-launch checks](../../prototypes/native-services/README.md#registry-backed-content-tests). The chapter worker runs in controlled steps. The history model does not perform Git operations. The word count uses simple generated paragraphs, not the packaged counting algorithm. The display checks freshness, not the correctness of arbitrary plugin calculations. Real Git contention, WebView ordering, memory on an 8 GB machine, the public presentation contract and implementation of the [approved desktop design](content-desktop-integration-review.md) require separate review.
