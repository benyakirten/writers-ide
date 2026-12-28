# Authored project history experiment

This fixture tests whether one project history entry can reverse an editor change and a change outside the editor. It uses a chapter and project-owned notes kept in memory. It does not use the app's undo stack, the SQLite fixture, or an external plugin. It does not implement durable branches.

## Project ownership

Writer's IDE owns the order and meaning of project history. A text edit, a project organization change, or a change to plugin-owned project data can be the last action on the active branch. The focused editor or panel does not own a second competing history. Writer's IDE can reuse ProseMirror's text edits and position mapping without delegating project-wide Undo to it.

Project-owned data can participate in history. An external side effect, such as a message sent to a remote service, cannot generally be reversed by restoring project data. This experiment makes no plugin contract or permissions decision. It also does not choose the eventual record format for history.

## How the experiment works

1. The [history fixture](../../e2e/fixtures/word-processing/authored-project-history.ts) owns an authored ProseMirror document, a list of notes and an authored selection. The document uses one initial page because the current schema requires pages. It contains no calculated page splits. ProseMirror applies the text operation to that document, but its history plugin is not used.
2. The [browser view](../../e2e/fixtures/word-processing/AuthoredProjectHistoryFixture.svelte) renders a separate projection. It is read-only except during a bounded keyboard trial. It uses [real DOM measurement and fixture-only pagination transactions](../../e2e/fixtures/word-processing/measured-marker-layout.ts) to make visible pages. The markers from the [earlier experiment](pagination-provenance-design.md) identify which fragments came from the same paragraph.
3. The browser control selects text across a measured boundary. The history fixture first verifies that the projected blocks match the authored document. It maps both endpoints to their offsets in one logical paragraph. The mapping counts ProseMirror content positions, including inline objects, rather than using character counts from visible text. Stale projections, unknown endpoints, selections containing only a page wrapper and selections spanning different logical blocks are refused.
4. **Replace and add linked note** changes the authored text, marks the replacement as a reference to the new note, and stores the note. The fixture records one before-and-after entry for the two changes. A validation failure leaves both parts unchanged. A note-only action uses the same history without changing the authored document.
5. Undo restores both the original writing and the note list, along with the original authored selection. Redo restores the replacement, note and caret. Each time writing changes, the view starts from the authored document and measures a new layout. A width change can rebuild that projection without adding an undo entry.

## What the comparison shows

The [browser scenario](../../e2e/word-processing-authored-project-history.test.ts) selects one logical paragraph across two pages, creates a linked note, and invokes Undo from the notes panel. It checks that the original text and reverse selection return and that the note is removed. It then narrows the page before Redo. The restored text, note and caret match the authored history, while the view has more pages. A second case undoes and redoes only a note while leaving the editor document and selection intact. The [model tests](../../src/lib/testing/authored-project-history.test.ts) exercise different split positions, inline objects, validation failures and one-entry Undo and Redo.

The [marker repair approach](pagination-provenance-design.md#undo-repair-experiment) keeps the paginated document as the one history edits. Its verified Undo patterns preserve the existing editor flow, but a cross-page replacement can consume a layout boundary and leave an orphaned marker. The project-owned experiment handles the paired text and note change without repairing that history event. It pays for this by mapping the selection, checking the projection against the authored document, and rebuilding the view. Its save source would not need to reconstruct authored text from that view. Its editing controls still need a way to map positions from the view. The separate [two-paragraph comparison](authored-content.md#two-paragraph-save-source-comparison) tests a bounded replacement between adjacent logical paragraphs. A [separate paste comparison](authored-content.md#rich-text-paste-across-the-same-boundary) maps the same endpoints to insert a parsed two-paragraph HTML fragment. The original text-and-note and keyboard trials still use the one-paragraph rule.

The in-memory before-and-after entries cover one undo path only. They are not a recommendation for durable history, memory use, or the public plugin API.

## Real keyboard replacement and layout work

**Try keyboard replacement** makes the projection editable for one trial and sets the same reverse selection across a measured page boundary. The browser test then presses a real `x` key. ProseMirror calls its public `handleTextInput` hook. The fixture accepts a single printable ASCII character only when the hook's range matches the view's selected range and the editor is not composing. The project maps the selection and calls ProseMirror's `insertText` on the authored document. It does not apply the equivalent change to the paginated document first. ProseMirror inherits the authored bold mark. The history entry leaves the notes alone and restores the selection on Undo and the caret on Redo.

The trial programs the initial selection. It does not test how a writer drags or moves a selection across pages. Separate [mouse-selection](authored-content.md#mouse-selection-across-the-displayed-pages) and [keyboard-selection](authored-content.md#keyboard-selection-across-the-displayed-pages) tests cover one range in the two-paragraph fixture. It also does not qualify general typing, IME, paste, or editing several logical blocks. If the view sends a document change that does not use the supported input route, the fixture reports that result and restores the authored projection. It does not invent a matching authored edit.

The [measured layout helper](../../e2e/fixtures/word-processing/measured-marker-layout.ts) counts pages visited for layout and the layout transactions it applies. The view counts page DOM elements that survive by identity. This does not count reuse of every descendant. A local timed phase starts before updating the view from authored content and ends after measuring and projecting the selection. It does not include browser paint. The authored operation and its mapping have a separate timing.

In the tested four-page chapter, both Chromium and WebKit visited all four pages and applied three layout transactions for one character. One page wrapper kept its identity. The last page after an explicit break had unchanged model content, but its wrapper was replaced. The [tests](../../e2e/word-processing-authored-project-history.test.ts) attach these counters and local timings. The counts describe the current full rebuild, not the amount of work an incremental projector must do or a latency benchmark.

## Reuse after an explicit break

The optional **Reuse pages after the explicit break** mode compares the full rebuild with reusing the later pages. The [prefix planner](../../e2e/fixtures/word-processing/prefix-projection-plan.ts) requires the same width, an existing projection that matches the previous authored state, a first explicit break at the end of a page, and the same authored blocks after it. If any condition fails, the fixture rebuilds the whole projection. A width change therefore triggers a full rebuild. Width is the only changing geometry input in this fixture. The check does not establish reuse rules for changing margins, fonts, assets, or renderer settings.

When eligible, the fixture replaces the leading pages with the new authored blocks through the break. It measures only through that break and checks that the retained pages are still the same model nodes. It then maps the authored selection back into the resulting layout. The [model tests](../../src/lib/testing/prefix-projection-plan.test.ts) retain two later pages by identity and exercise refusal cases. The browser test retains one later page and checks the DOM element itself through the edit and Undo. After a width change forces a full rebuild, Redo can reuse the later page at the new width.

Both Chromium and WebKit reported these counts for the same four-page keyboard replacement:

| Work or result                                      | Full rebuild | Prefix rebuild |
| --------------------------------------------------- | ------------ | -------------- |
| Pages visited by the pagination pass                | 4            | 3              |
| Pagination transactions                             | 3            | 2              |
| Page wrappers that kept their DOM identity          | 1            | 2              |
| Unchanged page after the break kept its DOM wrapper | No           | Yes            |

The pagination transaction count does not include the initial replacement of the prefix. Selection mapping and reuse validation still compare whole documents. The browser may still lay out the retained elements as they move, and the test reads their bounds to check for overflow. The result shows less work in this pagination pass, not a measured speedup or a general incremental layout policy.

Reuse without a whole-document comparison is still open. The [end-to-end project session fixture](project-session-design.md) uses the full projection to isolate editing, history and save ownership. Further reuse experiments can test several pages after an explicit break without assuming every automatic boundary is safe.

## Git snapshot prototype

The opt-in macOS prototype loads two generated chapters, one at a time, in the original marked paginated editor. It stores both authored chapter bodies and the outline title in one Git commit. Editing either chapter or renaming the outline uses the same kind of revision. History restores the whole snapshot without looking up an edit type or running a special inverse action. Layout pages and fragment markers are rebuilt, not stored. The temporary repository uses embedded Git and has no working tree. This generated mode does not open real projects. The [copy trial](#try-history-on-a-copy-of-a-saved-wide-project) below accepts saved WIDE projects without editing the original.

Use **Chapter 1** and **Chapter 2** to switch between chapter drafts without recording a revision. **Record revision** captures both bodies and the outline title together. **Undo revision** restores the parent commit. The **Retained revisions** tree shows each revision below the one it was recorded from. If B and C both started from A, they appear at the same indentation level under A. Choose any revision in the tree to make it **Current**. The **Saved** badge stays on the point that will open next time. The line above the tree shows where the next recording will start. **Save revision** marks the selected point for the next reopen. It does not remove alternates. **Reopen saved revision** reads that pointer from a fresh repository handle and remounts the editor. Moving the current revision does not change which one was saved. Record an edit first if you want to keep it. Save and navigation refuse when unrecorded edits are present or when the encoder cannot verify the capture.

The prototype tests ordinary text insertion and one verified replacement across a split heading. It reuses the [bounded heading repair](pagination-provenance-design.md#cross-page-heading-replacement-probe) before capture. It does not replay ProseMirror Undo to restore a commit, so it does not need to repair that heading for Undo or a branch switch. The generated editor mode does not qualify paste, input method composition, cross-chapter edits, or general formatting. The copy mode supports the bounded paste described below. It restores chapter text and the outline title, not the exact caret or selection. The interactive trial owns a disposable repository and removes it when its window closes. The separate restart check keeps its generated repository between two app processes and removes it when the runner finishes. Neither mode changes the regular editor, production Save, or the project format.

### Try the prototype

From the repository root, build the [separate benchmark bundle](../browser-performance/context.md#run-the-same-comparison-in-packaged-macos-webkit), then open its foreground history trial. This command requires a logged-in macOS desktop:

```sh
open -n --env WIDE_MANUSCRIPT_BENCHMARK_STRATEGY=git-history-trial \
  -a "$PWD/src-tauri/target/release/bundle/macos/WIDE Manuscript Benchmark.app"
```

1. In **Chapter 1**, choose **Select across marked boundary** and type a short replacement. Switch to **Chapter 2** and do the same. Change **Outline title** to `Outline B`, then choose **Record revision** once.
2. Choose **Undo revision**. Both chapters and the outline title return to their original state. Make a different edit in Chapter 2, change the outline title to `Outline C`, then choose **Record revision**.
3. Pick `Outline B` from **Retained revisions**. Choose **Save revision**, then visit `Outline C`.
4. Choose **Reopen saved revision**. B returns, and all three revisions remain listed.

### Verify a full app restart

Build the same release bundle, then run this from the repository root with the desktop unlocked:

```sh
node tooling/manuscript-native-benchmark.mjs --restart-history --rounds 3
```

For each round the runner creates a private temporary directory. It launches the first app process, which applies synthetic text replacements through the paginated editor in both chapters. The app records B, undoes to A, and records a different edit as C. It returns to B, saves, visits C without saving, and quits. A second app process opens the same generated repository. It must start at B with both edits, then revisit A, C, and B. The check verifies the rendered chapter bodies, explicit breaks, and unchanged saved pointer. The runner compares the revision IDs and requires different process IDs. It writes a `restart-report.json` under `test-results/manuscript-native-*` before reporting success.

No project path is accepted from the WebView. The native trial only reopens a marked repository in the runner's private temporary directory. The regular app cannot use these commands. Use `git-history-trial-check` in place of `git-history-trial` in the `open` command for a self-check that reopens within a single process. The browser test separately uses real keyboard input with mocked native commands. Native tests stop a child process after preparing, retaining, or saving a revision. Neither the restart check nor those controlled exits simulate arbitrary crashes or power loss.

#### Repeat the restart through the continuous workspace

Use the same benchmark bundle and run this from the repository root:

```sh
node tooling/manuscript-native-benchmark.mjs --restart-workspace-history --rounds 3
```

Add `--debug` if you built the debug bundle. This check uses the continuous paginated editor and the docked **Commit History** graph. The first process records B and C from A. It saves at B and exits from C. The second process opens at B. It checks that both edited chapter bodies, the renamed chapter, formatting, and explicit breaks survived. It verifies the graph's parent links and **Current** and **Saved** labels, then selects A, C, and B through the graph.

The runner compares the retained IDs and requires distinct process IDs. It writes the reports and per-process logs under `test-results/manuscript-native-*`. Each round uses a new generated repository. The runner removes it when the round ends. No project picker is used and no existing manuscript is touched. This is a normal process-exit check, not a crash recovery test. Interactive copies are still deleted when they close.

For timing and scale rather than restart correctness, run the [continuous workspace benchmark](../browser-performance/context.md#scale-the-continuous-git-history-workspace) with the same bundle. It uses generated manuscripts and reports Git snapshot work separately from editor pagination. Use the [cooperative Open comparison](../browser-performance/context.md#compare-synchronous-and-cooperative-open) to test spreading the opening layout work across frames. This prototype does not run on interactive copies.

### Try history on a copy of a saved WIDE project

Build the [separate macOS release bundle](../browser-performance/context.md#run-the-same-comparison-in-packaged-macos-webkit). Run from the repository root in a logged-in macOS desktop session:

```sh
open -n --env WIDE_MANUSCRIPT_BENCHMARK_STRATEGY=git-history-copy \
  -a "$PWD/src-tauri/target/release/bundle/macos/WIDE Manuscript Benchmark.app"
```

1. Choose **Choose saved WIDE project…** and select a project folder created by the regular app. The native code reads the saved commit and creates a private temporary Git repository. It does not take the original's writer lease, copy visible uncommitted edits, or copy earlier revisions. The trial starts its own history with that saved snapshot.
2. Choose a chapter from **Chapter outline** and type in its paginated editor. To try an outline change, edit **Chapter title** or move the selected chapter up or down. The copy preserves chapter identities across a move. Choose **Record revision** to capture the pending changes together.
3. Choose **Undo revision** to restore the parent snapshot. Record a different edit, visit the previous revision from the list, and choose **Save revision**. **Reopen saved revision** returns to that point without removing the alternate.

The trial supports up to 16 chapters, 128 KiB of JSON per chapter, and 512 KiB of chapter JSON in total. It accepts plain-text changes within a text block, the verified cross-page heading replacement, and the bounded paste described below. It does not qualify general clipboard content, text composition, other cross-page replacements, adding or deleting chapters, or cross-chapter editing. The original paginator still moves and splits blocks for display. Before recording, the trial compares the chapter recovered after reflow with the expected authored edit. It also refuses a document change outside the verified input path. A refusal leaves the draft visible and writes no revision. Unchanged chapter bodies keep their saved bytes, even when their outline positions change.

**Save revision** only moves the saved pointer in the copy. It does not update the original or export visible project files. **Reopen saved revision** remounts the copy in the same window. Closing the window deletes the copy, including its saved revision. This trial does not replace the default project editor or Save.

#### Paste two formatted paragraphs across a page boundary

In the copy editor, select text from one paragraph into the next logical paragraph on a different page. The two paragraphs must be adjacent in the authored chapter. Do not select across an explicit page break. Paste two HTML paragraphs with plain, bold, or italic text. The trial uses the project format's default paragraph style. It does not import custom paragraph alignment or indentation.

The trial checks that the browser and editor agree on the selection. It applies the paste to the chapter without automatic page splits, then runs the original paginator and checks the rendered model against the expected authored chapter. An unsupported paste leaves the draft unchanged. If the check after reflow fails, the trial leaves the resulting draft visible and refuses to record it. **Record revision** remains explicit.

To check the result, record the paste, undo it, select the paste revision, then save and reopen it. The packaged self-check does this with a programmatic HTML paste and verifies the exact chapter, including its bold and italic text and the explicit break beyond the selection. It does not test the macOS system clipboard.

`git-history-copy-check` runs a packaged self-check with a generated project created through the regular WIDE storage writer. It verifies capture, outline changes, branch visits, and Save and reopen through the copy path. The interactive chooser is separate. Native tests also check that the source main ref, outline, and a visible chapter file with uncommitted changes are not modified.

#### Try the copy in the workspace

Build the same macOS benchmark bundle and launch this separate mode:

```sh
open -n --env WIDE_MANUSCRIPT_BENCHMARK_STRATEGY=git-history-workspace \
  -a "$PWD/src-tauri/target/release/bundle/macos/WIDE Manuscript Benchmark.app"
```

In the left sidebar, choose **Project → Open Project…** and select a saved WIDE project. The app opens a disposable copy. The workspace uses the normal dock targets and hosts the bundled Basic Menu and Project Outline. Use Project Outline to choose the chapter you want to edit. The next chapter's first page appears below as a read-only preview. Choose **Edit** above that preview to switch to it. If both pages fit, you do not need to scroll to see the next chapter. The trial does not support editing both at once or selecting across chapters. It uses fixed trial page dimensions and bounded passes through the original paginator, not the normal workspace pagination queue.

Drag Basic Menu by its grip to move it. The editor remains mounted. Bold and italic text can be captured when the trial verifies the change. Formatting that the project format cannot represent still blocks recording. The history controls work as in the standalone copy mode. **Record revision** remains explicit, and **Save revision** only sets the saved point in the disposable copy. **Project → Close Project** deletes the copy and its history without closing the workspace. If there are unsaved edits, choose **Stay Open** or **Discard Unsaved Edits**. After Close, the sidebar says **No project loaded**. You can open a fresh copy in the same window. Closing the window also deletes the copy. Neither the production Save command nor the original project is used for writes.

Use **Plugins** to disable or re-enable Project Outline while a copy is open. The same editor, draft, and revision history remain in place. If you click **Plugins** while editing, closing the manager returns focus to the editor at the same caret.

`git-history-workspace-check` runs the packaged paste, Record, Undo, Save, and Reopen check inside this workspace against embedded Git. The browser checks also verify that the next chapter is visible at the top of the scroll area, an explicit break starts the next page, and dragging Basic Menu preserves the mounted editor and its draft. These checks are not a manual walkthrough with a user-selected project.

#### Use the Commit History graph

In either workspace copy mode, **Commit History** starts in the right dock. Drag its grip to another edge, or drop it over the writing area to float it. In a shallow top or bottom bar, scroll the graph to see the remaining revisions. Dock placement resets when you relaunch the trial. Each dot is one retained revision. The lines connect revisions to their parents. Children appear above their parents. Independent branches use different columns. Each row shows a label and short commit ID. **Current** marks the editor's revision. **Saved** marks the revision that **Reopen saved revision** selects. The panel also names the parent of the next recording.

1. Start at A. Make an edit and choose **Record revision** to create B.
2. In the graph, select A. Make a different edit and record C. Both B and C should connect to A.
3. Select B and choose **Save revision**. Visit C, then choose **Reopen saved revision**. The editor should return to B. A and C should still be selectable.
4. Make an unrecorded edit and try visiting another revision. The workspace refuses the visit until you record the edit. Your current draft and saved pointer stay in place.

Use **Plugins** to disable or re-enable Commit History independently of Project Outline. This hides or restores the graph at its current placement without changing the trial copy, draft, or revision history. The graph shows only the copy's retained revisions, not the original project's prior history. Do not close the copy during this check. Closing deletes it and its revisions.

#### Try the continuous paginated draft

Use the same macOS benchmark bundle with `git-history-workspace-contiguous` instead of `git-history-workspace`. Choose a saved project with at least two chapters. Edit text in both chapters. Use **Project Outline** to jump between them in the same editor. The outline focuses the editor and scrolls the new caret into view so you can resume typing. Choose **Record revision** once. **Undo revision** restores both original bodies. Select the recorded revision to restore both edits.

This mode uses one editable view and the original paginator. A divider identifies where the next chapter starts. It is not an explicit page break. **Record revision** verifies the live draft and extracts the chapter bodies without running pagination. It preserves formatting and explicit page breaks. It does not include dividers, automatic breaks, or layout-only blanks. If the trial cannot verify the draft, it leaves the editor unchanged and writes no revision. **Save revision** checks for unrecorded edits and marks the current revision saved without paginating. The original project stays untouched. The trial uses the existing paginator to open a revision. To switch revisions, it first reads the target from Git without changing **Current**. It verifies the target in a hidden, read-only editor. Only a verified target can become **Current**. If reading or layout fails before confirmation, the original editor, caret, and **Current** and **Saved** labels stay in place. You can retry the switch. If the native reply is lost, the trial checks which revision is current before enabling edits. If that check also fails, quit and reopen the trial. The saved revision does not change during a switch.

To merge two adjacent chapters, put the caret just after their divider and press **Backspace**. You can also put it just before the divider and press **Delete**. Both keep the two paragraphs in the preceding chapter. To replace a range instead, select from one paragraph into a paragraph in the next chapter, across one divider. Type plain text or press **Delete** to remove the selection. The outline updates when the edit succeeds. The trial keeps the preceding chapter's ID and title.

Choose **Record revision** before saving or visiting another revision. **Undo revision** restores both chapters. Selecting the merge revision restores the merged chapter. **Save revision** and **Reopen saved revision** can verify this without closing the disposable copy. The native trial checks that the record omits exactly the chapter IDs declared as retired. It does not retire files in the original project. The continuous mode does not yet support chapter reordering or replacing a range across more than one divider. See the [remaining checks](manuscript-editor-plan.md#git-workspace-roadmap-and-remaining-checks).

#### Try the clipboard in the continuous draft

Use **Cmd+C**, **Cmd+X**, and **Cmd+V** in the macOS benchmark. The **Edit** menu also offers **Copy**, **Cut**, **Paste**, and **Select All**. Editing commands use the focused WebView. The trial does not add a clipboard permission to any plugin.

1. Select text within a paragraph that wraps across pages. Copy it and paste it into a paragraph. The automatic page break should not add a paragraph break to the pasted text.
2. In a copy where the selected range does not contain a heading, select from one paragraph into a paragraph in the next chapter, across one divider. Cut the selection. The chapters merge, just as they do when you delete that selection. Paste at the caret. The text returns, but the chapter divider does not. **Record revision** captures the result. **Undo revision** restores the previous recorded chapters.

The continuous trial accepts plain paragraphs and bold or italic text. It preserves explicit page breaks in supported rich clipboard content. It does not copy automatic page breaks or chapter dividers. It refuses unsupported clipboard blocks or marks rather than applying an unverified edit. For example, if the next chapter begins with a heading inside the range, Copy and Cut refuse the selection and leave the clipboard and draft unchanged. Keyboard deletion or typing over the same selection can still merge the chapters when both ends of the selection are in paragraphs. The browser checks send clipboard events with test data. They do not exercise the macOS clipboard, keyboard shortcuts, or context menu.

For a repeatable native clipboard check in the viewport-restart prototype, use the [generated two-chapter fixture](../browser-performance/context.md#check-the-macos-clipboard-across-an-automatic-page-boundary). It selects a known range across an automatic page boundary and leaves Record and Undo available. It does not read or change a saved project.

#### Try text composition in the continuous draft

On macOS, switch to an input source that offers candidates, such as Japanese Romaji. Open a disposable project copy in the continuous workspace. Put the caret inside a displayed paragraph. You can also select text within that paragraph. Do not start with a selection across pages or chapter dividers.

1. Compose a candidate and confirm it. Check that the text appears once. Choose **Record revision**, then **Undo revision**. Visit the new revision again and check that it restores the confirmed text once.
2. Compose another candidate and cancel it with your input method's cancellation key. Check that the original text is unchanged. For an extra check, start by selecting a word. Canceling should keep the selected word.
3. While a candidate is active, try **Record revision** or selecting an older revision. The trial blocks the action if composition has not finished. A mouse click may confirm or cancel the candidate before the command reaches the app. The trial does not queue a blocked action. Try it again after composition finishes.

The trial verifies the final text against the selection at composition start before allowing it into a revision. An unsupported or unverified composition restores the earlier draft. The browser checks use synthetic composition events and Chromium's input driver. They do not use a macOS input source.

## Run the evidence

From the repository root:

```sh
pnpm exec vitest run src/lib/testing/authored-project-history.test.ts
pnpm test:word-processing e2e/word-processing-authored-project-history.test.ts
```

On the dedicated word-processing fixture server, open `/?case=authored-project-history`. Select **Select across an automatic page boundary**, then **Replace and add linked note**. Undo, select **Use narrower pages**, then Redo. For the keyboard trial, select **Try keyboard replacement** and press `x`. Repeat with **Reuse pages after the explicit break** enabled for the prefix path. The **Inspect project history** output shows whether the hook accepted the key, which projection path ran, pages visited, and page wrappers retained. The [change log](change-log.md) records verified results.
