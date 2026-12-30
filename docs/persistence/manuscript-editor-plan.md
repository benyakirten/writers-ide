# Editable manuscript in the main workspace

**Default desktop workflow.** **New Project** and **Open Project** open the paged editor with Git Undo. The project records your edits automatically. Reopen restores the last active revision, even if you did not update the ordinary project files. No launch flags or Git installation are needed.

## Write and navigate in one document

The app reads the outline and the first chapter at Open. Scroll to load neighboring chapters into the same editor. Select an entry in **Project Outline** to jump to it. A distant jump opens only that chapter and caches the bodies you have already opened. The editor uses fixed-size pages. It renders page contents near the viewport, at the selection, and where layout needs to measure them.

You can select and edit across chapter boundaries within the loaded window. The editor does not fetch unread chapters to complete an edit or selection. Loading chapters, navigation, and automatic layout do not record revisions.

## Merge chapters by deleting the boundary

A **chapter boundary** is the editable division between two adjacent chapters. It is distinct from the chapter title and from a page break. The next chapter starts on a new page. The boundary is not text and does not appear in exported content.

- Press **Backspace** immediately after the boundary or **Delete** immediately before it to remove the boundary. No separate command or confirmation is required.
- Deleting or replacing a selection that includes the boundary also removes it. Text within the selection is deleted or replaced as usual. Surviving text from the following chapter becomes part of the preceding chapter. Its formatting and any explicit page breaks outside the selection remain intact.
- The merged chapter retains the preceding chapter's identity. The following chapter no longer appears as a separate outline entry. **Undo** restores both chapters, their outline entries, and any text removed by that edit. **Redo** reapplies the edit.
- Editing a visible chapter title without removing the boundary does not merge chapters. Deleting an explicit page break does not merge chapters either. An automatic page break is a layout result, never a chapter boundary.

For example, place the caret at the end of Chapter 1 just before the boundary with Chapter 2. Press **Delete**. Chapter 2's surviving text now follows Chapter 1's text, and the outline shows one chapter in place of the two. Undo once to restore the two chapters. The same rule applies whether the boundary appears at a page edge or within the visible page layout.

**Deferred: Split Chapter at Caret.** A future command could move the text after the caret into a new chapter. This is separate from **Add Chapter**, which inserts a blank chapter after the current one. Splitting at the caret is outside the current project workflow.

## File menu and bundled tools

Open **Settings** above the docked toolbars or press **Cmd/Ctrl+,**. The macOS app menu also has **Settings…**. **General** shows options for the current project when available. **Plugins** is where you enable and disable bundled features.

On macOS, use **File** in the system menu bar. On Windows and Linux, including Ubuntu, **File** starts in a toolbar at the top left of the app window. The toolbar also appears on macOS if the app cannot connect to the system menu. Drag the toolbar by its grip to move it. If you remove or minimize it, select **Restore File Toolbar** in the main editor. Its position resets on launch. Moving it does not move the project header.

**New Project…** and **Open Project…** use the native folder picker. Use **Cmd/Ctrl+N** or **Cmd/Ctrl+O**. Close the current project before opening another. **Update Project Files** (`Cmd/Ctrl+S`) updates the ordinary project files. It is not needed to keep your writing. **Close Project** (`Cmd/Ctrl+K`) finishes recording pending changes. A recording error leaves the project open. **Check File Update** can confirm a file update with a missing reply.

**Project Outline** starts in the left dock and shows the open project's title. The bold chapter follows the top of the manuscript viewport. A progress bar and percentage show how far that position is through the chapter's laid-out pages. The outline keeps the highlighted chapter in view. Scrolling does not move the caret. Drag the toolbar grip to move the outline. Its **Project** menu shares the guarded Open and Close actions with **File**. Select a chapter to jump to it. Use **Add Chapter**, **Rename Chapter**, **Move Up**, and **Move Down** to organize the outline. Dragging chapter rows and extending a selection through unread chapters are not available in the paged editor.

**Basic Menu** provides formatting. **Revision History** opens in the right dock. Disabling Project Outline or Revision History hides its controls without closing the project or turning off Undo. The workspace owns the draft, file writes, and chapter actions. The tools do not expose a public project API.

## Return to the original paginated editor

The desktop workspace uses the original paginated view and Basic Menu. Each chapter starts on a new page. An explicit page break is authored content. A calculated page boundary is not. Window resizing changes the viewport, not the paper size. Making an explicit paper-size change undoable remains future work.

### Try the original paginator in the workspace

The opt-in macOS [Git history workspace trial](authored-project-history.md#try-the-copy-in-the-workspace) puts a disposable project copy in the central area of the existing workspace shell. Basic Menu uses the normal toolbar and docking controls. The workspace hosts the bundled Project Outline separately from the editor. Project Outline starts in the left dock. It stays visible before Open and after Close. Its Project menu opens or closes the disposable copy. Disabling the plugin does not replace the editor or reset the draft. This path does not replace the default editor.

One chapter is editable at a time. The next chapter's first page appears as a read-only preview below it. When a short chapter and the preview fit in the viewport, the writer can see the next chapter without scrolling. An explicit break ends the current page and puts following text on the next page. This trial does not put adjacent chapters on the same page or allow selections across chapters. It is not full manuscript parity.

The separate [continuous workspace mode](authored-project-history.md#try-the-continuous-paginated-draft) opens the copy in one editable paginated view. Chapter clicks move the caret and scroll it into view without replacing the editor. One **Record revision** action can capture verified edits in both chapters. Backspace or Delete at a divider merges the two chapters. Replacing or deleting a text range across one divider also merges them. The preceding chapter keeps its ID. Record captures the new outline and merged body. Undo revision restores both chapters. The trial supports [bounded Cut, Copy, and Paste](authored-project-history.md#try-the-clipboard-in-the-continuous-draft) in paragraphs. It still does not support chapter reordering, general rich clipboard content, or a replacement across more than one divider.

### Git workspace roadmap and remaining checks

The copy-based benchmarks compare storage and layout techniques with generated projects. The [browser performance guide](../browser-performance/context.md) keeps their run instructions and results separate from the shipping editor. The current desktop workflow and its remaining checks are described in the [Git Undo guide below](#git-undo-in-the-desktop-workspace).

#### Original editor parity

The desktop workspace uses the original page containers and the shared formatting toolbar. The browser tests still exercise earlier editor configurations with mocked storage. Those configurations are not available as desktop launch options.

#### Development-only paged chapter trial

The [browser comparison](../../e2e/local-project.test.ts) uses one chapter at a time and ProseMirror session Undo. Run `pnpm exec playwright test --config playwright.manuscript-pagination-trial.config.ts -g "original pages"` for the mocked native-bridge checks. This is not an alternate desktop editor.

##### Check the native macOS clipboard

Use the [system clipboard and input method walkthrough](#check-the-system-clipboard-and-input-method) for the current desktop workspace.

##### Development-only paged neighbor trial

The [browser comparison](../../e2e/local-project.test.ts) tests adding adjacent chapters with session Undo and a mocked Save command. The desktop editor uses adjacent loading with Git Undo instead.

<a name="development-only-git-undo-trial"></a>

## Git Undo in the desktop workspace

Launch the app normally, or run `pnpm dev:tauri` from the repository root during development. Git Undo is always active in desktop projects. Open a disposable copy for the following walkthrough.

1. Open Chapter 4 in Project Outline and type a word. Do not save. Select Chapter 12 directly. The editor records the pending edit before it opens Chapter 12. It does not read Chapters 5–11 to make that jump.
2. With Chapter 12 open, press `Cmd/Ctrl+Z`. Chapter 12 stays open. Press `Cmd/Ctrl+Shift+Z` or `Cmd/Ctrl+Y` to redo. Open Chapter 4 to check its text.
3. Undo the edit and type a different word. Open **Revision History** in the right dock. The graph shows both paths from the same parent. Select a revision to visit it. **Current** marks the revision in the editor. **Published** marks the revision from the last file update.
4. Choose **File → Update Project Files** or press `Cmd/Ctrl+S`. The command records pending edits, then writes the active revision to the ordinary files. A toast confirms a successful update. It does not create another Undo step. Undo waits for a file update already in progress. Visit a different revision, then close and reopen. The project opens at the active revision you visited. **Published** still marks the revision from the last file update.

Typing is recorded after 350 ms without edits, or after two seconds of continuous editing when no input method is composing text. Text typed immediately before or after Enter shares one Undo step with the break if the editor verifies the split. If you press Enter without nearby typing, the break records on its own. If the preceding text has already recorded, Enter does not reopen that revision. Chapter merges, cross-chapter replacements, and paragraph joins still record separately. A file update, Undo, a revision visit, and a chapter jump that replaces the editor finish recording pending verified changes. Selection, scrolling, chapter loading, and automatic reflow are not recorded. If a revision changes the loaded pages, the editor rebuilds the active chapter and restores the caret against the authored text. An unaffected mounted window keeps its selection and scroll position. New edit revisions store the caret positions before and after the edit in the commit message body. They are available for Undo and Redo after reopening.

**Jump to an adjacent chapter.** Choose it in Project Outline. It opens in the same editor and its opening stays in view as earlier pages reflow. The jump does not record a revision. If layout takes longer, **Catching up with document layout** appears above the pages. You can keep editing, scrolling, or using Project Outline without dismissing it.

**Jump to the beginning or end of the manuscript.** With the editor focused, press `Cmd+↑` to place the caret at the beginning of the first chapter and show its opening page. Press `Cmd+↓` to place the caret at the end of the final chapter. If layout is still pending, the editor prepares the last page without scrolling through the chapter and reveals it in one jump. If the destination is not already loaded, the editor opens it directly. It does not read intervening chapters. If the destination cannot be read, the current view and caret stay in place.

**Edit across several loaded chapters.** Load the chapters by scrolling or by opening each adjacent chapter in Project Outline. Select from a paragraph in the first chapter into a paragraph in a later chapter. You can select in either direction. Cut copies the selected rich text without the internal chapter boundaries. Cut, typing a replacement, and pasting supported text paragraphs keep the first chapter's ID. They join the surviving text and remove the later chapters in the selected range from the outline. One Undo restores those chapter IDs, bodies, and formatting. A Paste can keep bold and italic marks and add paragraph breaks. Endpoints inside headings and pasted headings or page breaks are refused without changing the draft. The editor does not load missing chapters to complete a selection or edit.

Normal Close and quit record pending edits without updating the ordinary project files. You do not need to update the files first, even if an update failed or its result is unknown. If recording fails, the project stays open. If a file update reply is lost, you can use **Check File Update** while the project is still open. It confirms only that attempt and does not retry the write. Open **Settings → General** to set the current project's automatic file update interval. The schedule is off by default and reopening restores your choice for this project. To try plugin-controlled timing, enable **Project File Update Scheduler** in **Settings → Plugins**. On that tab, check **Allow this plugin to update this project's files**. You can close Settings and keep editing. The plugin requests an update every five seconds. Disable the plugin or clear the checkbox to stop requests. Reopening requires fresh consent. See [project file updates](context.md#project-file-updates) for the checks shared by both schedules. Use **Preview** beside a revision to read its chapters without switching revisions or updating files. **Visit revision** switches the active revision.

The bundled **Revision History** plugin owns the dockable graph and its Preview and Visit controls. Disable it from **Settings → Plugins** without changing Undo, Redo, or the retained revisions. This plugin is separate from Commit History in the [copy trial](#try-the-original-paginator-in-the-workspace). Neither exposes a public history API. See [storage and failure rules](context.md#git-undo-in-the-paged-workspace-trial).

**Organize chapters.** Select a chapter in Project Outline. **Add Chapter** inserts a blank chapter after it. **Rename Chapter** changes the title. **Move Up** and **Move Down** change its position without changing its contents. Each change is a separate Undo step. Drag reorder is not available in this editor.

Run the Chromium and WebKit checks with `pnpm exec playwright test --config playwright.manuscript-pagination-trial.config.ts e2e/local-project-git-undo.test.ts`. These tests use the app route and mock native storage calls. The regular rendering option checks a Cut and Paste of 130 paragraphs across four chapters against exact clipboard payloads and recorded content. It also checks Undo and Redo. This uses synthetic clipboard events. The [wide edit benchmark](../browser-performance/context.md#measure-bulk-edits-and-writes-in-the-paged-git-undo-trial) covers up to sixteen loaded chapters. Native tests verify that updating files publishes the exact multi-chapter merge and that Undo after reopening restores the original chapters.

**Open follow-ups:** The owner confirmed the small and large macOS clipboard checks. The current editor still needs real input-method checks, wider desktop qualification, and clearer reporting when a file update was interrupted. Testing on the 8 GB target is separate work.

### Try the bounded page window

The bounded page window is always on in the desktop editor. The editor keeps loaded chapters in its document model. It renders text near the viewport and selection and when pagination needs to measure a page. Other pages keep their dimensions without mounting all their text.

1. Open several adjacent long chapters with Project Outline. Drag the scrollbar to a later page and back while pages fill in. Unfinished text should not spill onto other pages. Use the outline to return to an earlier chapter. Its opening should align at the top of the viewport, including for the last chapter. Drag the scrollbar after an outline jump while layout is still catching up. The editor should not pull you back to the opening.
2. Select across several loaded chapters and use Copy, Cut, or formatted Paste. Undo from the editor. Verify the restored text, formatting, and chapter order. A Cut entirely within one chapter is refused if the selection crosses an unrendered page. This prevents copying an incomplete range before deleting it.
3. Edit one paragraph, wait for it to record, then select text in a different paragraph of that chapter. Press `Cmd+Z` while the editor has focus. The unchanged selection should survive. Also try Undo and Redo with a caret in the edited paragraph. If only that paragraph changed, the caret should stay at the corresponding edit position. If a range in altered text cannot be restored, it collapses at the edit location.

4. Press Enter at the end or in the middle of a paragraph. Undo after the edit records. The caret should return to the split point. Try typing a few words and pressing Enter right away. One Undo should remove the new words and the break and put the caret back where you started typing. Try typing immediately after Enter as well. One Undo should remove the break and the new text, then return the caret to the split point.

5. Type across several new paragraphs before the edit records. Make one more edit after that. Press Undo twice quickly. Both edits should be undone in order, and the caret should return to the first edit's starting position. Redo should put it back after the restored edit.

Close and reopen after a recorded edit. Undo and Redo can still use the caret positions stored with the edit. For revisions without usable positions, the editor tries to restore the caret from the text near the edit.

Browser tests cover the viewport, wide Copy and Cut, authored record requests, and restored selections with mocked native storage. The unbounded renderer remains only a browser comparison.

### Check the system clipboard and input method

From the repository root, generate two disposable projects with the native writer:

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --release --lib \
  local_project::storage::tests::desktop_clipboard_fixture::prepare_git_undo_clipboard_projects \
  -- --exact --ignored --nocapture --test-threads=1
```

The command prints the folder containing **Clipboard Check** and **Clipboard Stress**. It creates both from generated text and does not open an existing manuscript. Launch with `pnpm dev:tauri`. In the project picker on macOS, press `Cmd+Shift+G` to go to the printed folder, then open **Clipboard Check**. You can remove the generated folder after closing both projects.

1. Load Chapters 1–4 in the same view by choosing each next chapter in Project Outline. Place the caret just after `indigo` in Chapter 4. Scroll back to Chapter 1 without clicking the outline. Hold Shift and click just before `orange`. The selection should contain `orange`, `violet`, `green`, and `indigo`, in that order. It must not include either `KEEP` label.
2. Press `Cmd+X`. Paste into a blank rich-text TextEdit document. Expect four paragraphs. `orange` and `green` should be bold. `violet` and `indigo` should be italic. In Writer's IDE only Chapters 1 and 5 should remain, with `KEEP LEFT` and `KEEP RIGHT` joined in Chapter 1. The explicit break before `AFTER BREAK` should remain. Undo once to restore Chapters 2–4. Load them again before selecting across them.
3. Copy two rich-text paragraphs from TextEdit. Use bold on a word in the first paragraph and italic on a word in the second. Select the same range in Writer's IDE and use ordinary `Cmd+V`, not Paste and Match Style. Verify the marks and the paragraph break. Update the project files, close, and reopen. The merged Chapter 1 and untouched Chapter 5 should remain. Undo should restore the original outline and text.
4. With a real input method, compose a candidate in an ordinary paragraph. Check whether Update Project Files and Undo act while the candidate is still active. Confirm one candidate and cancel a second. Check that the confirmed text appears once in a recorded revision and the canceled text is absent. The browser regression exercises these rules with simulated composition. Only the desktop check covers the system input method.
5. To check a visibly large Cut or Paste, open **Clipboard Stress**. Load Chapters 1–16 in order. Use the `KEEP LEFT` and `KEEP RIGHT` labels as the selection endpoints. Report any pause, lost formatting, extra deletion, or verification message. This is a manual responsiveness check, not a timing benchmark.

The two projects have been generated and verified after reopening through native storage. The owner confirmed **Clipboard Check** and the large system clipboard round trip on macOS. The larger browser regression uses a different generated project and does not exercise the system clipboard. The system input-method check remains open.

### Qualify the packaged Git Undo workspace

From the repository root on macOS, build a separate local debug app. This bundle uses the same editor as a release build. It has its own app identifier.

```sh
pnpm exec tauri build --debug \
  --config '{"productName":"WIDE Git Undo Qualification","identifier":"com.writers-ide.git-undo-qualification"}' \
  --bundles app --no-sign --ci
'./src-tauri/target/debug/bundle/macos/WIDE Git Undo Qualification.app/Contents/MacOS/writers-ide'
```

Generate fresh projects with the [fixture command above](#check-the-system-clipboard-and-input-method). Open them in the qualification app. Confirm the project title appears in Project Outline and the editor displays pages before testing. Use a fresh disposable project for each interruption. Leave automatic file updates off.

1. For a recording check, edit a generated chapter. Force-quit only the qualification app immediately after editing. Reopen the same project. This may miss the recording window. Use the native subprocess tests below to exercise exact stop points. Check the active revision and preview the retained edit if it exists. Verify that ordinary files still represent the published revision.
2. For a file update check, wait for the edit to record. Choose **Update Project Files** and force-quit only the qualification app while the update is running. Reopen the same project. Check the active and published revisions separately. Inspect the ordinary chapter files, Git index, and any leftover locks before attempting another update. Keep that folder for diagnosis; do not remove locks or repair the files during the check. The status text does not identify the exact point where the process stopped.
3. With a fresh project, run the larger system clipboard and real input-method checks above. For memory, record the app and its WebKit content process before Open, after loading adjacent chapters, after a cached jump, and after Close. Record the host RAM and the rendering mode. A sample of the app process alone does not include WebKit content memory.

Native subprocess tests cover precise stop points that are hard to hit in the UI. A stopped file update can leave the active revision readable while the visible files or index lag behind `main`. Reopen does not repair that folder. Neither the subprocess tests nor this walkthrough qualify power-loss recovery.

### Development-only workspace pagination trial

The [browser comparison](../../e2e/local-project.test.ts) measures visual page gaps with mocked storage. Run it through `playwright.manuscript-pagination-trial.config.ts`. This comparison is no longer a desktop launch option.

## Save authored content, not page layout

The authored manuscript contains the text, formatting, chapter structure, and explicit page breaks. The editor verifies that the page model still represents that content before recording an edit. Automatic page breaks do not enter the revision. The [prior save-source experiments](authored-content.md#next-decision-where-saved-chapters-come-from) explain why reading the displayed page structure alone is not enough.

### Native merge-save support

The editor records the merged chapter body, the changed outline, and the IDs of the removed chapters in one revision. The [native writer](../../src-tauri/src/local_project/storage.rs) checks that the declared removals match the outline changes. Earlier revisions still contain the original chapter bodies and IDs. Undo can restore them after reopening.

Recording the merge does not remove ordinary chapter files. **Update Project Files** publishes the active revision. If a file update is interrupted, reopening does not repair the ordinary files or the index. See [project file updates](context.md#project-file-updates) for what the update writes.

### Packaged manuscript merge trial (macOS)

The old two-chapter merge mode is not a desktop launch option. The [browser workspace tests](../../e2e/local-project.test.ts) still exercise its measured gap and Save capture with a mocked desktop bridge. The current editor supports chapter merge directly. See [Merge chapters by deleting the boundary](#merge-chapters-by-deleting-the-boundary).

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

The [incremental browser comparison](#incremental-projects-workspace) uses one editor for a run of adjacent chapters. This keeps nearby text in one editing surface without reading the entire manuscript at Open. Loaded text is not unloaded from the active editor. A later design must preserve dirty drafts and any text needed by the active selection, composition, or Undo before it can safely unload content. The [browser fixture](#current-incremental-browser-fixture) shares the editor and can hold or fail chapter reads without writing to disk.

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

In the incremental browser comparison, select a chapter and choose **Move Up** or **Move Down** to move it one row. You can also drag the handle beside any chapter title. Blue rectangles appear only while dragging. They mark valid insertion points and take up space between rows. Hovering over one animates its height and shifts the nearby rows, not the manuscript. Reduced-motion settings turn off the transition. Drop on the rectangle or on the corresponding half of a chapter row. Click the title itself to jump or Shift-click to extend a text selection.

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

These checks cover selective reads, scroll stability, and the amount of measurement code that runs per frame. The [manuscript workspace benchmark](../browser-performance/context.md#manuscript-workspace-benchmark) also measures open, typing, memory growth, jumps, and a move in a generated 64-chapter book. It uses the earlier incremental editor with a mocked desktop bridge. A [matched jump comparison](../browser-performance/context.md#compare-two-distant-jump-paths) measures a destination-only jump and a jump that keeps the intervening chapters for history. A separate [two-window prototype](../browser-performance/context.md#prototype-load-two-chapter-windows) measures what changes if the editor delays loading the chapters between the source and destination. The [packaged macOS comparison](../browser-performance/context.md#run-the-same-comparison-in-packaged-macos-webkit) repeats the prototype with real saved chapter reads. That fixture loads the intervening span when it needs to preserve history. The [packaged bulk-edit benchmark](../browser-performance/context.md#measure-a-wide-selection-and-bulk-delete-in-the-packaged-editor) measures loading a wide selection separately from Delete, Undo, and Redo. These benchmarks do not establish rules for unloading chapters or performance on the 8 GB baseline.

### Current incremental browser fixture

The [incremental fixture](../../e2e/fixtures/word-processing/IncrementalManuscriptFixture.svelte) starts at Chapter 2 of an 18-chapter outline. It uses generated bodies and can hold or fail a read. A plain outline click reads the destination only when there are no edits or history to keep. Otherwise it loads the missing span while keeping the current editor. Shift-click also loads the missing range, in either direction, with one read in flight. It adds the adjacent text to the same editor and installs the selection only after all required reads complete. A wheel or trackpad gesture near either end requests the previous or next chapter. At the last text position, Shift+Right Arrow also requests the next chapter without extending through unloaded text.

The [browser tests](../../e2e/word-processing-incremental-manuscript.test.ts) check the exact requests, preservation of live drafts and Undo, and a stable scroll offset when the next chapter arrives. They verify that keyboard editing is blocked during a held range and does not run later. A newer jump supersedes a held request. A failed read leaves the original selection. Once a wide range is ready, its replacement is one Undo action. The fixture's **Capture Save** control reports the outline, changed bodies, and explicitly retired chapters without writing to disk. The tests check that unread chapters remain in the captured outline.

The base mode is unpaginated. The fixture supplies generated chapter bodies in place of the native reader. It does not export a plugin API. It tests wheel gestures in both directions and a forward keyboard gesture at an unread edge. It does not test drag selection through unloaded text. It does not unload bodies or keep separate editor states for distant ranges. Native text composition and large manuscript performance are not qualified here.

### Nearby page layout in the browser fixture

The `/?case=paginated-incremental-manuscript` mode uses the same editor and generated outline. It measures paragraphs in the viewport and within 64 pixels above or below it. The [layout controller](../../src/lib/editor/local-project/nearby-manuscript-layout.ts) processes at most two candidates per animation frame. It measures at most 512 UTF-16 code units in a paragraph and leaves larger paragraphs in continuous flow. The measured gap uses the same single-break decoration as the desktop merge trial. Applying gaps preserves the screen position of visible text by adjusting the scroll offset. It does not edit the document.

The [browser tests](../../e2e/word-processing-incremental-manuscript.test.ts) select across chapters 2 through 15 without measuring every paragraph. They scroll to a previously unmeasured paragraph and check that it gains a gap without a visible jump. They hold a measured batch, resize or type, then release it and check that the old result is discarded. The selected range stays editable. Undo restores the edited text and selection, and the Save capture still omits layout data.

This mode can draw at most one gap per measured paragraph. It does not calculate continuous page numbers or paginate a whole book. It observes the loaded paragraphs and keeps their DOM in the single editor, even where it does not measure a gap. The tests limit calls made by the measurement code, not the browser's own work or memory use. The same code runs in the incremental comparison. Browser results do not establish manuscript-scale performance or verify packaged behavior.

### Incremental Projects workspace

The [browser tests](../../e2e/local-project.test.ts) exercise the earlier continuous editor with mocked storage. The incremental layout and drag-reorder comparisons remain available to tests. They are not alternate desktop launch modes.

### Legacy chapter editor fallback

The single-chapter editor and read-only preview remain in browser comparisons only. Desktop projects open the paged Git Undo editor.

## Packaged acceptance checks

Use the [qualification walkthrough](#qualify-the-packaged-git-undo-workspace) to start from a generated project. Verify that the editor opens without flags and that **Update Project Files** is available through the native File menu or toolbar. Check that Close and Reopen restore the active revision independently of the last file update. Check formatting, chapter navigation, and Undo or Redo in the packaged app. The browser tests use a mocked desktop bridge and cannot verify the native picker or input method.
