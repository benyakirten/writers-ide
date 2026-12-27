# Editable manuscript in the main workspace

**Default desktop workflow.** **New Project** and **Open Project** open the [incremental manuscript editor](#incremental-projects-workspace) in the central writing area. The header above the manuscript shows the open project and its save status. It loads only the first chapter initially. Writers can edit across chapters in one continuous view with nearby page gaps. This guide describes the editor, its limits, and the checks still needed in a packaged app.

## Write and navigate in one document

Open a project and write in the continuous manuscript view. Scroll near the end of Chapter 1 to load Chapter 2. Keep writing in the same editor when it arrives. The project follows outline order. Clicking a chapter in the outline scrolls to its start in the same manuscript. It does not replace the current editor with an isolated chapter view.

A writer can move the caret, select with the mouse or keyboard, type, cut, paste, and delete across both page and chapter boundaries. Undo and Redo work across those boundaries. A single cross-chapter edit is one Undo action, even when it changes more than one saved chapter. The writer does not need to know which files contain the selected text.

The app loads the outline first. It loads chapter bodies and lays out pages as the writer moves through the manuscript. Opening a project must not load and lay out every chapter. Navigation, reflow, and loading more pages must not change the authored text or create Undo entries.

## Merge chapters by deleting the boundary

A **chapter boundary** is the editable division between two adjacent chapters. It is distinct from the chapter title and from a page break. The editor shows a subtle marker at the division. A tooltip can explain it: **Chapter boundary · Delete to merge chapters**. The marker is an editing aid. It is not text and does not appear in print or exported content.

- Press **Backspace** immediately after the boundary or **Delete** immediately before it to remove the boundary. No separate command or confirmation is required.
- Deleting or replacing a selection that includes the boundary also removes it. Text within the selection is deleted or replaced as usual. Surviving text from the following chapter becomes part of the preceding chapter. Its formatting and any explicit page breaks outside the selection remain intact.
- The merged chapter retains the preceding chapter's identity. The following chapter no longer appears as a separate outline entry. **Undo** restores both chapters, their outline entries, and any text removed by that edit. **Redo** reapplies the edit.
- Editing a visible chapter title without removing the boundary does not merge chapters. Deleting an explicit page break does not merge chapters either. An automatic page break is a layout result, never a chapter boundary.

For example, place the caret at the end of Chapter 1 just before the boundary with Chapter 2. Press **Delete**. Chapter 2's surviving text now follows Chapter 1's text, and the outline shows one chapter in place of the two. Undo once to restore the two chapters. The same rule applies whether the boundary appears at a page edge or within the visible page layout.

**Deferred: Split Chapter at Caret.** A future command could move the text after the caret into a new chapter. This is separate from **Add Chapter**, which inserts a blank chapter after the current one. Splitting at the caret is outside the current project workflow.

## File menu and bundled tools

On macOS, use **File** in the system menu bar. On Windows and Linux, including Ubuntu, **File** starts in a toolbar at the top left of the app window. The toolbar also appears on macOS if the app cannot connect to the system menu. Drag the toolbar by its grip to move it. If you remove or minimize it, select **Restore File Toolbar** in the main editor. Its position resets on launch. Moving it does not move the project header.

**New Project…** and **Open Project…** use the native folder picker. Use **Cmd/Ctrl+N** for New Project and **Cmd/Ctrl+O** for Open Project. Close the current project before opening another. **Save Project** and **Cmd/Ctrl+S** save the whole project, not just the chapter at the caret. Neither can start a second save or retry an unconfirmed save. **Close Project** and **Cmd/Ctrl+K** offer **Stay Open** and **Discard Unsaved Edits** if there are unsaved changes. **Check Save** appears when a Save reply is unconfirmed. The workflow does not require a terminal, a Git installation, or a CI run.

**Implemented: Project Outline.** The bundled plugin shows a sidebar separate from the central editor. It stays mounted when the central editor shows **No project open**. With no project open, the body says **No project loaded**. The header’s **Project** menu provides **Open Project…** and **Close Project**. It uses the same availability rules and close prompt as **File**. It does not replace **File**. With a project open, it lists chapters in order and highlights the current chapter. In the default manuscript editor, select a chapter to jump or Shift-click to extend the selection. **Add Chapter** inserts a blank chapter immediately after the current one and moves the caret there. **Rename Chapter** changes its title without moving the caret or changing the body. Both are separate Undo actions in the manuscript's editing history. Use the same sidebar to [move chapters](#reorder-chapters). The legacy fallback keeps its single-chapter navigation and move buttons. The small merge trial keeps its separate controls.

Project Outline starts enabled. Use **Plugins → Disable Project Outline** to remove the sidebar. The open editor, draft, selection, Undo history, and File actions remain in place. Re-enable it in the same manager to see the current outline again. The choice resets on reload. The plugin receives chapter IDs and titles and requests actions. The workspace validates and applies those actions. The plugin does not own drafts, filesystem access, or Save. Once third-party installation and approved public project controls are available, a third-party outline should be able to replace it through the same supported API.

The default manuscript editor has no element-insertion toolbar. Saved and pasted headings and explicit page breaks still work. The opt-in legacy chapter editor still uses the bundled **Insert Elements** toolbar. Disable it through **Plugins** without changing the draft or Undo history. The choice resets on launch.

## Return to the original paginated editor

**Approved direction.** Use the original paginated view for local projects. Keep the existing Basic Menu and toolbar docking. A short opening chapter should reveal the next chapter if it fits in the visible area, without asking the writer to scroll. Explicit page breaks should start a new rendered page. The default editor has not switched.

Before switching, verify that saving after reflow and Undo preserves authored text, structure, formatting, and breaks. Also verify chapter navigation, selection across chapters, and the original formatting and docking controls. The [original editor probe](authored-content.md#project-chapters-in-the-original-editor) checks one chapter at a time and records the save blockers. It does not qualify the new project path. The [marked probe](pagination-provenance-design.md#markers-with-the-original-paginator) preserves the tested chapter through reflow and Undo. The [heading replacement probe](pagination-provenance-design.md#cross-page-heading-replacement-probe) also preserves one plain-text replacement across a verified heading split through Undo and Redo. Other cross-page replacements are not qualified by that probe. The page size, not the size of the window, controls reflow. An explicit page-size edit should be undoable before Undo reaches earlier text edits. This is an accepted direction, not current history behavior.

### Try the original paginator in the workspace

The opt-in macOS [Git history workspace trial](authored-project-history.md#try-the-copy-in-the-workspace) puts a disposable project copy in the central area of the existing workspace shell. Basic Menu uses the normal toolbar and docking controls. The bundled Project Outline stays mounted before a copy is opened and selects chapters after Open. This path does not replace the default editor.

One chapter is editable at a time. The next chapter's first page appears as a read-only preview below it. When a short chapter and the preview fit in the viewport, the writer can see the next chapter without scrolling. An explicit break ends the current page and puts following text on the next page. This trial does not put adjacent chapters on the same page or allow selections across chapters. It is not full manuscript parity.

## Save authored content, not page layout

The authored manuscript records what the writer created: text, formatting, chapter structure, and explicit page breaks. The page layout shows that content and maps editing actions back to it. Resizing the editor can move automatic page breaks without changing what Save stores. The [prior save-source experiments](authored-content.md#next-decision-where-saved-chapters-come-from) explain why reading the displayed page structure alone is not enough. The default manuscript editor uses the existing [nearby measurement and gap decorations](#nearby-page-layout-in-the-browser-fixture). It does not replace the separate paginator or establish a full-book layout design.

Separate chapter files and stable IDs remain storage details. Save captures the outline and changed chapter bodies together. For a merge, the new commit contains the combined chapter and omits the retired chapter. The previous saved revision remains readable. If refreshing the visible files or index fails after publication, report that the save committed and block further writes. The editor keeps any pending edits open. Keep **Check Save** for uncertain replies. Edits made during a save stay pending.

### Native merge-save support

The [native writer](../../src-tauri/src/local_project/storage.rs) accepts explicit retirements. It still refuses a save that drops a chapter without declaring it. The private desktop Save command accepts `retiredChapterIds` with the captured outline and chapter edits. The caller supplies the stable IDs from the saved revision that are absent from that capture. The writer checks that the list matches those omissions exactly. The default manuscript editor and the small merge trial send this list through the same Save command when saving a merge. The legacy single-chapter editor does not send it. The browser editing fixtures do not call the native command.

The writer publishes the new commit before removing any retired visible file. It checks each retired file against the previous commit and the identity it recorded before publishing. If it observes an outside edit or a replacement file, it leaves the file alone and reports an incomplete refresh. This is a cooperating-writer guard, not an atomic comparison with outside programs that change files while WIDE saves.

Undo and Redo for edits in the open manuscript do not require durable Undo history after restarting the app. Autosave, Save and Close, and export implementation are outside this scope.

### Packaged manuscript merge trial (macOS)

Launch with `WIDE_MANUSCRIPT_MERGE_TRIAL=1` to use the legacy chapter editor and make **Open Manuscript Merge Trial** available above the manuscript. This flag is separate from the [legacy fallback flag](#legacy-chapter-editor-fallback). The action opens one or two saved chapters in a single editor in the central workspace. It uses the same File commands and Check Save control as the default manuscript editor. Use a disposable project for the walkthrough.

The trial can display one measured page gap in the opening paragraph if it wraps past five lines. Use **Use wide pages** or **Use narrow pages** to move the gap while editing. The gap is a view decoration, not part of the authored paragraph or the save request. Opening paragraphs over 8,192 text units are left in continuous flow. Other blocks are not automatically paginated. This trial does not replace the current paginator or load chapters on demand.

Launch the built macOS debug bundle from the repository root. Use the same command after quitting:

```sh
env PATH= WIDE_MANUSCRIPT_MERGE_TRIAL=1 './src-tauri/target/debug/bundle/macos/writers-ide.app/Contents/MacOS/writers-ide'
```

1. Create or open a disposable project from **File**. Give it two chapters with different text and save them. For an extra check, add bold or italic text and an explicit page break before saving. The opt-in legacy editor can insert a break with **Insert Elements**.
2. Select **Open Manuscript Merge Trial**. Put the caret at the start of the second chapter, immediately after the chapter divider. Press **Backspace**. Both chapters' text should remain in the editor. The outline above the editor should show only the first chapter.
3. Press **Cmd+Z** to restore the divider and both chapter entries. Press **Cmd+Shift+Z** to merge again. Select **File → Save Project**. Wait for **There are no unsaved edits**, then quit.
4. Relaunch and open the same folder from **File**. Verify that one chapter contains both chapters' text and any formatting or explicit break you added. If you inspect `project.json` and `chapters/`, the current outline and chapter file should reflect the merge. The previous two-chapter revision remains in Git history.

To check the page gap and Save together, use a disposable project whose first paragraph wraps to at least eight lines at the narrow width. In the trial, drag from before the automatic gap into Chapter Two. Select **Use wide pages** without changing the selection. Replace the selected text, Undo, and Redo. Save, quit, and reopen. Check that the first chapter contains the surviving text and that the second chapter is no longer listed. Check that an explicit break outside the selection survived but the automatic gap did not become an authored break.

The [browser workspace tests](../../e2e/local-project.test.ts) check the exact Save payload with a mocked native bridge. They also verify that Undo during an in-flight Save keeps the restored chapter pending after Check Save. The [native storage tests](../../src-tauri/src/local_project/storage/tests.rs) cover disk reopen, the previous revision, and writing a restored chapter body under the same ID. See the [change log](change-log.md#first-desktop-project-workflow) for the packaged walkthrough results. The browser workspace test covers moving the gap before a merge and checks the exact Save payload. The packaged walkthrough also checks native Save and reopen with the measured gap present before Save. Reopen with the same flag and inspect the chapter in the legacy editor to distinguish an authored break from the trial's calculated gap.

## Current browser fixture

The [two-chapter boundary fixture](../../e2e/fixtures/word-processing/ManuscriptBoundaryFixture.svelte) uses one continuous ProseMirror view. It has an unpaginated mode and a mode with measured page gaps. A fixture-only marker identifies the following chapter. The browser checks derive chapter IDs and bodies from the edited document. They verify Backspace and Delete at the boundary, deletion and replacement of a range that includes it, and Undo and Redo. They also verify that an explicit page break is independent of the chapter boundary.

The fixture handles **Shift+Left Arrow** and **Shift+Right Arrow** when the moving end of a selection is next to a chapter marker. It moves that end to the nearest text position across the marker and keeps the fixed end in place. It leaves movement within text to the browser. This avoids Chromium collapsing the selection while crossing the marker. Reversing direction retracts the selection across the same boundary. Moving a selection does not edit the document or create an Undo entry.

The [browser cases](../../e2e/word-processing-manuscript-boundary.test.ts) use real horizontal key presses and mouse drags in both directions. They check the editor's selection before deleting and verify that Undo restores the selection as well as the chapters. Separate replacement and paste cases set the selection directly. The paste case uses a synthetic clipboard event. The fixture uses left-to-right sample text. It does not test bidirectional text, selection while scrolling, composition, or disk persistence.

### Measured page gaps in the editable view

The [page layout probe](../../e2e/fixtures/word-processing/manuscript-page-layout.ts) measures rendered blocks. It places an automatic gap when the next block will not fit and respects an explicit page break. It adds spacing to the editable view. It does not add page nodes to the document or split a paragraph across pages. Resizing the page or editing the text recalculates the gaps without adding Undo entries.

The browser tests scroll from Chapter One into Chapter Two and keep typing in the same editor. They drag a selection across a visible page gap, then delete it to merge the chapters. Another test creates a cross-chapter selection with the keyboard and widens the pages until the gap disappears. The selection stays in place. Typing replaces the intended text. Undo at the narrower width restores the selection and both chapters. These cases test whole-block breaks in a small document. They do not write to disk.

### One paragraph across page columns

The `/?case=editable-spanning-paragraph` browser fixture lets CSS flow one editable paragraph across fixed-height columns. The columns sit side by side. They model a break inside a paragraph, not the vertically stacked pages intended for the app. The paragraph stays one ProseMirror node. Resizing changes where the browser wraps it without adding a break to the document or changing Undo history.

The browser cases measure where the text continues into the next column. They use real Shift+Arrow presses and mouse drags to select across that break in both directions. Then they widen the columns so the break moves beyond the selection. The tests check that the same text remains selected. They type a replacement or press Delete, then verify one authored paragraph with the surrounding bold and italic text unchanged. Undo restores the exact text and selection. Redo reapplies the edit.

This mode is a horizontal comparison. It does not choose the app's layout approach.

### One paragraph across stacked pages

The `/?case=editable-stacked-paragraph` mode measures a hidden copy of the authored paragraph at the editor's current width. It adds a visual gap before the sixth rendered line in the editable view. ProseMirror renders the gap as a decoration, so it does not add a page break to the document. The paragraph remains one authored node. The editor recalculates the gap after a resize or an edit.

The browser tests verify that the text after the gap is below the text before it. They select across the gap with the keyboard and mouse in both directions, then widen the page. The gap moves past the selection, but the selected text stays the same. Typing or deleting changes exactly that range. The snapshot still contains one paragraph with the surrounding bold and italic text. Undo at the original width restores the text and selection. Redo reapplies the edit.

The probe handles one gap in one left-to-right paragraph. It measures the sample's text positions directly. It does not establish a bounded layout strategy for long manuscripts. It does not test real text composition, selection while scrolling, or disk persistence.

### Page and chapter boundaries in the same manuscript

The `/?case=editable-stacked-manuscript` mode places the measured gap inside Chapter One's opening paragraph, then displays Chapter Two and an explicit page break in the same editable view. The fixture lays out the opening paragraph only. The rest of the manuscript follows it in normal document order.

The browser tests distinguish two edits. Deleting selected text across just the automatic gap leaves both chapter IDs intact. Dragging from before that gap into Chapter Two selects the chapter marker too. Deleting or replacing that range merges the chapters under the first chapter's ID. Widening the page before the edit preserves the selected range. The merged snapshot preserves the unselected text, its formatting, and the explicit break. Another test scrolls into Chapter Two, extends the selection backward to Chapter One with Shift+Left Arrow, and deletes the selected boundary. Undo restores the chapters and selection in each case. No automatic break appears in the authored snapshot.

This probe still inserts at most one measured gap. It does not choose a production pagination design, validate native text composition, or write a merge to disk.

## Incremental manuscript editor

The [central manuscript editor](#incremental-projects-workspace) uses one editor for a run of adjacent chapters. This keeps nearby text in one editing surface without reading the entire manuscript at Open. Loaded text is not unloaded from the active editor. A later design must preserve dirty drafts and any text needed by the active selection, composition, or Undo before it can safely unload content. The [browser fixture](#current-incremental-browser-fixture) shares the editor and can hold or fail chapter reads without writing to disk.

### Open, scroll, and jump

- Open the saved outline first. Read only the first chapter before showing editable text. Use the existing chapter reader with one body read in flight. Scrolling near the end of the loaded text with a wheel or trackpad requests the next chapter. Scrolling up near the beginning requests the previous chapter. Do not load or lay out the rest of the manuscript as a side effect of Open.
- Add the completed neighbor to the same editor. Adding text above keeps the text you were reading in the same place in the viewport. Scroll up again to reveal the earlier chapter. Loading keeps the existing caret or selection and does not create an Undo item. Canceling or failing the read leaves the same text loaded.
- A distant jump from an editor without edits or Undo/Redo history reads only the destination. If there are edits or history to keep, the jump loads the missing chapters between the loaded text and the destination. It reads one body at a time. The current draft, caret, and view stay in place until the span is ready. The editor then adds the chapters and moves the caret without making an Undo entry. Failed or canceled jumps leave the view in place. An edit or a newer navigation request can cancel a pending jump.

### Selection and Save

Within loaded text, selecting through a chapter boundary stays one range. If gradual selection with the mouse or arrow keys reaches unread text, request the missing chapter and keep the last valid range while it loads. The next gesture can extend the range once the chapter is ready.

A command with an explicit destination can extend the range in one action. For example, Shift-clicking Chapter 15 in the outline with the caret in Chapter 2 selects from the caret through the end of Chapter 15's text. Shift-clicking an earlier chapter selects backward to the end of that chapter's text. If a range is already selected, Shift-click keeps its fixed end and moves the other end. A bundled plugin can ask the editor to make the same selection. The app records the fixed end and the destination in the authored document, not as page numbers or screen coordinates. It loads the missing chapter bodies between those ends in order. It uses the live text for chapters that already have drafts. Only visible and nearby pages need layout during this work.

Once the entire range is available, the editor applies the selection once. It does not apply a partial range as if it were complete. A newer selection or an explicit cancellation can invalidate the pending request. The workspace waits for the native read to finish before closing the project. A failed read leaves the previous selection in place and reports the error. The editor declines commands that would act on the pending range, such as copying, typing, Delete, cut, or paste. It never queues those commands to run when loading finishes. This rule applies to pending ranges, not edits across loaded chapters. There is no public plugin API for this action. The loaded range counts toward memory use, so whole-book selections still need memory and rendering checks.

Save uses the captured outline and changed authored bodies. It does not read unloaded bodies into the WebView, include loading indicators in the document, or retire chapters just because they are not loaded. A chapter is retired only when an authored structural edit removes it. Adding a chapter does not read the following chapter. Rename changes the outline but does not rewrite an unchanged body. Undo can remove a previously saved addition. Redo can restore it under the same ID. The existing native checks and recovery actions still apply. The native writer currently verifies the existing project files before it commits. Selective chapter loading does not make native Save incremental.

### Reorder chapters

In the default manuscript editor, select a chapter and choose **Move Up** or **Move Down** to move it one row. You can also drag the handle beside any chapter title. Blue rectangles appear only while dragging. They mark valid insertion points and take up space between rows. Hovering over one animates its height and shifts the nearby rows, not the manuscript. Reduced-motion settings turn off the transition. Drop on the rectangle or on the corresponding half of a chapter row. Click the title itself to jump or Shift-click to extend a text selection.

Both controls ask the app to move the chapter by ID. The editor moves the whole chapter, including its formatting and explicit page breaks. It keeps the caret or selection if it is inside that chapter. Otherwise it moves focus to the chapter at its new location. One **Undo** restores the previous order. Loading earlier chapters later does not undo or retarget the move. Missing chapters in the span load one at a time. The outline and editor stay unchanged until all required bodies are ready. A failed read or **Cancel loading** leaves the order unchanged.

The first loaded chapter has a hidden identity marker in the editor, just as later chapters have markers at their boundaries. The first marker is not a visible divider and cannot be removed by ordinary editing. None of these markers goes to the clipboard or into a saved chapter body. A move without text edits saves the new order under the same IDs. It sends no edited bodies or retirements. Reordering does not change the native writer or introduce a public plugin API. The main desktop window leaves drag events to the WebView. Tauri’s native file-drop handler would intercept them before the outline could respond. Opening a project still uses the native picker.

### Layout and evidence

Measure the visible text and a short look-ahead. Break measurement into small batches that return control to the browser between frames. Width changes or edits can invalidate a batch. Ignore its result if it no longer matches the current text and width. Keep page gaps in the view, not in the authored document. Do not promise exact page numbers for distant chapters before earlier pages have been laid out.

Test a generated manuscript with several chapters, including a long chapter and a paragraph that crosses pages. Record which bodies are requested, how many layout batches run, and whether editing stays responsive while a read or layout batch is held. Verify these cases:

1. Open shows the starting chapter without reading the remaining bodies. Scroll into the next chapter and keep typing in the same editor. Jump to a later chapter and scroll up. Check that only the previous chapter loads and that the visible text, selection, and Undo history stay in place.
2. Hold a neighbor read. Attempt to extend a selection into the unread chapter. Check that no edit or retirement occurs. Release the read, extend the selection again, and verify that merge and Undo still work across the now-loaded boundary.
3. From a clean editor, start a distant jump and request another while the first is pending. Neither jump reads intervening bodies. The old reply does not replace the newer destination. Repeat from an editor with Undo or Redo history. Check that the missing span loads as one view change, history is preserved, and a failed or canceled jump does not move the caret.
4. Request an extended selection from Chapter 2 to Chapter 15, then repeat in reverse. Check that only missing bodies in the range are read and the selection includes the intervening text in outline order. Hold a read and verify that a cut does not act on a partial range or run after loading. Also cancel one request and verify its late reply does not change the selection.
5. Resize with an active selection, then edit and save. The same range is edited. Save does not treat an unread chapter as removed. Reopen and check the changed body and unchanged outline entries.

These checks cover selective reads, scroll stability, and the amount of measurement code that runs per frame. The [manuscript workspace benchmark](../browser-performance/context.md#manuscript-workspace-benchmark) also measures open, typing, memory growth, jumps, and a move in a generated 64-chapter book. It uses the default app route with a mocked desktop bridge. A [matched jump comparison](../browser-performance/context.md#compare-two-distant-jump-paths) measures a destination-only jump and a jump that keeps the intervening chapters for history. A separate [two-window prototype](../browser-performance/context.md#prototype-load-two-chapter-windows) measures what changes if the editor delays loading the chapters between the source and destination. The [packaged macOS comparison](../browser-performance/context.md#run-the-same-comparison-in-packaged-macos-webkit) repeats the prototype with real saved chapter reads. The default editor still loads the intervening span when it needs to preserve history. The [packaged bulk-edit benchmark](../browser-performance/context.md#measure-a-wide-selection-and-bulk-delete-in-the-packaged-editor) measures loading a wide selection separately from Delete, Undo, and Redo. These benchmarks do not establish rules for unloading chapters or performance on the 8 GB baseline.

### Current incremental browser fixture

The [incremental fixture](../../e2e/fixtures/word-processing/IncrementalManuscriptFixture.svelte) starts at Chapter 2 of an 18-chapter outline. It uses generated bodies and can hold or fail a read. A plain outline click reads the destination only when there are no edits or history to keep. Otherwise it loads the missing span while keeping the current editor. Shift-click also loads the missing range, in either direction, with one read in flight. It adds the adjacent text to the same editor and installs the selection only after all required reads complete. A wheel or trackpad gesture near either end requests the previous or next chapter. At the last text position, Shift+Right Arrow also requests the next chapter without extending through unloaded text.

The [browser tests](../../e2e/word-processing-incremental-manuscript.test.ts) check the exact requests, preservation of live drafts and Undo, and a stable scroll offset when the next chapter arrives. They verify that keyboard editing is blocked during a held range and does not run later. A newer jump supersedes a held request. A failed read leaves the original selection. Once a wide range is ready, its replacement is one Undo action. The fixture's **Capture Save** control reports the outline, changed bodies, and explicitly retired chapters without writing to disk. The tests check that unread chapters remain in the captured outline.

The base mode is unpaginated. The fixture supplies generated chapter bodies in place of the native reader. It does not export a plugin API. It tests wheel gestures in both directions and a forward keyboard gesture at an unread edge. It does not test drag selection through unloaded text. It does not unload bodies or keep separate editor states for distant ranges. Native text composition and large manuscript performance are not qualified here.

### Nearby page layout in the browser fixture

The `/?case=paginated-incremental-manuscript` mode uses the same editor and generated outline. It measures paragraphs in the viewport and within 64 pixels above or below it. The [layout controller](../../src/lib/editor/local-project/nearby-manuscript-layout.ts) processes at most two candidates per animation frame. It measures at most 512 UTF-16 code units in a paragraph and leaves larger paragraphs in continuous flow. The measured gap uses the same single-break decoration as the desktop merge trial. Applying gaps preserves the screen position of visible text by adjusting the scroll offset. It does not edit the document.

The [browser tests](../../e2e/word-processing-incremental-manuscript.test.ts) select across chapters 2 through 15 without measuring every paragraph. They scroll to a previously unmeasured paragraph and check that it gains a gap without a visible jump. They hold a measured batch, resize or type, then release it and check that the old result is discarded. The selected range stays editable. Undo restores the edited text and selection, and the Save capture still omits layout data.

This mode can draw at most one gap per measured paragraph. It does not calculate continuous page numbers or paginate a whole book. It observes the loaded paragraphs and keeps their DOM in the single editor, even where it does not measure a gap. The tests limit calls made by the measurement code, not the browser's own work or memory use. The same code runs in the default manuscript editor. Browser results do not establish manuscript-scale performance or verify packaged behavior.

### Incremental Projects workspace

Use **New Project** or **Open Project** in the central writing area or the File menu to open the manuscript editor directly. No launch flag or trial action is needed. The app reads the outline, then loads only the first chapter initially. More chapter bodies load on demand through the existing native reader. Only one read runs at a time. If the initial read fails or is canceled, the project stays open. Choose **Retry chapter load** to try again.

The Project Outline sidebar lets you jump or Shift-click to extend a text selection. It highlights the chapter at the moving end of the selection. A distant jump reads only the destination when there are no edits or Undo/Redo history to keep. Otherwise it loads the missing chapters before moving the caret to the destination's first text block. This can take longer, and the loaded chapters stay in memory. Shift-click stops at the end of the destination's last text block. A trailing explicit break after that block is outside the selection. If the chapter has no text block, the editor leaves the previous selection in place and reports the problem. Use a wheel or trackpad near either end of the loaded text to request the neighboring chapter in that direction. The editor keeps loaded text and does not calculate page numbers for the entire manuscript.

**Cancel loading** is available while the request is pending. If it takes 200 ms or more, the editor names the action and shows how many missing chapter bodies have loaded. Cached bodies do not count. Fast reads do not show the progress message.

Cancel discards the request's effect on the editor. It does not interrupt a native read that has already started. If that read is still running when the progress delay expires, the editor says it is waiting for the current chapter read to finish. Save, Check Save, and Close wait until the read returns. Native actions and an unconfirmed save block new navigation, but do not freeze editing of loaded text. During composition, the editor defers navigation, draft publication, and measurement.

Save sends the full outline and only changed authored bodies. It compares retirements to the last acknowledged outline, not to the visible chapters. Undo can restore a chapter while its retirement is being saved. The restored chapter then stays pending for the next Save. Automatic gaps never appear in the capture. The [workspace tests](../../e2e/local-project.test.ts) check the exact requests with a mocked native bridge. The [native storage tests](../../src-tauri/src/local_project/storage/tests.rs) verify the existing writer separately. Neither test replaces the packaged walkthrough.

For a packaged check, launch without either fallback flag. Create a disposable project with five chapters of distinct text and save. Jump to Chapter 2 and place the caret partway through it. Shift-click Chapter 4 and replace the selection. The outline should now show Chapters 1, 2, and 5. Choose **File → Save Project**, wait for **There are no unsaved edits**, quit, and relaunch without either flag. Reopen the project through **File → Open Project…**. Check that Chapters 1 and 5 still have their original text and Chapter 2 keeps the text before the original caret, followed by the replacement. No text from Chapter 4 remains.

To check reordering in the packaged app, open a disposable project with at least five saved chapters without either flag. Place the caret inside Chapter 2 and choose **Move Down**. Check that the caret stays in Chapter 2 and that one Undo restores the order. Drag Chapter 2 by its handle to the bottom half of Chapter 5. Check that the blue rectangle below Chapter 5 expands while you hover there. Drop and verify that Chapter 2 moves with its formatting and explicit breaks. Save, close, and reopen the project through **File** to verify the new order and unchanged bodies.

### Legacy chapter editor fallback

Set `WIDE_PROJECT_CHAPTER_EDITOR=1` before launching the desktop app to use the legacy chapter editor. It edits one chapter at a time. Use **Show Page Preview** to inspect read-only pagination. There is no live switch. Quit and relaunch without the fallback flags to return to the default manuscript editor. The separate `WIDE_MANUSCRIPT_MERGE_TRIAL=1` flag also starts in the legacy editor and adds the [small merge trial action](#packaged-manuscript-merge-trial-macos). Neither flag changes File commands, the project format, or the native writer.

## Packaged acceptance checks

The [macOS walkthrough](change-log.md#first-desktop-project-workflow) verified drag, Save, and reopen in the default editor. It also checked saving confirmed text from a real input method without saving a canceled candidate. These checks do not cover every input method or platform.

To check composition, open a disposable project in the packaged app and select a macOS input source that offers text candidates, such as Japanese. Compose a candidate without confirming it. Check that project Save and Close do not run while composition is active. Confirm the candidate, then save and reopen. Check that the confirmed text appears once. Repeat with a canceled candidate and check that it is not saved.

1. **Prove the editing path first.** Use two chapters in one editable paginated surface. Scroll from the last page of one chapter into the next. Use mouse and keyboard selections across automatic page breaks and across the chapter boundary. Verify typing, cut, paste, deletion, Undo and Redo. Include a resize between actions. Check real text composition in a packaged WebView, not only synthetic browser events.
2. **Prove the merge on disk.** Test Backspace and Delete at the boundary, plus deletion and replacement of a range that includes it. Check that editing a title and deleting a page break do not merge chapters. Delete a boundary, Undo, Redo, Save, and reopen. Check the merged text, surviving formatting and explicit breaks, outline, visible files, index, and previous saved revision. Cover outside changes, interruption before and after publication, and edits arriving during Save.
3. **Verify the regular app workflow.** In a packaged desktop build, use **File → New Project**, write on the pages, add and jump to another chapter with **Project Outline**, and write in the manuscript. Save with **Cmd/Ctrl+S**, quit, and reopen through **File → Open Project**. Verify the order and text. Disable Project Outline and confirm the draft, project header, and File actions still work. The packaged app must pass this workflow without automated trials.
4. **Verify File on each desktop.** On macOS, confirm that the system menu works without an extra File toolbar. On Windows and Ubuntu, drag File from the top dock to a side dock and save from there. Confirm the project name and save status are still visible above the manuscript.
