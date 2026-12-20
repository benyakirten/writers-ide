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

## Run the evidence

From the repository root:

```sh
pnpm exec vitest run src/lib/testing/authored-content-probe.test.ts
pnpm test:word-processing e2e/word-processing-authored-content.test.ts
```

The browser command builds the standalone word-processing fixture and runs both Chromium and WebKit. On that fixture server, open `/?case=authored-content` and select **Compare layouts** or **Check split heading** to see the pages. See the [change log](change-log.md) for verified results.
