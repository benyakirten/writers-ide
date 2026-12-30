# Authored content round-trip investigation

The app's ProseMirror document includes both writing and calculated page structure. This investigation asks whether the current document alone is enough to save the writing without treating automatic reflow as an edit. It uses the actual editor schema and pagination code in a browser fixture. No save path or production format uses this experiment. The separate [SQLite fixture](../../prototypes/save-reopen/README.md) still uses its own small editor schema.

## What the probe does

The [test-only encoder and decoder](../../e2e/fixtures/word-processing/authored-content-probe.ts) accept a model document, not an editor session or a DOM snapshot. The encoder drops automatic page wrappers and page indexes. It joins a continuation paragraph to the preceding paragraph only at a direct page boundary. The continuation must be marked `peer: true`, start the next page, and have compatible formatting. The encoder preserves the first fragment's indentation and combines its marked text and inline nodes with those of the continuation. It keeps deliberate `pageEnd` nodes. It does not join unmarked blocks or delete empty paragraphs.

For the experiment the encoder writes an ordered JSON array of blocks. The decoder places them in one initial page and checks the document against the current schema. The fixture mounts that document and gives it to the existing paginator. The array is not a format contract. The probe does not serialize cursor state, undo or plugin state. Its model checks do not qualify it to open untrusted production files.

## What worked

The [browser fixture](../../e2e/fixtures/word-processing/AuthoredContentFixture.svelte) lays out the same chapter in pages 280 and 520 CSS pixels wide. Both layouts use real browser measurements and split a long, formatted paragraph. The fixture runs a bounded pass through the existing paginator. It does not test the application's pagination queue. The raw ProseMirror JSON differs because the pages and fragments differ. The authored JSON matches the original chapter at both widths. It retains the paragraph's alignment and indentation, bold and italic text, and an explicit page break. The decoder reconstructs the original single-page model. Reflowing it again yields valid pages with the same authored JSON.

The [model tests](../../src/lib/testing/persistence/authored-content-probe.test.ts) cover multiple continuations, split marked runs, inline breaks, image attributes and nested authored blocks. They also check that adjacent paragraphs remain separate without a continuation marker and that invalid continuation shapes are refused. These tests check model data rather than rendering or asset import.

## Where the live model is ambiguous

- **Blank paragraphs.** The paginator can insert a blank paragraph to keep a page valid after reuniting a continuation. A model test runs that real transaction and compares the result with a document containing an authored blank. The two model trees are equal. Keeping both avoids losing deliberate blanks, but a snapshot taken at this point could record an automatic change as authored content. Waiting for that one operation to finish is not a general solution to the second case.
- **Split headings.** The browser fixture also overflows one heading. The real paginator wraps its fragments in separate heading nodes without a continuation marker. Flattening the pages yields several headings. A document with separate authored headings at those boundaries could have the same structure. Merging adjacent headings by type or formatting would risk merging actual authored headings.

These cases rule out a general lossless conversion from the current live document tree alone. The tests intentionally record the limitations. They do not change pagination or silently repair either case.

## Decision before production saving

If production history must ignore automatic reflow, the save path needs information the current tree does not always retain. One option is to mark layout-created filler and all supported split fragments, then specify how those markers behave as users edit across pages. This could preserve the present page-based editor, but it changes model invariants and needs tests for editing, undo and reflow. Another option is to maintain authored content separately and derive page layout from it. This gives saving a direct source of authored data, but it is a larger redesign. An unmodified ProseMirror snapshot can serve as a comparison or recovery baseline. It cannot promise layout-independent history.

The separate [layout marker experiment](pagination-provenance-design.md) tests explicit filler and matched pairs for split boundaries. These markers let the fixture recover split headings and distinguish temporary blanks from authored ones. It also exposes a stale marker when Undo follows reflow of the block that was edited. A narrow history repair handles the verified split chain, including multiple boundaries. An ordinary replacement across a page boundary can still leave an orphaned marker, including on Redo. Neither probe is a production codec. Do not add a rule that guesses which blanks or headings to merge.

## Next decision: where saved chapters come from

The project needs one source that can say exactly what the writer authored at a history point. SQLite can store and reopen a chapter version, but it cannot determine whether a blank paragraph or page break came from the writer or the layout engine. The [selective loading](project-session-design.md#bulk-undo-and-late-chapter-loads) and [bounded layout](project-session-design.md#reveal-more-chapter-blocks-while-scrolling) trials do not answer this question. They start from known authored content.

| Candidate                                                                  | What saving reads                                                                                             | Main risk                                                                                                                                                                                |
| -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep paginated ProseMirror as the editing source and record layout markers | An immutable copy of the live document. The save code removes layout-only nodes and joins verified fragments. | Every accepted edit, including Undo and Redo, must leave the markers meaningful. An ordinary cross-page replacement already exposes an orphaned marker in the fixture.                   |
| Keep authored content as the editing source and project pages from it      | The authored ProseMirror document at the selected history point. Layout is not an input to saving.            | Editing the displayed pages requires reliable mapping back to the authored document. The fixture only maps the tested selections within one paragraph or across two adjacent paragraphs. |

Raw paginated JSON can help compare results or inspect a failed save. It is not a third source for layout-independent history. An isolated experiment can compare the candidates without changing the normal editor, selecting a storage format, or choosing a threading model.

### Two-paragraph save-source comparison

The [browser fixture](../../e2e/fixtures/word-processing/README.md#authored-save-source-comparison) builds the same chapter for both candidates. It selects across two adjacent logical paragraphs and an automatic page boundary. The browser presses `x` to replace that text. A deliberately empty paragraph and an explicit page break sit outside the selection. The fixture applies the same operation directly to the unpaginated ProseMirror document to get the expected saved content. The expected result preserves the leading bold text, the trailing italic text, the empty paragraph, and the explicit break.

The trial starts at 520 or 360 CSS pixels, then narrows the pages to 260 pixels before Undo and Redo. It uses real browser measurements and fixture-only pagination transactions. Both candidates keep one history item for the replacement. Narrowing does not create another one.

| Step                       | Marked paginated editor                                                                                       | Separate authored document                                                                             |
| -------------------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| Replace and narrow         | The visible text matches the reference. The save reader refuses an outgoing split token with no matching end. | The authored snapshot and the displayed content match the reference.                                   |
| Undo at the narrower width | The save reader recovers the original authored content.                                                       | The authored snapshot matches the original.                                                            |
| Redo at the narrower width | The unmatched token returns. The save reader refuses again.                                                   | The authored snapshot matches the reference again.                                                     |
| Reopen at 450 pixels       | The fixture refuses to reopen from an unverified snapshot. It leaves the edited view intact.                  | The fixture decodes the saved content into a fresh editor. The repaginated view matches the reference. |

The authored candidate adds one private input route for two adjacent logical paragraphs on different pages. It verifies that the projection matches the authored content before mapping the endpoints. It refuses nonadjacent paragraphs, including a range across a deliberate page break. It rebuilds the projection rather than editing the page layout first. The keyboard trial does not cover general selection, composition, or incremental layout. Reopen in this comparison reads the fixture's serialized chapter in memory. A [separate SQLite paste trial](project-session-design.md#save-and-reopen-a-cross-page-paste) verifies the authored paste and project history after a fresh session opens from disk. No production save source is selected.

### Mouse selection across the displayed pages

The [browser tests](../../e2e/word-processing-authored-save-source.test.ts) also recreate the same two-paragraph selection with the mouse at 520 CSS pixels. The test uses the prepared range only to measure the endpoint coordinates. It clears that selection before dragging from one page to the other. It tests forward and backward drags in Chromium and WebKit.

Typing `x` after either drag produces the same authored snapshot as the unpaginated reference. After narrowing the pages to 260 pixels, Undo restores the original text, selected text, and selection direction. Redo restores the edited snapshot. This tests one measured range in the fixture's one-character edit mode. It does not test keyboard selection, dragging while scrolling, general editing on pages, or composition.

### Keyboard selection across the displayed pages

The [browser tests](../../e2e/word-processing-authored-save-source.test.ts) also use `Shift+Right Arrow` and `Shift+Left Arrow` to extend a selection across the same automatic page boundary at 520 CSS pixels. The test places the starting caret by collapsing the prepared reference range. The arrow keys then set the other end. The **Read current selection** control reads the ProseMirror selection without moving focus on a mouse click. Before typing `x`, the test checks that ProseMirror reports the expected text, direction, and endpoint pages.

In early Chromium runs, typing as soon as the browser's selection text matched the reference replaced a different range. Waiting for the ProseMirror selection to match let the tested replacement and Undo and Redo pass in both Chromium and WebKit. The probe observes that distinction. It does not change how ProseMirror accepts a selection or establish a general input-readiness signal. The test covers horizontal keys on one range in the fixture's one-character edit mode, not vertical navigation, general editing on pages, or composition.

### Browser and model selection at the replacement hook

The [save-source test](../../e2e/word-processing-authored-save-source.test.ts) also creates a controlled disagreement. It moves the browser selection endpoint one character without changing the ProseMirror selection. It sends a synthetic `x` keypress in the same JavaScript turn, before the browser can report the selection change. At the replacement hook, the fixture records the model range and maps the browser selection into the same document positions using ProseMirror's public `posAtDOM` method. The readout does not change either selection.

Chromium and WebKit both report the one-character mismatch. The authored candidate now refuses the one-character replacement if the two ranges disagree or the browser endpoints cannot be mapped. It preserves the text, selection, and Undo history, and asks the writer to select the text again. It leaves the fixture ready for a new attempt. The browser must report a different mapped selection before another `x` can succeed. The new keypress still checks both ranges. The fixture never queues or replays the refused keypress.

The tests verify refusal with both a mismatched and an unavailable browser range. They also verify that ProseMirror catching up to the unchanged browser range does not by itself enable a retry. Changing the selection without pressing `x` leaves the document intact. The ordinary mouse and keyboard tests still exercise successful replacements. Exact comparison can refuse ambiguous positions at a page boundary. This guard applies only to the authored fixture's replacement hook. It does not change selection handling or apply to the app, paste, or input method composition. The experiment does not establish how often a real keystroke arrives before selection updates finish.

### Rich-text paste across the same boundary

The paste comparison uses the same two starting widths and the same selection. It sends a synthetic browser paste event with two HTML paragraphs. One has bold text and the other has italic text. ProseMirror parses the HTML and passes the fragment to the fixture's `handlePaste` hook. The fixture verifies the fragment against the independently constructed ProseMirror slice used for the unpaginated reference. A slice is a piece of a document; this sample leaves both paragraph edges open so they can join the text around the selection. The test does not read the system clipboard or perform a native paste gesture.

The marked candidate applies the parsed slice to the paginated view. The authored candidate checks the slice for layout markers, maps the selected endpoints to the authored document, and applies the same slice there. Both record one history item. The authored snapshot matches the reference through narrowing, Undo, Redo, and in-memory reopen. It preserves the new paragraph boundary, bold and italic formatting, the untouched blank paragraph, and the explicit page break. The marked view displays the same text, but the save reader refuses the unmatched split marker after paste and Redo. Undo restores the original visible text. Depending on the measured layout, the marked reader either recovers the exact original chapter or still refuses an outgoing token with no matching endpoint. It never saves an unverified chapter.

The sample supplies explicit paragraph alignment. In an exploratory run, an unstyled HTML paragraph parsed with an empty alignment value, which the paragraph schema does not accept as valid. The fixture did not change that parser. The comparison covers these two styled paragraphs, not arbitrary clipboard HTML, paste across more blocks, composition, or paste from a native application.

The [Git project copy trial](authored-project-history.md#paste-two-formatted-paragraphs-across-a-page-boundary) uses the same authored range mapping with the original paginator. It verifies the capture after reflow and records the paste as a Git snapshot, not a ProseMirror history operation.

### Authored editor and paginated preview

The [incremental desktop trial](project-session-design.md#incremental-desktop-mode) already accepts ordinary edits in an unpaginated ProseMirror view and commits them to SQLite. The [Close observation trial](project-session-design.md#input-settlement-evidence) also shows that a real input method can put provisional text into ProseMirror before the writer confirms it. These outcomes leave two separate questions. What model should saving read? When is input ready to save? A choice about the model does not resolve input settlement.

**Implemented in the [word-processing browser fixture](../../e2e/fixtures/word-processing/README.md#authored-editor-and-paginated-preview).** One unpaginated ProseMirror editor owns the authored document and its local Undo history. The fixture uses selected node and mark definitions from the [app schema](../../src/lib/editor/prosemirror/view/schema.ts). Its authored schema has no page wrapper or paragraph continuation attribute. The read-only preview converts the authored blocks to a separate paginated document and runs the existing paginator on that copy. It refreshes after every document change, including Undo and Redo. It does not write back to the editor or its history.

The browser test presses Enter at the end of a heading, before a blockquote. It compares the entire authored snapshot against the sample with the expected new blank paragraph. The sample also contains a deliberate blank, bold and italic text, an inline image with attributes, and an explicit page break. At 280 CSS pixels, the preview produces more pages than at 520. The authored snapshot is byte-for-byte identical at the same edit state. Undo restores the original snapshot, and Redo restores the edited one. The preview reflects both changes.

**Save snapshot** captures the authored JSON in memory. **Reopen snapshot** opens it in a fresh editor and regenerates the preview. The test reopens after undoing the live edit and verifies that the saved structure, image attributes, and explicit break return. The fresh editor starts with empty local history. This does not save to disk or test durable history.

The fixture does not test editing directly on displayed pages, page headers, unfamiliar plugin content, asset storage, or pending input. Direct editing on pages would need a separate decision about selection mapping and input. The current app paginator, storage format, Undo grouping policy, input settlement and native Close behavior are unchanged. The [desktop writing trial](project-session-design.md#desktop-writing-trial) verifies that a read-only preview can reflow while SQLite saves an earlier accepted edit. Reopening the stored chapter rebuilds the preview without using it as a save source.

The [editable workspace trial](prototype-plan.md#editable-workspace-trial) tests the same separation in the main workspace with a smaller generated chapter. The trial session owns the authored draft, and the read-only preview derives pages from it. The draft stays available when the preview is removed during a tab switch. The [simulated save](prototype-plan.md#simulate-a-save-while-editing) captures the authored revision from the draft, not the preview. It does not write to disk. The [desktop workspace save trial](prototype-plan.md#desktop-workspace-save-trial) sends both authored chapter bodies and their outline order across the native bridge in one project snapshot. An independent reader verifies the authored blocks, explicit break, and chapter order in temporary SQLite storage. A fresh workspace [resumes editing from the committed chapter](prototype-plan.md#resume-editing-after-a-restart) and saves the next revision. The final [read-only reopen](prototype-plan.md#reopen-the-saved-chapter) builds its page preview without using any stored page layout.

## Project chapters in the original editor

The [paginated project chapter probe](../../e2e/fixtures/word-processing/README.md#paginated-project-chapter-probe) opens project-format chapter bodies in the original registered ProseMirror view. It uses the normal paginator, queue, and Undo history. The probe keeps candidate snapshots in memory by chapter ID. It opens one chapter at a time. It does not invoke the native writer or test selection between chapters.

At a fixed width, the test edits a heading, runs Undo and Redo, then captures and reopens the chapter. The snapshot preserves a deliberate blank, bold and italic text, and an explicit page break. The text after the break starts on the next rendered page. Opening another chapter does not change the first chapter's captured body.

Three cases still block a production switch:

- After a narrower reflow and Undo, the text and marks match the original. The candidate nevertheless turns one italic paragraph into two and includes an extra blank.
- An automatically split heading still projects as separate authored headings. The current view cannot identify its fragments as parts of one heading.
- Centering a paragraph works in the original editor, but the current project format has no paragraph alignment attribute. The probe detects the loss and rejects that candidate.

These tests set a floor for the approved direction: open projects in the original paginated editor and test parity before switching the default. The safe source for authored saves and the required project format changes still need a design decision. Do not use the fixture encoder for production saves. The current project editor, native writer, and project format are unchanged.

### Page size, window size, and Undo

The probe changes the document page width from 500 to 250 CSS pixels while leaving the window alone. That is a page-size change, not a window resize. In a separate test, it keeps pages at 500 pixels and changes the browser window. A short viewport lays out a smaller prefix before scrolling. Once both viewport runs visit the full chapter, Chromium and WebKit produce the same page tree for both window sizes. This result covers the tested chapter and does not prove that all reflow paths are equivalent.

The probe also narrows the page and then restores the original width before undoing a text edit. The candidate already has the extra paragraph fragments and blank before Undo. The fixture traces accepted pagination transactions. It records the new blank when the paginator rejoins a split paragraph and leaves a placeholder to keep the next page valid. Undo restores the heading text but does not remove those extra blocks from the candidate. Making page-size changes undoable would restore the expected page size. It would not, by itself, recover the authored block boundaries lost during reflow.

### Marked run with the original paginator

The [marked variant](pagination-provenance-design.md#markers-with-the-original-paginator) tracks real paginator splits, reunions, and temporary blanks in the fixture. It preserves the chapter snapshot across the tested width round trip, Undo, Redo, and reopen. It does not make arbitrary edits safe to capture. An unhandled cross-page replacement still leaves unmatched markers and is refused. The [heading replacement probe](pagination-provenance-design.md#cross-page-heading-replacement-probe) tests a separate opt-in input path for one plain-text replacement across a verified split. The default project editor and production Save are unchanged.

## Run the evidence

From the repository root:

```sh
pnpm exec vitest run src/lib/testing/persistence/authored-content-probe.test.ts
pnpm test:word-processing e2e/word-processing-authored-content.test.ts e2e/word-processing-authored-save-source.test.ts e2e/word-processing-authored-preview.test.ts
```

The browser command builds the standalone word-processing fixture and runs both Chromium and WebKit. On that fixture server, open `/?case=authored-content` and select **Compare layouts** or **Check split heading** to see the pages. For the two-paragraph comparison, see the [fixture controls](../../e2e/fixtures/word-processing/README.md#authored-save-source-comparison). The [change log](change-log.md) records verified results.
