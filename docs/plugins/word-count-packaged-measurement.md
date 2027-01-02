# Stage 4C.15B: packaged word-count measurement

**Approved and implemented:** the workload, instrumentation and [M1–M5 contracts](#approved-contracts) for the isolated native services fixture. The [first packaged campaign](#first-packaged-campaign) stopped during the first pair. The [second campaign](#stage-4c15f-packaged-comparison) passed all five pairs and the separate cancellation trial. **Further packaging and launches require separate approval.** Start with the [non-launch checks](#approval-and-non-launch-checks). The [packaged correctness run](word-count-ipc-review.md#stage-4c15a-evidence) verified the integrated reader. It did not measure the effect of counting on typing or recording.

## First packaged campaign

The owner approved one unsigned debug build and a campaign of up to eleven launches. The fixture ran from clean revision `c2715b4d` on macOS 27.0.1 (Apple M2 Max, 64 GiB). The [supervisor](../../prototypes/native-services/measure-packaged-word-count.mjs) stopped on the first failure. It saved `performance-results/word-count-packaged.json` locally. Git ignores that file.

- **Idle passed.** The process exited with code 0 after 4.992 seconds. Both gestures had focus and visibility. The editor accepted them in 4 and 1 ms. The two recording callbacks took 71 and 78 ms through reply application. Rust measured 53.484 and 53.202 ms through settlement. These intervals overlap. There were no count passes or paused reads.
- **Active failed.** The process exited with code 1 after 78.543 seconds. The supervisor recorded `exit`, not `timeout`. It had no validated native report for this process. Elapsed time alone cannot establish whether the fixture reached its own 75-second deadline or which operation failed.
- Both temporary parents were empty after exit. The other nine slots, including cancellation, were `notRun`. No trial was retried. Neither summary has a complete pair. The idle observations alone cannot establish the cost of counting.

The [packaged diagnostic](#stage-4c15d-packaged-diagnostic) passed without reproducing the failure. The campaign report does not identify the last successful step on an abnormal exit. See the [separate failure diagnostics](#stage-4c15c-failure-diagnostics).

## Stage 4C.15C: failure diagnostics

**D1–D4 are approved and implemented in the isolated fixture only.** They add evidence for a single active trial, not a fix for the earlier failure. No packaging or launches are authorized. Do not run either supervisor or overwrite the existing campaign report.

### What the controlled tests establish

- The [native tests](../../prototypes/native-services/src-tauri/src/capture/transport/integration/measurement.rs) use temporary Git storage. They inspect a snapshot of the [count runtime](../../prototypes/native-services/src-tauri/src/capture/count/runtime.rs). When the editor never pins an offered capture, expiry removes the pass. The owner still has an unanswered notice until retirement. A shutdown-only snapshot would miss the offer. The tests also distinguish a paused read from the same read after admission and from a pending editor receipt.
- The [editor tests](../../prototypes/native-services/frontend/word-count/run.test.ts) use a simulated clock. Waiting for `start`, a count checkpoint or `drained` produces the same `timeout` envelope. A rejected terminal report is not retried. The [consumer tests](../../prototypes/native-services/frontend/word-count/trial.test.ts) hold a chapter reply or a completion receipt. The waits expire after 30 seconds and two seconds respectively. Both paths end in `abandon`. Recording only the final operation would hide the original wait.
- The [supervisor test](../../prototypes/native-services/measure-packaged-word-count.test.mjs) uses a simulated child process. It reproduces the observed exit and missing report, not the cause. It preserves `exit`, stops after two slots and excludes the incomplete pair. It does not read or replace the campaign file.

These are separate failure cases. None identifies the cause of the packaged failure.

### D1. Isolate the diagnostic run

The [Rust selector](../../prototypes/native-services/src-tauri/src/capture/measurement.rs) accepts `--diagnose-word-count-active` only as the sole argument. It selects the existing active workload. Only this mode adds `diagnostic:true` to the [M1 session](#m1-select-one-fixed-trial-at-launch). Each role receives `measurement:{v:1,trial:"active",diagnostic:true}`. The [frontend](../../prototypes/native-services/frontend/word-count/run.ts) checks that the mode survives the consumer reload. The role checks, permissions, deadlines and workload remain unchanged.

Rust cannot tell whether the editor is waiting for input, a frame or a count. Progress messages help distinguish those waits but can change scheduling. They are disabled in timing trials. A successful diagnostic cannot rule out a race or complete the failed pair.

### D2. Preserve the first native failure before cleanup

The [native recorder](../../prototypes/native-services/src-tauri/src/capture/transport/diagnostics.rs) freezes the first observed failure before expiry or retirement can erase the active operation. Later failures do not replace it. On success it freezes the final state. The expected file-only denials count as completed checks. The recorder uses existing state transitions. It does not poll WebViews or read project files.

The `native` object has exactly `{phase,pass,mode,ordinal,writer,hintPending,settled,ownerIdle,reported,lastStep,lastNotice}`:

- `phase` is `idle`, `reserved`, `offered`, `pinned`, `claimed`, `paused`, `reading`, `disposed`, `receipt` or `failed`. `pass` is an integer from 1 through 8, including a reservation before pinning. `mode` is `live` or `recorded`. `ordinal` is the one-based read number from 1 through 100 during a pause or read, not a chapter ID. `pass`, `mode` and `ordinal` are `null` when unavailable.
- `writer` is `absent`, `idle`, `loading`, `recording`, `closing` or `closed`. `settled` counts settled recordings from 0 through 2. The booleans `hintPending` and `ownerIdle` indicate an outstanding hint and an idle capture owner respectively. `reported` is `{editor,consumer,probe}` with a boolean for each accepted successful terminal report.
- `lastStep` is the last successful command or expected denial: `fixture_session`, `fixture_report`, `editor_capture`, `plugin_activation`, `plugin_request`, `plugin_control`, `fixture_writer`, `fixture_display` or `fixture_counter`. `lastNotice` is the last successful send: `start`, `cancel`, `drained`, `hint`, `result` or `capture`. Both fields start at `null`. A send does not prove receipt.

### D3. Identify frontend waits without granting authority

Only diagnostic mode accepts progress on `fixture_report`. The outer argument is `{raw}`. The UTF-8 JSON string in `raw` is at most 256 bytes and has exactly `{v:1,session,progress:{step,phase,pass,ordinal}}`. The [decoder](../../prototypes/native-services/src-tauri/src/capture/measurement.rs) requires consecutive integer steps from 1 through 64 per reporting document. Rust checks the caller and session. Only the editor, confirmed second consumer and probe can send markers before their terminal reports. Extra fields, duplicate keys, skipped steps, invalid phases and retired sessions are rejected.

- Editor phases: `bind`, `start`, `frame`, `accept`, `apply`, `checkpoint`, `drained`, `close`, `report`.
- Consumer phases: `bind`, `hint`, `setup`, `read`, `dispose`, `receipt`, `report`.
- Probe phases: `denials`, `report`.

`pass` is required as an integer from 1 through 8 for `checkpoint`, `setup`, `read`, `dispose` and `receipt`. Otherwise it must be `null`. `ordinal` is required as an integer from 1 through 100 for `read` only. Otherwise it must be `null`.

The [progress tracker](../../prototypes/native-services/frontend/word-count/progress.ts) sends at most one marker for a wait that lasts one second. Completion cancels the timer. On earlier failure it can send one final marker before cleanup. Only one call per role can be outstanding. The tracker never queues or retries markers. An uncertain reply stops tracking. A marker cannot authorize work, renew a deadline, trigger a notice, replace an [M4 terminal report](#m4-accept-one-bounded-report-per-role) or change the verdict. The last marker does not prove the wait persists. A stalled event loop may send nothing.

### D4. Keep failure evidence separate from benchmark results

After [teardown](../../prototypes/native-services/src-tauri/src/capture/transport/counting.rs), Rust emits one `WIDE_DIAGNOSTIC_V1 ` line outside the state lock. The JSON after the prefix is at most 4,096 bytes. It has exactly `{v:1,trial:"active",failure,native,roles,drained,cleaned}`:

- `failure` is `operationDeadline`, `scenarioDeadline`, `roleFailure`, `rejectedReport`, `transport`, `retirement` or `null` on success. If the run fails without an earlier category, Rust uses `transport`. Elapsed time does not determine the category.
- `native` is the frozen [D2 snapshot](#d2-preserve-the-first-native-failure-before-cleanup). `roles` is `{editor,consumer,probe}`. Each value is the last accepted `{step,phase,pass,ordinal}` from [D3](#d3-identify-frontend-waits-without-granting-authority) or `null`. These markers are separate from `native.reported`.
- `drained` records worker drain. `cleaned` records project removal. The supervisor accepts a boolean or `null` for each. Missing evidence never counts as success.

The [single-run macOS supervisor](../../prototypes/native-services/diagnose-packaged-word-count.mjs) takes no arguments. It uses the [shared process watchdog and temporary-parent check](../../prototypes/native-services/packaged-word-count-process.mjs). It writes only `performance-results/word-count-diagnostic.json`, replacing only that file. **Preserve `performance-results/word-count-packaged.json`.** The diagnostic file has exactly `{v:1,exitCode,timedOut,emptyParent,diagnostic}`:

- `exitCode` is the process exit code or `null`. `timedOut` is a boolean for the supervisor watchdog, not a native deadline. `emptyParent` is the independent check of the original temporary directory: `true` for confirmed empty and removed, `false` for leftovers or `null` if unverified. The supervisor never recursively removes leftovers.
- `diagnostic` is the validated object above or `null` for missing, interrupted, duplicate, malformed or oversized evidence. A nonzero exit can still preserve a valid snapshot. The supervisor discards unrelated output. It saves no sessions, request IDs, paths, manuscript text, raw messages, logs or stack traces.

Success requires exit code 0, no watchdog timeout, an empty parent, `failure:null`, `drained:true` and `cleaned:true`. The frozen snapshot must show an idle count and capture owner, no pending hint, a closed writer and two settled recordings. All three roles must have reported success. The supervisor also requires a valid active [M5 report](#m5-keep-native-evidence-and-supervisor-output-separate) that passes the [workload checks](../../prototypes/native-services/packaged-word-count-campaign.mjs). It does not save that report or require timing-pair overlap. It never retries.

**Non-launch checks:** Use the [fixture commands](../../prototypes/native-services/README.md#check-without-launching). The [progress tests](../../prototypes/native-services/frontend/word-count/progress.test.ts) exercise marker timing and limits. The [diagnostic supervisor tests](../../prototypes/native-services/diagnose-packaged-word-count.test.mjs) use synthetic processes and temporary output files. Review the results before requesting separate approval for packaging or a diagnostic launch.

## Stage 4C.15D: packaged diagnostic

The owner authorized one unsigned debug build and one active diagnostic launch. The [supervisor](../../prototypes/native-services/diagnose-packaged-word-count.mjs) passed on macOS 27.0.1 at clean revision `c4d35063`. The process exited with code 0. The watchdog did not fire. The supervisor validated the six-pass active workload, including 204 consumer reads. It saved only the diagnostic evidence in `performance-results/word-count-diagnostic.json`. The original campaign report was unchanged.

All three roles reported success. Both recordings settled and the writer closed. The count and capture owner were idle with no pending hint. Workers drained, the fixture removed its project and the supervisor found the temporary parent empty.

No role recorded a progress marker. That does not establish an upper bound on wait times. The diagnostic did not reproduce the [first campaign failure](#first-packaged-campaign). It used a different revision and can change scheduling. It did not require overlap or supply a timing pair. The original cause remains unknown. Further packaging and launches require new approval.

## Stage 4C.15E: failure evidence for timing trials

**E1–E4 are approved and implemented in the isolated fixture.** Timing trials preserve the first observed native failure. They do not send frontend progress or change the workload. The supervisor leaves the [first campaign](#first-packaged-campaign) and the [single diagnostic](#stage-4c15d-packaged-diagnostic) untouched. Neither packaging nor another launch is authorized.

### E1. Observe native failures without enabling frontend diagnostics

Idle, active and cancellation trials share the [native recorder](../../prototypes/native-services/src-tauri/src/capture/transport/diagnostics.rs). Keep the [D1 flag](#d1-isolate-the-diagnostic-run), consumer lease tracking and progress decoder exclusive to the separate diagnostic. Timing sessions must continue to reject progress. Do not add IPC, polling, timers, deadline changes or extra locks around channel sends.

Capture the [D2 fields](#d2-preserve-the-first-native-failure-before-cleanup) as bounded numbers, enums and flags. Copy state before an operation that can erase a pass. Keep the first failure, not a sequence of snapshots. Defer JSON construction until after teardown. Keep `lastNotice` null in timing trials rather than acquire a second lock to confirm a send. This small amount of native bookkeeping can still affect scheduling. Apply it equally to both halves of a pair.

The expected file-only denials and the read rejected by the authenticated cancellation are not failures. Disposal can return `invalid-input` after the host verifies removal of the interrupted snapshot. That rejection is expected only for the verified disposal. Unrelated rejected reads still count as failures. Missing focus or overlap remains a measurement miss.

### E2. Emit a separate line only on native failure

Leave the [M5 report](#m5-keep-native-evidence-and-supervisor-output-separate) unchanged. After the drain and cleanup attempt, emit at most one `WIDE_MEASURE_FAILURE_V1 ` line outside the state lock. Limit its JSON to 4,096 bytes. Use exactly `{v:1,trial,failure,native,drained,cleaned}`. Match `trial` to `idle`, `active` or `cancel`. Use the six non-null [D4 categories](#d4-keep-failure-evidence-separate-from-benchmark-results) and add `finalization` for a failure first detected during drain, project verification, cleanup, report construction or final workload validation. In that case use the last pre-retirement snapshot, not a claim that the snapshot identifies the cause. Keep unknown cleanup evidence null.

A failed workload can already emit a valid M5 report before returning failure. Keep both lines independent. Success and clean misses emit only M5. Failure output is best effort. A killed process may emit nothing. Do not include role markers, credentials, identifiers, paths, manuscript data or raw errors. The separate active diagnostic keeps its existing format.

### E3. Preserve each campaign without changing its verdict

Before launching, the [campaign supervisor](../../prototypes/native-services/measure-packaged-word-count.mjs) creates a fresh private directory with `mkdtemp` under `performance-results/` using the prefix `word-count-campaign-`. Stop before launch if creation fails. Save the unchanged M5 document as `campaign.json`. On the first failing slot only, save a validated native failure as `failure.json` with exactly `{v:1,order,evidence}`. `order` is the one-based slot and `evidence` is the E2 object. Save the campaign first. Report a write error separately. Do not retry a trial or replace another run. A separate file keeps existing M5 readers usable. It can be absent even when the campaign failed.

Accept failure evidence only for the matching trial with a nonzero numeric exit and an uninterrupted stream. Discard missing, duplicate, malformed, oversized or inconsistent evidence. Never save raw output. A failure line cannot replace M5, change a verdict, turn an exit into a timeout or complete a pair. Keep the existing watchdog, independent parent check, stop rule and remaining `notRun` slots.

### E4. Validate without a desktop launch

The [controlled Rust scenarios](../../prototypes/native-services/src-tauri/src/capture/transport/integration/measurement.rs) passed all 15 tests. The Node readers accepted seven M5 reports, seven separate diagnostic reports and five timing failure reports. A redundant refresh produced both M5 and `finalization`. Success and clean misses produced no timing failure line. Cancellation before and after admission did not mask an unrelated rejection. Expiry preserved the offered pass. A rejected report took precedence over a later deadline.

The [synthetic campaign tests](../../prototypes/native-services/measure-packaged-word-count.test.mjs) use simulated children and temporary directories. They cover invalid evidence, interrupted streams, watchdog expiry, supervisor-only failures, unchanged summaries, repeated runs from one revision, preservation of existing files and write errors. All 17 campaign and eight diagnostic tests passed. These checks do not establish packaged performance or explain the first failure. Any unsigned build and campaign of up to eleven launches require separate approval.

## Stage 4C.15F: packaged comparison

The owner approved one unsigned debug build and one campaign. All 11 launches passed at clean revision `393a3c13` on macOS 27.0.1 (Apple M2 Max, 64 GiB). All five pairs verified overlap. There were no misses, retries, focus changes or visibility changes. Each process exited with code 0. The fixture verified publication, drained the workers and removed its project. The supervisor found each temporary parent empty. The local report is `performance-results/word-count-campaign-3d1I2Y/campaign.json`. No failure file was produced. The earlier reports were unchanged. This run did not explain the [first failure](#first-packaged-campaign). Further builds and launches require separate approval.

### Input and recording

Each cell shows milliseconds for the first and second edits, in that order. The last column is the median of the five differences within pairs. It need not equal the difference between the two column medians. Recording intervals overlap. Do not add them.

| Interval                            | Idle median     | Active median   | Median active minus idle |
| ----------------------------------- | --------------- | --------------- | ------------------------ |
| Input to acceptance                 | 3 / 1           | 4 / 1           | 0 / 0                    |
| Input to second animation frame     | 33 / 10         | 32 / 26         | −1 / +15                 |
| Recording callback to request       | 0 / 0           | 1 / 0           | 0 / 0                    |
| Recording callback to applied reply | 53 / 51         | 47 / 46         | −6 / −5                  |
| Native worker                       | 50.095 / 49.727 | 43.919 / 44.550 | −5.712 / −4.877          |
| Native decoding through settlement  | 50.895 / 50.459 | 44.760 / 45.392 | −5.709 / −4.877          |

All pairs are included below. Differences are active minus idle in milliseconds. Each active trial paused exactly one chapter read in the second pass. Rust admitted it on the original snapshot after the first recording settled. The editor rejected the stale result after applying the recording reply.

| Pair | First trial | Second frame, edit 1 / 2 | Native settlement, edit 1 / 2 | Paused read number | Pause (ms) |
| ---- | ----------- | ------------------------ | ----------------------------- | ------------------ | ---------- |
| 1    | Idle        | −1 / +24                 | −5.369 / −8.293               | 6                  | 43.542     |
| 2    | Active      | 0 / +16                  | −6.698 / −4.877               | 7                  | 43.915     |
| 3    | Idle        | +7 / +8                  | +0.419 / −4.686               | 17                 | 50.136     |
| 4    | Active      | −1 / +13                 | −6.251 / −5.489               | 20                 | 43.928     |
| 5    | Idle        | −6 / +15                 | −5.709 / −2.759               | 12                 | 44.039     |

The second edit reached its second animation frame later with counting active in every pair. Acceptance took 1 ms in both variants. The [input script](../../prototypes/native-services/frontend/word-count/trial-workspace.ts) aligns only the first edit to an animation frame. The second follows the first applied reply when idle and the count checkpoint when active. The inputs may start at different points in the frame cycle. These samples cannot distinguish that effect from actual work on the editor thread. They do not measure display latency or establish that counting speeds up recording.

### Count, cancellation and resource use

Each active trial made 204 consumer reads and 203 Git reads. Both cold passes read 100 chapters. Each refresh read one chapter. The pending live edit came from the editor without a Git read. The table shows median milliseconds from starting a pass through disposal and through editor receipt. Receipt includes disposal.

| Pass                           | Result                        | Disposal | Receipt |
| ------------------------------ | ----------------------------- | -------- | ------- |
| 1. Cold live                   | 200                           | 124      | 126     |
| 2. Cold recorded               | Stale, not shown              | 177      | 178     |
| 3. Live after edit             | 201                           | 17       | 18      |
| 4. Recorded after confirmation | 201                           | 15       | 16      |
| 5. Live pending edit           | 202 while recorded stayed 201 | 7        | 9       |
| 6. Recorded after confirmation | 202                           | 16       | 17      |

The largest observed frame gap during a cold pass was 18 ms. No incremental pass yielded a frame gap sample. Missing samples are not zero.

The separate cancellation trial stopped recorded read 13 before admission. The consumer received the rejection after 2 ms. Rust released the wait 6 microseconds after authentication. Scratch cleanup took 9.191 ms from storage release and completed 7.986 ms after disposal. No partial result was delivered. The writer settled. This trial is not part of either timing summary.

Excluding measurement traffic, idle used 30 application messages and 22,775 payload bytes per trial. Active used 575 messages and 182,220 bytes. Including measurement traffic, idle used 46 messages and 23,983–23,986 bytes. Active used 591 messages and 184,048–184,052 bytes. These totals include replies and notices, not transport framing. Active retained at most 14,998 tracked bytes. The largest compressed read copy was 124 bytes. The staged byte peak was zero.

Sampled native process maxima ranged from 128.58 to 129.47 MiB idle and 129.41 to 130.33 MiB active. The largest sample gap was 117.051 ms. WebKit memory was unavailable. These are not whole-app peaks. Five pairs on one machine with 100 two-word chapters do not establish performance for full manuscripts or the 8 GB baseline.

## Stage 4C.16: second edit frame alignment

The [packaged comparison](#input-and-recording) measured a 15 ms median difference for the second edit. The [WebKit test](../../prototypes/native-services/frontend/word-count/trial-browser.mjs) checks whether the interval changes when the simulated host releases a reply at a different point in the animation frame cycle. It does not change the [packaged input script](../../prototypes/native-services/frontend/word-count/trial-workspace.ts). It uses the real paged editor and simulated replies, not Tauri, Git or a running counter.

Run `node --test prototypes/native-services/frontend/word-count/trial-browser.mjs` from the repository root after [fixture setup](../../prototypes/native-services/README.md#check-without-launching). Each of six blocks runs idle and active with three schedules. Each sample opens a fresh document. The blocks use all six schedule orders and alternate which trial runs first. All 36 samples check the same edits, carets, recording calls, count outcomes and close operation as the original browser tests.

- `original` uses the existing simulated replies without added waits. It does not replay the packaged timings.
- `0` and `8` hold the first recording reply for two animation callbacks so the first edit can finish its frame measurement. The test then controls the reply that allows edit two to start. This is the first recording reply when idle and the fourth count receipt acknowledgement when active. It releases that reply at a frame callback or requests an additional 8 ms timer. The delay precedes the measured input. It is not a simulated cost of typing.

Each diagnostic row contains the block, schedule and paired observations in milliseconds. `start` measures from the reference frame callback to the second `beforeinput` event. It is null without a reference frame. `first` measures from that event to the next animation callback. `gap` measures between the next two callbacks. `accept` and `total` come from the existing workspace measurements for acceptance and the second callback. The observer and workspace read the clock in separate callbacks, so the components need not sum exactly. Tests check event order, focus, visibility and workload, not a latency threshold.

In one local run the medians were:

| Schedule                   | Start idle / active | First idle / active | Gap idle / active | Total idle / active | Median paired total difference |
| -------------------------- | ------------------- | ------------------- | ----------------- | ------------------- | ------------------------------ |
| Original simulated replies | —                   | 16 / 16.5           | 17 / 16.5         | 33 / 33             | +0.5                           |
| At frame                   | 1 / 0               | 16 / 16.5           | 17 / 17           | 33 / 34             | +1                             |
| 8 ms timer                 | 9 / 8.5             | 7.5 / 8             | 16 / 17           | 24 / 25             | +1.5                           |

Within each block, switching from the frame callback to the 8 ms timer shortened the measured total by a median of 9 ms in both variants. Most of the change occurred before the first callback. The median paired acceptance difference was zero under each schedule. Starting later can shorten the measured interval without making the editor faster. The browser did not reproduce the packaged difference. It establishes sensitivity to start time, not the cause of the packaged result. In particular, the packaged report did not separate the two callback intervals.

## Stage 4C.17: manuscript comparison

**Approved and implemented in the isolated fixture:** M6–M9 extend [M1–M5](#approved-contracts) to 100 generated chapters of 2,000 words each. The editor still loads only chapter 42. Both workloads use the same [overlap checks](#script-and-proof-of-overlap), recording and resource measurements, cancellation rules, size limits and deadlines. The [packaged manuscript campaign](#packaged-manuscript-results) passed. Further builds and launches require separate approval.

### Native manuscript checks

The [opt-in Rust test](../../prototypes/native-services/src-tauri/src/capture/data/tests/manuscript.rs) uses the [temporary project builder](../../prototypes/native-services/src-tauri/src/local_project.rs), native writer and snapshot reader. Run the [non-launch check](../../prototypes/native-services/README.md#check-the-generated-manuscript). The generator starts each chapter with its two-word title. It then produces 37 paragraphs of 54 words. Each chapter number seeds a separate sequence of names, places, objects and sentence variants. This makes the text repeatable without making all chapters identical. It does not model the vocabulary or compression ratio of a particular novel.

The test sends one chapter load through the writer. It appends ` extra` and ` again` to the first paragraph. The two caret offsets remain 16 and 22. Rust compares each delivered body with the expected text and formatting. A test-only Rust recount uses whitespace boundaries and separate version caches for live and recorded snapshots. It is not the TypeScript counter.

| Check                      | Live    | Recorded | New body reads | Git reads |
| -------------------------- | ------- | -------- | -------------- | --------- |
| Cold snapshots             | 200,000 | 200,000  | 200            | 200       |
| First recording confirmed  | 200,001 | 200,001  | 2              | 2         |
| Second edit pending        | 200,002 | 200,001  | 1              | 0         |
| Second recording confirmed | 200,002 | 200,002  | 1              | 1         |

The cold recorded snapshot was pinned before the first recording and read after settlement. It retained the original text. The test also captured recorded content during the pending edit and live content after confirmation. Neither check needed another body read. All 204 body reads matched, including 203 Git reads. The published reference, index and ordinary files were unchanged. Scratch cleanup and project removal passed.

In the local check, the stored chapter 42 document occupied 16,389 bytes. Compact record requests were 20,857 and 20,863 bytes, below the existing 65,536-byte writer limit. These are test payloads, not measured Tauri traffic. The test does not establish editor mounting, concurrent writer priority, cancellation or timing at this scale.

### M6. Select the workload before startup

The [campaign supervisor](../../prototypes/native-services/measure-packaged-word-count.mjs) selects the small workload with no arguments. It accepts only a single `--manuscript` argument for the larger workload. For each manuscript trial it passes Rust exactly one flag: `--measure-manuscript-idle`, `--measure-manuscript-active` or `--measure-manuscript-cancel`. There is no manuscript diagnostic mode.

Rust returns `measurement: {v:2,trial,workload:"manuscript"}` through `fixture_session`. The consumer checks both trial and workload across its one reload. A WebView cannot select the project, workload or timing policy. Role permissions do not change.

### M7. Check the generated content independently

Before timing, [Rust](../../prototypes/native-services/src-tauri/src/capture/data/manuscript.rs) computes full totals for the three revisions and SHA-256 digests for 100 original encoded bodies and two edits to chapter 42. It checks delivered bodies against the expected chapter and revision without regenerating prose during reads. It also checks the edited documents and final content.

The [TypeScript consumer](../../prototypes/native-services/frontend/word-count/trial-consumer.ts) runs the incremental counter. It checks chapter identity and order, tracks versions separately for live and recorded snapshots and checks that only chapter 42 changes. Each body must have the expected first paragraph and 37 more paragraphs of 54 words each. Each paragraph has one plain text run. The consumer keeps verification metadata, not a second copy of the manuscript. Rust checks exact prose. The [totals above](#native-manuscript-checks) also apply to the active script. It requires 204 body reads, including 203 from Git and one pending edit from the editor. Idle performs no analysis reads.

### M8. Align both inputs and split the frame timing

The [editor script](../../prototypes/native-services/frontend/word-count/trial-workspace.ts) waits for a frame after the start notice. For manuscript trials it also waits for a new frame after the second edit's prerequisite checkpoint. Neither wait delays an admitted writer. Cancellation has only the first gesture.

**The terminal role report stays V1.** Both workloads use the [M4 success and failure envelopes](#m4-accept-one-bounded-report-per-role) on `fixture_report`. Neither envelope carries a workload. Only the native manuscript session requires two extra editor gesture fields. Small trials reject them.

- `firstFrameUs` runs from `beforeinput` to the first animation frame callback.
- `frameGapUs` runs from that callback to the second.
- `secondFrameUs` still runs from `beforeinput` to the second callback.

All three intervals use the same local clock. Rust and the supervisor require `acceptUs <= firstFrameUs <= secondFrameUs`. The first two intervals must sum to the third within one microsecond of rounding. These callbacks do not measure when pixels reach the display.

### M9. Keep manuscript reports separate

Rust prefixes manuscript measurements with `WIDE_MEASURE_V2 ` and native failure evidence with `WIDE_MEASURE_FAILURE_V2 `. Both JSON objects use `v:2` and `workload:"manuscript"`. The [supervisor](../../prototypes/native-services/packaged-word-count-report.mjs) rejects mixed versions and mismatched workloads. A wrong-profile measurement stops the campaign before it can enter a pair. Optional failure evidence cannot change the verdict.

The supervisor writes `campaign.json` and any `failure.json` with the same V2 header in a fresh `performance-results/word-count-manuscript-` directory with a random suffix. Paired differences and both summary groups include `firstFrameUs` and `frameGapUs` for each edit. Small campaigns keep their V1 formats and separate directories. Never pool the workloads.

### Controlled manuscript checks

Use the [opt-in commands](../../prototypes/native-services/README.md#check-the-generated-manuscript). The frontend suite passed 95 tests by default and 104 with manuscript cases enabled. All eight WebKit tests passed with the option enabled. All 30 tests across the campaign and diagnostic supervisors passed. These counts include the existing small cases.

Vitest exercises the real counter with simulated snapshots. WebKit mounts the paged editor with simulated transport and supplied totals. Both use repeated `example` words instead of Rust's generated prose. The tests check workload mismatches, cancellation and the frame boundaries separately from native storage. The supervisor tests use synthetic processes and reports. These checks do not establish packaged overlap, Tauri transfer costs or desktop performance.

All 16 [controlled native measurement tests](../../prototypes/native-services/src-tauri/src/capture/transport/integration/measurement.rs) passed with ignored tests enabled. One test ran five manuscript scenarios against temporary Git projects. The active script verified six passes and stale delivery. Cancellation released a paused read. A late cancellation counted as a missed window. An extra refresh produced a seven-pass report with `checks.counts:false` and a separate `finalization` failure. The idle script made no analysis reads.

The Node readers accepted five V2 measurements and one V2 failure from these scripts. They also accepted seven V1 measurements, five V1 failures and seven diagnostic reports. The scripts supply role messages and gesture times. They do not run the TypeScript counter against native prose through Tauri.

### Packaged manuscript results

All 11 launches passed on macOS 27.0.1 (Apple M2 Max, 64 GiB). The owner authorized one unsigned debug build and one campaign at clean revision `1eed418c`. All five alternating pairs verified overlap. There were no retries, focus changes or visibility changes. Each process exited with code 0 after checking publication, draining workers and removing its project. Each temporary parent was empty. The local report is `performance-results/word-count-manuscript-Gc9XqT/campaign.json`. There was no failure file. The four earlier reports were unchanged.

Each cell shows milliseconds for edits one and two. The last column uses the median of the five within-pair differences. It is not the difference between the column medians. Recording intervals overlap.

| Interval                            | Idle median     | Active median   | Median active minus idle |
| ----------------------------------- | --------------- | --------------- | ------------------------ |
| Input to acceptance                 | 4 / 1           | 4 / 1           | 0 / 0                    |
| Input to first frame callback       | 17 / 17         | 16 / 17         | 0 / 0                    |
| First to second callback            | 17 / 17         | 17 / 17         | 0 / 0                    |
| Input to second callback            | 33 / 34         | 33 / 33         | 0 / −1                   |
| Recording callback to request       | 0 / 0           | 0 / 1           | 0 / +1                   |
| Recording callback to applied reply | 57 / 56         | 54 / 54         | −4 / −4                  |
| Native worker                       | 51.238 / 50.615 | 49.317 / 49.362 | −1.947 / −1.703          |
| Native decoding through settlement  | 53.934 / 53.132 | 51.787 / 51.847 | −2.147 / −1.859          |

For edit two, the paired difference to the second callback ranged from −4 to +10 ms. The [small campaign](#input-and-recording) showed a consistent delay. This campaign did not. Both input scheduling and chapter size changed. The comparison cannot isolate the cause of the earlier delay. Five pairs do not establish a recording speedup or predict performance on an 8 GiB machine.

Each active trial loaded only chapter 42 in the editor. The counter read 204 bodies, 203 from Git. One recorded read paused for 43.939–51.254 ms in each trial. It resumed on the pinned revision. The editor rejected the stale total after applying the recording reply. The table shows median milliseconds from pass start. Receipt includes disposal.

| Pass                            | Result           | Disposal | Receipt |
| ------------------------------- | ---------------- | -------- | ------- |
| Cold live                       | 200,000          | 326      | 329     |
| Cold recorded                   | Stale, not shown | 348      | 349     |
| Live after first recording      | 200,001          | 20       | 21      |
| Recorded after first recording  | 200,001          | 17       | 18      |
| Live with pending edit          | 200,002          | 10       | 11      |
| Recorded after second recording | 200,002          | 17       | 18      |

The longest observed frame gap during a cold pass was 18 ms. Incremental passes had no frame gap samples. The separate cancellation trial stopped recorded read 10 before admission. Rust released the wait 6 microseconds after authentication. The consumer received the rejection after 1 ms. Scratch cleanup took 7.459 ms from release. No partial total appeared. The writer settled.

Excluding measurement traffic, each idle trial used 30 messages and 67,730 payload bytes. Each active trial used 575 messages and 3,069,148 bytes. These are application payloads, not transport framing. Active trials retained at most 28,836 tracked bytes. The largest compressed copy was 2,191 bytes. No bytes were staged. The median sampled native resident memory peak was 136.4 MiB idle and 138.7 MiB active. Sampling can miss peaks. WebKit memory was unavailable. These are not whole-app memory figures.

## Remaining fixture work

The [production readiness review](native-production-review.md) identifies the remaining permission, snapshot, cancellation and resource checks. Its recommendations do not authorize implementation, packaging or desktop launches.

## Question and comparison

Does a project-wide count through Tauri change how quickly the editor accepts input or Git records it? The [Chromium comparison](../browser-performance/context.md#controlled-word-count-benchmark) uses simulated storage. The [native comparison](word-count-ipc-review.md#integrated-native-comparison) omits WebViews. The comparison combines both workloads in the isolated macOS fixture, not the desktop app.

Use a separate opt-in scenario. Keep the existing `--word-count` checks unchanged. Use the same unsigned debug build, three WebViews, generated 100-chapter Git project, editor settings and window layout in both variants. Start each process with a fresh temporary parent. Open only chapter 42. The small workload starts with two words per chapter. The [manuscript workload](#stage-4c17-manuscript-comparison) starts with 2,000. Keep the editor in front for input. Report focus and visibility changes.

- **Idle:** Load the same consumer code and check role restrictions. Leave counting inactive. Require no captures, chapter reads or count results.
- **Active:** Run the TypeScript counter over the real snapshot bridge. Use the normal authorization, deadlines, disposal, writer priority and stale-result checks. Do not substitute a native count.

Start with five pairs. Alternate which variant runs first. Run serially with no retries. Count the first pair and identify it in the report. These are fresh processes, not guaranteed cold filesystem caches. Keep a separate cancellation trial outside the pairs. A complete campaign uses **11 launches**. Keep the two workloads in separate campaigns. An 8 GB machine needs a separate run.

## Script and proof of overlap

The numbers below describe the small workload. For manuscript trials, add 199,800 to each word total and use [M8 frame alignment](#m8-align-both-inputs-and-split-the-frame-timing).

1. In the active variant, finish a cold live count of 200. Start the cold recorded count. After its first successful chapter delivery, Rust sends one editor-only start notice. In the idle variant send the same notice after setup. Do not use a fixed sleep to guess when the scan is active.
2. On the next animation frame, use the [workspace input path](../../prototypes/native-services/frontend/word-count/workspace.ts) to append ` extra`. Trigger the first recording on the next microtask after acceptance. Do not delay a writer or hold its reply to manufacture overlap. The old recorded scan must still read the original text. After the new position is applied, the editor must reject the old total as stale. Refresh both modes to 201.
3. Start the second gesture after that checkpoint, or after the first applied reply when idle. Append ` again`. Use the fixture's controlled recording callback to leave the second edit pending. Check 202 live and 201 recorded when active. Then trigger recording in both variants. Confirm 202 in both modes. This deliberate hold tests pending data. Exclude it from recording latency. Never make an admitted write wait for analysis.
4. Check the same two edit groups, selection, one editor load, one mounted chapter, revision ancestry and active content in both variants. Compare logical edits, not random IDs or commit timestamps. Check the published reference, index and ordinary files outside timed intervals. Require unchanged publication, successful Close, drained workers, three role reports, exit code 0 and independent temporary-directory cleanup.

Use native event order to establish overlap. Require a recorded pass still in progress at first writer admission, a chapter request paused before settlement and its admission after settlement. Check that the paused request did not start a worker or renew its deadline. Also record the order of editor application and stale receipt. If the run misses an intended overlap, label it **inconclusive for overlap** and retain it. Report all pairs and identify those with verified overlap. Never count a stale total shown as current as a timing miss. That is a correctness failure.

Check totals independently from the generated text and edit script. Expect 100 reads for each cold mode and one changed body for each subsequent refresh. The pending edit must come from the editor, not Git. Record any extra passes and their causes. Do not silently discard them or weaken the existing twenty-pass checks.

## Instrumentation boundaries

Use monotonic durations within each process or WebView. Match events by fixed trial step and local sequence number. Never subtract a JavaScript timestamp from a Rust timestamp.

| Measurement     | Start and end                                                                                                                                                                                                                                                                                                                                              |
| --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Editor input    | From `beforeinput` to the workspace accepting the edit, then to the second animation frame. Report the longest frame gap during each scan. Scripted input and frames are not physical keystroke or display timings.                                                                                                                                        |
| Recording       | In the editor, from invoking the recording callback to sending the request and applying the reply. In Rust, from request decoding through settlement. Separate worker time. Do not add overlapping intervals.                                                                                                                                              |
| Count           | In the consumer, from starting each refresh through disposal and separately through the editor receipt. Group cold, stale and incremental passes by freshness. Count editor uploads, consumer reads, Git reads and editor loads separately.                                                                                                                |
| Writer priority | In Rust, from pausing a chapter request until admission or cancellation. Record the number of pauses and the longest pause. Distinguish a draining read from a new admission.                                                                                                                                                                              |
| IPC             | Count calls, replies and channel notices by route, role and direction. Count each application payload once. Use the sender’s UTF-8 JSON or binary length, not a parsed object’s memory size. Include control traffic and failures. Separate benchmark traffic. Label these application payloads, not WebKit framing or physical transport bytes.           |
| Memory          | Sample native process resident memory externally every 100 ms during the scenario. Report baseline, sampled maximum, sample count and largest gap. Attribute WebKit processes only if their ownership can be verified. Otherwise report them as unavailable. Report internal retained and temporary byte counters separately. Neither is a whole-app peak. |

In the separate cancellation trial, start a read during recording and cancel it while it is waiting. Measure consumer cancellation to rejection locally. In Rust measure authenticated cancellation to release of the wait. Measure scratch cleanup separately because it can finish before disposal. Verify no chapter worker started for that request, no partial total was delivered, the writer settled and Close drained. A missed cancellation window is inconclusive. Do not add an artificial writer delay to the timing campaign. Keep deterministic race tests in [native integration tests](../../prototypes/native-services/src-tauri/src/capture/transport/integration/priority.rs).

## Authority and reporting

Use fixed fixture-only launch choices for idle, active and cancellation. Rust selects the script. WebViews cannot choose a workload, supply a path or change a budget. Use the existing role-specific channels for bounded start and cancellation signals. Permit only a fixed-size, strictly validated summary from each role through the fixture reporting path. Keep measurements out of the normal command contracts. The contracts grant no new filesystem, shell, Git or plugin access. They require no change to the content security policy or dependencies.

Have the supervisor collect sanitized numeric samples, scenario verdicts, build revision, OS, hardware and timing boundaries. Store the report in the existing ignored `performance-results/` directory. Never log text, credentials, identifiers from requests, file paths or raw messages. Record all timeouts, missing metrics and cleanup failures. Preserve the [current deadlines](word-count-ipc-review.md#p5-deadlines-teardown-and-evidence) and process watchdog. Report raw pairs, medians, ranges and paired differences. Do not set a release threshold from five pairs.

## Approved contracts

M1–M5 describe the small workload. [M6–M9](#stage-4c17-manuscript-comparison) specify the manuscript differences. These contracts apply only to the [measurement trials](../../prototypes/native-services/README.md#packaged-word-count-measurement). They do not change the ordinary `--word-count` scenario or the desktop plugin API. The flags below specify the protocol. They are not launch instructions.

### M1. Select one fixed trial at launch

The [Rust trial selector](../../prototypes/native-services/src-tauri/src/capture/measurement.rs) accepts exactly one of `--measure-word-count-idle`, `--measure-word-count-active` or `--measure-word-count-cancel` as the sole argument. Use the corresponding `trial` value `idle`, `active` or `cancel`. Reject unknown measurement suffixes, mixed flags and extra arguments before creating a project or WebView. Leave the current modes unchanged. No path, iteration count, delay or script comes from a WebView.

In the three campaign modes, `fixture_session` returns `measurement: {v:1,trial}` for each role. Only the [separate diagnostic mode](#d1-isolate-the-diagnostic-run) adds `diagnostic:true`. The editor and probe still get `session`. The consumer still gets `session`, `round` and `offer`. Both consumer documents must see the same trial. Keep the [role checks](word-count-ipc-review.md#p1-separate-callers-and-dependencies), file-only denial, activation end, single reload and second confirmation. A trial label grants nothing. Reject measurement fields in ordinary modes.

Keep the [writer messages](word-count-ipc-review.md#p2-give-the-editor-a-small-writer-protocol) unchanged. The host checks Open, one load of chapter 42, two records and Close in order. The cancellation case stops after the first record and Close. Verify the exact edits and caret against the generated script in memory. Use a separate set of expected results for these trials. Do not relax the ordinary twenty-pass checks.

### M2. Coordinate without blocking a writer

Use the existing [display and counter bindings](word-count-ipc-review.md#p3-bound-refresh-traffic-and-bind-one-pass). Rust sends each notice at most once, outside the state lock. These are complete JSON objects. The byte cap is 128 UTF-8 bytes per notice. No notice contains a credential, request ID or chapter ID.

| Channel and receiver         | Exact notice                             | When Rust sends it                                                                                                                     |
| ---------------------------- | ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `fixture_display` → editor   | `{"v":1,"measure":"start"}`              | Idle: after the authorized second consumer binds. Active and cancel: after the first successful read of the initial recorded pass.     |
| `fixture_counter` → consumer | `{"v":1,"measure":"cancel","ordinal":n}` | Cancel only: when the first recording pauses a read of that recorded pass. `n` is its one-based read number, 2–100.                    |
| `fixture_display` → editor   | `{"v":1,"measure":"drained"}`            | After accepting the terminal consumer report and verifying no unfinished count, read or receipt. This permits teardown, not recording. |

Distinguish notices by the exact `measure` field before invoking the existing result or hint decoder. Check role, trial, session lifetime, phase and cardinality. Ignore nothing except a documented late cancellation miss. Fail on duplicates, unknown fields or send failure. Never retry. The start notice schedules the first gesture. Do not wait for an acknowledgement inside a read or writer operation. The editor closes only after both its own script and `drained` finish. It can receive `drained` early in the idle trial. Keep the 75-second scenario and 30-second cleanup watchdogs.

In idle, authorize and bind normally but suppress the [initial count hints](../../prototypes/native-services/src-tauri/src/capture/count/mod.rs) and subsequent refreshes. Reject `begin` and content work after the denial checks. In active, retain normal hint coalescing and receipts. In cancel, schedule only the initial live and recorded passes. Do not start a refresh after the first edit. Preserve the existing hint acknowledgements. No client can switch these policies.

### M3. Prove what happened

Use separate monotonic event sequences in Rust and in each document. Match fixed script steps, not clock values. Keep temporary request associations inside Rust. The host must establish this order for the **same** recorded pass, writer ticket and waiting read:

1. First successful cold recorded read, then first recording admission while the pass is unfinished.
2. Pause a subsequent read without reserving a chapter worker.
3. Settle the writer, then admit that read against the original snapshot and deadline.
4. Deliver the original chapter content. The editor must not show a superseded position. Record whether its stale receipt preceded or followed application of the writer reply.

For active trials expect six completed passes. Check the mode and original position at pin, not just the total. The two refreshes after the first confirmation can arrive in either order. Verify each body against the generated script and each total against a separate recount.

| Pass                               | Total | Consumer reads | Expected source                       |
| ---------------------------------- | ----: | -------------: | ------------------------------------- |
| Cold live                          |   200 |            100 | Git                                   |
| Cold recorded                      |   200 |            100 | Original Git revision, normally stale |
| Live after first confirmation      |   201 |              1 | Git                                   |
| Recorded after first confirmation  |   201 |              1 | Git                                   |
| Live with second edit pending      |   202 |              1 | Editor                                |
| Recorded after second confirmation |   202 |              1 | Git                                   |

The expected path has 204 consumer reads and 203 Git reads. A still-current cold result shown before recording starts is an overlap miss, not stale publication. Extra refreshes must be identified and checked, not folded into the six samples. Allow at most eight passes for diagnosis. Mark an unexpected pass sequence as a failed workload. A wrong total, source, revision or receipt always fails.

**Cancellation:** The consumer matches `ordinal` to its current read in the initial recorded pass. Use the [adapter's existing cancellation route](../../prototypes/native-services/frontend/capture/adapter.ts) with that read's private request ID. In this trial only, observe the pending invoke before triggering its local abort. Send exactly one authenticated cancel from the adapter. Observe its acknowledgement and the original invoke outcome before disposal. Keep the original deadlines. Do not retry an uncertain cancellation. Never cancel the next request. Record the local abort and the original invoke's rejection separately. An aborted JavaScript wait alone proves nothing about native work. Rust must observe authenticated `cancel` while the matching wait still exists, release it without starting a worker and reject the read as `cancelled`.

The [native priority path](../../prototypes/native-services/src-tauri/src/capture/transport/priority.rs) can release storage before the consumer disposes the handle. Measure release to cleanup and record whether cleanup already finished at disposal. Do not report a negative duration. Require disposal and `abandon`, no `complete` for the interrupted pass and no partial display. The [pass validator](../../prototypes/native-services/src-tauri/src/capture/count/pass.rs) can reject a failed pass's disposal as `invalid-input` after the owner removed its slot. Accept that response only for this expected failure with independently verified slot removal and pass abandonment. Do not change general disposal semantics.

If no read pauses or the wait ends before cancellation reaches Rust, record a miss. Let already admitted work drain. Check any completed result for freshness. Require normal writer settlement and cleanup even on a miss. Never stretch the recording or repeat the trial.

### M4. Accept one bounded report per role

Measurement and diagnostic modes use `fixture_report` with the single outer argument `{raw}`. The rules here cover terminal reports. [Diagnostic progress](#d3-identify-frontend-waits-without-granting-authority) has a separate limit. `raw` is a UTF-8 JSON string of at most 4,096 bytes. Return JSON `null` on acceptance. Keep the ordinary `{session,passed}` call unchanged elsewhere. Derive the role and trial from the [native caller and session](../../prototypes/native-services/src-tauri/src/capture/transport.rs), never the payload. Only the second consumer document reports. Reject early, duplicate, foreign and post-retirement reports. Permit the editor's final report after its expected Close, as in the current fixture.

Success has exactly `{v:1,session,passed:true,metrics}`. Failure has exactly `{v:1,session,passed:false,reason}`, where `reason` is `validation`, `timeout`, `transport` or `cleanup`. A failure can terminate a trial early. Do not accept arbitrary diagnostics. Keep the current 32-character lowercase hexadecimal session format. Never persist the session. Reject duplicate JSON keys, missing or additional fields, wrong types, fractional counts, overflow and overlong arrays. Use `invalid-input` for shape errors, `limit-exceeded` for size or capacity and `revoked` for stale authority. A report never overrides native evidence.

Use integer microseconds rounded once from each local interval. Allow 0–75,000,000 per duration. Zero is a measurement, not a missing value. `null` is allowed only where noted. Use booleans for flags. Event counts are integers from 0 to 65,535. The exact `metrics` objects are:

- **Probe:** `{}`. The existing role denials must pass.
- **Editor:** `{gestures,frames,focusChanges,visibilityChanges,staleOrder}`. Each gesture is `{acceptUs,secondFrameUs,sendUs,applyUs,focused,visible,caret}`. Sample the two flags at input. Require one mounted editor and a collapsed selection at the end of its first paragraph after application. `caret` is the text offset in UTF-16 units, 16 then 22 for the generated edits. Require two gestures, or one for cancel. The first two durations start at `beforeinput`. The last two start at the recording callback. Require `sendUs <= applyUs`. Each frame row is `{pass,maxGapUs}` for a pinned pass in pin order, up to eight. Measure from the editor's pin to receipt or interruption. Use `null` for `maxGapUs` if fewer than two frames were observed. `staleOrder` is `beforeApply`, `afterApply` or `none` for the first recorded result.
- **Consumer:** `{passes,abortUs,rejectUs}`. Each pass is `{pass,mode,reads,disposeUs,receiptUs}`. Use consecutive one-based `pass` values through eight and `mode` of `live` or `recorded`. Count successful reads from 0 through 100. Measure both durations from pass start. `receiptUs` ends when `complete` resolves and must be at least `disposeUs`. It is `null` for an interrupted pass. `abortUs` and `rejectUs` measure from a matching cancel notice to local abort rejection and original invoke rejection respectively. Use `null` when the event did not happen. Idle has no passes or frame rows. Cancel has two pass rows. It never submits a total for a cancelled read.

Use the existing two-second control budget for report confirmation. Do not retry an uncertain report. Missing focus or timing evidence cannot silently become zero. Flag a hidden or unfocused editor at either gesture as unsuitable for input comparison. Keep the raw sample and its correctness verdict.

### M5. Keep native evidence and supervisor output separate

Rust emits one line after drain and project cleanup. Prefix it with `WIDE_MEASURE_V1 ` and limit the following JSON object to 32 KiB. The supervisor accepts exactly one line with that prefix. Reject missing, duplicate, malformed or oversized output. Do not save arbitrary stdout or stderr. The object has exactly `{v:1,trial,roles,writes,passes,waits,traffic,buffers,cancel,checks}`:

- `roles` contains the three validated `metrics` objects under `editor`, `consumer` and `probe`. Omit the report envelopes. `writes` contains one or two `{workerUs,settleUs}` rows in admission order. Worker time is the blocking call. Settlement time starts before native decoding.
- `passes` contains up to eight `{pass,mode,gitReads,uploads,outcome,trigger}` rows. `outcome` is `shown`, `stale` or `abandoned`. `trigger` is `initial`, `edit`, `confirmation`, `stale` or `coalesced`. Count binary upload frames, not chapters. `waits` contains at most two `{write,pass,ordinal,waitUs,end}` rows. `write` is one-based. `end` is `admitted`, `cancelled` or `stopped`. Report the pause count as the row count and the longest pause as the maximum `waitUs`. Verify the event order in M3 before setting the overlap verdict.
- `traffic` contains one `{role,route,kind,measurement,count,bytes}` row per nonempty group, at most 96. Use only the three roles and the nine existing word-count command names. `kind` is `request`, `reply`, `error` or `notice`. Set the boolean `measurement` for benchmark-only traffic. Count application data at the native boundary: incoming `raw` string bytes or binary frame lengths, outgoing compact JSON or binary lengths. Count setup and control calls, including rejected calls reaching a handler. Classify measurement notices, the entire session exchange and terminal reports as measurement traffic. Count empty calls as zero payload bytes. Exclude the supervisor output itself. Exclude Tauri wrappers, channel handles and ACL denials before handler entry. Check those denials independently. Do not estimate unobservable transport bytes.
- `buffers` is `{peakStagedBytes,peakRetainedBytes,peakCopyBytes}`. The last value is the largest disposable compressed read copy, not disk usage. Byte counts are nonnegative safe integers. `cancel` is `null` outside cancellation trials. Otherwise use `{releaseUs,cleanupUs,disposedToCleanUs,cleanBeforeDispose}`. Measure authenticated cancel to wait release, storage release to cleanup, and disposal to cleanup respectively. Use `null` for an unobserved interval or cleanup before disposal. Never infer cleanup from a scheduled task.
- `checks` contains booleans `roles`, `writer`, `selection`, `counts`, `publication`, `drained`, `cleanup` and `overlap`. All except `overlap` must be true for a pass or miss. Use the cancellation order rather than admission after settlement to verify overlap in the cancel trial. Check one editor load, one mounted chapter, the same final caret and the expected edit groups. Use `overlap:false` for idle. The supervisor independently checks process exit and an empty temporary parent. A clean measurement miss can exit 0. A correctness or protocol failure cannot.

The supervisor writes `campaign.json` in a [fresh campaign directory](#e3-preserve-each-campaign-without-changing-its-verdict). The optional `failure.json` is separate. The campaign document has `{v:1,environment,trials,pairs,summary}`. `environment` records `{revision,dirty,profile,os,arch,cpu,ramBytes}`. Use the tested source revision, not a project commit. Each of the eleven planned slots contains `{order,pair,trial,exitCode,elapsedUs,emptyParent,status,reason,native,memory}`. Use one-based order, pair 1–5 or `null` for cancel. Save the validated Rust object as `native` or `null` on failure. Permit `null` for unavailable exit, timing or cleanup evidence, never as a successful check. Use `pass`, `miss`, `fail` or `notRun`. Use `null` or one reason from `overlap`, `focus`, `timeout`, `exit`, `protocol`, `correctness`, `cleanup`, `stopped`. Select `miss` for missing overlap in active or cancel, or for input without focus or visibility. Missing optional memory data alone does not make a miss. Failure takes precedence over a miss. Stop the campaign on failure. Keep later slots as `notRun`. Do not relaunch automatically.

`memory` contains `native` and `webkit`. Each is `null` if unavailable, otherwise `{baselineBytes,maxBytes,samples,maxGapUs}` from the supervisor's monotonic samples. Baseline is the first valid sample. Use `null` for the gap with fewer than two samples. Never attribute unrelated WebKit processes. Record native memory even when WebKit attribution is unavailable.

Odd pairs run idle first. `pairs` contains five `{pair,verified,deltaUs}` rows. `deltaUs` is an array of two objects in gesture order. For each gesture, subtract idle from active for `acceptUs`, `secondFrameUs`, `sendUs`, `applyUs`, `workerUs` and `settleUs`. Keep negative differences. Use `null` for an incomplete pair. `verified` requires both trials to pass and native proof of overlap. `summary` contains `allComplete` and `verified` groups. Each group has `idle`, `active` and `deltaUs` arrays of two objects with the same six keys as a paired difference. Each key maps to `{n,min,median,max}`. For an empty group use 0 for `n` and `null` for the other three values. Average the middle two values for even samples. Omit no failed or missed trial from the raw list. Do not pool the cancellation case with timing pairs.

## Approval and non-launch checks

Use the [fixture check commands](../../prototypes/native-services/README.md#check-without-launching) from the repository root. The [WebKit workspace test](../../prototypes/native-services/frontend/word-count/trial-browser.mjs) supplies simulated replies. The [native scenarios](../../prototypes/native-services/src-tauri/src/capture/transport/integration/measurement.rs) use temporary Git projects. The [supervisor tests](../../prototypes/native-services/measure-packaged-word-count.test.mjs) use synthetic evidence instead of a bundle. The tests cover invalid flags, wrong roles and sessions, duplicate reports, limits, cancellation on both sides of wake-up, an early correct result, a stale result shown as current, missed overlap, missing process samples and cleanup failure. Keep the ordinary twenty-pass scenario and frontend tests in the regression checks. These checks cannot establish packaged performance. The owner must review the results and separately authorize packaging and any of the eleven launches. Do not run the [campaign supervisor](../../prototypes/native-services/measure-packaged-word-count.mjs) or the [diagnostic supervisor](../../prototypes/native-services/diagnose-packaged-word-count.mjs) as a check.

**Controlled small-workload results:** All seven native trial scenarios passed. The expected active script used 204 consumer reads and 203 Git reads. Idle issued no analysis reads. A cancellation during the pause stopped the read before admission. Cancellation after admission and a result shown before recording were overlap misses. A redundant refresh appeared as a seventh pass and failed the workload. A stale result marked as current stopped the scenario before reporting. The [supervisor parser](../../prototypes/native-services/packaged-word-count-report.mjs) accepted all six reports produced by these tests. These checks do not use a packaged app.
