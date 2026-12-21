# Authored content round-trip investigation

The app's ProseMirror document includes both writing and calculated page structure. This investigation asks whether the current document alone is enough to save the writing without treating automatic reflow as an edit. It uses the actual editor schema and pagination code in a browser fixture. No save path or production format uses this experiment. The separate [SQLite fixture](../../prototypes/save-reopen/README.md) still uses its own small editor schema.

## What the probe does

The [test-only encoder and decoder](../../e2e/fixtures/word-processing/authored-content-probe.ts) accept a model document, not an editor session or a DOM snapshot. The encoder drops automatic page wrappers and page indexes. It joins a continuation paragraph to the preceding paragraph only at a direct page boundary. The continuation must be marked `peer: true`, start the next page, and have compatible formatting. The encoder preserves the first fragment's indentation and combines its marked text and inline nodes with those of the continuation. It keeps deliberate `pageEnd` nodes. It does not join unmarked blocks or delete empty paragraphs.

For the experiment the encoder writes an ordered JSON array of blocks. The decoder places them in one initial page and checks the document against the current schema. The fixture mounts that document and gives it to the existing paginator. The array is not a format contract. The probe does not serialize cursor state, undo or plugin state. Its model checks do not qualify it to open untrusted production files.

## What worked

The [browser fixture](../../e2e/fixtures/word-processing/AuthoredContentFixture.svelte) lays out the same chapter in pages 280 and 520 CSS pixels wide. Both layouts use real browser measurements and split a long, formatted paragraph. The fixture runs a bounded pass through the existing paginator. It does not test the application's pagination queue. The raw ProseMirror JSON differs because the pages and fragments differ. The authored JSON matches the original chapter at both widths. It retains the paragraph's alignment and indentation, bold and italic text, and an explicit page break. The decoder reconstructs the original single-page model. Reflowing it again yields valid pages with the same authored JSON.

The [model tests](../../src/lib/testing/authored-content-probe.test.ts) cover multiple continuations, split marked runs, inline breaks, image attributes and nested authored blocks. They also check that adjacent paragraphs remain separate without a continuation marker and that invalid continuation shapes are refused. These tests check model data rather than rendering or asset import.

## Where the live model is ambiguous

- **Blank paragraphs.** The paginator can insert a blank paragraph to keep a page valid after reuniting a continuation. A model test runs that real transaction and compares the result with a document containing an authored blank. The two model trees are equal. Keeping both avoids losing deliberate blanks, but a snapshot taken at this point could record an automatic change as authored content. Waiting for that one operation to finish is not a general solution to the second case.
- **Split headings.** The browser fixture also overflows one heading. The real paginator wraps its fragments in separate heading nodes without a continuation marker. Flattening the pages yields several headings. A document with separate authored headings at those boundaries could have the same structure. Merging adjacent headings by type or formatting would risk merging actual authored headings.

These cases rule out a general lossless conversion from the current live document tree alone. The tests intentionally record the limitations. They do not change pagination or silently repair either case.

## Decision before production saving

If production history must ignore automatic reflow, the save path needs information the current tree does not always retain. One option is to mark layout-created filler and all supported split fragments, then specify how those markers behave as users edit across pages. This could preserve the present page-based editor, but it changes model invariants and needs tests for editing, undo and reflow. Another option is to maintain authored content separately and derive page layout from it. This gives saving a direct source of authored data, but it is a larger redesign. An unmodified ProseMirror snapshot can serve as a comparison or recovery baseline. It cannot promise layout-independent history.

The separate [layout marker experiment](pagination-provenance-design.md) tests explicit filler and matched pairs for split boundaries. These markers let the fixture recover split headings and distinguish temporary blanks from authored ones. It also exposes a stale marker when Undo follows reflow of the block that was edited. A narrow history repair handles the verified split chain, including multiple boundaries. An ordinary replacement across a page boundary can still leave an orphaned marker, including on Redo. Neither probe is a production codec. Do not add a rule that guesses which blanks or headings to merge.

## Next decision: where saved chapters come from

The project needs one source that can say exactly what the writer authored at a history point. SQLite can store and reopen a chapter version, but it cannot determine whether a blank paragraph or page break came from the writer or the layout engine. The [selective loading](project-session-design.md#bulk-undo-and-late-chapter-loads) and [bounded layout](project-session-design.md#reveal-more-chapter-blocks-while-scrolling) trials do not answer this question. They start from known authored content.

| Candidate                                                                  | What saving reads                                                                                             | Main risk                                                                                                                                                                |
| -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Keep paginated ProseMirror as the editing source and record layout markers | An immutable copy of the live document. The save code removes layout-only nodes and joins verified fragments. | Every accepted edit, including Undo and Redo, must leave the markers meaningful. An ordinary cross-page replacement already exposes an orphaned marker in the fixture.   |
| Keep authored content as the editing source and project pages from it      | The authored ProseMirror document at the selected history point. Layout is not an input to saving.            | Editing the displayed pages requires reliable mapping back to the authored document. The existing keyboard fixture only maps a replacement inside one logical paragraph. |

Raw paginated JSON can help compare results or inspect a failed save. It is not a third source for layout-independent history. An isolated experiment can compare the candidates without changing the normal editor, selecting a storage format, or choosing a threading model.

### Proposed comparison for approval

Start with one ordinary replacement across two adjacent authored paragraphs. Arrange for an automatic page boundary between the selected endpoints. Keep a deliberate empty paragraph and an explicit page break outside the selection. Use the same authored input and replacement for both candidates. This extends the earlier single-paragraph keyboard test without also introducing paste or composition.

- Apply the replacement directly to the unpaginated document using ProseMirror. Use that result as the expected saved content. Check the replacement text, preserved marks, untouched blank, and untouched explicit break.
- Repeat the edit through the paginated fixture at widths that place the automatic splits differently. Change the width before Undo and Redo. Compare each normalized or authored result with its expected version. Width changes alone must not create history points.
- Reopen the resulting chapter at another width and compare authored content. If a candidate cannot represent the edit or verify its result, record what failed. Do not guess a repair during save or report an unverifiable snapshot as saved.

A passing case would justify testing the same approach with rich-text paste, block operations, and composition. It would not by itself qualify a production save path. A failing case would identify whether marker maintenance or mapping from the paginated view is the next problem to solve. No approach is selected yet.

## Run the evidence

From the repository root:

```sh
pnpm exec vitest run src/lib/testing/authored-content-probe.test.ts
pnpm test:word-processing e2e/word-processing-authored-content.test.ts
```

The browser command builds the standalone word-processing fixture and runs both Chromium and WebKit. On that fixture server, open `/?case=authored-content` and select **Compare layouts** or **Check split heading** to see the pages. See the [change log](change-log.md) for verified results.
