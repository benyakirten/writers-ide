# Word-processing browser fixtures

This directory builds a small browser application for testing the public word-processing provider. It is separate from the default Writer's IDE application. The plugin host enables registered feature plugins and supplies their activation context. Consumers resolve the provider through their declared dependency, then use connection-owned editor APIs.

Read the [connection setup](../../../packages-js/word-processing/README.md#connect-your-feature) and [renderer author guide](../../../packages-js/word-processing/README.md#part-3c-renderers-for-existing-content) before reusing the examples. These are trusted, bundled examples, not externally loaded packages or finished user features.

## Run the fixtures

From the repository root, with the [required toolchain and browser engines](../../../CONTRIBUTING.md#toolchain) installed:

```sh
pnpm test:word-processing
```

To run only the renderer suites on one engine:

```sh
pnpm test:word-processing --project=chromium e2e/word-processing-renderers.test.ts e2e/word-processing-renderer-pagination.test.ts
pnpm test:word-processing --project=webkit e2e/word-processing-renderers.test.ts e2e/word-processing-renderer-pagination.test.ts
```

[`playwright.word-processing.config.ts`](../../../playwright.word-processing.config.ts) builds this fixture with Vite, then serves the production build on port 4177. It selects Chromium and WebKit. The main app e2e suite excludes these tests. Test references here describe coverage, not a recorded pass result. See the [plugin changelog](../../../docs/plugins/change-log.md) for verified outcomes.

## Workspace discard fence

Open `/?case=discard-fence` on the dedicated fixture server to mount [`DiscardFence.svelte`](DiscardFence.svelte) instead of the ordinary examples. It initializes the shortcut service and uses production `MainView`, two mounted editor buffers, the real bundled session, guarded editor views and pagination. Its controls prepare/cancel session admission, confirm the private workspace fence, remove presentation metadata and shut down the session. These are test controls, not the normal route's Close dialog or native consent.

Run the focused suite from the repository root:

```sh
pnpm test:word-processing e2e/word-processing-discard-fence.test.ts
```

[`word-processing-discard-fence.test.ts`](../../word-processing-discard-fence.test.ts) defines four cases per engine. They cover live preconfirmation typing/formatting and Cancel, both-view capture with the same promise, queued-root rejection before handlers/appends, pagination-job removal, synthetic composition ordering, pinned mounts after metadata removal and state/history preservation during actual session cleanup. The fixture uses the app's explicit `Meta+B` binding on every platform. Synthetic composition events are not OS IME qualification or a supported input-settlement acknowledgement.

Immediately when `session.shutdown()` fulfills, the fixture compares each view's plugin list with the exact baseline plugin identities. It records `cleanupAtShutdown` before `tick()` or later inspection. The browser test requires this value to be true, so eventual removal alone cannot satisfy the assertion. The application adapter now forwards the real private `whenCleanupSettled()` result to session-owned cleanup. Separate real-manager integration tests in [`word-processing-fence.svelte.test.ts`](../../../src/lib/testing/word-processing/word-processing-fence.svelte.test.ts) prove that a held gate delays `BundledApplicationSession.shutdown()` until physical behavior/renderer removal. They also verify model/history/mount preservation and an actual `updateState` failure that prevents lease replacement. The held-gate tests complement the browser assertion at shutdown completion. Native wiring and normal-route confirmation invocation remain absent. See the [implemented contract](../../../docs/plugins/enablement-bundled-durable-review.md#approved-and-implemented-exact-fence-contract) and [cumulative validation record](../../../docs/plugins/change-log.md#durable-bundled-plugin-planning).

## Authored content probe

Open `/?case=authored-content` on the dedicated fixture server. **Compare layouts** paginates the same production-schema chapter at two widths and reopens a test serialization of it. **Check split heading** shows a case that the serialization cannot normalize safely. These controls run the real paginator directly in a bounded browser fixture. They do not exercise the scheduler, normal app or SQLite store.

Run `pnpm test:word-processing e2e/word-processing-authored-content.test.ts` from the repository root. See the [authored-content investigation](../../../docs/persistence/authored-content.md) for the model tests and storage implications.

## Paginated project chapter probe

Open `/?case=paginated-project-chapter` on the word-processing fixture server. The original registered editor opens one generated project chapter at a time. **Capture candidate** reads the current page tree through the test encoder. A candidate that fits the project format is held in memory for that chapter. Open another chapter and then return to reopen the candidate. Do not treat a candidate as a verified production Save.

Use **Change document page width**, **Undo chapter edit**, and **Open long heading chapter** to inspect cases where the candidate can differ from what was authored. To compare window sizes without changing the page, use **Open long project chapter**. The tests visit the full chapter before comparing final page trees. The width control itself does not add a history entry. **Center paragraph** shows formatting that the current project format cannot represent. The probe does not use the native writer or mount the app’s toolbar shell. See the [results and limits](../../../docs/persistence/authored-content.md#project-chapters-in-the-original-editor). Run `pnpm test:word-processing e2e/word-processing-authored-content.test.ts`.

## Marked project chapter probe

Open `/?case=paginated-project-chapter&markers=1` to run the original paginator with the fixture’s provenance hooks. The fixture runs bounded reflow when opening a chapter, changing page width, or using its Undo or Redo buttons. Use **Reflow marked pages** to run it after an edit. **Capture candidate** runs the strict marker reader and stores a successful result in memory. It writes no files.

Use **Open long heading chapter** at the narrower page width to see a marked heading split. **Select across marked boundary** selects text on both sides of a real split. Type a replacement. Without the repair enabled, Capture refuses the broken pair. The tested reflow and capture conditions are in the [provenance guide](../../../docs/persistence/pagination-provenance-design.md#markers-with-the-original-paginator). Run `pnpm test:word-processing e2e/word-processing-authored-content.test.ts`.

## Cross-page heading replacement probe

Open `/?case=paginated-project-chapter&markers=1&repair=1`. Choose **Change document page width**, then **Open long heading chapter**. Choose **Select across marked boundary** and type a replacement. Use **Reflow marked pages**, **Undo chapter edit**, and **Redo chapter edit**, then **Capture candidate** to inspect the result after each step. The fixture handles only plain-text input across one verified heading split. It does not write project files. See the [test design and scope](../../../docs/persistence/pagination-provenance-design.md#cross-page-heading-replacement-probe).

## Git snapshot history prototype

Use the [packaged macOS trial](../../../docs/persistence/authored-project-history.md#git-snapshot-prototype) to record changes to two chapter drafts and an outline title in one Git snapshot. This mode reuses the marked chapter fixture above. It needs the packaged native bridge. The separate [saved-project copy trial](../../../docs/persistence/authored-project-history.md#try-history-on-a-copy-of-a-saved-wide-project) reads a real project's saved commit and writes only to a disposable copy. Its [workspace variant](../../../docs/persistence/authored-project-history.md#try-the-copy-in-the-workspace) uses the app's existing dock shell, Basic Menu, and Project Outline. `pnpm test:word-processing e2e/word-processing-git-history.test.ts` tests the browser controls and keyboard replacement with mocked native commands.

The `/?case=git-history-workspace&contiguous=1` variant uses one editor for the copied manuscript. The same Git history browser suite supplies a two-chapter copy through the mocked bridge. It checks a fixed page width, an explicit page break, in-place chapter jumps, and the exact two-chapter snapshot through Record, Undo, and a revision visit. It also checks replacement or deletion across one divider, Backspace and Delete beside the divider, and restoring both the merged and unmerged outlines. The tests check the exact captured body and retired chapter ID. They also open and close a copy from the dockable Project Outline and toggle the plugin without replacing the editor or losing its caret, draft, or revisions. The Git workspace test also exercises the [Commit History graph](../../../docs/persistence/authored-project-history.md#use-the-commit-history-graph). It verifies both forks, separate current and saved labels, and a refused visit with a pending draft. It moves the graph between docks and floats it without replacing the editor. The same suite sends clipboard events with test data. It checks Copy across an automatic page break, Cut across a chapter divider, and verified plain and formatted Paste. It does not access the system clipboard. The composition checks exercise cancellation, final-text verification, and blocked revision actions. They use synthetic DOM events in both browsers and an input-driver case in Chromium. For a real input method, follow the [macOS walkthrough](../../../docs/persistence/authored-project-history.md#try-text-composition-in-the-continuous-draft). The separate [packaged mode](../../../docs/persistence/authored-project-history.md#try-the-continuous-paginated-draft) uses the native picker and embedded Git. The [workspace restart check](../../../docs/persistence/authored-project-history.md#repeat-the-restart-through-the-continuous-workspace) opens a generated repository in two packaged processes and revisits retained revisions through the real graph.

## Layout marker experiment

Open `/?case=layout-markers` on the dedicated fixture server. **Measure marked breaks** creates pages from a chapter with a long heading and paragraph. **Reopen authored chapter** rebuilds it from the test serialization and measures it again. **Edit reunion filler** installs a visible placeholder after a layout join. **Edit continuation** lets you press Enter at the continuation start. Use Undo and Redo to revisit those edits, or **Reflow other block** to add a non-undoable split before Undo. To test the repaired case, choose **Edit reunion filler**, type at least two characters, then click **Split the edited paragraph**. Undo restores the filler and clears the consumed endpoint. Redo restores the writing and the split. For the width trial, choose **Start width trial**, type at least four characters, click **Split the edited paragraph** twice, then Undo. Choose **Reflow at a narrower width** and Redo. The fixture measures a real reflow of the earlier paragraph before restoring the edit. **Displace an endpoint** makes the test reader refuse normalization while retaining the text. **Inspect authored snapshot** shows the current result or refusal.

The experiment uses production layout measurements and private fixture transactions. It does not change the production schema, paginator or save path. Run `pnpm test:word-processing e2e/word-processing-layout-markers.test.ts`. The [design and results](../../../docs/persistence/pagination-provenance-design.md) describe the split-chain repair and why an ordinary cross-page replacement can still leave an unresolved boundary.

## Authored project history experiment

Open `/?case=authored-project-history`. **Select across an automatic page boundary** and **Replace and add linked note** create one project history entry for a text edit and a note. Undo from the notes panel, choose **Use narrower pages**, then Redo. **Add note only** exercises the same history with no document change. The view uses a read-only projection except for **Try keyboard replacement**. That control selects across an automatic page boundary and accepts one printable ASCII key. Press `x`, then expand **Inspect project history** to see the result, pages measured, and page wrappers retained. Enable **Reuse pages after the explicit break** and repeat to compare the prefix path. A width change still triggers a full rebuild. The scenario does not accept general editing or load a plugin.

Run `pnpm test:word-processing e2e/word-processing-authored-project-history.test.ts`. See the [experiment](../../../docs/persistence/authored-project-history.md) for the history boundary and the comparison with marker repair.

## Manuscript chapter boundary

The `/?case=manuscript-boundary` route opens two chapters in one unpaginated editor. It tests horizontal keyboard selection and mouse drags across the boundary in both directions. It also tests deleting the selection and restoring the chapters and selection through Undo. The `/?case=editable-manuscript-pages` route measures whole blocks and displays page gaps in that same editable view. It tests selection and editing across the gaps and after changing page width. The `/?case=editable-spanning-paragraph` route flows one paragraph across side-by-side CSS columns. The `/?case=editable-stacked-paragraph` route measures a single paragraph and draws a vertical page gap within it. Both sets of tests select across a break, resize, and check the authored paragraph after editing. The `/?case=editable-stacked-manuscript` route adds a chapter boundary after the measured paragraph. It tests editing across both kinds of boundary and scrolling into the next chapter. None of these routes writes project files or uses the production paginator. Run the focused browser cases from the repository root with `pnpm test:word-processing word-processing-manuscript-boundary.test.ts`. See the [manuscript plan](../../../docs/persistence/manuscript-editor-plan.md#current-browser-fixture) for what the tests cover and what still needs evidence.

## Incremental manuscript

The `/?case=incremental-manuscript` route opens Chapter 2 of a generated 18-chapter outline. Click a chapter to jump or Shift-click to select the intervening text. Scroll up or down near the edge of the loaded text to request the previous or next chapter. **Hold next read** lets a test delay or fail a chapter request. The base route is unpaginated. The `/?case=paginated-incremental-manuscript` route measures nearby paragraphs and adds visual page gaps. **Hold next layout** and **Release layout** let tests resize or edit between measurement and display. Neither route writes to disk. See the [incremental browser fixture](../../../docs/persistence/manuscript-editor-plan.md#current-incremental-browser-fixture) for its coverage and limits.

## Two-window manuscript benchmark

The `/?case=sparse-manuscript` route compares a contiguous chapter span and two separated windows in a standalone editor. The route needs the benchmark's generated chapter reader. Use [the benchmark command](../../../docs/browser-performance/context.md#prototype-load-two-chapter-windows) rather than opening the route alone. It does not write to disk or change the default editor.

## Authored save-source comparison

Open `/?case=authored-save-source`. Select **Mark layout at 520** to edit the paginated model, or **Keep authored at 520** to edit the authored model through the page view. The buttons for 360 use a narrower starting width. Each button prepares a selection across two paragraphs. Press `x`, then choose **Use narrower pages**, **Undo**, **Redo**, and **Reopen chapter**. Expand **Inspect save-source comparison** to see the authored snapshots, expected output and any refusal to save. The fixture uses no storage commands.

For HTML paste, open `/?case=authored-save-source&input=paste` instead. Select a candidate and starting width, then choose **Paste sample rich text**. The button sends the fixture's HTML through ProseMirror without reading the clipboard. The browser tests exercise the same input hook using a synthetic paste event. Use the same resize, Undo, Redo, and reopen controls. After Undo, the marked view restores the original text. The marked save reader can still refuse an unmatched layout token. The authored candidate must recover the original snapshot exactly.

Run `pnpm test:word-processing e2e/word-processing-authored-save-source.test.ts` to repeat both comparisons in Chromium and WebKit. The suite also recreates the prepared range in both directions with mouse drags and with `Shift+Left Arrow` or `Shift+Right Arrow`. **Read current selection** shows the ProseMirror selection in **Inspect save-source comparison** without moving focus on a mouse click. The test checks that the model reports the expected range before typing `x`. After a typed replacement, the same report shows `inputSelection`. It contains the model range and the browser range mapped to model positions at the replacement hook. When the authored candidate cannot verify that the ranges match, it leaves the text unchanged. Select the text again and press `x`. The fixture does not replay the refused keypress. The [controlled mismatch tests](../../../docs/persistence/authored-content.md#browser-and-model-selection-at-the-replacement-hook) cover refusal and retry. See the [design and results](../../../docs/persistence/authored-content.md#two-paragraph-save-source-comparison) for the evidence and limits.

## Authored editor and paginated preview

Open `/?case=authored-preview` on the dedicated fixture server. In **Authored chapter**, place the caret at the end of **Harbor approach** and press Enter. The new paragraph appears before the quote in the read-only **Page preview**. Choose **Narrow preview** or **Wide preview** to reflow the copy at 280 or 520 pixels. Use **Undo edit** and **Redo edit** to change the authored document and refresh the preview.

Choose **Save snapshot**, make another edit, then choose **Reopen snapshot** to load the saved text in a fresh editor and rebuild the preview. The snapshot stays in memory, and reopening starts a new local Undo history. The preview does not accept edits. Run `pnpm test:word-processing e2e/word-processing-authored-preview.test.ts` to verify the snapshot and history checks in Chromium and WebKit. See the [design and limits](../../../docs/persistence/authored-content.md#authored-editor-and-paginated-preview).

## Choose a scenario

Without a `case` query, [`main.ts`](main.ts) mounts [`WordProcessingFixture.svelte`](WordProcessingFixture.svelte). Its initial scenario uses a small schema with `paragraph` nodes and `strong` marks. It provides two independent editor views, history, public API controls, and worker examples. Views are not synchronized copies of one document.

Additional scenarios are opt-in:

| Control                             | Mounted component                                                    | Purpose                                                                                                                                             |
| ----------------------------------- | -------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Mount behavior proofs**           | [`BehaviorFixture.svelte`](BehaviorFixture.svelte)                   | Input rules, mapped decorations, and bounded worker analysis. See the [behavior examples](../../../src/lib/editor/prosemirror/behaviors/README.md). |
| **Mount renderer proofs**           | [`RendererFixture.svelte`](RendererFixture.svelte)                   | Existing-type Svelte node/mark views, lifecycle, conflicts, and failure recovery.                                                                   |
| **Mount paginated renderer proofs** | [`PaginatedRendererFixture.svelte`](PaginatedRendererFixture.svelte) | A separate production-schema editor and real pagination geometry.                                                                                   |

The normal application route does not enable these examples. Mounting renderer controls does not itself enable the example renderer plugin. Use **Enable Svelte renderers** or **Enable paginated renderer** after mounting the corresponding scenario.

## Svelte node and mark example

`RendererFixture.svelte` registers feature plugins with a required word-processing dependency. The host calls each plugin's `activate(context)` when enabled. Activation resolves the API and calls `registerNodeView` for `paragraph` and `registerMarkView` for `strong`. Their per-view factories receive `EditorRendererContext` and return constructors from `@writers-ide/word-processing/svelte`.

- [`RendererNode.svelte`](RendererNode.svelte) receives current node/decorations/selection props, `getPos`, and a `contentDOM` action. Its native button and input are non-document UI. Its empty editable host uses the action so ProseMirror owns the children.
- [`RendererMark.svelte`](RendererMark.svelte) receives the current mark, inline flag, and the same editable-content action. The adapter supports `MarkView.update`. Marks have no node-specific selection callbacks.
- Each adapter receives `onError: ctx.reportError`. This ties later Svelte boundary failures to the owning registration rather than losing connection ownership.

The controls can release just the paragraph renderer, reject a conflicting registration, open a later view, or disable the feature. Release and disable return content to normal schema rendering. They do not delete content or serialize component UI.

[`AsyncFailureRendererNode.svelte`](AsyncFailureRendererNode.svelte) and [`AsyncFailureRendererMark.svelte`](AsyncFailureRendererMark.svelte) fail from independent reactive state. The failure controls enable one of these variants without enabling the ordinary renderers first. **Trigger independent reactive failure** then changes Svelte state without dispatching a ProseMirror transaction. Only one view throws, but quarantine removes that registration from all views. The adapter rescues editable content before boundary teardown.

[`word-processing-renderers.test.ts`](../../word-processing-renderers.test.ts) covers typing, range and node selection, navigation, native controls, schema serialization, stored marks, history, later views, disable/re-enable, conflicts, and constructor/update/async-boundary failures. Synthetic composition events exercise event routing only. They do not simulate an operating-system IME. Arbitrary event-handler, timer, and promise failures are not universally caught by Svelte boundaries.

## Production pagination example

`PaginatedRendererFixture.svelte` creates a separate document using the production schema and `createView`. It mounts the production `Paginator` and connects the provider to the app's source adapter. It does not replace the current model-mutating pagination implementation.

[`PaginatedRendererNode.svelte`](PaginatedRendererNode.svelte) adds resizable Svelte UI around existing paragraph content. **Grow renderer UI** and **Shrink renderer UI** change component state without a document transaction. Optional `sources.invalidateLayout(viewId)` calls `PageObserver.invalidate` in the app adapter. One lazy resize observer per editor view is shared across renderers. Inline renderers also observe a containing layout box. A shared child-list observer refreshes targets after mounting or reparenting. The first size delivery only records a baseline. Actual installed renderer-set changes and subsequent dimension changes request coalesced frame invalidation. Selection updates and ordinary source notifications do not each restart layout work.

[`word-processing-renderer-pagination.test.ts`](../../word-processing-renderer-pagination.test.ts) measures real page-content bounds. It checks settled pagination after renderer installation, UI growth/shrink, removal, editing, and undo. Production pagination validates the visible prefix plus one lookahead page. The test scrolls to the end as reflow creates pages before requiring every page to fit. Inspection reports the viewed page, validated prefix and current target. Serif and wider monospace variants cover different page counts without changing the fit tolerance. The [mark example](PaginatedRendererMark.svelte) changes font size without a transaction. Its tests verify reflow without forcing inline marks into block-like wrappers. The suite also checks text and caret preservation and that idle or selection-only activity does not continuously invalidate geometry. These browser tests, not the small-schema scenario or jsdom tests, exercise pagination geometry.

## Mounted page range benchmark

Run `pnpm exec playwright test --config playwright.mounted-page-window.config.ts` from the repository root. The fixture compares a full mounted ProseMirror document with a smaller range backed by fixed-height spacers. It runs one overflow split and checks that Shift-click and dragging can extend a selection after its anchor page unmounts. It compares mounting the whole selection with keeping the range in the backing document and highlighting just the mounted part. It verifies controlled Cut, one-key replacement, formatted Paste, and visits to in-memory snapshots. It also checks selection restoration when a page-height change moves a split inside the selected paragraph. **Carry selection to** tests whether the current endpoints still match the chosen snapshot. If they cannot be matched, the fixture reveals a caret instead. Filter on `logical wide edits` to run the larger verified range edits and measure clipboard work separately. It does not invoke Git. See the [workload and limits](../../../docs/browser-performance/context.md#mount-a-smaller-slice-of-the-page-document).

## Scope and related tests

The first Part 3C slice renders existing types only. It does not add nodes or marks, define schema lifecycle, preserve unknown custom content, or establish support for columns and other arbitrary layouts. Those need separate approval. External package loading and native restrictions also remain design gates. See the [implementation plan](../../../docs/plugins/implementation-plan.md#3c--custom-content-and-svelte-node-views).

Related unit/integration coverage lives in:

- `src/lib/testing/word-processing/word-processing-renderers.svelte.test.ts`: registration, scope conflicts, ownership, callback guards, schema fallback, and layout integration.
- `src/lib/testing/word-processing/word-processing-svelte-views.svelte.test.ts`: adapter props, stable editable hosts, reactive updates, boundary recovery, and teardown.
- `src/lib/editor/prosemirror/renderer-layout.svelte.test.ts`: shared observation, size baselines, coalescing, and cleanup.

These paths are relative to the repository root. See the [plugin source/test map](../../../docs/plugins/context.md#source-and-test-entry-points) for provider, behavior, host, and worker coverage. Browser tests do not verify packaged Tauri permissions or native isolation.
