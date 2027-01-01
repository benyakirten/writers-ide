# Stage 4C.15B: packaged word-count measurement

**Approved and implemented:** the workload, instrumentation and [M1–M5 contracts](#approved-contracts) for the isolated native services fixture. The [first packaged campaign](#first-packaged-campaign) stopped during the first pair. **Further packaging and launches require separate approval.** Start with the [non-launch checks](#approval-and-non-launch-checks). The [packaged correctness run](word-count-ipc-review.md#stage-4c15a-evidence) verified the integrated reader. It did not measure the effect of counting on typing or recording.

## First packaged campaign

The owner approved one unsigned debug build and a campaign of up to eleven launches. The fixture ran from clean revision `c2715b4d` on macOS 27.0.1 (Apple M2 Max, 64 GiB). The [supervisor](../../prototypes/native-services/measure-packaged-word-count.mjs) stopped on the first failure. It saved `performance-results/word-count-packaged.json` locally. Git ignores that file.

- **Idle passed.** The process exited with code 0 after 4.992 seconds. Both gestures had focus and visibility. The editor accepted them in 4 and 1 ms. The two recording callbacks took 71 and 78 ms through reply application. Rust measured 53.484 and 53.202 ms through settlement. These intervals overlap. There were no count passes or paused reads.
- **Active failed.** The process exited with code 1 after 78.543 seconds. The supervisor recorded `exit`, not `timeout`. It had no validated native report for this process. Elapsed time alone cannot establish whether the fixture reached its own 75-second deadline or which operation failed.
- Both temporary parents were empty after exit. The other nine slots, including cancellation, were `notRun`. No trial was retried. Neither summary has a complete pair. The idle observations alone cannot establish the cost of counting.

The failure remains unresolved. The current report does not identify the last successful step on an abnormal exit. See the [diagnostic proposal](#stage-4c15c-failure-diagnostics).

## Stage 4C.15C: failure diagnostics

**Current scope:** controlled tests and design only. D1–D4 below need owner approval before implementation. No new command, flag, output format or launch is enabled by these tests.

### What the controlled tests establish

- The [native tests](../../prototypes/native-services/src-tauri/src/capture/transport/integration/measurement.rs) use temporary Git storage. They inspect a test-only snapshot of the [count runtime](../../prototypes/native-services/src-tauri/src/capture/count/runtime.rs). When the editor never pins an offered capture, expiry removes the pass. The owner still has an unanswered notice until retirement. A shutdown-only snapshot would miss the offer. The tests also distinguish a paused read from the same read after admission and from a pending editor receipt.
- The [editor tests](../../prototypes/native-services/frontend/word-count/run.test.ts) use a simulated clock. Waiting for `start`, a count checkpoint or `drained` produces the same `timeout` envelope. A rejected terminal report is not retried. The [consumer tests](../../prototypes/native-services/frontend/word-count/trial.test.ts) hold a chapter reply or a completion receipt. The waits expire after 30 seconds and two seconds respectively. Both paths end in `abandon`. Recording only the final operation would hide the original wait.
- The [supervisor test](../../prototypes/native-services/measure-packaged-word-count.test.mjs) uses a simulated child process. It reproduces the observed exit and missing report, not the cause. It preserves `exit`, stops after two slots and excludes the incomplete pair. It does not read or replace the campaign file.

These are separate failure cases. None identifies the cause of the packaged failure.

### D1. Isolate the diagnostic run

Propose one sole argument, `--diagnose-word-count-active`, for the isolated fixture. Rust would select the existing active workload and add `diagnostic: true` inside the [M1 session measurement object](#m1-select-one-fixed-trial-at-launch) only in this mode. Check the same mode across the consumer reload. Keep all existing role checks, permissions, deadlines and correctness checks. Do not add a delay, retry or alternate path to completion.

Native observations alone cannot show whether the editor is waiting for input, a frame or a count. Extra messages could change scheduling. Use them only in this diagnostic mode. Never pool a diagnostic run with the timing pairs. A passing diagnostic run would not disprove a race.

### D2. Preserve the first native failure before cleanup

Keep a fixed-size record in Rust. Update it on existing state transitions, not by reading files or polling WebViews. Track the last completed step and current wait separately. Before expiry, rejection or retirement clears state, copy the first failing snapshot once. Record an expected file-only denial as a completed check, not a failure. Preserve a rejected terminal report even if the scenario deadline fires later.

- Record the count phase (`idle`, `reserved`, `offered`, `pinned`, `claimed`, `paused`, `reading`, `disposed`, `receipt` or `failed`), pass 1–8, freshness, current read ordinal 1–100 and whether a hint awaits acknowledgement. Use `null` when a number or mode does not apply. Count the reserved pass before the pin. A read ordinal is not a chapter identifier.
- Record writer state (`absent`, `idle`, `loading`, `recording`, `closing` or `closed`), settled record count 0–2, owner idle status and whether each role reported. Record the last successful notice send separately from a receipt. A send does not establish delivery.
- Distinguish a native operation deadline, a scenario deadline, a role failure, a rejected report, a transport failure and an unexpected retirement. Use only fixed reason and route names. Do not classify from elapsed time. Record drain and project cleanup separately after teardown. Use `null` for unavailable evidence. Never wait for a frontend response during shutdown.

### D3. Identify frontend waits without granting authority

Propose a diagnostic-only progress message on the existing `fixture_report` route. Keep the outer `{raw}` argument. The proposed inner object is exactly `{v:1,session,progress:{step,phase,pass,ordinal}}`. Limit it to 256 UTF-8 bytes. Use a consecutive local `step` from 1 through 64 per reporting document. Use nullable pass and ordinal bounds from D2. Apply the [M4 validation rules](#m4-accept-one-bounded-report-per-role). Rust derives the role from the caller. Accept only the editor, confirmed second consumer or probe in its own session before its terminal report. Reject extra fields, duplicates, wrong phases, retired callers and excess messages. A progress message cannot satisfy a terminal report, authorize work, renew a deadline or change a verdict.

Use fixed editor phases `bind`, `start`, `frame`, `accept`, `apply`, `checkpoint`, `drained`, `close` and `report`. Use `bind`, `hint`, `setup`, `read`, `dispose`, `receipt` and `report` for the consumer. Use `denials` and `report` for the probe. Track the current operation locally. Send one marker only if the same wait lasts one second. Cancel its timer on completion. Never send one message per chapter. Preserve the failed operation before cleanup replaces it. Attempt one final marker for an earlier failure if no marker covered that wait. Do not block a writer, delay a terminal report or retry an uncertain marker. Bound outstanding progress calls to one per role. Treat missing markers as unknown. A stalled event loop may not send anything. The latest accepted marker is a hint, not proof that the wait persists.

### D4. Keep failure evidence separate from benchmark results

Propose one `WIDE_DIAGNOSTIC_V1 ` line with at most 4 KiB of JSON after teardown. Use exactly `{v:1,trial:"active",failure,native,roles,drained,cleaned}`. `failure` is the first native failure category from D2 or `null` on success. `native` is the frozen D2 snapshot or the final snapshot on success. `roles` holds only each role’s last accepted progress fields or `null`. Never copy sessions, IDs, paths, text, raw messages, exception strings or stack traces. Emit outside the state lock. A failure still exits nonzero. Keep the successful [M5 report](#m5-keep-native-evidence-and-supervisor-output-separate) unchanged.

Use a separate single-run supervisor. Validate the fixed fields and bounds. Discard unrelated output. Reject duplicate, malformed and oversized evidence. Save only validated evidence and independent process exit, watchdog and temporary-parent checks to `performance-results/word-count-diagnostic.json`. Never replace `word-count-packaged.json`. A crash or forced termination can prevent any diagnostic line. Preserve that absence rather than inventing a phase. Do not retry.

**Before requesting a launch:** test the approved codecs, message budgets, session changes, first-failure retention, missing markers, cleanup failures and interrupted output without a desktop process. Review the results before separately authorizing one diagnostic build and one active launch.

## Question and comparison

Does a project-wide count through Tauri change how quickly the editor accepts input or Git records it? The [Chromium comparison](../browser-performance/context.md#controlled-word-count-benchmark) uses simulated storage. The [native comparison](word-count-ipc-review.md#integrated-native-comparison) omits WebViews. The comparison combines both workloads in the isolated macOS fixture, not the desktop app.

Use a separate opt-in scenario. Keep the existing `--word-count` checks unchanged. Use the same unsigned debug build, three WebViews, generated 100-chapter Git project, editor settings and window layout in both variants. Start each process with a fresh temporary parent. Open only chapter 42. Each chapter starts with two words. Keep the editor in front for input. Report focus and visibility changes.

- **Idle:** Load the same consumer code and check role restrictions. Leave counting inactive. Require no captures, chapter reads or count results.
- **Active:** Run the TypeScript counter over the real snapshot bridge. Use the normal authorization, deadlines, disposal, writer priority and stale-result checks. Do not substitute a native count.

Start with five pairs. Alternate which variant runs first. Run serially with no retries. Count the first pair and identify it in the report. These are fresh processes, not guaranteed cold filesystem caches. Keep a separate cancellation trial outside the pairs. A complete campaign uses **11 launches**. Defer larger chapters and an 8 GB machine to separate campaigns.

## Script and proof of overlap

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

M1–M5 apply only to the [measurement trials](../../prototypes/native-services/README.md#packaged-word-count-measurement). They do not change the ordinary `--word-count` scenario or the desktop plugin API. The flags below specify the protocol. They are not launch instructions.

### M1. Select one fixed trial at launch

The [Rust trial selector](../../prototypes/native-services/src-tauri/src/capture/measurement.rs) accepts exactly one of `--measure-word-count-idle`, `--measure-word-count-active` or `--measure-word-count-cancel` as the sole argument. Use the corresponding `trial` value `idle`, `active` or `cancel`. Reject unknown measurement suffixes, mixed flags and extra arguments before creating a project or WebView. Leave the current modes unchanged. No path, iteration count, delay or script comes from a WebView.

Only in these modes, add `measurement: {v:1,trial}` to the existing `fixture_session` reply for each role. The editor and probe still get `session`. The consumer still gets `session`, `round` and `offer`. Both consumer documents must see the same trial. Keep the [role checks](word-count-ipc-review.md#p1-separate-callers-and-dependencies), file-only denial, activation end, single reload and second confirmation. A trial label grants nothing. Reject measurement fields in ordinary modes.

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

Only in measurement mode, use `fixture_report` with the single outer argument `{raw}`. `raw` is a UTF-8 JSON string of at most 4,096 bytes. Return JSON `null` on acceptance. Keep the ordinary `{session,passed}` call unchanged elsewhere. Derive the role and trial from the [native caller and session](../../prototypes/native-services/src-tauri/src/capture/transport.rs), never the payload. Only the second consumer document reports. Reject early, duplicate, foreign and post-retirement reports. Permit the editor's final report after its expected Close, as in the current fixture.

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

The supervisor writes one local `performance-results/word-count-packaged.json` with `{v:1,environment,trials,pairs,summary}`. `environment` records `{revision,dirty,profile,os,arch,cpu,ramBytes}`. Use the tested source revision, not a project commit. Each of the eleven planned slots contains `{order,pair,trial,exitCode,elapsedUs,emptyParent,status,reason,native,memory}`. Use one-based order, pair 1–5 or `null` for cancel. Save the validated Rust object as `native` or `null` on failure. Permit `null` for unavailable exit, timing or cleanup evidence, never as a successful check. Use `pass`, `miss`, `fail` or `notRun`. Use `null` or one reason from `overlap`, `focus`, `timeout`, `exit`, `protocol`, `correctness`, `cleanup`, `stopped`. Select `miss` for missing overlap in active or cancel, or for input without focus or visibility. Missing optional memory data alone does not make a miss. Failure takes precedence over a miss. Stop the campaign on failure. Keep later slots as `notRun`. Do not relaunch automatically.

`memory` contains `native` and `webkit`. Each is `null` if unavailable, otherwise `{baselineBytes,maxBytes,samples,maxGapUs}` from the supervisor's monotonic samples. Baseline is the first valid sample. Use `null` for the gap with fewer than two samples. Never attribute unrelated WebKit processes. Record native memory even when WebKit attribution is unavailable.

Odd pairs run idle first. `pairs` contains five `{pair,verified,deltaUs}` rows. `deltaUs` is an array of two objects in gesture order. For each gesture, subtract idle from active for `acceptUs`, `secondFrameUs`, `sendUs`, `applyUs`, `workerUs` and `settleUs`. Keep negative differences. Use `null` for an incomplete pair. `verified` requires both trials to pass and native proof of overlap. `summary` contains `allComplete` and `verified` groups. Each group has `idle`, `active` and `deltaUs` arrays of two objects with the same six keys as a paired difference. Each key maps to `{n,min,median,max}`. For an empty group use 0 for `n` and `null` for the other three values. Average the middle two values for even samples. Omit no failed or missed trial from the raw list. Do not pool the cancellation case with timing pairs.

## Approval and non-launch checks

Use the [fixture check commands](../../prototypes/native-services/README.md#check-without-launching) from the repository root. The [WebKit workspace test](../../prototypes/native-services/frontend/word-count/trial-browser.mjs) supplies simulated replies. The [native scenarios](../../prototypes/native-services/src-tauri/src/capture/transport/integration/measurement.rs) use temporary Git projects. The [supervisor tests](../../prototypes/native-services/measure-packaged-word-count.test.mjs) use synthetic evidence instead of a bundle. The tests cover invalid flags, wrong roles and sessions, duplicate reports, limits, cancellation on both sides of wake-up, an early correct result, a stale result shown as current, missed overlap, missing process samples and cleanup failure. Keep the ordinary twenty-pass scenario and frontend tests in the regression checks. These checks cannot establish packaged performance. The owner must review the results and separately authorize packaging and any of the eleven launches. Do not run the [campaign supervisor](../../prototypes/native-services/measure-packaged-word-count.mjs) as a check.

**Controlled results:** All seven native trial scenarios passed. The expected active script used 204 consumer reads and 203 Git reads. Idle issued no analysis reads. A cancellation during the pause stopped the read before admission. Cancellation after admission and a result shown before recording were overlap misses. A redundant refresh appeared as a seventh pass and failed the workload. A stale result marked as current stopped the scenario before reporting. The [supervisor parser](../../prototypes/native-services/packaged-word-count-report.mjs) accepted all six reports produced by these tests. These checks do not use a packaged app.
