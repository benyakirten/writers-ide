# End-to-end project session design

This guide describes two standalone desktop experiments with generated projects. The full-snapshot mode connects authored editing, project Undo, saving and reopening. The [incremental mode](#incremental-desktop-mode) tests the same boundaries with selective reads and per-item writes. Neither mode selects the app's storage format or a public API.

## Why connect the experiments

The [authored history fixture](authored-project-history.md) treats the authored document and project notes as one model. It can edit and undo them without treating the page layout as history. The [standalone SQLite fixture](prototype-plan.md) can write a captured revision while the live editor keeps changing. Its editor uses a different schema and owns its own working document. The project-session mode combines those results to test one authored state across layout, history and storage.

The original SQLite mode still reads the [catalog and payloads separately](../../prototypes/save-reopen/src-tauri/src/main.rs) for its individual inspection controls. The project-session mode uses a separate read that returns all required records from one SQLite transaction.

## Fixture ownership

| Owner                                   | Responsibility in this fixture                                                                                                                       | What it does not own                                                                                    |
| --------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Project session in the fixture frontend | Owns both authored chapters, the note and its reference, the working revision and the project undo tree. Applies each accepted action as one change. | Disk commits, page geometry or a public plugin interface.                                               |
| Editor projection                       | Renders the chapter. Maps a supported selection and text intent to authored positions. Displays the session's result.                                | An independent authoritative chapter, project history, save status or project-wide permissions.         |
| Save coordinator                        | Takes one immutable snapshot of the session. Tracks the captured request and the confirmed stored revision. Bounds overlapping save requests.        | Editable content, the caret or the active undo entry. A save result is never an editor update.          |
| Native store                            | Owns the temporary folder, writer lock and database connection. Commits each submitted revision as a unit. Reads a complete revision for opening.    | Authored editing, how Undo works or what a page looks like. It must not need a WebView to reopen bytes. |

The standalone Tauri fixture's `--project-session` mode reuses the SQLite worker, pause and failure controls, and fixed generated-project boundary. It uses the authored projection and history helpers from the browser investigation. The existing independent scenarios remain baselines. No storage commands were added to the normal application. The fixture does not accept a caller-supplied filesystem path.

An editor-owned design could read ProseMirror state when saving, but it would have to synchronize that state with notes, history and pending writes. It would also make the choice of open view matter. Keeping the live model in Rust is a different option. It would require a frontend mirror or a native round trip for editing, neither of which has been tested here. The frontend session instead uses ProseMirror directly for supported authored edits and hands the native store only detached save data. This is an ownership choice for the experiment, not a production choice about process boundaries.

## Editing and revision rules

- Open a generated project with Chapter Five, Chapter Six and no note yet. Chapter Five is formatted and spans an automatic page boundary. It also has an explicit page break. Its editor accepts a narrow keyboard replacement across pages and a combined command to replace text and add a linked note. Chapter Six is an independent plain-text item. This lets the trial test a change to a second chapter without requiring a second paginated editor. Its field edits a draft until the writer selects **Apply Chapter Six edit**. The note is project data, not a plugin instance.
- The combined command validates the document change and note reference together. On success it records one Undo entry. Undo removes the note and its link together; Redo restores both. A normal note edit can be undone without altering the chapter. An invalid action advances neither history nor the working revision.
- The **working revision** identifies an accepted state during the session. Opening starts at the stored revision. Each accepted project-changing action, Undo or Redo advances the working revision even if the resulting contents match a prior state. History position and revision number are separate. Caret movement, layout changes and save completion advance neither. This also means that a save finishing after Undo cannot mistake older content for the current revision just because its history position matches.
- The authored model is the input to saving. Keep both chapters and the note as separate fixture payloads with stable IDs. Chapter Six uses UTF-8 plain text. Chapter Five keeps the authored rich-text format. If the combined action created the note, save the note record and the chapter's reference in the same transaction. If Undo removed them, a subsequent save removes both together. Use a distinguishable fixture format for authored chapter blocks, not the existing smoke fixture's raw document JSON label. The chapter payload has no automatic page wrappers, continuation markers or selection. It keeps explicit breaks and formatting. Undo data is separate from the chapter payload.
- Rebuild the read-only projection from authored content when opening. Accept only the fixture's supported edit intents afterward. Use the full measured projection for this slice so an optimization does not obscure the ownership test. Prefix reuse remains a separate [comparison](authored-project-history.md#reuse-after-an-explicit-break).

## Durable Undo experiment

Each accepted edit adds a point to a tree. A point has a parent and a complete copy of both authored chapters and the optional note. The root has no parent. Undo visits the parent and restores the selection from before the action. Redo follows the only child when there is one. At a fork, choose a point explicitly instead of guessing which action to redo. Visiting a point changes the working revision but does not create a new history point. Editing from that point adds a child without removing any existing children. The active point is saved along with all other points.

The fixture stores full copies to verify that branches survive a fresh open without requiring a change replay engine. The private history JSON uses array positions for parent links and for the buttons in the fixture. It stores a random project ID and a separate random ID for each history point. An ID identifies the same point across reopening without disclosing its array position. Each point also stores both chapters, optional note text and the authored selection in Chapter Five. Non-root points also store the selection to restore when undone. The root and parent ordering let the frontend reject disconnected or cyclic history. The frontend decodes all points, validates the note links and selections, and checks that the active point matches both chapters and the note in the catalog. It refuses an invalid tree rather than silently opening only the active draft.

The worker stores the serialized history in a separate SQLite row. It treats the history as bounded UTF-8 and does not interpret editor data. The generated seed can omit history. Once history is stored, a save cannot omit it. The fixture allows 16 points and a history payload of up to 256 KiB. It refuses edits that exceed the point count and refuses saves that exceed the byte limit without deleting a branch. There is no migration for older disposable fixture folders.

The frontend serializes the bounded tree before sending it to Rust. Editing can continue during the background write, but capture and transfer have costs. Full copies use more space as drafts and history grow. This trial does not show what a manuscript-scale store can afford. The separate [history storage comparison](history-storage-comparison.md) shows how much repeated content per-item versions can avoid without replaying edits. It measures JSON preparation and loading, not an incremental storage engine. If per-item versions still prove too expensive at realistic scale, a later trial could compare storing changes plus periodic complete copies.

## Save and reopen a cross-page paste

The [paste run](../../prototypes/save-reopen/README.md#save-and-reopen-a-cross-page-paste) uses the same Chapter Five as the [browser paste comparison](authored-content.md#rich-text-paste-across-the-same-boundary). The standalone project session starts with this generated chapter, a separate Chapter Six, and no note. The ordinary project-session seed is unchanged.

**Paste sample rich text** selects across two authored paragraphs in the measured Chapter Five view. The control passes the fixture's styled HTML to ProseMirror. The session maps the parsed fragment's replacement range back to authored positions. It records the edit as one project Undo point and rebuilds the displayed pages. The control is available at the starting point only. It does not read from the system clipboard or add general paste handling.

**Save project** uses the existing captured-revision writer and SQLite transaction. It stores the authored blocks and the root and edited history points. A fresh read before Save still shows the original chapter. A fresh read after Save shows the exact edited chapter, including the two formatted paragraphs, the untouched blank, and the explicit page break. Chapter Six does not change.

The macOS smoke reloads the WebView after Save, so the reopened session reads from SQLite rather than borrowing the old session's state. Undo restores the original chapter in that fresh session. Redo restores the pasted version. Neither operation is saved by the smoke. A separate Rust check reads the database again and compares the saved chapter and both history snapshots with the expected content. It checks that Chapter Six is unchanged and that the authored payload has no layout markers. This smoke reloads the WebView, not the whole desktop process. It does not test arbitrary clipboard input or the normal app's editor.

### Reopen the paste after a native writer exits

A [native process test](../../prototypes/save-reopen/README.md#check-paste-recovery-across-native-processes) uses the same generated chapter and expected paste result. It gives a native writer a prepared revision with the pasted chapter and both history points. The starting revision already has its own stored history root. No WebView or clipboard participates in this test.

The writer exits inside the transaction hook in the first case, after staging the update but before commit. A different native process opens the same temporary folder and checks that the original catalog, both chapter payloads, and original history are unchanged. In the second case, the writer exits right after commit without closing the store normally or returning a UI acknowledgment. A different native process opens the pasted revision. It checks the complete catalog, both chapters, and the history payload, then verifies that the stored original and pasted chapters match their expected contents.

This distinguishes an interrupted save from a committed save whose acknowledgment did not arrive. It tests process exit with no Rust destructors, not power loss or shutdown behavior in the desktop app. It does not test recovery of edits that were never submitted.

## Preview and apply an alternate chapter

Each history point has a **Preview Chapter Five** control. It shows the current and selected versions side by side as plain text. It also shows each version's note. Preview does not switch branches, save anything or create an Undo point. The comparison is not a diff. It does not render formatting changes. Applying still uses the complete authored chapter, with its marks and explicit breaks.

**Use this Chapter Five** creates one Undo point on the current path. It replaces the content of the same chapter ID. It keeps the current Chapter Six and does not change the source point. The new point has the previous destination point as its parent. This is not a history merge and does not add the source as another parent. An identical result creates no point.

- If the source has a linked note and the destination has none, add the note and its link with the chapter.
- If both have the same note ID and text, reuse the destination note. If the note ID is the same and the text differs, refuse the apply without changing either draft.
- If the source has no note and the destination has one, refuse the apply. This fixture does not model retaining the note after removing its only link. Applying a chapter must not silently delete research.

This test isolates item-level replacement from switching a whole draft. It does not define a general dependency graph, a note conflict resolution flow, comparing individual changes, or keeping both chapter versions as separate items. The [run guide](../../prototypes/save-reopen/README.md#apply-chapter-five-without-replacing-chapter-six) shows the two-chapter workflow.

## Offline share copy

A share copy is a small JSON file for returning one chapter, not a backup or a writable copy of the project folder. Make and save at least one edit before exporting. This records the project and point IDs in SQLite. Export is available only when the active point is saved and no project draft or write is pending.

The file contains a version number, the authored chapter, its linked note if present, the project ID, the chapter ID and the ID of the starting point. It omits Chapter Six, the Undo tree and the contents of earlier versions. This keeps the rest of the draft private. The project ID does let a recipient link copies from the same project. The identifiers are not proof of who edited the file. The review accepts bounded UTF-8 JSON and only the fixture's research link. It displays all text as text, not HTML.

The detached editor works from the file alone. It can append a paragraph and download a return file with the same starting-point ID. The original looks up that ID in its saved history. It requires the point to be on the current path. If the point is missing or on another path, the original refuses to guess which version to compare. That is a fixture rule, not a decision about merging branches in the app.

A read-only review shows the starting, current and returned chapters and their notes. If both sides changed Chapter Five to different content, the fixture keeps both versions available and refuses to apply. Unchanged returns require no action. An unrelated Chapter Six edit is not a conflict. The note follows the [whole-chapter apply rules](#preview-and-apply-an-alternate-chapter). The original rechecks these conditions when the writer selects Apply. The replacement becomes one Undo action. This trial does not authenticate files, merge competing edits or define a collaboration protocol. See the [run guide](../../prototypes/save-reopen/README.md#return-an-edit-from-a-share-copy).

## Save and reopen rules

1. **Capture synchronously after accepted model edits.** When a save starts, capture the working revision, both immutable chapter values, the note, the history tree and active point, and the expected stored revision. Build the catalog, reference list and payloads from that capture alone. The bounded sample can send all of its payloads. Do not infer the note from a DOM link or read the current session again after asynchronous work starts. Capture concerns already accepted edits only. It does not claim that pending browser input or composition is settled.
2. **Reuse the single native write lane.** A second save request while one is active sets one pending intent. It does not capture another large snapshot. If the first save succeeds, take the next capture from the session's latest accepted state. If it fails or its result is uncertain, stop automatic progress through the intent and require a retry after checking the stored snapshot. Do not overwrite an unexpected revision. Keep live changes and history available during the write and after failure.
3. **Mark only the receipt's revision as stored.** If revision 8 commits while the session is on revision 10, the indicator reports that 8 is stored and newer edits remain pending. It does not change the contents, history, selection, layout or focus. If acknowledgment is lost, a coherent read can confirm exactly which snapshot committed. The comparison includes the history bytes, since identical current chapters and notes can have different alternate drafts. A missing acknowledgment is not proof of a failed commit.
4. **Read one coherent snapshot.** The fixture's private project snapshot command reads both fixed chapters and the optional note. On a fresh read-only SQLite connection, read the revision, relevant catalog records, bounded payloads and history in one read transaction. Return owned results together. Validate both chapters, the optional note and the reference before constructing the new session. A reader sees either the previous complete state or the new complete state, not a catalog from one commit and text from another. Retain the existing split catalog and payload inspection commands for their original scenario.
5. **Use a fresh session to verify reopen.** A fixture control can build a separate read-only verification model from the real database read. It restores the captured Undo tree from disk without borrowing the live session. A separate **Close and reopen saved editor** control reloads the WebView and starts a fresh editable session from the same temporary folder. It is available only when the fixture is saved, no write is running and no chapter input, Chapter Six draft or note draft is pending in the controls. It does not close or restart the native process. Launching the binary again still creates a new temporary project.

Manual Save remains the default in the project-session fixture. The opt-in [autosave trial](autosave-trial.md) requests the same operation after an idle interval or a maximum request wait. The default mode also tests the [Save and close action](#save-and-close). Neither mode implements normal window close or Quit, or settles general browser input.

## Save and close

**Implemented in the standalone project-session fixture's default manual-save mode.** **Save and close** is separate from **Close and reopen saved editor**, which only reloads an already saved project. Here, closing means reloading the WebView into a fresh editable session from the same temporary folder. It does not mean closing a native window, restarting the process or handling OS Quit.

Three states matter:

- **Pending input:** Chapter Five's one-shot keyboard input is armed, or a Chapter Six or note draft has not been applied. These inputs are not part of a saved snapshot.
- **Accepted working revision:** The project has applied these changes to its model. The revision can advance while a previous snapshot is being written.
- **Confirmed stored revision:** The save coordinator has verified which revision committed. A queued request or an awaited `save()` call does not by itself confirm a commit.

### Close rules

1. **Refuse to start when input is pending.** Keep the editor open and explain what needs attention. Do not apply or clear a draft, disarm the chapter input, or try to force browser composition to finish. The fixture flags identify only the cases this experiment controls. They are not a general test for whether browser or input method editor (IME) input has reached the model.
2. **Target the working revision at the request.** Use the existing save lane, including its single pending request if a write is active. Do not take an extra snapshot. A save for an older revision does not satisfy the close request. If the requested revision is already confirmed and the lane is idle, no new write is needed.
3. **Keep editing available while waiting.** Cancel the automatic reload if a new project revision is accepted, a draft is created, or chapter input is armed. Cancel even if the draft is cleared or the input is no longer armed before the write finishes. This keeps the fixture from closing at an unexpected time after the writer resumes work. Explain that the project stayed open and require a new close request. Canceling the close does not roll back a write or remove an intent already handed to the save lane. The lane can still save normally.
4. **Check at the point of reload.** Reload only if the close request is still active, the target equals both the current working revision and the confirmed stored revision, the lane has no active or pending write, no retry is required, and none of the fixture input flags are set. Check and initiate reload together without awaiting another operation between them. Use the coordinator's validated receipt or its coherent read of the exact snapshot after a lost receipt, not a timing guess or a match on chapter text alone.
5. **Stay open on failure or uncertainty.** End that attempt and keep the live editor and history. Explain the save problem. Offer explicit **Retry Save and close** as a new request, with the same pending-input checks and a target taken from the then-current working revision. Use the existing retry path to confirm disk state before writing again. A normal Save retry does not revive an earlier close request. Recovery copies are part of the product direction, but not this first test.

Canceling the close lets the writer keep working and choose when to try again. The [discard cutoff](../plugins/enablement-bundled-durable-review.md#discard-confirmation-cutoff-and-model-capture) is not a save boundary: it can reject later input but cannot prove that the model accepted it.

### What the tests cover

The [browser tests](../../prototypes/save-reopen/frontend/project-session.browser.ts) control the responses from a mocked bridge:

- Request close separately with Chapter Five armed and with each draft unapplied. Verify that it stays open, preserves the draft or armed state, reports the blocker and starts no save for that request.
- Hold the save for revision A. Accept revision B and request close. Release A but hold the write for B. Verify that A is readable on disk and the editor has not reloaded. Release B. Verify that a fresh session opens B with both chapters, the note and its link, and the expected active Undo point and alternate history.
- Repeat with a later accepted edit while waiting. Also test arming input or starting a draft during the wait, then clearing that condition before the receipt. Verify that no automatic reload occurs even if the lane eventually saves the latest accepted revision.
- Force a rollback during a close request. Verify that the editor stays open with its live work and a fresh read sees the last committed revision. Then explicitly retry and verify that only the confirmed current revision reloads. In a separate lost-receipt case, verify that the editor stays open until explicit retry checks the complete stored snapshot. If the target already committed and matches exactly, no duplicate write is needed.

The [macOS smoke](../../prototypes/save-reopen/frontend/project-session-smoke.ts) uses the real Tauri bridge and SQLite. It forces a rollback, confirms disk still has the earlier revision, and pauses a manual retry. It accepts a later edit and queues **Save and close** behind that retry. A fresh WebView then reopens the later revision and checks both Undo paths. The lost-receipt injection is browser-only.

This tests a close decision against accepted revisions. It does not settle pending input in a general browser editor or establish normal window close, OS Quit, crash recovery or public plugin lifecycle behavior.

### Input settlement evidence

The paginated editor can receive an end-of-composition event before the composed text is in its model. The [browser test](../../e2e/word-processing-discard-fence.test.ts) uses the app's editor with sample text and no active close attempt. It simulates a composition update in the editable DOM and dispatches `compositionend`. Immediately after the event handlers return, `view.composing` is false, but the model still lacks the inserted text. A later model read includes it. The sample does not change focus, invoke Save, or install a discard cutoff. This ordering was observed in Chromium and WebKit.

This is a counterexample to using `compositionend` or `view.composing === false` as a save boundary. It is not a real input method editor (IME) test. It does not establish how long acceptance takes, what a native window close does, or whether all edits have reached the model after any fixed wait.

**Observation fixture implemented; one real native Close case observed.** The [manual run guide](../../prototypes/save-reopen/README.md#observe-a-real-input-method) uses a separate Tauri mode with a small, unpaginated ProseMirror editor. It makes no project or storage calls. Native code prevents window Close in this mode and sends a marker to the WebView. The trace records delivery of that marker, not the time the operating system first received the request. Browser input and focus events are sampled before their editor handlers. The fixture also records the model after each accepted document change. The trace stays in memory and displays on request. No timer or event authorizes closing.

In an owner-run macOS test with Japanese Romaji, the title-bar Close request reached the WebView while composition was still active. The ProseMirror model already contained the unconfirmed candidate `カナ`. There was no `compositionend` in the captured trace. A request reaching the WebView does not imply that the input method confirmed the candidate. Text appearing in the model does not imply confirmation either. This is one observation from the unpaginated fixture, not a test of saving or actual window destruction.

The owner also ran explicit confirmation and cancellation with the same candidate. On confirmation, WebKit removed the provisional candidate, inserted `カナ` through `insertFromComposition`, and then delivered `compositionend`. The final model contained one `カナ`. On cancellation, WebKit removed the provisional text and delivered `compositionend` with empty data. The final model matched the original sample. Both cases delivered `deleteCompositionText`. That event alone does not distinguish confirmation from cancellation. The trace samples `compositionend` before ProseMirror handles it, so `composing: true` on that row does not show the state afterward.

The automated Chromium and WebKit cases verify the trace mechanics with a simulated Close notification. They do not exercise native Close or a real input method. The manual results describe one editor, WebView and input method. They do not supply a supported signal that all input is settled.

**Close status implemented in the observation fixture.** Every Close notification samples `view.composing` when it reaches the WebView. If the editor reports active composition, the status explains why Close was blocked and asks the writer to confirm or cancel the candidate before requesting Close again. The fixture does not move focus or alter composition. Ending composition does not clear the previous status or resume the request. On a new request with no active composition reported, the fixture says only that it did not observe active composition. It never treats that result as permission to save or close. The browser test checks both messages, the separate requests, and unchanged editor focus and text. In an owner-run macOS trace with Japanese Romaji, the first Close notification arrived during active composition. After the writer confirmed `かな`, a second Close notification arrived with `view.composing` false and one `かな` in the model. No focus change was recorded between the two requests. The trace verifies the state sampled by the fixture. It does not capture the displayed status text or establish general input settlement.

## Acceptance walkthrough

Use Chapter Five for the delayed-save and fork steps. Label the revisions in the test from the opened state instead of relying on specific seed numbers.

| Step                                                                                                                    | Required evidence                                                                                                                                                                                                                                                                                                   |
| ----------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Open the fixture and run the cross-page replacement plus linked-note command. Undo, then Redo.                          | One history event covers both parts. Undo removes the link and note and restores the selection. Redo restores both. Each advances the working revision.                                                                                                                                                             |
| Request Save with the native transaction paused. While it is paused, use the supported keyboard edit and edit the note. | The live revision advances and remains usable. A fresh transactional reader sees the previous complete chapter and note state.                                                                                                                                                                                      |
| Release the save. Read and reopen that revision through a fresh reader.                                                 | The saved chapter, note and link match what Save captured. The later text and note edits did not leak into it. Reopening restores authored formatting and the explicit break without using the live projection. The receipt does not change the original session's newer content, selection, focus or Undo history. |
| Save again, then reopen through a fresh verification session.                                                           | Both later edits are present. In a separate case, save the combined action, then undo it and save again before making other edits. The chapter and catalog no longer reference the removed note, and its old payload is not returned.                                                                               |
| Fail a save before commit, or queue a request during a paused save.                                                     | Failure leaves the last complete revision readable and the live edits available for retry. In a separate success case, the queued request captures the latest revision only after the first attempt completes.                                                                                                      |

For the branch walkthrough, make the combined edit and undo it. Type a different chapter edit, save, then close and reopen the saved editor. Verify that the new path opens with no note. Undo the new edit, then explicitly select the original point. Its chapter text, note and link must return together. Undo from that point must undo the combined action.

The [fixture guide](../../prototypes/save-reopen/README.md#end-to-end-project-session) explains the controls and commands. The [session model tests](../../src/lib/testing/persistence/save-reopen-project-session.test.ts) cover revision progression, immutable capture, branching, invalid history and uncertain writes. The [native store tests](../../prototypes/save-reopen/src-tauri/src/store.rs) verify coherent history reads across rollback, commit and fresh store open. The [browser tests](../../prototypes/save-reopen/frontend/project-session.browser.ts) use real browser keyboard input with a mocked native bridge. The desktop smoke uses controlled key events and a fresh WebView load with the real Tauri bridge and SQLite. See the [change log](change-log.md) for results.

The fixture uses manual Save. It does not qualify real manuscript recovery, pending browser composition, or power-loss durability. Application startup and close, manuscript-scale history, fine-grained comparison and merging, general editing, plugins and collaboration remain separate decisions.

## Incremental desktop mode

The `--incremental-session` mode is built into the same standalone Tauri binary. It creates a separate temporary SQLite database. The original desktop mode and `--project-session` remain available. This mode takes the [grouped save trial](history-storage-comparison.md#grouped-save-and-undo) through a real WebView, ProseMirror editor and Rust writer. It uses two books, two chapters, a linked note and one older saved point. Chapter Five uses the authored-block codec but the editor is unpaginated. It preserves authored formatting and explicit breaks. See the [desktop walkthrough](../../prototypes/save-reopen/README.md#try-the-incremental-desktop-session).

At startup the session reads the active catalog and only the Chapter Five body. The outline uses catalog metadata. A historical preview requests the chosen point and its Chapter Five body. The preview does not replace the active editor. The note and Chapter Six bodies are not loaded at startup. Each point keeps separate references to placements and bodies, so moving Chapter Six does not need its text.

The session owns accepted ProseMirror edits. The grouped control adds a paragraph, updates the linked note and moves Chapter Six to Book Two in one action. When Save starts, the frontend captures an immutable request for the changed bodies and placement. The Rust writer checks both the last saved revision and its active point. It stages the point, new versions and updated pointer in one SQLite transaction. Existing points and unchanged item versions are reused. The receipt advances only the captured working revision. It does not replace the live editor state. If the writer rejects the request or rolls back, live work remains available. There is no automatic retry or lost-acknowledgment reconciliation in this mode.

A freshly opened session can Undo the saved group by reading its parent catalog and Chapter Five. The restored note is available through the parent when requested. This changes the working draft, not the saved pointer. The fixture requires an explicit Save before editing from that parent. Saving the parent selection advances the saved revision and changes the pointer without writing a body or placement. The previous point is still available to a reader. This tests one parent step and does not define general branch navigation or persist every intermediate typing action. The fixture saves the bounded batch captured by each manual Save as one point.

The timings distinguish frontend capture, the full invoke round trip, native processing, the SQLite commit call and reopening. Native processing includes the deliberate pause. The displayed write time excludes it. The difference between the round trip and native time is an estimate of bridge and scheduling overhead, not a direct measurement of transfer. Startup reports catalog and body requests separately, including a body count. The macOS smoke checks the real bridge and SQLite with controlled WebView input. Chromium and WebKit tests exercise actual keyboard input through a mocked bridge. These checks use the small fixture. The [manuscript-scale benchmark](#manuscript-scale-desktop-benchmark) measures two larger generated histories. Neither run tests IME.

### Desktop writing trial

**Implemented in the standalone fixture.** The [`--incremental-writing-preview` mode](../../prototypes/save-reopen/README.md#try-the-desktop-writing-preview) uses the existing incremental SQLite path and an unpaginated ProseMirror editor. The editor starts with the [richer generated chapter](authored-content.md#authored-editor-and-paginated-preview), including a heading, quote, marked text, deliberate blank, and explicit break. It preserves the sample image attributes and renders a placeholder without loading the image. The read-only preview runs the existing paginator on a separate document derived from that chapter. It never writes back to the editor or store.

The Chromium and WebKit tests type two edits and use a mocked native bridge. The macOS smoke uses controlled paste events, the real WebView, and SQLite. They check these outcomes:

1. Narrowing the preview adds pages without making the chapter dirty. The macOS smoke checks that the working revision and serialized authored bytes are unchanged.
2. While Save for edit A is paused, widening the preview and accepting edit B leave the earlier capture intact. A separate read still sees the last committed chapter during the pause. After release, SQLite holds only edit A. The working editor and preview retain edit B. The saved body contains the authored blocks, not the preview's automatic splits or width.
3. A second Save commits B. A fresh WebView reopens B with its full structure and rebuilds the preview. Undo reads the stored parent and restores A in the editor and preview. Disk stays at B. The native verifier reads and compares the seed and both saved bodies. The trial uses the existing Save grouping and adds no branch navigation.

The scenario does not change the app editor, file format, or native Close. It does not test pending input, editing directly on pages, autosave, crash recovery, or image import. The [page replacement guard](authored-content.md#browser-and-model-selection-at-the-replacement-hook) remains a separate, bounded experiment. The [incremental folder restart trial](prototype-plan.md#incremental-folder-restart-trial) separately verifies that a new native test process can reopen the project and append to its history. It does not change the WebView reload or ordinary desktop startup path. The opt-in [desktop restart smoke](prototype-plan.md#desktop-restart-smoke) verifies the authored editor and preview after fully exiting and relaunching the standalone desktop process. It also checks that Undo after restart leaves the saved head unchanged.

### Manuscript-scale desktop benchmark

The `--incremental-session-benchmark` mode runs the same Rust writer and unpaginated ProseMirror editor with a generated manuscript. The Rust seed follows the [Node workload's structure](history-storage-comparison.md#workload-and-measurements). It does not reuse its encoded chapter bytes. Both desktop variants have three books, 72 chapters and two notes. A trunk leads to three divergent paths. `61` and `601` select the number of seeded points. Each launch uses a new temporary database.

Build the desktop fixture as described in the [run guide](../../prototypes/save-reopen/README.md#build-and-run). From the repository root, run:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-session-benchmark 61
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-session-benchmark 601
```

The runner prints a JSON report and exits. Startup measures from opening the session until the editable ProseMirror view is mounted. It excludes native project generation, process launch and paint. Preview measures the catalog and body requests for point 1 plus decoding. The benchmark verifies the body IDs: startup loads only active Chapter Five, and preview loads only that chapter at point 1. Preview must not change the live editor.

One paused grouped save warms the path and verifies that the chapter, note and placement commit together. The runner then makes seven chapter-only saves. Both variants use the same encoded chapter size. Each sample changes the first character and schedules a synthetic paste before calling Save. It compares that timer delay and synchronous input-handler time with a matched idle paste. The idle and save probes alternate order. After the writer is released, every receipt must leave the later edit, selection and focus intact. The saved body must contain only the earlier capture. This is a controlled probe for input delayed by capture or invoke setup. It does not measure physical keystrokes, paint or input during the commit call itself.

The report separates frontend capture, synchronous Save call time, native write work and commit. Invoke round-trip time includes the deliberate pause. The reported bridge remainder also includes scheduling and should not be read as pure transfer time. The report gives medians and maximums for the seven samples. Timing is diagnostic. Correctness and the expected counts determine pass or failure.

The runner measures database counts outside the timed sections. Every chapter-only save adds one body and 77 item references. SQLite page size and the main and write-ahead log file lengths are separate measurements. SQLite can reuse space in the log file without changing its length. These measurements are not physical write counts. The [recorded runs](change-log.md) compare different history depths at a fixed item count and chapter size. They do not test much larger individual chapters, more catalog items, an 8 GB baseline or a paginated editor. The [load-phase benchmark](#desktop-load-phase-benchmark) varies chapter size and catalog size separately.

### Desktop load-phase benchmark

`--incremental-load-benchmark` opens a generated read-only project through the same Rust store and WebView editor. All profiles have 61 retained Undo points. `baseline` uses 77 catalog items and an authored Chapter Five of about 13 KiB. `chapter` enlarges the active and historical Chapter Five to about 1 MiB without changing the item count. `outline` increases the catalog to 2,077 items without changing either Chapter Five body. The native tests compare the untouched inputs directly. No profile enables pagination or changes the work scheduler.

After the [desktop build](../../prototypes/save-reopen/README.md#build-and-run), run each profile from the repository root:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-load-benchmark baseline
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-load-benchmark chapter
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-load-benchmark outline
```

The runner opens the catalog and Chapter Five, constructs the editor state, and mounts the view. After the outline update and two animation-frame callbacks, it previews point 1 through the normal UI. It verifies one catalog and one chapter-body request in each operation. It also verifies the outline row count, the older text and the unchanged live editor. Each process prints a JSON report and exits. The frame waits are preparation and are not part of preview timing.

The report separates time in Rust's reader from each complete frontend invoke. The difference can include marshaling, transfer, scheduling and other bridge overhead. It is not a direct measurement of transfer or of blocked UI time. The synchronous decode timings distinguish JSON parsing, authored validation and model construction, and conversion to the fixture's editor schema. Editor state construction and view mounting are timed separately. The outline and preview DOM timings include the Svelte update flush. They do not measure paint. These are phase timings, not a continuous measurement of main-thread stalls. Adjacent synchronous phases can still compete for the same frame.

In the [recorded runs](change-log.md), the largest cost of opening the 1 MiB chapter was waiting for the body invoke. Enlarging the outline mainly increased the catalog request. The results do not support scheduling a whole load after it crosses a wall-clock threshold. Rust reads already run off the UI thread. The [existing cooperative queue](../pagination/context.md#generic-work-queue) can help only if a measured frontend phase can be split into short steps. The [bridge response benchmark](#desktop-bridge-response-benchmark) isolates large responses from reading and rendering.

### Desktop bridge response benchmark

`--incremental-transfer-benchmark` compares the JSON envelope used by the desktop body command with a raw response containing the same chapter's UTF-8 bytes. Rust reads the two generated Chapter Five samples before opening the WebView. It closes and removes the temporary databases. The timed requests use only cached data. They do not read SQLite or open an editor. The commands are available only in this fixture mode.

After the [desktop build](../../prototypes/save-reopen/README.md#build-and-run), run from the repository root:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-transfer-benchmark
```

Each round requests a tiny control response and two chapter sizes through both response paths. The requests run sequentially in rotating order. The report includes seven recorded rounds after two warm-up rounds. A measured invoke starts in the WebView and ends when the response promise resolves. JSON already supplies a string at that point. Raw supplies an `ArrayBuffer`, and the benchmark separately times decoding it to equivalent text. Each response is checked outside the timers for exact text and UTF-8 byte count. The report includes all samples and their minimum, median and maximum times.

In the [recorded macOS runs](change-log.md), the same cached 1 MiB chapter took about 32 ms to become available as text over JSON and 1–2 ms over the raw path. This compares response paths, not wire byte counts or pure transfer time. It includes work such as preparing and marshaling the response and resolving the promise. The WebView clock does not resolve work below its timer precision. The trial does not measure typing stalls and has not qualified the raw path on other desktop platforms.

The regular incremental editor still uses the JSON body command. The [editor load A/B benchmark](#json-and-raw-editor-loads) tests the raw response on the real open and preview paths. The response benchmark does not change the storage format, choose a production transport or change the cooperative queue.

### JSON and raw editor loads

The read-only load benchmark uses JSON by default. Add `--raw` after any profile name to change only how Chapter Five's body is returned. For example, compare the 1 MiB chapter with these two commands after the same desktop build:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-load-benchmark chapter
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-load-benchmark chapter --raw
```

Both modes request the same catalog and use the same bounded SQLite reader, authored decoder and editor. Raw mode returns an `ArrayBuffer` with a 24-byte header and the UTF-8 chapter body. The header contains the requested history point, the version of the body SQLite returned, and the native read time. The reader checks the header and rejects invalid UTF-8. The session checks the body version against the catalog before constructing a document. An invalid response fails the benchmark rather than falling back to JSON. Only the private raw load mode can call this command.

The report names the transport. The body invoke measurement ends when usable chapter text is ready. Raw also reports when the buffer arrived and how long header validation and UTF-8 decoding took. Authored decoding and editor mounting are still separate, and catalog transport stays JSON in both modes. Both variants keep the same settling frames before preview.

After timing startup and preview, the raw benchmark reads the same versions through JSON and compares the exact text and bytes. These checks are outside the timers and do not feed data into the live editor. The measured startup and preview each still ask for just one chapter body. The historical preview must leave the active editor unchanged.

The [recorded macOS runs](change-log.md) found a shorter open and preview for the 1 MiB chapter. They did not find a comparable improvement for the large outline, which still sends the same JSON metadata. This is evidence about the macOS WebView and these fixtures. It does not qualify the raw path on other desktop platforms, decide how to transfer the catalog or change scheduling.

### Bulk Undo and late chapter loads

The `--incremental-bulk-undo` mode starts with the generated 61-point manuscript and one additional saved point. The fixture creates point 62 in SQLite by adding one paragraph to every chapter. That point changes 72 chapter bodies at once. It keeps all 77 outline items, their placements and the note bodies. This is a seeded saved action, not a general bulk-edit command.

The read-only editor initially opens the outline and Chapter Five. Undo reads the parent catalog without reading any chapter bodies in that request. Once it has the catalog, the session switches all chapter references to point 61 as one working change. It replaces the old editor with a loading message and requests the currently selected chapter. Switching to Chapter Six requests that chapter at the same working point. The rest of the outline stays available without loading the other chapters. If the parent catalog fails to load, the old working point stays selected. If a body fails, the selected view shows an error instead of showing text from a different version.

Each chapter load records its point, item ID, body version and request ID. The session checks that the request is still current before decoding its response and checks the body's version against the target. The request ID also distinguishes repeated requests for the same chapter. Leaving the view does not cancel SQLite in this trial. A late response or error cannot replace the current editor. This keeps all visible text and metadata tied to the selected point, even when different reads finish out of order.

After the [desktop build](../../prototypes/save-reopen/README.md#build-and-run), run either path from the repository root:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-bulk-undo
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-bulk-undo-smoke
```

The fixture shows a status label as soon as it starts waiting. A spinner appears next to that label after 150 ms if the operation is still pending. With reduced motion enabled, the indicator appears without spinning. The old catalog and chapter remain visible during the catalog read. Only the chapter pane shows a loading state after the catalog switch. The writer can select another chapter at that point. Switching chapters starts a new indicator delay, and a ready chapter or an error removes the indicator. There is no full-window overlay.

The smoke holds delivery of the parent catalog and Chapter Five body after the bridge returns them. It checks that each indicator becomes visible while the session is still waiting. It checks that the old chapter stays visible until the catalog is released. It then switches to Chapter Six while the Chapter Five body is held and verifies that the indicator clears and the late response does not replace Chapter Six. The browser tests also capture the visible chapter status with reduced motion enabled. This simulates a wait at the session boundary. It does not deliberately slow SQLite or measure whether an indicator could appear during a busy WebView task.

The smoke verifies three session body requests in order: active Chapter Five, parent Chapter Five, then parent Chapter Six. No other chapter or note body enters the session. The native verifier separately inspects the database and confirms that point 62 and all 72 edits remain stored. The bulk fixture rejects writes. The small incremental mode still demonstrates saving an Undo pointer explicitly.

### Bulk Undo responsiveness

The [desktop benchmark](../../prototypes/save-reopen/README.md#measure-undo-responsiveness) uses the same read-only bulk editor and the same JSON bridge. It does not hold or reorder responses. Each fresh launch opens point 62 and mounts Chapter Five. After the initial view settles, the runner clicks Undo once. All three profiles restore the same 72 chapter references:

| Profile    | Outline rows | Chapter Five at point 61 |
| ---------- | ------------ | ------------------------ |
| `baseline` | 77           | 12,975 bytes             |
| `outline`  | 2,077        | 12,975 bytes             |
| `chapter`  | 77           | 1,048,604 bytes          |

The added outline entries are short journal documents. Their versions do not change between the two points. The larger-chapter profile changes only the size of Chapter Five. The runner checks the displayed point and chapter version, the number of outline rows and the exact requests. The session reads one catalog and one body during Undo. The native verifier checks that the stored point and its 72 edits remain intact.

The runner records elapsed time from clicking Undo until two milestones: the parent outline finishes its Svelte update, and ProseMirror mounts the historical chapter. Neither milestone measures paint. The view remains read-only. The report separates the complete catalog and body requests from the time Rust reports for its SQLite reads. The difference can include response preparation, transfer and scheduling. It is not a direct bridge measurement. The report also records body response to model publication and model publication to view mount. The catalog response to outline flush is an inclusive timing. It includes other Svelte work in that update, such as removing the old editor.

A repeating 8 ms timer measures how late its callbacks run compared with their requested deadlines. The runner samples an idle period before Undo and again from the click through two animation callbacks after mount. It also waits for the last scheduled timer. Each report includes the largest delay and when that timer was due and actually ran. This is a sign that the WebView could not service a timer on time. It does not identify the operation responsible, measure physical keyboard latency or establish the length of a single JavaScript task. Browser scheduling and timer precision also affect it. A 50 ms request is not by itself a reason to schedule frontend work differently.

The report also lists when animation-frame callbacks run, relative to the Undo click. The recorder starts at the click and stops after the second animation callback following mount. These callbacks show when the browser runs work scheduled for a frame. They do not tell us when pixels were presented or what work ran between callbacks. The report notes whether the WebView exposes Long Task or Long Animation Frame entries. Neither was available in the tested macOS WebView.

In the [macOS runs](change-log.md), the large outline and large chapter took about the same time to reach mount. They did not delay timers in the same way. Most of the outline's added time appeared before the catalog response or during the following Svelte update. For the large chapter, the worst timer in each run fired after mount. Chapter decoding and mounting were much shorter than that delay. In the follow-up, the large chapter's first animation callback after mount took 49–52 ms to arrive, compared with 10 ms for the baseline and 17–18 ms for the large outline. The benchmark does not tell us whether the browser was doing layout, paint or other work in that gap. The controlled comparison below tests whether that larger delay depends on mounting the historical chapter.

#### Compare mounting with editor state only

Add `--skip-mount` after a [bulk Undo benchmark profile](../../prototypes/save-reopen/README.md#measure-undo-responsiveness) to prepare the restored chapter without displaying it. Both variants fully mount Chapter Five at startup. Both remove that original view when the parent outline arrives. Both use the same JSON request, version check, authored decoder and ProseMirror `EditorState` construction. The state-only variant leaves the chapter pane empty below the title instead of constructing a historical `EditorView`. The outline and pending status use the same path in both variants.

Compare `undoToViewFlushMs` and `firstFrameAfterViewFlushMs` across the two variants. The view flush is the Svelte update after the decoded chapter is available. In the mounted variant that includes construction of the historical `EditorView`. In the state-only variant it includes construction of the editor state, but no view. The mount-specific report fields are `null` in the state-only variant. Both variants measure through two frame callbacks after the same milestone. The runner checks the restored version, the chapter model, the exact requests and whether a historical view was created. The native verifier checks the same saved state in both variants.

In the [paired macOS runs](change-log.md), the 1 MiB chapter still incurred roughly the same request and decode time without a view. The median delay to the first frame callback after the view flush fell from 51 ms with a view to 1 ms without it. The median worst timer delay fell from 59 ms to 13 ms. This points to the large chapter's presentation path for the additional delay, not SQLite, transfer or decode alone. The detached-view comparison below tests whether constructing the view without attaching it can reproduce the delay. Neither trial selects a scheduler or a way to render long chapters.

#### Compare attached and detached chapter views

Add `--detached-mount` after the same benchmark profile to construct a read-only `EditorView` in a detached element. A detached element belongs to the WebView's DOM API but is not part of the displayed page. The fixture never attaches it. Startup still mounts the saved chapter in the page. Only the historical view changes. The same outline, requests, decoder and editor-state construction run in all three variants.

The report measures `editorViewConstructMs` around the `EditorView` constructor. It records `editorElements` after the timed interval. The runner checks that the editor holds the restored chapter and that the parent is in the intended DOM tree both before construction and when the result is checked. The detached and attached variants build the same number of elements for the same chapter. The detached case does not report a visible mount time. Compare frame and timer delays after the view flush, not just constructor time.

In the [rotated macOS runs](change-log.md), the full 1 MiB chapter view took about 7 ms to construct in either parent. The next frame callback after the flush took 51–53 ms with the view attached and 0–1 ms with it detached. Timer delays with the detached view were close to the state-only control. The large delay depends on participating in the displayed page in this fixture. The comparison does not separate layout, paint, compositing or other browser work. It also does not show that preparing a detached view and then attaching it would avoid the cost.

#### Cap the initial chapter layout

Add `--cap-layout` after the same benchmark profile. Both variants build and attach the full historical `EditorView`. In the capped variant, CSS excludes all but the first 40 blocks of the fixture's single page wrapper from layout. The full chapter remains in the ProseMirror model and DOM. The runner checks that both ends of the visible prefix have layout boxes and that the chapter tail does not. The startup view has no cap. The test uses a fixed block count, not a calculation of what fits in the viewport.

The runner measures the initial Undo as before. Once that measurement and the layout checks finish, it waits 150 ms and removes the cap in one operation. The report measures the two frame callbacks and the worst timer delay after removal. It checks that the original model and DOM are still in place, the tail now has layout boxes, and no extra read occurred. The 150 ms pause only separates the measurements. It is not a proposed loading policy.

In the [macOS comparison runs](change-log.md), the large chapter's first callback after the initial update fell from a median of 53 ms to 4 ms with the cap. The same 2,861 elements were present in both variants. Revealing the remaining blocks in one operation still delayed a timer by a median of 41 ms. This shows that doing less chapter layout up front can reduce the initial delay in this fixture. A fixed delay followed by one reveal just moves substantial work later. The test does not validate keyboard selection through hidden content or pagination. The next comparison tests a bounded reveal during sequential scrolling.

#### Reveal more chapter blocks while scrolling

Run the [scroll-layout benchmark](../../prototypes/save-reopen/README.md#measure-undo-responsiveness) with `--scroll-layout`. The historical view attaches the full chapter DOM, just like `--cap-layout`. It lays out the first 40 blocks inside a fixed-height scroll pane. When the reader scrolls down to within 96 pixels of the end of the laid-out content, a scroll event reveals at most 40 more blocks. Scrolling away from the end does not reveal more. The fixture changes a stylesheet rule outside the editor's content DOM. It does not replace blocks or fetch more chapter text. Previously revealed blocks remain laid out.

After measuring Undo, the runner scrolls once away from the end. It then sets the pane's scroll position to the current end once per batch. It waits through two animation callbacks and the last pending timer before moving on. It checks each revealed boundary and the next hidden block. It also checks that the last previously revealed block keeps the same position in the scroll content and that the scroll position stays where the runner set it. The report gives the first and last batch timings, worst delays across the run, and maximum movement. These are programmatic scrolls, not wheel or touchpad input. The single-reveal comparison uses the regular page scroll rather than this fixed-height pane, so it is not a controlled comparison of identical scroll geometry.

In the [macOS runs](change-log.md), the 1 MiB chapter reached all 2,287 blocks in 57 batches after laying out the first 40. No extra catalog or body reads occurred. The checked content and scroll positions did not move after each reveal. The largest timer delay in each run was 12–16 ms across the five runs. This supports testing bounded reveals in a reading view. It is not an editable virtualization design. It keeps the full DOM and does not test fast fling scrolling, jumps into hidden content, selection, find, or pagination.
