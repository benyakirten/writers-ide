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

The [marker repair approach](pagination-provenance-design.md#undo-repair-experiment) keeps the paginated document as the one history edits. Its verified Undo patterns preserve the existing editor flow, but a cross-page replacement can consume a layout boundary and leave an orphaned marker. The project-owned experiment handles the paired text and note change without repairing that history event. It pays for this by mapping the selection, checking the projection against the authored document, and rebuilding the view. Its save source would not need to reconstruct authored text from that view. Its editing controls still need a way to map positions from the view.

The in-memory before-and-after entries cover one undo path only. They are not a recommendation for durable history, memory use, or the public plugin API.

## Real keyboard replacement and layout work

**Try keyboard replacement** makes the projection editable for one trial and sets the same reverse selection across a measured page boundary. The browser test then presses a real `x` key. ProseMirror calls its public `handleTextInput` hook. The fixture accepts a single printable ASCII character only when the hook's range matches the view's selected range and the editor is not composing. The project maps the selection and calls ProseMirror's `insertText` on the authored document. It does not apply the equivalent change to the paginated document first. ProseMirror inherits the authored bold mark. The history entry leaves the notes alone and restores the selection on Undo and the caret on Redo.

The trial programs the initial selection. It does not test how a writer drags or moves a selection across pages. It also does not qualify general typing, IME, paste, or editing several logical blocks. If the view sends a document change that does not use the supported input route, the fixture reports that result and restores the authored projection. It does not invent a matching authored edit.

The [measured layout helper](../../e2e/fixtures/word-processing/measured-marker-layout.ts) counts pages visited for layout and the layout transactions it applies. The view counts page DOM elements that survive by identity. This does not count reuse of every descendant. A local timed phase starts before updating the view from authored content and ends after measuring and projecting the selection. It does not include browser paint. The authored operation and its mapping have a separate timing.

In the tested four-page chapter, both Chromium and WebKit visited all four pages and applied three layout transactions for one character. One page wrapper kept its identity. The last page after an explicit break had unchanged model content, but its wrapper was replaced. The [tests](../../e2e/word-processing-authored-project-history.test.ts) attach these counters and local timings. The counts describe the current full rebuild, not the amount of work an incremental projector must do or a latency benchmark.

This is evidence for a targeted follow-up: test keeping the unchanged pages after an explicit break while rebuilding the affected portion and preserving the selection. Full-document comparison in the selection mapper remains another cost. Neither the storage format nor a general editing or rendering contract follows from these results.

## Run the evidence

From the repository root:

```sh
pnpm exec vitest run src/lib/testing/authored-project-history.test.ts
pnpm test:word-processing e2e/word-processing-authored-project-history.test.ts
```

On the dedicated word-processing fixture server, open `/?case=authored-project-history`. Select **Select across an automatic page boundary**, then **Replace and add linked note**. Undo, select **Use narrower pages**, then Redo. For the keyboard trial, select **Try keyboard replacement** and press `x`. The **Inspect project history** output also shows whether the hook accepted the key and how much projection work the fixture did. The [change log](change-log.md) records verified results.
