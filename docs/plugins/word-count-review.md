# Stage 4: count a project through the content bridge

**WC1–WC5 and the [Stage 4B protocol](word-count-ipc-review.md) are approved.** [Rust tests](word-count-ipc-review.md#stage-4c2-evidence) connect the writer and snapshot reader to temporary Git storage. [Browser tests](word-count-ipc-review.md#stage-4c3-evidence) run the Svelte editor with controlled replies. The [coordination tests](word-count-ipc-review.md#stage-4c4-evidence) connect the TypeScript counter and editor display through a simulated host. The [incremental word-count fixture](word-count-ipc-review.md#stage-4c6-evidence) connects these parts over Tauri. The initial counts passed in a packaged macOS run. The edit, recording, Undo and Redo checks have passed only in separate native and frontend tests. Further runs need separate approval.

Can a reader count all 100 chapters while the writer edits only chapter 42? The test should prove that a live total includes accepted typing before Git records it. A recorded total should follow the active revision, even after Undo. Neither count should depend on **Update Project Files**.

The [Rust reference counter](project-content-review.md#project-wide-word-count) already checks the algorithm. The [editor and Git tests](content-capture-review.md#verification-order) exercise each side separately. The [packaged transport](content-transport-review.md) uses generated drafts and an in-memory baseline. None of these tests runs the whole path.

## Stage 4A evidence

The [TypeScript tests](../../prototypes/native-services/frontend/word-count/count.test.ts) supply synthetic snapshots to the [incremental counter](../../prototypes/native-services/frontend/word-count/count.ts). The test creates a counter per opening and activation. It calls the counter with one snapshot at a time. The counter disposes each snapshot and retains only the last complete count map per mode. The [Rust recount](../../src-tauri/src/plugin_native/fixture/content/recount.rs) builds expected states independently. It reads every expected body at each checkpoint. Both suites check the same [six word-boundary examples and twelve expected totals per mode](../../prototypes/native-services/frontend/word-count/cases.json). The frontend also checks body read counts. These are simulated consumer reads, not Git or IPC measurements.

The [Git tests](../../src-tauri/src/local_project/storage/capture.rs) use temporary projects. The [recording encoder](../../src-tauri/src/local_project/storage/format.rs) validates the editor JSON, formats it and appends a newline. The tests predict the Git blob identity from those bytes before recording. They compare it with the stored object and its bytes after recording. They check Undo and Redo. A missing blob still permits version lookup from the pinned mapping, but the body read fails. This establishes equivalence for the tested inputs, not arbitrary JSON spellings. Keep the original authored input for encoding. Do not derive this identity from the converted plugin blocks.

Run the [fixture checks](../../prototypes/native-services/README.md#check-without-launching) without opening a WebView.

## WC1. Connect the real editor and Git in a disposable fixture

**Implemented for initial counts, one edit, Undo and Redo:** use the `--word-count` mode of the [native services fixture](../../prototypes/native-services/README.md). Keep its default and `--capture` modes unchanged. A browser mock would cost less to maintain, but could not detect a mismatch between a recording acknowledgement, the actual Git mapping and a Tauri reply.

- Rust creates one temporary WIDE project with 100 deterministic chapters. Use the [desktop storage and history code](../../src-tauri/src/local_project/storage/history.rs), not a simulated commit list. Rust alone selects the directory. Never accept a path, open a writer project or use normal app settings. Clean up only the owned directory after workers stop. Report cleanup failure.
- The application-owned editor document runs the [local workspace](../../src/lib/editor/local-project/LocalProjectWorkspace.svelte) and its paged editor. Open directly on chapter 42 with neighbor loading off. Track editor body loads and mounts separately. The count must not create a view, change selection, paginate another chapter or trigger a chapter load in the editor.
- Give only that editor a fixture-specific project adapter for the generated opening. Restrict it to the workspace operations needed to open, load, record, navigate and close that project. Keep writer authority separate from `editor_capture`. The analysis path cannot call writer operations. Do not enable the normal desktop command set or expose browser test globals.
- The consumer document runs a private TypeScript reference counter through the [snapshot adapter](../../prototypes/native-services/frontend/capture/adapter.ts). This tests the actual plugin-facing transport. Running the existing Rust counter against storage directly would bypass it. Keep the Stage 3 file-only denial, separately granted activation and unauthorized probe. Test that neither consumer nor probe can use the writer adapter. No external scripts run.

This tests a reader of host services, not an executable backend plugin. It does not decide where the official counter will run.

## WC2. Pin Git objects without scanning the manuscript

**Approved approach:** reuse the [ordered editor turn](content-capture-review.md#b3-bind-one-capture-to-one-active-revision) and [native pin rules](../../src-tauri/src/local_project/storage/capture.rs). Extract only the needed private helpers. Do not compile test harnesses into the desktop app.

1. Rust issues a new opaque position on Open and each settled recording or history transition. The editor applies the outcome before admitting the next ordered capture. Returning to the same commit must not make an old position valid. If the outcome is uncertain, refuse both modes until reopen. Do not retry a write.
2. At the ordered turn, freeze the accepted outline, edit sequence and immutable pending bodies for `live`. Exclude provisional composition. Pin the active chapter-to-object mapping in Rust. `recorded` uses only that mapping and outline. Release the turn before transferring pending bodies through the [acknowledged frames](content-transport-review.md#t3-bound-the-editor-upload). A writer or Close can interrupt the wait. No editor or writer lock spans transfer, counting or result delivery.
3. Read a requested body from the frozen overlay first, otherwise from the pinned Git object. Use opening-bound read access that cannot keep the writer lease alive. Never resolve against a later active revision or fall back to ordinary files. Missing or invalid data fails the pass.
4. For an unchanged recorded chapter, derive an opaque, opening- and mode-scoped version from its internal object identity. For a pending body, use the identity of the bytes the real recording encoder would store. Verify byte equivalence against the actual object produced on confirmation before reusing that identity. If the encodings differ, keep a bounded association for verified equivalent authored bodies, not a guess based on edit sequence. The [Stage 4A tests](#stage-4a-evidence) check the encoder match. Stop for review if equivalence requires reading all baseline bodies. Never expose Git IDs.

The [Stage 3 baseline](../../prototypes/native-services/src-tauri/src/capture/data/mod.rs) already has every body in memory. Hashing every body at each Git capture would turn even a rename into a full project read. Require zero baseline body reads for snapshot setup. Track pending uploads separately: zero consumer reads need not mean zero upload bytes.

## WC3. Count incrementally using a fixed test rule

**Approved approach:** match the [Rust test rule](../../src-tauri/src/plugin_native/fixture/content/words.rs), not a new production definition of a word. Count contiguous non-whitespace text in each authored paragraph or heading. Use Unicode `White_Space` as in Rust, not JavaScript's default whitespace expression. Formatting changes do not split a word. Block boundaries do. Exclude titles, page breaks, layout filler and caret data. Test split runs, empty blocks, non-breaking spaces and Unicode whitespace differences explicitly.

Keep one pass active across both modes. Allow one pending refresh per mode and alternate when both are pending. Claim one snapshot per pass. Walk its complete outline. Read one changed chapter at a time. Yield between chapters and in bounded slices within long runs. Check cancellation between slices. Use the separate consumer document rather than counting on the editor thread. Measure its effect on typing rather than assuming separate WebViews guarantee responsiveness.

Keep only the last complete map of chapter ID to body version and count for each opening, activation, mode and rule. Build the next map separately. Reuse matching entries, omit retired IDs and sum only current members. Never cache bodies. Release the snapshot on every path. Discard incomplete work. Clear both maps on revocation, document loss or Close. Identical text in a reopened project must not reuse the previous opening's cache.

## WC4. Publish only a current total

**Approved approach:** use a private fixture refresh signal and a result check in the editor. Defer general Tauri subscription delivery. Explicit checkpoints alone could test arithmetic but would miss races during typing. A full [subscription protocol](project-content-review.md#c4-notify-without-streaming-the-manuscript) would add unrelated listener and recovery work.

- Install refresh handling before the initial count. The editor marks its displayed result stale synchronously when accepted content changes. Invalidate recorded results on confirmed history transitions. An applied history move also invalidates live results. A typing group need not commit before live analysis starts. A caret move, reflow or ordinary file update does not invalidate a count.
- Rust forwards only a refresh hint for the affected mode to the authorized consumer. Bound delivery to one outstanding hint and one combined pending set of modes. Acknowledge scheduling, not completion. A stalled consumer cannot block writing or create an unbounded queue. Missing delivery leaves the display stale, never falsely current.
- At pin time, bind the attempt to the editor's accepted sequence for live or applied position for recorded. Keep this private association through result delivery. Rust binds one pass to the claimed snapshot, opening, activation and mode. Accept only a bounded integer total for that pass from its consumer. Forward it to the bound editor with the original capture identity. Do not use body equality or a snapshot digest alone as proof of freshness.
- Immediately before display, the editor checks that the opening, mode, pass and current sequence or position still match. Reject unknown, duplicate, superseded or late results. Coalesce a refresh when superseded. Expire associations on completion, failure, deadline or teardown. Never revive a disposed snapshot. A count is not authority to perform an action.

Keep this exchange off the public SDK and the three plugin routes. Use role-restricted fixture controls and targeted channels. Before wiring them, review the exact messages, caller checks, acknowledgement deadlines and cleanup order. In particular, test an edit after Rust accepts a result but before the editor displays it. No automatic replay after uncertain transport or recording failure.

## WC5. Verify against a separate full recount

**Approved approach:** run a deterministic script with an independent expected manuscript for each checkpoint. Track accepted operations and confirmed history moves separately. Use a full Rust recount of the expected authored blocks without the consumer cache, transport summaries or active project lookup. Include hand-checked totals to catch shared counting mistakes. Compare each published total with the expected state for its pass. Keep verification reads out of consumer and storage metrics.

Start with both caches warm after the first row. Unless noted, hold the next recording until the live checkpoint. Use explicit test barriers, not sleeps. Each read count is for a completed pass in that mode. A mode that did not change need not run.

| Checkpoint                                                       | Expected evidence                                                                                                                                             |
| ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| First live and recorded totals                                   | 100 consumer body reads per mode. Only chapter 42 mounted. Both totals match a full recount.                                                                  |
| Type one new word in chapter 42                                  | One live read. Recorded total unchanged. No extra commit or file update.                                                                                      |
| Confirm exactly that edit                                        | One recorded read. No live reread. Keep ordinary files behind.                                                                                                |
| Submit another word, then type a third before confirmation       | After the ordered wait, recorded includes the submitted word. Live includes both once. Provisional composition contributes nothing.                           |
| Rename and reorder                                               | Zero consumer body reads in either refreshed mode. The outline still matches.                                                                                 |
| Add, remove and merge                                            | Read only new or changed surviving bodies. Never request retired IDs. Verify membership and totals.                                                           |
| Undo, Redo and Visit revision                                    | Follow the selected revision, not `main`. Reuse only matching versions. A previously pinned lazy read still returns its original body.                        |
| Hold a result across typing, then across a move away and back    | No obsolete total appears as current, even with delayed hints. One pending refresh per affected mode suffices.                                                |
| Cancel, expire, lose a recording reply, revoke, close and reopen | No partial publication or stale delivery. Release reservations after cleanup. A fresh opening starts cold. A failed file update alone still permits counting. |

Compare the same writer script with analysis off and on. Check recording groups, revision ancestry, active position, index and ordinary file contents around count-only intervals. Do not compare independently generated commit timestamps as evidence of writer interference. Record consumer reads, Git body reads, editor loads, frame and reply bytes, retained and temporary buffers, peak process memory where measurable, cancellation delay, input latency and recording latency. Distinguish measured memory from byte counters. Report sampling gaps. Keep [existing bounds](content-transport-review.md#t5-stop-safely-and-test-the-limits); report deadline failures rather than raising limits. Performance comparisons are evidence, not new release thresholds.

## Execution and approval order

1. **4A (implemented):** check counting parity, scripted reference states and lazy version equivalence without launching the desktop app.
2. **[4B (approved) and 4C.1 (implemented in tests)](word-count-ipc-review.md#stage-4c1-evidence):** P1–P5 define the transport. Controlled tests cover private codecs, writer priority and count delivery.
3. **[4C.2 (implemented in tests)](word-count-ipc-review.md#stage-4c2-evidence):** Read the generated project through the capture owner. Check lazy Git reads, pending edits, recording, navigation and cleanup.
4. **[4C.3 (implemented in browser tests)](word-count-ipc-review.md#stage-4c3-evidence):** Mount chapter 42 and capture accepted edits through the private workspace adapter.
5. **[4C.4 (implemented in frontend tests)](word-count-ipc-review.md#stage-4c4-evidence):** Count generated snapshots, combine refresh hints and reject stale results.
6. **[4C.5 (implemented for initial counts)](word-count-ipc-review.md#stage-4c5-evidence):** Native tests and a packaged macOS run verified both modes against temporary Git storage.
7. **[4C.6 (implemented, not launched)](word-count-ipc-review.md#stage-4c6-evidence):** Check one accepted edit before recording, then confirmation, Undo and Redo. Verify the changed chapter and read budgets. Request separate approval for the packaged case. Overlapping edits, structural changes, Visit, failures and performance comparisons remain outside this script.
8. Record evidence and remaining gaps in the [PR #95 entry](change-log.md#95--plugin-organization-and-native-services). Production integration, permissions, public APIs, external plugin loading, production language rules and UI remain separate decisions.
