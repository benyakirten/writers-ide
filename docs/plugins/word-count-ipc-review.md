# Stage 4B: private word-count transport

**P1–P5 are approved. Rust tests use temporary Git storage. Separate frontend tests check counting, refresh and result delivery with simulated host replies.** [Stage 4A](word-count-review.md#stage-4a-evidence) checks counting and Git identity separately. The [ten-pass macOS run](#stage-4c7-evidence) covered overlapping edits. The [twenty-pass scenario](#stage-4c8-evidence) adds Project Outline actions. The packaged macOS fixture passed the extended sequence. [Failure and recovery checks](#stage-4c9-evidence) and [revision and file-update checks](#stage-4c10-evidence) run separately in controlled tests. Further desktop runs need separate approval.

The writer must be able to type, record, navigate and close without waiting for the counter. A complete count can still be out of date. Only the editor knows whether another edit was accepted while the result was in transit.

## Stage 4C.1 evidence

The [native protocol](../../prototypes/native-services/src-tauri/src/capture/count/mod.rs) runs in the isolated fixture. Tests supply document sessions, a controlled clock and simulated worker outcomes. They use the existing activation and content grant checks. The commands below are private to the fixture.

- The [writer](../../prototypes/native-services/src-tauri/src/capture/count/writer.rs) validates operations against the active outline, position and seed revision. [Writer tests](../../prototypes/native-services/src-tauri/src/capture/count/writer/tests.rs) cover interrupted pins, no-op records, navigation, lost outcomes and worker cleanup. No Git worker runs in this model.
- The [control decoder](../../prototypes/native-services/src-tauri/src/capture/count/wire.rs) checks Tauri argument shapes and strict JSON payloads. The [pass state](../../prototypes/native-services/src-tauri/src/capture/count/pass.rs) keeps identifiers and deadlines, not chapter bodies. The [controlled tests](../../prototypes/native-services/src-tauri/src/capture/count/tests.rs) feed it capture events. One uses the Stage 3 in-memory owner to claim, read and dispose a recorded snapshot before sending a test total. It checks the delivery handshake, not the arithmetic or a rendered result.
- Rust can combine invalidations, stop a stalled delivery and reject late acknowledgements. The tests simulate `shown` and `stale` replies. These controlled tests do not exercise actual WebView roles or channel delivery.

Run the [fixture checks](../../prototypes/native-services/README.md#check-without-launching) from the repository root. To select just these tests, use `cargo test --offline --locked --manifest-path prototypes/native-services/src-tauri/Cargo.toml --all-targets plugin_native::capture::count`.

## Stage 4C.2 evidence

The [Rust integration tests](../../prototypes/native-services/src-tauri/src/capture/count/writer/project/tests.rs) use [desktop storage](../../prototypes/native-services/src-tauri/src/local_project.rs) in a new temporary directory for each test. Rust publishes the seed once. The [writer adapter](../../prototypes/native-services/src-tauri/src/capture/count/writer/project.rs) then records and navigates without updating ordinary files. The [shared pin helper](../../src-tauri/src/local_project/storage/pinned.rs) freezes the active outline and Git object IDs. The consumer sees opaque versions, not those IDs.

- The writer requests only chapter 42. Snapshot setup reads no Git bodies. Reading all 100 chapters through the capture owner takes 100 body reads. The two-word samples total 200 words. Every ordinary file and Git file matches its bytes before analysis.
- A live upload supplies an edited body without reading Git. Its version survives recording in the same opening and mode. An old snapshot still reads its original revision after navigation. A changed live outline excludes retired chapters and can supply a new chapter.
- A simulated timeout after a real recording blocks new pins. Reopening finds the edit even though the ordinary chapter file still contains the seed text. Unchanged chapters get fresh versions in the new opening.
- A worker pauses after reading a Git body. Cancellation retains capacity until cleanup. Another recording and Close can finish. A separate storage open checks that the worker holds no writer lock. Close prevents delivery of the late result.

These tests supply editor requests and pending bodies directly. They check the simple seed total, not the TypeScript incremental counter. They do not measure UI latency or exercise WebView delivery. See the [focused test command](../../prototypes/native-services/README.md#check-without-launching).

## Stage 4C.3 evidence

The [browser test](../../prototypes/native-services/workspace.test.mjs) builds the [isolated workspace](../../prototypes/native-services/frontend/word-count/workspace.ts) in memory. It mounts the real paged editor with Git Undo enabled. The test supplies a 100-chapter outline. It answers writer requests and acknowledges capture frames without contacting Tauri. The [private writer](../../prototypes/native-services/frontend/word-count/writer.ts) opens directly on chapter 42. It can load, record, navigate and close. The workspace does not start desktop file menus, automatic file updates or the application exit listener.

The [shared capture state](../../src/lib/editor/local-project/capture-state.ts) tracks accepted edits through submission and confirmation. The [editor adapter](../../prototypes/native-services/frontend/word-count/editor.ts) takes the current writer position inside the ordered pin. After that turn, it sends a live plan and one pending document at a time. Each binary frame needs an acknowledgement. Recorded captures upload no draft data.

- Chromium and WebKit each mounted one editor and requested one chapter during live capture. The uploaded draft included typing before the recording timer fired. The next recording contained the same authored document.
- A recorded capture waited for the delayed recording reply and used its new position. Undo restored the original text and advanced the live sequence. Close prevented another capture.
- [Controlled tests](../../prototypes/native-services/frontend/word-count/editor.test.ts) interrupt a pending pin, refuse a competing capture, delay a frame while another edit arrives and expire an unanswered frame. Unsupported workspace operations do not call desktop commands.

This checks the editor side only. No browser test reads the temporary Git project or runs the full count through Tauri. The one-editor measurement covers capture, not a complete counting pass. See [how to run the checks](../../prototypes/native-services/README.md#check-without-launching).

## Stage 4C.4 evidence

The [coordination tests](../../prototypes/native-services/frontend/word-count/coordination.test.ts) connect the editor capture adapter, snapshot reader, incremental counter and display. A simulated host routes messages and provides 100 generated chapters. The [consumer](../../prototypes/native-services/frontend/word-count/consumer.ts) reserves the setup request ID before dispatch. It alternates modes when both need work. Each mode can have one pending refresh. The consumer disposes the snapshot before sending the total. It abandons a failed pass and stops rather than replaying an uncertain delivery.

The [display](../../prototypes/native-services/frontend/word-count/display.ts) keeps one local capture identity. It clears a live result on accepted edits. It hides recorded results while recording and hides both during navigation. It checks the live sequence or exact recorded position before showing a total. A stale reply lets the host merge a replacement request with any pending refresh. Close or loss of the opening clears the display.

- The first pass reads all 100 chapters in each mode and counts 200 words. Adding a word to chapter 42 changes only the live count to 201. Confirmation changes the recorded count to 201. Each mode reads just one changed body. A repeat live pass after confirmation reads none.
- Controlled delays cover repeated hints, stale results, a return to the same revision, cancellation, unconfirmed disposal and missing acknowledgements. The setup deadline includes reservation and claim. Writer activity does not wait for refresh acknowledgements.
- The [browser test](../../prototypes/native-services/workspace.test.mjs) supplies totals directly to the mounted workspace. It checks the displayed values, invalidation on Undo and refusal of a delayed total after typing. It does not run the counter or use Git.

These tests do not connect separate WebViews. They do not prove native caller identity, packaged performance or cleanup across processes. The [fixture checks](../../prototypes/native-services/README.md#check-without-launching) do not launch a desktop app.

## Stage 4C.5 evidence

The [Tauri handlers](../../prototypes/native-services/src-tauri/src/capture/transport/counting.rs) connect the [editor](../../prototypes/native-services/frontend/word-count/editor-entry.ts), [consumer](../../prototypes/native-services/frontend/word-count/consumer-entry.ts) and [probe](../../prototypes/native-services/frontend/word-count/probe-entry.ts) under the [role restrictions below](#p1-separate-callers-and-dependencies). Only the isolated fixture registers these controls. The [runtime](../../prototypes/native-services/src-tauri/src/capture/count/runtime.rs) checks the capture owner's actual claim, reads and disposal. A consumer report cannot substitute for an editor acknowledgement.

The [native integration tests](../../prototypes/native-services/src-tauri/src/capture/transport/integration.rs) drive the role state directly. They do not start WebViews.

- Consumer enrollment waits for chapter 42, capture enrollment and display binding. A file-only activation cannot request a snapshot or bind the counter. Both denials and a successful End precede the one expected consumer reload. The second activation has a synthetic content grant.
- Rust read 100 distinct chapter bodies per mode and counted 200 words in each. The editor requested one chapter. Ordinary files and Git files matched their pre-analysis bytes. The test counts the simple seed text itself. It does not execute TypeScript.
- Completion failed before disposal and stayed pending until the matching editor receipt. Unexpected navigation revoked access. Close stopped new requests without waiting for a final report. The test drained workers and removed its temporary project.

The initial [packaged macOS run](change-log.md#95--plugin-organization-and-native-services) verified the role restrictions, file-only refusals, consumer reload and delivery across WebViews. The TypeScript counter read all 100 chapters per mode. The editor acknowledged 200 live words and 200 recorded words with one chapter loaded. Rust reported 200 Git body reads and successful project removal. The temporary parent directory was empty after exit. This checks the initial counts only, not edits during analysis or recording latency.

## Stage 4C.6 evidence

The [one-edit packaged run](change-log.md#95--plugin-organization-and-native-services) passed on macOS. It verified 200 live and recorded words on Open, 201 live words before recording and 201 in both modes after confirmation. Undo restored 200 and Redo restored 201. Rust confirmed 206 consumer reads, 205 Git body reads, one editor load and one new revision. The ordinary chapter file still matched its initial bytes. The process exited successfully and removed the temporary project. This result does not cover the second edit below.

## Stage 4C.7 evidence

The [editor script](../../prototypes/native-services/frontend/word-count/workspace.ts) opens chapter 42 and inserts two words in separate edits. The fixture controls when each recording starts. It holds the first successful recording reply **after Rust has finished the write**. The writer can accept another edit before the editor applies that reply. This tests delayed confirmation, not the speed of Git or typing during a blocked disk operation.

The editor hides the recorded total during recording. The second edit also invalidates the live total. The script waits for the live capture request to enter the editor queue, then releases the first reply. It does not wait for the snapshot or its result. The queued capture can now pin the first revision and use the second draft for chapter 42. The recorded count reads the first revision without the draft. These barriers belong to the script, not normal editing.

| Checkpoint                | Live   | Recorded | New consumer body reads | New Git body reads |
| ------------------------- | ------ | -------- | ----------------------- | ------------------ |
| Open                      | 200    | 200      | 100 per mode            | 200                |
| Add the first word        | 201    | 200      | 1 live                  | 0                  |
| Start the first recording | 201    | Hidden   | None                    | 0                  |
| Add the second word       | Hidden | Hidden   | Capture queued          | 0                  |
| Apply the first reply     | 202    | 201      | 1 per mode              | 1                  |
| Apply the second reply    | 202    | 202      | 1 recorded              | 1                  |
| Undo the second edit      | 201    | 201      | 1 per mode              | 2                  |
| Redo the second edit      | 202    | 202      | 1 per mode              | 2                  |

Both pending drafts come from the editor. The ten passes therefore need 208 consumer reads but only 206 Git body reads. Every read after the initial counts is for chapter 42. These numbers exclude the writer load and verification work.

- The [native integration test](../../prototypes/native-services/src-tauri/src/capture/transport/integration.rs) uses temporary Git storage. It checks that the old position cannot serve the queued capture. Rust checks each total against a full recount of the expected generated text. It verifies both parent revisions, Undo and Redo targets and unchanged persisted bytes around analysis. The ordinary chapter file stays at the seed.
- The [coordination tests](../../prototypes/native-services/frontend/word-count/coordination.test.ts) use simulated storage with the TypeScript counter. A separate delayed result for the first edit is rejected after the second edit. Replaying it cannot replace the current total.
- The [Chromium and WebKit checks](../../prototypes/native-services/workspace.test.mjs) supply totals and writer replies. They compare the two recording requests, including chapter bodies and caret data, with analysis on and off. The script checks the DOM selection between each pin and its acknowledgement. The writer loads one chapter. Undo and Redo each replace its view. Analysis does not mount a chapter.

The earlier ten-pass packaged case passed on macOS. All three WebViews reported success. Rust verified the totals and read budgets above, one editor load, two revisions and unchanged ordinary chapter bytes. The process exited successfully and removed the temporary project. See the [run record](change-log.md#95--plugin-organization-and-native-services). The comparison with analysis disabled and the deliberately stale result are controlled tests only. This script does not measure typing or recording latency.

## Stage 4C.8 evidence

The [isolated word-count scenario](../../prototypes/native-services/README.md#incremental-project-word-count) continues after Redo of the second edit. The script uses the real Project Outline controls in the isolated workspace. **Rename Chapter** changes `Chapter 42` to `Revised chapter`. **Move Down** puts it after `Chapter 43`. **Add Chapter** inserts a blank `Chapter 101` immediately after the moved chapter. Undo and Redo target only the addition. Standalone removal and merge have controlled test coverage only. They are not Project Outline actions in this scenario.

After each action, the counter checks the live manuscript first and the recorded revision second. Each pass must report 202 words. A matching total alone cannot prove that the outline changed correctly.

The workspace submits each outline change immediately. The display hides the invalidated count at once. If the latest change is already submitted when the display would send a live refresh, it combines that refresh with the recorded refresh on confirmation. This prevents analysis from starting ahead of the write. Newer unsubmitted typing still triggers a live refresh during an earlier recording. The writer never waits for the counter.

The [browser tests](../../prototypes/native-services/workspace.test.mjs) use controlled replies in Chromium and WebKit. They check all five recording requests and both pairs of history moves. Git history needs an opening chapter marker to capture the caret even with neighbor loading off. Add selects the blank chapter. Undo returns to chapter 42. Redo restores the new chapter without replacing the view of chapter 42. The [counter tests](../../prototypes/native-services/frontend/word-count/coordination.test.ts) separately verify the outlines, totals and body reads with a simulated host.

| Action         | Chapters | Body reads per mode | Cumulative Git body reads |
| -------------- | -------- | ------------------- | ------------------------- |
| Rename Chapter | 100      | 0                   | 206                       |
| Move Down      | 100      | 0                   | 206                       |
| Add Chapter    | 101      | 1                   | 208                       |
| Undo Add       | 100      | 0                   | 208                       |
| Redo Add       | 101      | 1                   | 210                       |

Rename and Move Down preserve body versions. Add and Redo Add each require one read of the blank chapter per mode. Undo drops that chapter from each cache. Across all 20 passes, the [native runtime](../../prototypes/native-services/src-tauri/src/capture/count/runtime.rs) requires 212 consumer reads and 210 Git body reads. The two pending drafts account for the difference. The writer loads chapter 42 once. The two edits and three outline actions produce five records. Undo and Redo navigate existing revisions.

The [history checks](../../prototypes/native-services/src-tauri/src/capture/count/writer/history.rs) verify revision parents, exact chapter order and titles, the new chapter ID, the blank body and the caret transition. Undo returns to the Move Down revision. Redo restores the same chapter ID. These checks describe expected results. They do not grant new writer or consumer authority.

The [native integration test](../../prototypes/native-services/src-tauri/src/capture/transport/integration.rs) supplies writer requests directly against temporary Git storage. It checks the pinned positions, read budgets and unchanged project bytes around analysis. The ordinary chapter file still matches the seed. This test does not drive the UI or run the TypeScript counter.

**The packaged macOS run passed all 20 checks.** At `cb339ce1`, the editor, consumer and probe each reported success. Rust verified 212 consumer reads, 210 Git body reads, one editor load, five records and unchanged ordinary chapter bytes. The supervisor observed one temporary manuscript and confirmed that its parent was empty after exit. See the [PR evidence](change-log.md#95--plugin-organization-and-native-services) for the environment and timing. This run did not test standalone removal or merge.

## Stage 4C.9 evidence

These are controlled tests. They do not add failure controls to the packaged fixture or grant new permissions.

- **Chapter reads and edits.** The [coordination tests](../../prototypes/native-services/frontend/word-count/coordination.test.ts) run the TypeScript counter with simulated host replies. A failure on chapter 100 in either mode cancels the request, disposes the snapshot and abandons the pass. The consumer stops without sending a partial total. In a separate case, typing changes chapter 42 while the last read is pending. The editor rejects the old 200-word result. The next pass rereads only chapter 42 and displays 201.
- **Close and reopen.** The same tests close during a read and simulate the host retiring the consumer. The editor clears its display. A fresh opening rejects a delivery from the previous opening even while waiting for a result in the same mode. It reads all 100 chapters in each mode despite identical starting text.
- **Uncertain recording.** The [Chromium and WebKit tests](../../prototypes/native-services/workspace.test.mjs) run the paged workspace against a controlled writer. They reject a recording or delay its reply past the 30-second deadline. The draft stays visible. Both totals clear. The workspace refuses new captures and a delayed result. A late successful reply does not restart analysis or retry the write. The test explicitly chooses Close Anyway.
- **Git recovery.** The [native tests](../../prototypes/native-services/src-tauri/src/capture/count/writer/project/tests.rs) let a real recording finish in a temporary project and apply the deadline before confirming the outcome. New pins fail. A previously pinned snapshot still describes its original revision until Close. After reopening, neither old snapshot ID can trigger a Git body read. Both modes read the unpublished edit from Git. Analysis leaves the persisted bytes unchanged.
- **Revocation.** A native worker holds a Git read result before delivery. The tests distinguish cancellation from revocation of an uncancelled read. Revocation prevents new analysis and suppresses late results. The writer can still record and close before the held worker drains. The frontend tests simulate observed revocation by stopping the consumer and display. They do not measure propagation between WebViews.

## Stage 4C.10 evidence

**Revision navigation.** The [Git tests](../../prototypes/native-services/src-tauri/src/capture/count/writer/project/tests.rs) record two different edits to chapter 42 from the same starting revision. The first child, A, has 201 words. The second, B, has 202. The published revision still has 200. Starting at B, the tests visit A, B, the starting revision and A again. Both modes return 201, 202, 200 and 201 words in that order.

Each visit assigns a new position, even on a return to A. An older position cannot start a capture. A snapshot pinned before the visit still reads its original text. The new snapshot needs no Git body reads during setup. The native test reads the old and changed bodies separately, then reads all 100 chapters for an independent recount. It compares persisted bytes before and after analysis. The [TypeScript counter test](../../prototypes/native-services/frontend/word-count/coordination.test.ts) uses simulated revisions. It rereads only chapter 42 per mode on each switch. A subsequent pending edit raises the live count to 202 while the recorded count stays at 201.

**File-update failure.** A test changes the ordinary chapter file in a temporary project after recording A. The real storage update refuses to overwrite the external change. Both the active revision and the published revision stay in place. A live recount gives 201 words. With a newer pending body, the live recount gives 202 words from 99 Git bodies and the draft. The recorded recount still gives 201 from 100 Git bodies. The external change and all other persisted bytes remain untouched.

**Browser coverage and limits.** The [application browser tests](../../e2e/local-project-git-undo.test.ts) use the Revision History controls with simulated storage. They check the selected revision and capture generation in both modes across sibling visits. They also simulate a refused file update and a lost reply after publication. Neither outcome blocks capture or causes another write. The browser checks the pending draft and recorded position, not the full word count. The native tests exercise sibling visits at the storage and result-application boundary. The packaged writer still accepts Visit only to the seed. Neither the packaged writer nor the consumer gains a file-update operation.

## Stage 4C.11 evidence

The [non-launch measurements](../../prototypes/native-services/README.md#measure-word-count-without-launching-the-desktop-app) separate browser costs from native Git work. These times cannot be added to predict desktop latency. Both measurements ran locally on an Apple M2 Max with 64 GiB RAM and macOS 27.0.1. The timing comparisons are not pass/fail thresholds.

### Browser workload and payloads

The [Chromium benchmark](../browser-performance/context.md#controlled-word-count-benchmark) measures typing, recording dispatch, heap changes and six passes per enabled trial. It uses the real counter and simulated storage. For the 198,002-word case, the initial live pass needed 100 reads. Refreshing after a pending edit needed one. Both passes still transferred a 14,888-byte outline reply.

| Live pass                             | Content requests | Request bytes | Reply bytes | Editor upload frames | Upload bytes |
| ------------------------------------- | ---------------- | ------------- | ----------- | -------------------- | ------------ |
| Cold, 50 chapters and 100 words       | 53               | 9,685         | 12,470      | 1                    | 44           |
| Cold, 100 chapters and 200 words      | 103              | 18,987        | 24,722      | 1                    | 44           |
| Cold, 100 chapters and 198,002 words  | 103              | 18,987        | 1,013,732   | 1                    | 44           |
| Pending edit, either 100-chapter case | 4                | 586           | 15,040      | 2                    | 217          |

Requests include setup, claim, reads and disposal. The runner counts UTF-8 request bytes, binary replies and serialized acknowledgements. Editor upload bytes include the frame headers. The largest pending upload frame was 139 bytes. The report excludes writer traffic, refresh and delivery controls, outer IPC wrappers and transport copies. Individual payload sizes are not simultaneous memory use.

### Native recording and cancellation

The [ignored Rust test](../../prototypes/native-services/src-tauri/src/capture/count/writer/project/tests/measurements.rs) creates a fresh 100-chapter project per trial. It records one edit to chapter 42. The timer starts before decoding the request and ends after applying the writer reply. It includes worker creation, Git storage and settlement. It excludes setup, pinning, scan completion and cleanup. In the enabled case, a reader finishes one chapter before timing and reads chapter 42 from the original pin after settlement. The writer does not wait for the scan inside the timed interval. The test checks the revision parent, active revision, unchanged ordinary files, published reference and index, exact read counts and cleanup.

| Pair | First variant | Recording off / on (ms) | Reads completed during recording with analysis |
| ---- | ------------- | ----------------------- | ---------------------------------------------- |
| 1    | Off           | 52.397 / 113.798        | 4                                              |
| 2    | On            | 55.118 / 118.135        | 4                                              |
| 3    | Off           | 55.173 / 106.652        | 4                                              |
| 4    | On            | 53.213 / 122.585        | 4                                              |

Median recording time was 54.17 ms with analysis off and 115.97 ms with analysis on. All four paired recordings took longer during the scan. This debug-profile comparison does not isolate the cause. It uses a reader thread, not the TypeScript counter or a packaged WebView. A separate sample took 63 microseconds from cancellation to idle. It includes disposal, release and join of a worker holding an already completed read, and rejection of its result. It does not time interrupting filesystem I/O.

## Stage 4C.12 evidence

The [controlled storage comparison](../../prototypes/native-services/src-tauri/src/record_contention.rs) investigates why recording slowed during the [concurrent scan](#native-recording-and-cancellation). The original scan benchmark reproduced the result on a second run. Median time was 54.32 ms without analysis and 112.89 ms with analysis. Four reads finished during each recording.

The [new diagnostic](../../prototypes/native-services/README.md#investigate-recording-contention) measures only the synchronous storage call. It excludes request decoding, thread creation and reply handling. Each trial opens a fresh 100-chapter project and pins the starting revision. The reader checks the first chapter before the writer starts. It checks chapter 42 from the same pin after recording changes that chapter. The writer does not wait for the reader during the timed call. Every trial checks the revision parent, active content, unchanged publication, index and ordinary files, and project cleanup.

The reader works until the writer finishes. It checks for the stop signal between operations. A final operation may finish after the recording timer stops. The experiment varies reader pressure, not a fixed number of completed reads. It runs four rounds in different orders. The following times are medians in milliseconds on the same Apple M2 Max in the debug profile. The third column isolates the writer phase that stores blobs and builds the commit. It is part of the total.

| Reader workload                                     | Record | Store blobs and commit | Reader operations per trial |
| --------------------------------------------------- | -----: | ---------------------: | --------------------------: |
| Parked with the original pin                        |  51.56 |                  29.62 |                           0 |
| Validate chapter JSON in memory                     |  50.11 |                  27.65 |                 7,489–8,437 |
| Read compressed source files only                   |  49.94 |                  27.91 |                   879–1,022 |
| Create and remove private repositories only         | 116.60 |                  66.18 |                           7 |
| Current pinned reader                               | 104.39 |                  59.23 |                         4–5 |
| Fresh repository, disposable copy without flush     |  94.62 |                  56.08 |                         5–6 |
| Reuse one repository, flush each copy               | 115.08 |                  67.22 |                       14–15 |
| Reuse one repository, disposable copy without flush |  59.49 |                  34.09 |                       34–37 |
| One current read, then pause until settlement       |  66.28 |                  35.33 |                           1 |

**What the comparison isolates.** The [pinned reader](../../src-tauri/src/local_project/storage/pinned.rs) creates a private Git repository for each chapter. This keeps libgit2 away from project configuration and paths. [Setup](../../src-tauri/src/local_project/storage/git.rs) writes and flushes `config` and `HEAD`. The reader also flushes a temporary copy of each compressed Git object. The disposable-copy variants use the [existing prior-snapshot reader](../browser-performance/context.md#compare-save-with-and-without-flushing-private-git-copies). They still verify the object and validate the chapter. All variants keep the normal writer flushes.

For the current reader, the median per-trial average was 5.83 ms for the temporary object flush, 0.14 ms for opening the repository and object database, 0.040 ms for reading the header and 0.045 ms for reading the object. These are reader timings, not extra milliseconds to add to writer time. Object reading includes libgit2 work and does not isolate decompression alone.

**Interpretation.** Repeated private repository setup reproduced the slowdown without reading any chapter. Repeated object flushes also slowed recording with setup outside the timed interval. Neither JSON validation nor reading compressed source files alone reproduced it. These results implicate competing filesystem work rather than the mere presence of another thread. They do not separate directory operations from the two setup flushes, trace OS scheduling or establish desktop latency. The one-read case models pausing at a chapter boundary, not interrupting a running read. No production optimization is enabled.

## Stage 4C.13 evidence

The [native test prototype](../../prototypes/native-services/src-tauri/src/capture/count/writer/project/tests/priority.rs) gives recording priority at chapter boundaries. The test marks a write pending before decoding its request. A previously admitted read can finish. The scan reserves no new request until the last pending write settles. The writer never waits for the scan. The test driver retries on settlement and checks the claim again on lifecycle events. The [fixture integration](#stage-4c14-evidence) has its own admission and cleanup path.

The [private read pass](../../src-tauri/src/local_project/storage/pinned.rs) creates a scratch Git repository on the first Git read. It uses the existing disposable-copy reader. Only the temporary object copy skips its flush. Each read still needs the opening, the pinned object ID and the guarded source directory. It checks the object type, size, hash and chapter format. It removes the temporary object after the read. The pass does not cache chapter bodies. Pending editor bodies still take precedence. No writer flush or isolation check changed.

The [five-way comparison](../../prototypes/native-services/README.md#compare-writer-priority-and-private-read-passes) passed all 25 trials. Each round rotates the order. Each trial creates a new 100-chapter project. The writer timer covers request decoding through settlement as in [4C.11](#native-recording-and-cancellation). The scan timer starts just before the first chapter request and ends after disposal. It includes scratch creation, pauses and cleanup. The first read finishes before recording. The second is admitted before recording and released at the start of the comparison. Chapter 42 comes last. Unlike the original comparison, the test does not hold that chapter until settlement. All scans verified the original text of every chapter. The active revision contained the edit. The published reference, index and ordinary files stayed unchanged.

| Variant                             | Median recording (ms) | Median scan (ms) | Reads completed during recording |
| ----------------------------------- | --------------------: | ---------------: | -------------------------------: |
| Analysis off                        |                55.018 |                — |                                0 |
| Fresh repository per chapter        |               113.559 |        2,298.995 |                              4–5 |
| Writer priority only                |                72.621 |        2,325.129 |                                1 |
| Private reuse and disposable copies |                62.646 |          116.163 |                            29–38 |
| Both changes                        |                54.008 |          126.134 |                                1 |

These are five samples per variant on the Apple M2 Max in the debug profile. Recording ranged from 50.091 to 56.774 ms without analysis and from 53.310 to 58.404 ms with both changes. The overlap does not show that analysis makes recording faster. Reuse and disposable copies gave the shortest median scan. Adding priority let only the admitted read finish during recording. The original paired test also passed again. Its medians were 53.455 ms off and 114.133 ms on.

[Lifecycle tests](../../prototypes/native-services/src-tauri/src/capture/count/writer/project/tests/priority.rs) verified progress between four recordings, recovery after rejected admission and resumption after queued writes. They checked cancellation with an outstanding result and disposal, expiry, revocation and Close while paused. The [storage test](../../src-tauri/src/local_project/storage/capture.rs) removed a source object after reading it. The next read failed. Restoring the object allowed a new read. Closing the opening stopped access even with the pass retained. The tests checked removal of the temporary object and private directory.

**Limits.** A constant stream of pending writes could defer analysis until the claim expires. The tests do not establish fairness under sustained load. They use one serial reader and small generated chapters. They measure native reads and reply checks, not TypeScript counting, WebView traffic, memory on an 8 GB machine or desktop latency.

## Stage 4C.14 evidence

The `--word-count` fixture now applies writer priority across separate chapter requests. The [native host](../../prototypes/native-services/src-tauri/src/capture/transport/priority.rs) checks the active writer under the same lock as chapter admission. An admitted read can finish. During a recording or history move, the single count lane can hold one waiting request. It holds no chapter reservation, snapshot reference or worker for that wait. A second read is refused. The writer does not wait for analysis.

Settlement checks the pass, activation, snapshot and deadline before reserving the chapter. The host checks again before dispatching blocking work and before delivery. Waiting counts toward the original 30-second read deadline and the snapshot's 60-second lifetime. A cancellation, lost grant, disposal, expiry or Close can end the wait without a writer reply. Expiration discards the pass rather than forcing the writer to yield. An incomplete count cannot publish. The [scripted consumer](../../prototypes/native-services/frontend/word-count/consumer.ts) stops on a failed read. It does not automatically retry an expired refresh.

The [claimed snapshot](../../prototypes/native-services/src-tauri/src/capture/data/mod.rs) owns one private reader. Its first Git read creates a repository. Pending editor bodies and zero-read passes need none. The reader uses [disposable copies](../../src-tauri/src/local_project/storage/pinned.rs) and never shares storage with a writer or another snapshot. Source guards, object checks, document validation and project write durability are unchanged. Cleanup runs outside the host lock. The fixture waits for cleanup workers before removing the generated project. The desktop app and the separate `--capture` fixture do not use this scheduling path.

The [20-pass native test](../../prototypes/native-services/src-tauri/src/capture/transport/integration.rs) verified reuse across requests, lazy creation and the same 212 consumer reads and 210 Git reads. The [priority tests](../../prototypes/native-services/src-tauri/src/capture/transport/integration/priority.rs) held back a writer reply. They checked cancellation before and after wake-up, rejection of a wrong credential, expiry, disposal, revocation, Close and directory removal. A read that resumed after 29 seconds could not deliver at 30 seconds. A cancelled or incomplete pass could not submit a total.

### Integrated native comparison

The [opt-in comparison](../../prototypes/native-services/README.md#measure-the-integrated-native-reader) ran five alternating pairs in the debug profile on the Apple M2 Max. Every trial used a fresh 100-chapter Git project and a claimed live snapshot. The idle case did not read any chapters. The active case finished one read and admitted a second before recording. Each subsequent request went through native admission and a blocking worker. Each scan paused once. Chapter 42 still returned the original text. Reopening showed the recorded edit. The published reference, index and ordinary files stayed unchanged.

| Pair       | Recording with idle snapshot (ms) | Recording during scan (ms) | Full scan (ms) |
| ---------- | --------------------------------: | -------------------------: | -------------: |
| 1          |                            52.376 |                     59.283 |        132.825 |
| 2          |                            58.423 |                     60.667 |        127.132 |
| 3          |                            55.660 |                     53.188 |        115.010 |
| 4          |                            53.596 |                     53.472 |        122.011 |
| 5          |                            52.514 |                     51.029 |        117.103 |
| **Median** |                        **53.596** |                 **53.472** |    **122.011** |

Recording covers native request decoding through writer settlement. Scan time includes reading, reply checks, waiting and disposal. It excludes asynchronous directory removal. The test checked removal separately. These samples show similar medians, not a speedup from analysis or an upper bound on interference. They do not measure WebView traffic, TypeScript counting, sustained typing, large chapter bodies or memory pressure. The [packaged regression](#stage-4c15a-evidence) checks correctness separately.

## Stage 4C.15A evidence

The integrated reader passed the [twenty-pass scenario](#stage-4c8-evidence) at `d7572e60`. The [unsigned debug bundle](../../prototypes/native-services/README.md#run-the-macos-bundle) ran once with `--word-count` on macOS 27.0.1 (arm64, Apple M2 Max, 64 GiB RAM). The editor, consumer and probe all reported success. The process exited with code 0 after 5.36 seconds. This includes startup and cleanup.

The initial live and recorded totals were 200. The first pending edit raised the live total to 201. During the second edit the live total reached 202 while the first recorded revision had 201. Both reached 202 after the second recording. Undo returned both to 201 and Redo restored 202. Rename, reorder, Add, Undo Add and Redo Add kept both totals at 202.

Rust verified 212 consumer reads, 210 Git body reads, one editor load, five records and unchanged ordinary chapter bytes. It confirmed removal of the temporary project. The supervisor independently observed one generated manuscript and an empty temporary parent after exit.

This run did not establish that a chapter request paused during a recording. The separate [Stage 4C.15B comparison](word-count-packaged-measurement.md) requires native evidence that a read paused during recording. M1–M5 are approved and implemented in the isolated fixture only. The [first packaged campaign](word-count-packaged-measurement.md#first-packaged-campaign) stopped when the first active process failed. No pair completed in that campaign. The [second campaign](word-count-packaged-measurement.md#stage-4c15f-packaged-comparison) verified overlap in all five pairs. Further launches require approval.

## Manuscript measurement profile

The approved M6–M9 contracts extend the [measurement fixture](word-count-packaged-measurement.md#stage-4c17-manuscript-comparison), not the ordinary twenty-pass script. The [supervisor](../../prototypes/native-services/measure-packaged-word-count.mjs) selects the small campaign by default. Its sole optional argument, `--manuscript`, selects the 200,000-word campaign. [Rust](../../prototypes/native-services/src-tauri/src/capture/measurement.rs) accepts one fixed flag per manuscript trial: `--measure-manuscript-idle`, `--measure-manuscript-active` or `--measure-manuscript-cancel`. Only these trials return `measurement: {v:2,trial,workload:"manuscript"}` in the session. The consumer checks the trial and workload across reload. Neither field grants access. The small trials and separate diagnostic retain their version 1 formats.

Before timing, [Rust](../../prototypes/native-services/src-tauri/src/capture/data/manuscript.rs) computes reference digests and independent totals for the initial manuscript and both edits. The [benchmark](../../prototypes/native-services/src-tauri/src/capture/count/benchmark.rs) checks each delivered body against the expected chapter and revision. The [consumer](../../prototypes/native-services/frontend/word-count/trial-consumer.ts) checks the outline, versions and paragraph structure without generating a second manuscript. Its real counter must return 200,000, 200,001 and 200,002 words in each mode. The active trial keeps the [six-pass read budgets and overlap checks](word-count-packaged-measurement.md#m3-prove-what-happened). Cancellation remains separate.

The editor sends [additional frame intervals](../browser-performance/context.md#manuscript-word-count-comparison) inside the existing version 1 terminal report. Only manuscript gestures may include them, and both are required. Native timing and failure output use `WIDE_MEASURE_V2` and `WIDE_MEASURE_FAILURE_V2` respectively. Both require `v:2` and `workload:"manuscript"`. The supervisor rejects mismatched timing reports. Failure evidence cannot replace a valid timing report. The [packaged comparison](word-count-packaged-measurement.md#packaged-manuscript-results) verified the six passes in all five active trials. Further packaging and launches require approval.

## P1. Separate callers and dependencies

Use three new fixed labels. Each loads only its matching local `<label>.html` entry. Give each its own [Tauri capability](../../prototypes/native-services/src-tauri/tauri.conf.json). Register the command set only in this mode. Keep the default and `--capture` handlers and permissions unchanged.

| Document         | Additional allowed commands beyond `fixture_session` and `fixture_report`  |
| ---------------- | -------------------------------------------------------------------------- |
| `count-editor`   | `fixture_writer`, `fixture_display`, `editor_capture`                      |
| `count-consumer` | `fixture_counter`, `plugin_activation`, `plugin_request`, `plugin_control` |
| `count-probe`    | None                                                                       |

Reuse the [Stage 3 caller checks](../../prototypes/native-services/src-tauri/src/capture/transport.rs). Verify the actual caller, exact origin and entry, document generation across URL lookup, session and current opening. Deny new windows, foreign navigation and wildcard event access. Scope all channels to the invoking document. Neither the consumer nor the probe gets a writer position. The editor never gets the plugin credential. These checks do not identify scripts within one document. Run only fixture-owned code.

**Bootstrap:** `fixture_session()` returns `{session}` to editor and probe. The editor opens the project, enrolls capture and binds display before Rust offers the consumer `{session,round,offer}`. Keep the [two activation rounds](../../prototypes/native-services/frontend/capture/consumer.ts): deny file-only capture and counter binding before editor contact, end the activation, then permit one expected reload and issue the separate synthetic content grant. Require confirmation before binding. `fixture_report({session,passed})` remains a test verdict, not authority to change project state. Do not count a report alone as success.

**Reuse rather than copy:**

- Mount [LocalProjectWorkspace](../../src/lib/editor/local-project/LocalProjectWorkspace.svelte) with its required outline and insert slots, paged chapter and Git Undo enabled. Inject a private optional workspace adapter for the project operations below, initial selection and accepted-edit observation. Preserve the existing desktop defaults. Extract the immutable pending-state logic from [the browser helper](../../src/lib/editor/local-project/content-capture.ts) without its browser globals or bulk serialization. Keep the existing browser tests on the same logic.
- Use the repository's Svelte Vite plugin and workspace aliases in the fixture build. Do not boot SvelteKit, the bundled plugin host, native file menus, dialog pickers or the application exit listener. Return a disabled interval locally at startup. Exclude file update controls, revision preview, settings and other unsupported actions. Fail unexpected adapter calls. Do not intercept global `invoke` or grant general event permissions. Keep the existing CSP; stop for review if it must change.
- Reuse [desktop storage](../../src-tauri/src/local_project/storage.rs), not the [desktop command session](../../src-tauri/src/local_project/mod.rs). Follow the [fixture's shared source pattern](../../prototypes/native-services/src-tauri/src/main.rs) under a private `local_project` module. Extract a narrow internal pin and read helper at the storage boundary. Keep project fields private. Do not include the test-only storage owner as runtime code. Match the [main crate's vendored `git2` configuration](../../src-tauri/Cargo.toml) and make the fixture's existing `tempfile` test dependency available to the runner. Update only the fixture lockfile as needed. No new runtime or permission in WIDE.

Rust creates a fresh private temporary directory. Seed and publish one generated project there before measurements. Use 100 two-word bodies except in the [manuscript profile](#manuscript-measurement-profile), which uses 100 chapters of 2,000 words each. Keep the seed revision and chapter 42 ID in Rust. Open with `Project::open_history`. No caller supplies a path. Use a fresh opening identity and version scope even on reopening the same directory.

## P2. Give the editor a small writer protocol

The three new commands take one `raw` JSON string with exactly `{v:1,op,session,...}`. Only `bind` takes an additional Tauri `channel`. No other outer arguments are allowed. Use strict typed object decoding, duplicate-key rejection and the [existing error codes](content-transport-review.md#t5-stop-safely-and-test-the-limits). Successful replies are `{v:1,result}`. Use `null` unless specified. Reject unknown fields, arrays in place of objects, explicit null for omitted fields and malformed UTF-8. Control messages, replies and notices are at most 4 KiB each unless specified below. Count the whole encoded envelope. Never place chapter data on channels or in diagnostics.

Use distinct random 128-bit lowercase hex tokens for sessions, positions, passes and deliveries. Tokens are equality checks, not authority. Keep existing document, chapter, commit and credential formats. `freshness` is `live` or `recorded`. `sequence` is the [accepted edit sequence](content-transport-review.md#t2-pin-before-moving-text). Use canonical decimal strings for counters. Do not wrap counters.

`fixture_writer` calls also carry `operationId`, a strictly increasing positive decimal `u64` per editor session. Consume it once at admission, including failed work. Allow only one admitted writer operation. The [workspace project order](content-capture-review.md#b3-bind-one-capture-to-one-active-revision) serializes callers. Do not queue a writer behind a plugin read. Run Git and filesystem work off the UI thread. Do not hold the capture state lock while doing it.

| `op`      | Other fields                                                    | Result                                                                                                  |
| --------- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `open`    | None. Only once per editor document.                            | `{positionId,outline,initialChapterId}`. Use the active history summary and select chapter 42 directly. |
| `chapter` | `positionId,chapterId`                                          | `{document}` for a current member. This is a writer load, never a snapshot read.                        |
| `record`  | `positionId,baseCommit,chapters,edits,retiredChapterIds,caret?` | `{positionId,revision}` from `record_history_with_caret`, including a no-op result.                     |
| `move`    | `positionId,baseCommit,direction,loaded`                        | `{positionId,visit}` from `move_history`. A null visit means no transition and keeps the position.      |
| `close`   | None. Permit cleanup even when the position is uncertain.       | `null` after releasing writer ownership. Do not wait for a consumer acknowledgement.                    |

Use [workspace payloads](../../src/lib/editor/local-project/project.ts): `chapters` is the complete ordered list of `{id,title}`. Each edit is `{id,document}` with authored JSON as a string. Use the desktop [caret](../../src-tauri/src/local_project/storage/history_caret.rs) and [history](../../src-tauri/src/local_project/storage/history.rs) validators. `direction` is `{kind:'undo'}`, `{kind:'redo'}` or `{kind:'visit',commit}`. For this script, allow Visit only to the issued seed revision. Do not expose a history browser. `loaded` contains unique draft IDs, not the whole outline. Preserve changed IDs, loaded replacement bodies and caret restoration. The editor may need a `chapter` read at the returned position while applying a move.

**Approved fixture bounds:** 64 KiB for `record` input and for `open`, `chapter` and `move` replies. Other messages use the control cap. Limit this small script to 101 chapters and at most four edits, retirements or loaded IDs per list. Validate membership and exact retirements before recording. Do not truncate. A single bounded writer request preserves the desktop recording path. It is simpler than staging a second upload protocol and cannot be used by the consumer. This does not restrict desktop projects or change [binary capture limits](content-transport-review.md#t3-bound-the-editor-upload). If the script cannot fit, stop for review.

**Confirm without a second write acknowledgement:** Rust rotates `positionId` after a successful record, even with the same commit, or a non-null move. The editor holds the new token privately until it applies the outcome inside `inProjectOrder`. Only then may a queued pin echo it. Rust checks the token against its current opening and active position. It never trusts a commit chosen by a reader. A delayed old pin fails. If applying or returning a transition fails, use the workspace's history fault path. Neither side infers rollback or resubmits. A lost reply leaves the editor without the next token. This avoids making every write wait on an extra analysis handshake.

## P3. Bound refresh traffic and bind one pass

Keep [Stage 3 snapshot messages](content-transport-review.md#t4-return-one-consistent-snapshot), binary replies, `editor_capture` frames and claim/dispose unchanged. Extend neither the public plugin API nor the general subscription protocol. Use two fixture-only control routes. The editor sends no manuscript data through them.

| Route and `op`              | Extra fields                     | Effect                                                                                        |
| --------------------------- | -------------------------------- | --------------------------------------------------------------------------------------------- |
| `fixture_display.bind`      | Tauri channel only               | Bind one result channel before activation.                                                    |
| `fixture_display.dirty`     | `modes`                          | Merge an editor invalidation into the pending refresh set.                                    |
| `fixture_display.received`  | `deliveryId,passId,outcome`      | Retire the matching result. `outcome` is `shown` or `stale`.                                  |
| `fixture_counter.bind`      | `credential` and Tauri channel   | Verify confirmed content authority. Bind one hint channel and schedule both initial modes.    |
| `fixture_counter.scheduled` | `credential,deliveryId`          | Acknowledge that the hinted modes are queued, not that counting finished.                     |
| `fixture_counter.begin`     | `credential,requestId,freshness` | Reserve the next snapshot setup ID. Return `{passId}`.                                        |
| `fixture_counter.complete`  | `credential,passId,total`        | Consume the one matching completion record after successful disposal.                         |
| `fixture_counter.abandon`   | `credential,passId`              | Idempotently drop this pass without publishing. Normal cancellation and disposal still apply. |

The dot separates command and `op`. `modes` is a nonempty subset of `["live","recorded"]` in that order, without duplicates. Every counter call rechecks the credential, session, activation, opening and grant. `total` is a nonnegative JSON safe integer no greater than the claimed chapter count times the 8 MiB response limit. It has no privileged effect.

1. **Invalidate locally first.** Mark live stale synchronously after a complete accepted edit. Do not wait for a recording timer. Mark recorded stale on confirmed recording. On entry to a recording, temporarily hide the recorded total until the outcome is known. A non-null move invalidates both. Suppress display while applying a move or while the relevant history outcome is uncertain. No provisional composition, layout, caret or ordinary file-update signal. A no-op recording rotates the token but must not invalidate an unchanged live body.
2. **Coalesce twice.** The editor allows one `dirty` invoke in flight and unions further modes locally. Flush the union after acknowledgement, never from inside a writer wait. Before consumer binding, initial refresh covers all edits. Rust sends `{v:1,deliveryId,modes}` on the bound consumer channel. Keep one unacknowledged notice and one pending union. The consumer sets pending bits before `scheduled`. Run one pass at a time, alternating modes when both are pending. Hints have no text, credentials or revision IDs. Neither send success nor a notice proves freshness.
3. **Bind before setup.** Add a private pre-dispatch hook to the [fixture adapter](../../prototypes/native-services/frontend/capture/adapter.ts) after allocating the setup ID. Only this mode uses it. `begin` names that ID under the existing 128-digit rule. Bind `passId` to this caller and mode. Accept exactly one corresponding `snapshotContent`. Reject another setup until completion or cleanup. The denied file-only test still checks authorization first. Keep snapshot IDs inside the adapter. Bind the attempt on admission and the snapshot on claim. Do not infer identity from whichever snapshot happened to finish last.
4. **Pin in writer order.** Store the attempt's frozen live sequence or recorded position in the editor at pin. Use the unchanged targeted capture notice `{v:1,attemptId,freshness}`. The editor keys its single local record by `attemptId`. Only Rust knows which `passId` belongs to it until delivery. Rust retains the same association. Use the [4A encoder](word-count-review.md#stage-4a-evidence) on original authored input. Keep Git body reads lazy. Release the ordered turn after pin, before uploading or counting. A writer or Close can interrupt an outstanding pin. A competing pin fails instead of taking the writer's place. Count a previously pinned chapter against that mapping even after navigation.

## P4. Deliver a result after disposal, without reviving a handle

The [counter](../../prototypes/native-services/frontend/word-count/count.ts) awaits `dispose()` in `finally` before returning. Moving delivery before disposal would keep bodies alive while the editor responds. Instead, retain **one small completion record**, not a second snapshot.

- When the claimed handle is disposed with no reads outstanding, release its body data normally. Keep only the pass binding, chapter count, attempt, mode, frozen sequence or position and original expiry. No new reads are possible. Disposal alone never publishes. Reject completion after a failed or cancelled read, unclaimed setup, failed disposal, abandonment, expiry or lost authority. On any local failure the consumer abandons the pass. Keep earlier cache entries only for a still-valid activation and opening. If disposition is uncertain, do not send a total.
- On `complete`, validate and consume that record once. Send only `{v:1,deliveryId,passId,attemptId,freshness,total}` to the bound editor. The editor looks up the original pin locally. Do not send the plugin credential, snapshot ID, position or text. Resolve `complete` with `null` only after the matching `received`. Keep at most one result outstanding. This wait blocks the next count, never a writer operation.
- Immediately before display, check the document and opening, exact active attempt and mode, unused delivery, local deadline and absence of a history fault or Close. Compare the frozen accepted sequence for live or the exact applied position for recorded. A move increments the live sequence even when returning to identical text. Reject missing or superseded associations. Check and update the displayed state in one synchronous turn. Invalidate it again synchronously on the next relevant change. Do not use a digest or matching commit alone.
- Send `stale` for a superseded result and merge that mode into the normal refresh path. Do not schedule a duplicate if already pending. Reject foreign or duplicate messages without disturbing a newer attempt. Retire local pin metadata on receipt, replacement, timeout, interruption or teardown. No unlimited map of old attempts. A stale result is not a partial count. An incomplete pass never contributes to the displayed total.

**Distributed limit:** Rust rechecks authority before sending. An already delivered copy cannot be recalled. A WebView cannot learn of remote revocation synchronously. Clear local results on observed loss and tear down the affected document on native revocation. Never use a displayed total as proof of authority. Verify the actual display event against the [independent expected state](word-count-review.md#wc5-verify-against-a-separate-full-recount), not just against a consumer report.

## P5. Deadlines, teardown and evidence

All new times below are approved fixture limits, not production settings. Use monotonic clocks on each side. Do not compare wall clocks or absolute timestamps between processes.

| Work                                          | Bound and failure                                                                                                                                                                                                                                                     |
| --------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Writer invoke                                 | 30 seconds locally. On a missing mutation reply, freeze history and require reopen. Never kill a writer worker or retry because its reply timed out. A read failure alone is not an uncertain write.                                                                  |
| Bind, dirty, abandon and hint acknowledgement | 2 seconds each. On uncertainty stop the analysis lane and fail that scenario. Do not resend to a stalled channel. Writer operations remain available.                                                                                                                 |
| Begin through claim                           | One 10-second budget starting at `begin`, including the pre-dispatch hook. Preserve the earlier applicable [Stage 3 deadlines](content-transport-review.md#t5-stop-safely-and-test-the-limits). No reset at setup.                                                    |
| Read and lifetime                             | 30 seconds per read. Native expiry stays 60 seconds from snapshot completion. Editor and consumer also stop at 60 seconds from their respective pin start and setup start, conservatively. Neither disposal nor delivery extends expiry.                              |
| Completion                                    | Require `complete` within 2 seconds of native disposal and `received` within 2 seconds of sending the result, both capped by original expiry. Bound the consumer's `complete` wait to 2 seconds. Expire a lost completion record independently. Never replay a total. |

An acknowledgement timeout does not prove a message was never delivered. Retire the lane, suppress later sends and require a fresh document before reuse. A result can reach the editor before its acknowledgement is lost. Treat this as unknown delivery, not evidence of rollback. Do not make a delayed callback count as timely delivery. A failed analysis must not call `blockHistory`. Loss of a writer outcome must not be reported as a mere analysis timeout.

**Close and reopen:** invalidate local display and interrupt pin waits when Close begins. Preserve [the workspace's pending-recording and discard rules](../persistence/context.md#git-undo-in-the-desktop-workspace). If Close is cancelled before native release, only resume with a fresh capture in a known history state. At native Close stop admission, revoke the activation and detach channels outside locks. Cancel work and retain reservations through worker cleanup. A read uses a weak opening reference, never a writer lease. Release the project after admitted writer work settles. Do not wait for JavaScript to acknowledge cancellation. Stop and discard both mode caches on grant loss or document replacement. Unexpected navigation or window destruction fails the scenario. Reopen only via a harness-controlled fresh set of documents, sessions, grants and positions after drain. Old IDs cannot target the new opening.

**Full campaign test plan:**

1. Use controlled clocks and barriers for wrong callers, mixed wrappers, duplicate IDs, lost writer replies, no-op recordings, delayed pins and a stalled channel. Exercise cancellation while a Git read owns data. Check that the writer still records and closes. Test an edit after native completion but before display, and a move away and back. Never infer success from a channel send.
2. Run the same deterministic script with analysis off and on. Open directly on chapter 42 rather than briefly mounting chapter 1. Keep neighbor loading off. Assert one mounted chapter and no analysis-triggered editor reads during the 100-chapter count. Separate writer-driven structural changes from that measurement: [adding a chapter](../../src/lib/editor/local-project/LocalProjectWorkspace.svelte) can select it. Use actual workspace actions where available. Exercise any unsupported structural cases in the controlled storage and counter tests and label them separately. Do not invent writer commands or claim those cases ran in the UI.
3. Verify every [4A checkpoint](../../prototypes/native-services/frontend/word-count/cases.json) against independent full counts. Compare recording groups, selection, active history, index and ordinary files. Check file-update failure separately without granting the counter a file operation. Record the [WC5 measurements](word-count-review.md#wc5-verify-against-a-separate-full-recount) and any gaps. Do not log text, credentials, paths or raw messages.
4. Require all role checks, expected counts and read budgets, no unexpected publication, drained workers and successful removal of only the owned temporary directory. Missing evidence is not a pass. A future packaged run needs its own approved scenario list, overall watchdog and cleanup verification. No other desktop campaign is included.

**Current evidence:** The [packaged diagnostic](word-count-packaged-measurement.md#stage-4c15d-packaged-diagnostic) passed without reproducing the first campaign failure. The separate active mode is implemented only in the fixture. Its progress messages cannot replace terminal reports. Packaging and launches are not authorized. [Timing trials](word-count-packaged-measurement.md#stage-4c15e-failure-evidence-for-timing-trials) now preserve native failure evidence without frontend progress messages. The [second campaign](word-count-packaged-measurement.md#stage-4c15f-packaged-comparison) passed all 11 launches. The cause of the first active trial failure remains unknown. Keep the existing 20-pass correctness script separate. The remaining [WC5 checks](word-count-review.md#wc5-verify-against-a-separate-full-recount) include packaged latency, full IPC traffic and peak memory on representative hardware. The fixture counts application payloads, not transport framing. Native memory samples do not measure whole-app peak memory. Review any required expansion of writer authority, CSP or dependencies before proceeding. Public APIs, subscriptions, production integration and executable plugins remain outside this decision.
