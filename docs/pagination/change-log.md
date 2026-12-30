# Pagination PR change log

Read [current context](context.md) for today's contracts and limitations. Start one cumulative entry per PR under `In progress`. Update that entry as work changes. Keep the changes, reasons, tests and limits ready to read before merge. Do not append commit logs or session diaries.

After a confirmed merge, move the entry to `Merged PRs` in chronological merge order. Finalize only verified status, date and link metadata. Dates use GitHub's UTC `merged_at`, not local commit dates. Historical entries retain their API evidence. Never invent a PR or merge date.

## In progress

### [#95](https://github.com/benyakirten/writers-ide/pull/95) — Pagination state ownership

**In progress / unmerged.** Page layout, observation, split measurement, search and their tests now live in `src/lib/editor/state/pagination/`. The event bus and work queue remain shared. The pagination algorithm did not change. The unit pipeline, performance typecheck and browser smoke suite passed. Word-processing checks passed 357 cases with one skipped. See [organization validation](../organization/change-log.md). No performance claim is made.

### `bh/continue-persistance-work` — Editable manuscript pagination evidence

**In progress / unmerged.** The [browser fixture](../persistence/manuscript-editor-plan.md#measured-page-gaps-in-the-editable-view) measures whole blocks and adds visual page gaps without changing the authored document. Chromium and WebKit verify that cross-chapter selections survive a resize and that Undo still restores the previous chapter structure and selection. See the [persistence entry](../persistence/change-log.md#first-desktop-project-workflow) for validation. A [separate mode](../persistence/manuscript-editor-plan.md#one-paragraph-across-page-columns) tests a break within one editable paragraph. CSS flows the paragraph across horizontal columns without adding document nodes. It preserves the selected text when the break moves and preserves the paragraph and surrounding marks through an edit. The [stacked-page mode](../persistence/manuscript-editor-plan.md#one-paragraph-across-stacked-pages) uses the same browser tests with a measured vertical gap inside a single paragraph. Moving the gap preserves the range, authored content, and Undo history. The [two-chapter mode](../persistence/manuscript-editor-plan.md#page-and-chapter-boundaries-in-the-same-manuscript) combines that gap with a chapter marker and an explicit break. Browser tests distinguish edits that cross the visual gap from edits that also remove the chapter marker. The [opt-in desktop merge trial](../persistence/manuscript-editor-plan.md#packaged-manuscript-merge-trial-macos) reuses the opening-paragraph gap in the central workspace. An integration test moves that gap with a cross-chapter selection active, then checks that the save request contains no automatic page break. The production paginator and schema are unchanged. The [incremental manuscript trial](../persistence/manuscript-editor-plan.md#incremental-projects-workspace) shares an editor and nearby layout controller between the browser fixture and opt-in Projects route. The controller measures at most two nearby paragraph candidates per animation frame and pauses during composition. Browser tests verify scroll stability and that resize and text edits discard held measurements. It does not remove offscreen DOM or measure browser-internal layout costs. The full word-processing suite passed all 182 Chromium and WebKit cases. Layout at manuscript scale and native input remain open.

The [paginated project chapter probe](../persistence/authored-content.md#project-chapters-in-the-original-editor) now uses the original registered editor and pagination queue. Chromium and WebKit verify the fixed-width round trip and a real page advance after an explicit break. They also record the blockers: extra paragraphs after resize and Undo, an ambiguous split heading, and unsupported paragraph alignment in the current project format. A separate comparison holds page dimensions fixed across short and tall viewports. The short viewport lays out less before scrolling. Both reach the same page tree after the full chapter is visited. When the probe narrows and restores the document page, the authored snapshot mismatch appears before Undo. The accepted transaction trace identifies `ReunitePeers` as the source of the extra blank in this case. Undoable page size is accepted direction, not implemented. The prototype writes no project files. The app paginator and default editor are unchanged.

The [marked project chapter probe](../persistence/pagination-provenance-design.md#markers-with-the-original-paginator) exercises real forward and backward reflow with fixture-only markers. Chromium and WebKit preserve the authored snapshot through a width round trip, Undo, Redo, and reopen. They also recover a heading split across pages and refuse a snapshot after replacement across that split. The reader skips verified filler at adjacent page edges without skipping authored blanks or whole pages. Undo restores a valid candidate after the tested replacement. Production does not supply the hooks. The default reflow behavior, queue, and schema are unchanged. The focused model and transaction tests, 210 word-processing cases, and 264 app browser cases passed.

The [heading replacement probe](../persistence/pagination-provenance-design.md#cross-page-heading-replacement-probe) now tests plain-text input across a verified split in the original editor. Clearing a marker in the browser’s replacement step was not enough: reflow could invalidate the page structure stored in history. The probe joins the fragments before typing and coalesces the verified heading before Undo or Redo. The text edit stays one history item. Chromium and WebKit verify the authored result after replacement, reflow, Undo, and Redo. The unhandled replacement still refuses capture. The focused marker unit suites and all 212 word-processing browser cases passed. No production input or history behavior changed.

The [cooperative Open benchmark](../browser-performance/context.md#compare-synchronous-and-cooperative-open) advances the existing marked layout iterator on the shared queue. This isolates scheduling from paginator behavior. The draft stays locked throughout the pass. The task cancels at teardown and refuses to continue if the view or document changes between steps. Browser checks verify authored chapter bodies and explicit breaks before unlock. Three paired runs in each browser completed 49 pages through the queue, beyond the synchronous 40-step limit. The cooperative mode has its own 128-step safety limit. Three packaged macOS debug rounds also completed the 16-chapter workload in 64 steps. The largest sampled frame gap was 19 ms. The app paginator, its viewport queue, and synchronous history actions are unchanged.

The [Record benchmark](../browser-performance/context.md#compare-synchronous-and-cooperative-record-revision) uses the existing iterator and the same 128-step guard for both modes. The shared queue shortened frame gaps at 16 chapters but did not improve the two smaller cases. The fixture restores the draft if measurement or layout verification fails. Browser tests verify this with an injected error. They also check that verified split headings rejoin and record intact. The interactive continuous trial now captures verified authored content during Record and Save without reflow. Chromium and WebKit verify exact output from a split heading without running the layout measurements. The production paginator and revision navigation are unchanged.

The continuous Git trial now verifies target layout in a hidden view before changing revisions. It uses the same marked paginator, fixed page geometry, and 40-step limit. It does not reflow the outgoing draft or replace that editor on a target layout failure. Chromium and WebKit verify the draft and caret survive a failed switch. Three packaged restart rounds verified successful switches through Commit History. The [staged-switch benchmark](../browser-performance/context.md#measure-staged-branch-switching) also measures the target pass. It takes 17 ms at eight chapters and reaches the 40-step cap at 16. The benchmark also runs the same target pass on the shared queue. It reduces frame gaps at eight chapters but delays unlock. Both modes still stop at 40 steps and leave B current at 16 chapters. The production paginator and scheduler are unchanged.

The [viewport-first benchmark](../browser-performance/context.md#measure-viewport-first-switching) lays out three pages before activation in the packaged viewport. It finishes the remainder on the shared queue and verifies each changed state. A failed step restores the last verified state. The first edit cancels the old pass instead of continuing against changed content. Nine packaged runs verified completion without an edit, then verified cancellation with an edit. Chromium and WebKit also verify that a first-viewport failure leaves B unchanged. No interactive scheduling changed.

The [viewport restart benchmark](../browser-performance/context.md#resume-viewport-layout-after-editing) keeps the verified prefix and cancels obsolete work. It invalidates from the affected page's predecessor and schedules the replacement only after input verification. It defers replacement during composition. Two wrapping edits cancelled the original and first replacement in Chromium, WebKit, and the packaged debug bundle. The final pass preserved both edits, the caret, and explicit breaks. The cancel-only comparison and interactive switch are unchanged.

A longer viewport-restart browser sequence now checks twelve inserts across frames. The restarted layout completes at the manuscript end and before an explicit break. Previously, a filler left by an earlier reunion could hide a matched continuation. Moving the page boundary then put the filler between two fragments on the same page. The marked paginator now removes only untouched edge filler after finding a verified matching pair, then rejoins the fragments before moving content. Model tests reject reunion through an authored blank, a changed filler, an explicit break, or mismatched tokens. Both browser bursts preserve the caret and exact authored output. All 73 marker model and transaction tests and 275 word-processing browser cases passed, with one intentional browser skip. Packaged viewport-restart and history restart smoke checks passed. The unmarked paginator and scheduler are unchanged.

The [viewport-restart Cut prototype](../browser-performance/context.md#cut-across-an-automatic-page-boundary) retains valid leading pages where they do not divide an authored block. It lays out through the caret in a hidden view and uses the existing cooperative pass for the rest. This fixes the 16-chapter case without raising the synchronous limit. The trial also uses this path for [Backspace and Delete within one authored paragraph](../browser-performance/context.md#keyboard-deletion-at-an-automatic-page-boundary). It projects the caret or selection back to the authored paragraph before finding the text to remove. In the [repeated-key browser check](../browser-performance/context.md#repeated-keyboard-deletion), all 16-chapter bursts cancelled eleven superseded passes and finished the final layout. The [viewport-restart Paste prototype](../browser-performance/context.md#formatted-paste-at-manuscript-scale) now uses the same staging and cooperative layout path. It records the exact accepted replacement even if a background layout step fails. The [phase profile](../browser-performance/context.md#profile-the-synchronous-paste-handler) shows increasing paginator time at the opening despite a fixed count of two synchronous steps. The denser test that reached Paste had 116 pages. A larger attempt stopped at the existing cooperative Open limit. A [step breakdown and Chromium trace](../browser-performance/context.md#identify-the-work-inside-a-paginator-step) attribute most of the growth to synchronous layout at the first geometry read in each step, not to more calls. An [opt-in Paste experiment](../browser-performance/context.md#limit-the-hidden-paste-stage-at-an-explicit-break) stops mounting content at the next explicit break and reattaches the authored remainder before verifying the whole draft. It reduces geometry time near the manuscript opening, but shows no benefit near the end. A [local-stage variant](../browser-performance/context.md#leave-verified-leading-pages-out-of-the-hidden-stage) also leaves the verified leading pages out of the hidden view. It restores absolute page indexes and verifies the reassembled document before applying the edit. The late Paste comparison settles to the same page-by-page content in all three modes. A separate paired test compares full and local staging at three fixed page sizes and padding values. Both browser engines match block positions, caret geometry, and explicit-break placement within each pair. The [changed-width regression](../browser-performance/context.md#change-page-width-before-paste) now verifies that the local trial invalidates retained measurements and cancels pending work on a page-width change. The existing queue reflows from page one. Both browsers match a fresh layout and preserve the exact recorded content. Resizing only the viewport keeps verified pages reusable. The viewport-restart fixture keeps its model-only stage planner separate from the view, verification, and scheduler. Its unit tests exercise retained-page boundaries and suffix restoration without browser layout. The interactive trial, default paginator, step limits, and shared queue are unchanged.

The [development-only workspace trial](../persistence/manuscript-editor-plan.md#development-only-workspace-pagination-trial) runs the original paginator on a separate copy of the loaded chapter window. It verifies text, marks, and block order before showing page gaps. The original page editor, default manuscript editor, and storage format are unchanged. Chromium and WebKit verify automatic gaps at a fixed page size after a window resize, an explicit break, and the exact authored save after Paste. Both browsers can still save after a forced layout failure. Native input and performance for this opt-in are not yet qualified.

The parity comparison uses `0c4f258a`, the parent of the initial persistence merge, as its source reference. The app's current sample route retains the original page component and page styles. The development trial now inherits the same paper measurements and text spacing instead of setting its own dimensions. Chromium and WebKit compare the trial's displayed width, padding, font, and line height to an original sample page. A narrower browser window keeps those measurements and the gap count unchanged. This does not render page containers in the editable trial or change the default editor.

The [paged chapter trial](../persistence/manuscript-editor-plan.md#development-only-paged-chapter-trial) adds a second development launch option. It displays the original editable page containers for one selected chapter. The shared queue runs the original paginator with a separate, marked schema for that view. The trial refuses layout changes that alter the authored projection. Chromium and WebKit verified an explicit break followed by text on a new page, an automatic paragraph continuation, and refusal of an edit that would invalidate that continuation. Both engines passed Basic Menu and keyboard formatting checks and an exact authored Save after Paste, Undo, and Redo. Focused projection, formatting, and editor membership tests passed. The default editor remains unchanged.

The paged chapter trial now skips the original Backspace outdent step. That step changed paragraph indentation, which the current project format cannot store. Chromium and WebKit verify that Backspace joins two paragraphs on the same page and removes an empty paragraph without a verification error. The shared editor keeps its original outdent behavior. The trial's verification guard remains in place at automatic page splits. The owner confirmed the ordinary Backspace fix in the desktop trial.

The development-only paged chapter surface now centers the paper on a contrasting background and labels the trial. Chromium and WebKit verify the left and right gutters match at the regular window size and the paper width stays fixed in a narrower window. The default manuscript view and page settings are unchanged.

The [paged neighbor trial](../persistence/manuscript-editor-plan.md#development-only-paged-neighbor-trial) implements the approved chapter-start rule in the original editable page view. Its paginator adds overflow pages before the next chapter's start marker. It never pulls that chapter onto the previous page. Chromium and WebKit verify a short opening, viewport-independent page placement, and overflow after the adjacent chapter has loaded. Undo of an ordinary edit survives loading. A long paste can split one paragraph across pages. Undo previously removed the continuation fragments but left a stale marker on the surviving paragraph. The marked editor now clears that marker only for a history step that consumes a verified chain and leaves the expected remaining text. Chromium and WebKit verify Undo, Redo, and an exact Save after Redo. The neighboring chapter remains on its own page. The owner confirmed the long-paste Undo and Redo walkthrough on macOS. Copy across pages now joins verified paragraph fragments without copying the page wrappers. Browser checks cover a backward text selection across the chapter divider. The model check preserves bold and italic through a split and keeps the paragraph break between chapters. The owner confirmed native Copy across two loaded chapters on macOS using rich-text TextEdit. Deliberate Delete or Backspace at the chapter boundary now joins the page wrappers in one Undo step without joining authored paragraphs. Undo restores the second wrapper and chapter ID. The model check covers both caret directions. Chromium and WebKit verify that Undo restores the separate page and that Save omits the automatic break. The owner confirmed native merging and Undo on macOS. Cut deletes a range across one chapter boundary when both endpoints are in text paragraphs. The trial checks the result against the authored range deletion. Undo and Redo verify the inverse or replay against authored content. The same authored-range check covers typing and paragraph paste. Paste keeps recognized bold and italic marks and converts clipboard line breaks to paragraph boundaries. Undo and Redo verify the authored result even when the paginator has moved pasted paragraphs onto additional pages. Chromium and WebKit cover plain and formatted multi-paragraph paste, an empty paragraph, and refusal of headings. Either selection endpoint can be inside a split paragraph. The verifier keeps the authored text at both edges. Reflow can change the marker on the retained suffix, so Undo and Redo can repair the affected paragraph edges after checking the authored result. Chromium and WebKit verify Cut and paste between split paragraphs through Save and reopen. Pasted page breaks remain guarded. Enter inside a split paragraph now carries the correct split markers through the authored paragraph break. At a continuation start it keeps the empty left fragment with its existing paragraph and gives the new paragraph its default indent. Undo and Redo repair the affected marker links only when the result matches the expected authored split or join. Chromium and WebKit verify typing after Enter and saving the resulting paragraphs. The default editor and file format did not change.

The paged neighbor trial now appends chapters one at a time in the same view. It keeps section markers in outline order and verifies that admission does not change earlier bodies. The authored reader reuses unchanged bodies. The four-chapter browser fixture verifies that Undo survives admission and that a later boundary edit leaves already loaded chapters outside its range unchanged. A loaded Project Outline jump uses a selection-only transaction and focuses the editor before asking ProseMirror to scroll. The unit check covers leading page breaks and a chapter without a text block. Project Outline can request the next unloaded chapter using the same forward read. It moves the selection only after admission. The jump's scroll does not trigger admission of another chapter. A click on the immediately preceding chapter inserts its marked page at the top and maps existing selections and history forward. If another outline choice cancels the jump while the read finishes, or if a backward scroll requests the chapter, the editor anchors to the old first page. It adjusts for changes in the height above that page as the new chapter reflows. The browser test checks the old text position and caret after a prepend flows across several pages.

The [Git Undo workspace trial](../persistence/manuscript-editor-plan.md#development-only-git-undo-trial) records verified authored snapshots without reflow during recording. A history move leaves an unchanged editor mounted. If its loaded chapter bodies change, it opens the active chapter and reuses the normal cooperative paginator. The initial page already has its index when a view mounts during a guarded move. This prevents a cycle in which ProseMirror redraws a page and the observer writes its missing index again. The default editor and the paged chapter and neighbor trials still use ProseMirror history when launched without Git Undo. See the [persistence entry](../persistence/change-log.md#first-desktop-project-workflow) for validation.

The [paged Git Undo trial](../persistence/manuscript-editor-plan.md#development-only-git-undo-trial) now verifies Cut, typed replacement, and text paragraph Paste across several loaded chapters. It keeps the first chapter ID and removes the later markers in the selection. The authored reader compares the surviving text and all unrelated loaded chapter bodies before accepting the transaction. Endpoint mapping starts at the relevant chapter marker. Unsupported content is refused. The local-history neighbor trial still handles one boundary per edit. Native Undo restores the retired chapters from the previous revision. The original paginator and its scheduler did not change.

The paged chapter workspace now anchors an outline destination until the paginator reaches its start page. The initial selection scroll alone could leave the opening offscreen when earlier pages reflowed. Chromium and WebKit verify that the opening remains visible, wheel input releases the anchor, and the adjacent jump keeps the same editor and revision. The default editor and shared scheduler are unchanged.

The large-window trace showed that the catch-up modal intercepted outline clicks while background layout ran. The Git Undo trial now shows an inline status without taking focus. Other views keep the modal. A queue test covers both presentations at once and checks that the inline status clears on completion. All 27 focused pagination tests passed. The [retention benchmark](../browser-performance/context.md#separate-navigation-from-catch-up-layout) verified outline clicks while the status was visible. The layout target and scheduler are unchanged. A later [Chromium trace](../browser-performance/context.md#trace-the-remaining-layout-work) found repeated full browser layouts before the cached outline click. Moving focus away from the editor removed the selection-update stacks but left nearly the same layout cost. A [benchmark-only CSS comparison](../browser-performance/context.md#compare-page-containment-without-unloading-chapters) found that skipping offscreen page rendering reduced layout cost without removing page nodes. It preserved the tested page geometry and two-chapter copy in Chromium. Layout containment alone did not reduce the cost. The WebKit follow-up passed the caret, automatic page split, and wide edit checks with offscreen rendering. The longest frame gaps increased in the dense workload. Offscreen rendering stays benchmark-only. A later [WebKit step probe](../browser-performance/context.md#measure-pagination-steps-during-webkit-frame-gaps) found that one page dispatch dominated the longest gap with normal rendering. The dispatch cost grew with the mounted window. The [reduced rendered range experiment](../browser-performance/context.md#keep-a-smaller-range-of-page-contents-rendered) kept all page nodes and skipped older checked page contents. It preserved scrolling and wide copy but made the longest measured WebKit gap worse. A [standalone mounted-page fixture](../browser-performance/context.md#mount-a-smaller-slice-of-the-page-document) reduced a WebKit overflow split from 50–51 ms with 256 pages to 6 ms with seven. It verified the moved caret and exact authored bodies. A Shift-click remounted the selection's pages and verified formatted copy. The [batch follow-up](../browser-performance/context.md#compare-wide-selection-and-snapshot-restoration) verified controlled wide Cut, replacement, formatted Paste, and visits to alternate in-memory snapshots. Keeping the whole selection in the backing model let the viewport stay bounded and removed the large cost of mounting the selected pages. The [endpoint probe](../browser-performance/context.md#restore-selection-after-page-boundaries-change) verified selection restoration after a paragraph split moved. This works between verified projections of the same authored content. The [revision-selection check](../browser-performance/context.md#carry-a-selection-into-a-different-revision) preserves exact matches and collapses the range when an endpoint is missing or ambiguous. The [stress batch](../browser-performance/context.md#stress-wide-edits-in-the-bounded-view) extended the bounded edit checks to 188,358 selected characters. It separated view and model work from the synthetic clipboard cost. General editing and Git integration remain open. These diagnostics did not change the editor or select an unloading policy.

The [bounded Git Undo option](../persistence/manuscript-editor-plan.md#try-the-bounded-page-window) swaps unneeded page contents for empty fixed-size node views. It preserves the model and mounts the pages needed for measurement and selection. It refuses a same-chapter Cut across unmounted pages rather than risking a partial clipboard result. The default editor and scheduler are unchanged. See the [retention results](../browser-performance/context.md#measure-the-bounded-window-in-the-workspace). Outline jumps now align the opening at the top, including on a tall viewport when the destination is the final chapter. Chromium and WebKit check alignment after adjacent admission and when the chapter is already loaded. The Git Undo trial now groups a verified Enter at an automatic continuation with immediate typing. The bounded option uses authored caret bookmarks rather than page positions. This restores the edit point across several paragraph breaks even if the page boundary moved. Each queued revision move restores the caret before the next move starts. See the [persistence entry](../persistence/change-log.md#first-desktop-project-workflow) for recording and validation details.

**Git Undo scrollbar stability.** Long chapters could spill outside unfinished page boxes. The Git Undo trial now clips that overflow without making pages independently scrollable. The bounded window preserves the scroll position during page remounts and pagination, which can otherwise move the viewport in WebKit. Its outline alignment stops when a separate scroll movement occurs, even without a wheel or pointer event. The scrollbar, the default editor, and the pagination model are unchanged. The browser regressions failed before the fix and now pass in Chromium and WebKit. They cover a dense chapter and moving the scroll position during an outline jump. Existing wheel and last-chapter alignment checks still pass. See the [persistence entry](../persistence/change-log.md#first-desktop-project-workflow) for the full suite results.

**Jump to the manuscript boundaries.** In the Git Undo workspace, `Cmd+↑` sets the caret at the start of the first chapter and scrolls its opening to the top. `Cmd+↓` places the caret at the end of the final chapter. The existing queue can temporarily target the final page without scrolling the viewport. The paged view reveals the end once that page is ready. Interaction cancels the request and restores the viewport target. Browser tests exercise a dense final chapter with an explicit break in regular and bounded rendering. The paginator and default editor are unchanged. See the [persistence entry](../persistence/change-log.md#first-desktop-project-workflow) for the destination read and failure checks.

**Default paged project editor.** Desktop projects now use the bounded page window and Git Undo without a launch flag. The browser comparisons keep the earlier gap and unbounded renderers so their layout and editor behavior can still be tested. No alternate desktop editor is exposed. The paginator still updates the page model on the shared queue. See the [persistence entry](../persistence/change-log.md#first-desktop-project-workflow) for validation and current limits.

**Cross-platform pagination fixtures.** The Bold-and-Undo selection tests widen marked text with fixture-only CSS. They require a moved page boundary after Bold and the original boundary after Undo, with exact text and selection checks in both directions. The original-editor capture comparisons now require extra paragraphs without assuming a browser-specific fragment count. They still verify exact text, marks, and the unaffected chapter prefix. The narrow-page Paste fixture uses shorter opening paragraphs in the non-target chapters to leave headroom under the setup step cap. It keeps the 16-chapter setup and the late automatic boundary under test. The Ubuntu WebKit smoke suite and the macOS word-processing comparisons passed. The wheel-navigation comparison sizes the viewport using the measured gap, then requires the second chapter to enter view through real wheel input. All 25 manuscript-boundary cases passed in an Ubuntu WebKit container. The viewport-restart comparison checks the collapsed caret at its exact authored offset, even when the inserted text spans pages. The revised Git history suite passed 143 cases in macOS Chromium and WebKit, with one engine-specific skip. The full Ubuntu WebKit word-processing run still encountered three failures that also reproduced on the unchanged branch: two authored-save-source Undo cases and the synchronous baseline of the cooperative-open benchmark. Windows Chromium needs a CI rerun. Production pagination and history are unchanged.

**Desktop outline follows the viewport.** The paged editor reports the chapter at the top of the viewport and the progress through its laid-out pages. It batches geometry reads by animation frame and uses the existing page boxes, including placeholders. It does not move the caret or request extra chapter reads. Chromium and WebKit verify scrolling within a chapter and across the next chapter boundary, then back to the opening.

## Merged PRs

### `bh/initial-save-reopen-prototype` — Authored content round-trip evidence

**Merged 2026-12-24 (UTC).** [PR #93](https://github.com/benyakirten/writers-ide/pull/93).

No pagination behavior or schema change. The storage branch now tests the real paginator with two page widths and a reopened document. Marked paragraph continuations round-trip, but an automatic filler is identical to an authored blank and a split heading has no continuation marker. These findings limit what a save can infer from the current model. The approved [isolated layout marker experiment](../persistence/pagination-provenance-design.md) uses production measurements and fixture-only transactions to distinguish these cases. It also records a production integration blocker: Undo can leave a stale endpoint when layout splits the block that typing promoted from filler. The fixture uses the same repair for verified chains of one or more split boundaries and includes its inverse in Redo. Browser tests cover Redo after a measured width change. A cross-page range replacement and its Redo still leave an unresolved snapshot, so the result does not establish a general marker repair rule. The [authored project history experiment](../persistence/authored-project-history.md) reuses the fixture measurement helper to rebuild a page projection after project Undo and Redo. Its bounded keyboard trial now counts page visits and page wrapper reuse after a real cross-page replacement. The tested full projection visits all four pages even though the last page after an explicit break is unchanged. The opt-in prefix comparison visits three pages and keeps that last page's DOM wrapper. A width change falls back to the full path. This measures visits by the fixture's pagination pass, not a general rendering speedup. The app schema and paginator are unchanged. See the [storage validation record](../persistence/change-log.md#bhinitial-save-reopen-prototype--initial-design-and-standalone-savereopen-fixture).

The Playwright regression for displaced Select All now accepts a DOM event and narrows it to a keyboard event before handling the shortcut. It still removes the listener only after a matching key press. No editor or pagination code changed. The typecheck and the default Chromium and WebKit suites passed.

### 2026-12-19 — [#86 — Durable bundled plugins](https://github.com/benyakirten/writers-ide/pull/86)

**Status: Merged 2026-12-19.** Merge evidence: `57da90d0ef297bc37c988cebc2d4351076f7129d` on `main`.

#### Plugin planning documentation maintenance

The [pre-acceptance Discard verification mode](../plugins/enablement-bundled-durable-review.md#ubuntu-pre-acceptance-discard-verification) now invokes the existing fence in the opt-in editor. It leaves pagination live until confirmation, then cancels only the existing pagination jobs and retains the pinned editor. No pagination algorithm, queue contract or ordinary startup behavior changed. The portable unit pipeline passed. The owner reported a passing packaged Ubuntu pre-acceptance run. The separate accepted-close mode reuses the same fence and awaits physical cleanup before reporting host completion. Linux verification for accepted close is pending. See the [plugin entry](../plugins/change-log.md#durable-bundled-plugin-planning) for the native boundary and validation.

Finalizes the confirmed #85 documentation merge metadata without altering its historical content. The owner-approved [exact workspace discard fence](../plugins/enablement-bundled-durable-review.md#approved-and-implemented-exact-fence-contract) is now implemented internally. Confirmation closes admission synchronously, returns the same retained promise and captures immutable model references after entered dispatch/view updates finish. Later roots, including selection-only changes, reject before handlers/appends. Direct state guards permit only cleanup plugin-subset removal that preserves schema, document, selection, stored marks and surviving plugin state. The admitted-root installer is private to dispatch, not a method on the view. See the [discard-fence validation record](../plugins/change-log.md#durable-bundled-plugin-planning). Review found baseline/history removal was possible; the fix retains every constructor-original state plugin in order. Regressions reject history, all-plugin and baseline removal through `updateState`, `update` and `setProps`. Capture checks that supplied owners have pinned membership collections and records. Fifteen added coordinator tests include owner-consistency and failure cases. Tabs and editor/component registries pin membership and mount identity. Pagination suspends production and cancels/removes its job records without stopping unrelated shared-queue work. The model-mutating pagination algorithm is unchanged.

Input, composition and pagination stay live before confirmation. Cancel resumes session admission only; it neither drops pending input nor restarts pagination. Research found no supported input-settlement acknowledgement in installed ProseMirror 1.42.9 or the inspected upstream snapshot. That remains a future Save-and-close limitation, not a discard blocker. No timer, forced IME commit, private observer API, dependency patch or pagination redesign was adopted.

Private provider reconciliation defers physical removal until entered work returns. The private cleanup bridge is now implemented. The bundled session passes `ownCleanup` through the catalog to the default-source provider entry. Disposal awaits the real private `whenCleanupSettled()` result and retains synchronous disposal failure too, aggregating both if needed. `context.own` callbacks and service `dispose()` remain synchronous; the public SDK is unchanged. The session observes cleanup promises immediately, removes settled tracking records and retains the first failure across disable/reactivation. Failure makes management unavailable, refuses new management/preparation and notifies the current manager subscriber. A throwing listener releases its capacity. Shutdown retains one promise, awaits coordinator shutdown and all pending physical removals even if assembly disposal fails, then closes the source. Host and physical-cleanup failures are aggregated if both occur. The singleton lease admits no replacement while pending or after rejection.

Real-manager integration tests do not mock `whenCleanupSettled()`. Held gates delay shutdown until behaviors/renderers are removed. Tests preserve document, selection, stored marks, baseline history, surviving keyed state and mount identity. An actual `updateState` cleanup failure rejects shutdown and prevents lease replacement. The session caches frozen preparation wrappers in a `WeakMap`. Retained `resume()` calls recheck availability, so delayed cleanup failure cannot release preparation or restart automatic work. Core settlement-promise identity, duplicate-handle identity and stale rules are preserved. A regression covers refusal after failure. The browser fixture now samples exact baseline plugin identities immediately when shutdown fulfills, before `tick()` or inspection, and asserts `cleanupAtShutdown: true`.

Final results after the last runtime change are main-agent tool results confirmed by the owner: **84/84 focused tests across four files**, including **31 session tests and 13 private-fence tests**; the full `pnpm test:unit:ci` pipeline; `pnpm build`, then **46 smoke cases**, then **60 word-processing cases including eight fence cases**; and `pnpm lint` and `git diff --check` all passed. The browser commands were `CI=true pnpm test:smoke --workers=2` and `CI=true pnpm test:word-processing --workers=2`. The standalone `pnpm check` rerun reported only the known `Modal.svelte:4` generic-props and `e2e/pagination-selection.test.ts:147` `KeyboardEvent` listener errors, plus five DnD warnings, with no changed-file errors. These frontend results do not qualify native shutdown. No native/desktop application launch or remote CI ran for this slice. The normal route does not invoke confirmation; native wiring, control/startup integration, consent/status UI and desktop execution remain separate work.

The documentation-only bridge follow-up passed scoped Oxfmt for **12 changed Markdown files**, `git diff --check` and local checks of **1,002 file targets and 461 heading fragments**. Both affected changelogs' merged sections are unchanged. External URLs were not checked. No runtime tests, build, broader validation or desktop application ran for this documentation follow-up.

Earlier validation, before the cleanup bridge: the main agent tool-verified the focused editor/pagination/plugins/fence unit command: **1,111 tests across 52 files passed**. The full `pnpm test:unit:ci` pipeline, `pnpm build` and `pnpm lint` passed. `CI=true pnpm test:word-processing --workers=2` passed **60 Chromium/WebKit cases**, including all **eight discard-fence cases** after fixture shortcut initialization. `CI=true pnpm test:smoke --workers=2` passed **46 cases**. These earlier results are tool-verified, not owner-reported. They do not establish current broad validation of the cleanup bridge. `pnpm check` still reports the existing `Modal.svelte:4` generic-props and `e2e/pagination-selection.test.ts:147` `KeyboardEvent` listener errors, plus five DnD warnings; no changed-file errors were reported. Synthetic composition is not OS IME qualification. Browser observation of eventual removal alone does not prove that the session promise awaits it; the real-manager tests above now cover that wait. No native/desktop application launch or remote CI was run for this slice. Earlier scoped Markdown Oxfmt and `git diff --check` passed. Earlier local documentation checks resolved **1,000 file targets and 461 heading fragments across 12 Markdown files** and confirmed both affected changelogs' merged sections were unchanged. External URLs were not checked. See the [same cumulative plugin entry](../plugins/change-log.md#durable-bundled-plugin-planning) for exact commands, related implementation and limitations.

### 2026-12-06 — [#85 — Add some app integration docs](https://github.com/benyakirten/writers-ide/pull/85)

**Status: Merged 2026-12-06.** The [authoritative PR record](https://api.github.com/repos/benyakirten/writers-ide/pulls/85) reports `merged_at: 2026-12-06T06:11:15Z` and merge commit `fcd1eed79a74ee5196cf6d47b38d16e766960b11`. Merges `main` into the documentation branch. Records the owner-confirmed passing CI results for the Backspace and document-replacement regressions. Moves their implementation record to merged PR #84 with verified merge metadata. Preserves the existing heading links and packaged-platform limitations. No runtime code changes. CI success is owner-reported; individual job artifacts were not independently reviewed.

Validation: repository `pnpm lint` and `git diff --check` passed. A local link check resolved 738 targets across eight changed Markdown files, including the preserved implementation headings. The diff against `origin/main` contains only documentation. Runtime suites were not rerun for documentation-only changes.

### 2026-12-06 — [#84 — Production app integration](https://github.com/benyakirten/writers-ide/pull/84)

#### Page-aware Backspace and feature-owned keyboard formatting

**Status: Merged 2026-12-06.** The [authoritative PR record](https://api.github.com/repos/benyakirten/writers-ide/pulls/84) reports `merged_at: 2026-12-06T06:04:30Z` and merge commit `eb83b809d0faba6bf6b25d368966735883f6f94c`. The owner approved ordinary Backspace behavior across automatic pages, explicit-break removal and one-level de-indentation at paragraph starts. The current model-mutating page representation remains unchanged.

The app-owned `backspace.ts` keymap runs before the base keymap. At a top-level paragraph start, positive indentation decreases by one level without deleting content, including on an empty paragraph. At zero indentation, adjacent automatic pages and their boundary paragraphs join through ordinary mapped ProseMirror steps. For a continuation paragraph, Backspace deletes the preceding grapheme or inline atom as in continuous text. Unicode sequences may span marks or page fragments. A preceding explicit `pageEnd` is removed without joining authored paragraphs. Empty wrappers disappear without discarding populated content or the final valid page/block. Selection maps and user undo/redo remain intact. Unsupported shapes and noncollapsed selections fall through to existing behavior; Delete and word/line deletion bindings are unchanged. Nested blocks and general list semantics are not added.

Formatting keyboard commands now belong to Basic Menu's activation-owned behavior, not the editor baseline. Enter, deletion and undo/redo remain app-owned and available when the feature/provider stops. The provider is displayed as Editor integration without changing its API or machine identity. See the [related plugin entry](../plugins/change-log.md#production-application-integration) for plugin ownership, window defaults and management changes.

The owner later reported macOS WebKit failing during document-replacement setup, before Backspace ran. Both logical endpoints were `-1`, meaning the browser selection was outside the editor. The helper previously sent select-all once and then only waited for a valid range. It now reacquires focus and select-all during bounded setup polling, verifies the current text length and complete in-editor range, then performs replacement once. A test-owned microtask displaces the first select-all to the document body and reproduced the exact `-1` endpoint failure in both engines before the fix. No editor/pagination runtime code, Backspace action, timeout or preservation assertion changed. Only precondition setup may repeat. The corrected setup/outdent subset passed **24 repeated Chromium/WebKit cases**, followed by **46 smoke cases** with `CI=true`, two workers and no test retries. The owner subsequently confirmed that all CI passes after the correction. Exact run IDs and job artifacts were not independently reviewed.

Unit coverage includes indentation, automatic/explicit boundaries, marks, Unicode, inline atoms, mapped caret/history, empty pages, fallthrough and key aliases. A focused review identified a Unicode Prepend character absorbing a placeholder for an inline object after the caret. Two regressions reproduced deletion of the following image/line break. Grapheme segmentation now stops at real non-text inline boundaries and both regressions pass. The final command suite passes **29 tests**. Real-browser cases cover populated/empty indented paragraphs, continuation deletion and explicit-break deletion with content/caret/history checks. The full unit pipeline and **42 Chromium/WebKit smoke cases** passed after the correction. The wider word-processing suite passed **52 browser cases**. Normal frontend builds pass. Whole-app checking still reports only the existing `Modal.svelte` generic-props error and five DnD warnings. Repository lint, `git diff --check` and 791 local link targets across ten changed Markdown files passed. The normal macOS debug app was rebuilt after these changes. The owner confirmed paragraph-start outdenting, automatic-boundary deletion, explicit-break removal and undo in the packaged walkthrough. This is owner-reported manual verification, not automated native-engine evidence. CI success is owner-reported above. Windows/Linux packaged verification and minimum-macOS coverage remain outstanding. No schema or paginator algorithm redesign is included.

### 2026-12-05 — [#83 — Create plugin enablement layer](https://github.com/benyakirten/writers-ide/pull/83)

#### `bh/create-plugin-enablement-layer` — Browser replacement setup

**Status: Merged 2026-12-05.** The [authoritative PR record](https://api.github.com/repos/benyakirten/writers-ide/pulls/83) reports `merged_at: 2026-12-05T20:27:19Z` and merge commit `ca34b272a35b23d9ffd81dd5c058edf15ec78616`. The owner reported macOS and Ubuntu WebKit failing before document replacement because the Plugins launcher lost focus after browser selection was cleared.

The replacement regression now clears selection and waits for `selectionchange` before focusing the launcher. It establishes launcher focus and an empty browser selection together. Only this precondition setup may repeat if pending editor work changes those facts. Document replacement, typing, formatting, undo and their assertions are not retried. Existing focus, text, caret, page-fit and final page-count assertions remain. Production editor and pagination behavior are unchanged.

The exact reported focus failure has not reproduced locally. Before this change, 40 focused WebKit pagination-selection cases passed. A broader 96-case WebKit smoke run passed 95 cases but exposed a separate timeout in `selectWithKeyboard` during the provider-cascade test. This setup correction does not claim to fix that separate intermittent selection wait. After the change, **80 repeated Chromium/WebKit pagination-selection cases** passed with `CI=true`, two workers and no test retries. The complete **24-case Chromium/WebKit smoke suite** also passed with the same worker count. Repository lint and `git diff --check` passed. These are macOS-local results, and the exact reported focus failure remains unreproduced locally. The owner subsequently confirmed that CI and app verification all passed. This is owner-reported confirmation after the correction; no exact run IDs, additional platform details or merge metadata were supplied or inferred. Related native enablement work and owner-reported passing application-integration tests are recorded separately in the [plugin entry](../plugins/change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning).

### 2026-11-29 — [#81: Stage 2 baseline readiness, formatting boundary and shared tasks](https://github.com/benyakirten/writers-ide/pull/81)

**Status: Merged 2026-11-29.** Branch: `bh/phase-2-plugin-transition`.

Merge evidence: [GitHub PR metadata](https://api.github.com/repos/benyakirten/writers-ide/pulls/81) reports `merged: true`, `merged_at: 2026-11-29T15:45:49Z`, and merge commit `40a058a54dbdf12e47e92494262260b10e06c1ac`.

#### Context

This branch separates feature services and reusable tasks from the general plugin host. Owner-approved Parts 3A–3B also add word-processing APIs and behaviors. A behavior is a ProseMirror plugin installed through that API. Its connection owns it and removes it when the connection closes. The existing page model and reflow algorithms remain in place. See [current context](context.md) for the editing and pagination terms used below.

#### What changed and why

**TypeScript declarations.** The repository-wide convention uses types for data and interfaces for behavior. Formatting summaries, requests and node-view props are data types. Split-search predicates and plugin factories are callable interfaces. Search, formatting and pagination runtime behavior is unchanged. See the [contributor rule](../../CONTRIBUTING.md#use-types-for-data-and-interfaces-for-behavior) and [audit validation](../plugins/change-log.md#typescript-declaration-convention).

**Processing-step readability.** The repository-wide [readability rules](../../CONTRIBUTING.md#keep-processing-steps-separate) separate view projections from set/map construction in the word-processing service. The pagination sample uses named case/page/paragraph helpers and separates round construction from flattening. Sample content, source labels, page breaks and reflow algorithms are unchanged. The [cross-repository audit](../plugins/change-log.md#processing-steps-and-named-inline-implementations) records validation.

**Viewport-driven renderer geometry checks.** The renderer-pagination test now visits the document end as reflow creates pages before asserting that all pages fit. A wider monospace-font probe reproduced the CI failure mechanism: pagination was settled at target 6 while page index 6 overflowed by 10 CSS pixels. Scrolling extended the target and produced eight fitting pages. A monospace variant now exercises the full renderer growth/shrink/removal/content/caret/undo sequence, and failure diagnostics expose target progress and overflowing bounds. The 15-second timeout and 0.5-pixel tolerance are unchanged. Production pagination is unchanged. The dedicated Chromium/WebKit word-processing suite passed **52 tests** locally. Actual Ubuntu WebKit confirmation remains pending; the earlier CI font configuration was not independently inspected.

**Selection-fixture setup synchronization.** The owner reported macOS WebKit leaving the sample document unchanged during `replaceDocument`, before the overflow assertions. Local stress runs reproduced replacement retaining sample text and transient collapsed-range setup failures. Setup now sends select-all directly to the editor and verifies the complete logical range before Playwright's locator-scoped contenteditable fill. It then verifies focus, exact text and the collapsed logical caret at the new document end. Range setup re-resolves endpoints against the current DOM until the requested range is observed after selectionchange. Only setup is repeated; typing, formatting, undo and their content/geometry assertions are not replayed. A browser regression replaces a long document and then a short one while another control is focused and the DOM selection has been cleared. No private editor hooks, model transactions, sleeps, longer timeouts or production pagination changes were added. Final local validation passed **120 repeated Chromium/WebKit selection cases** with CI settings, two workers and no test retries, followed by all **24 smoke tests**. Repository lint, performance typecheck and `git diff --check` passed. New macOS CI confirmation remains required.

**Reliable undo baselines.** Formatting/reflow range tests now show the first page and wait for fitting content before recording its split. A smoke trace had recorded an unpaginated offscreen page containing all 4,340 characters. Undo then correctly produced a 1,792-character split, which did not match that baseline. This test correction does not weaken assertions or change selection helpers or production pagination algorithms.

**Feature-owned formatting.** Formatting contracts and the code that connects formatting to ProseMirror moved to `src/lib/editor/prosemirror/menu/basic/`. The general host no longer requires formatting.

The feature-local `scope-formatting-service.ts` handles ownership:

- It copies data and requests.
- It registers subscription cleanup through `context.own`.
- It uses `context.signal` to stop access when the plugin stops.

The approved Part 3A then replaces service injection from the route. `createFormattingPlugin()` resolves a required word-processing provider. A provider exposes an API to consuming plugins. Formatting creates `FormattingService(provider)` for each activation, meaning each enabled lifetime of the plugin.

The move preserves existing behavior:

- Requests still check the active view and revision to reject stale work.
- Peer-paragraph traversal remains safe. Resources are still acquired only when needed.
- Cleanup, error isolation and the full bridge test suite remain.
- Basic Menu still owns commands that do nothing at a caret, mutually exclusive marks and commands that account for paragraph continuations.

Stopping the provider does not destroy editor views owned by its sources. No generic service bus or external permission model is introduced.

**Implemented read-only grouping extraction.** The public `@writers-ide/word-processing/structure` entry exports exactly `groupSelectedBlocks`, `identifyBlockGroup`, `BlockReference` and `SelectedBlockGroup`. The algorithm was extracted unchanged from PageLayout. Its old grouping methods map/delegate to the same library while preserving the old API. The module uses type-only ProseMirror imports and has no DOM, Svelte or app imports. State-specific nodes/positions describe single blocks or head/continuation pairs under the existing page/block model. This does not extract/redesign pagination, change continuation semantics or add arbitrary-schema support.

Basic Menu's `FormattingService` uses the public structure API and feature-local `formatting-actions.ts`, `selection-coverage.ts` and `formatting-policy.ts`. It no longer imports private actions/selection helpers, PageLayout, constants or clamp. Legacy app `ActionUtilities`/`SelectionUtilities` delegate to feature-owned code as interim source-compatibility wrappers; `splitParagraph` remains app-owned. Formatting rules remain in Basic Menu. It is not separately packaged: private UI translations/icons/string utilities, locale migration and bundled registration remain unchanged. The [plugin entry](../plugins/change-log.md#implemented-sdk-and-formatting-foundation-slice) records the SDK outcome and remaining runtime gates.

**Shared tasks, Part 1.** Private `@writers-ide/tasks` owns generic `WorkQueue` mechanics. It provides iteration, generator, async and bundled-worker helpers. The library has no shared global queue or editor dependency.

Queue ownership stays explicit:

- The app keeps its queue instance and compatibility exports. `createApplicationPluginHost` shares that instance by default.
- Standalone hosts can receive `workQueue`. Otherwise they create independent queues.
- Pagination invalidation, layout revisions, catch-up UI, budget, fairness and model-mutating algorithms are unchanged.

`context.tasks` belongs to one plugin activation. It adds no contribution capabilities. Its ownership rules are:

- Task replacement keys stay within that activation. They cannot replace another activation's work.
- Cooperative tasks yield between small steps. Their helpers acquire and release queue leases. A lease keeps the queue running until released.
- Async and worker tasks need no lease.
- Handles expose progress and errors as they change. Outcome promises do not reject.
- Unloading a plugin cancels only its work.

Task errors appear in management. They do not disable plugins or fail an otherwise successful deactivation. Activation and host-cleanup failures still affect lifecycle success.

Short commands and hooks stay immediate. The soft budget cannot interrupt a running step. Editor results require synchronous current-state validation and application after yielding. Parts 1–2 and 3A–3B are implemented but unmerged. Part 3C custom content/schema work and Part 4 external loading/native enforcement retain separate approval gates. No pagination redesign is authorized. See the [plugin entry](../plugins/change-log.md) and [task guide](../../packages-js/tasks/README.md).

**Word-processing provider, Part 3A.** The owner approved callbacks that use live `EditorState` and `EditorView` objects synchronously. Edits go through the provider. Private `@writers-ide/word-processing` has no app imports.

`createWordProcessingPlugin(sources = defaultWordProcessingSources)` connects the API to existing views, active tabs and editor updates. These inputs are called sources. The route registers provider and formatting. Formatting's required dependency activates the provider.

Stopping the provider also stops its dependents and revokes their API resources. It does not destroy views owned by the sources. History, the fixed schema and model-mutating pagination stay intact.

Exact result targets contain `{ viewId, documentId, revision }`. Revision tokens increase across service restarts within the module. These editor-state revisions differ from layout revisions. A selection-only change makes an editor target stale without invalidating layout.

The editor API checks requests before using them:

- `inspect`, `edit`, `runCommand`, command registration/execution/listing and `applyResult` check that the target is current. They also check cancellation signals, lifetime, editability and any active-view requirement.
- Stale task/worker results are discarded. They are not mapped to new positions or redirected to another view.
- Commands capture at most one transaction. They apply only after returning boolean `true` synchronously and passing another validation.
- These commands belong to the editor service. They are not ProseMirror plugin registrations.
- Nested inspection is allowed. Nested edits and edits during notifications return `busy`.

Cleanup releases subscriptions to editor sources and reactive updates. It also releases connection callbacks and registry resources.

Callbacks remain trusted code. Rejecting a Promise-like return cannot undo an already-started async body or raw dispatch. Do not retain transactions or live objects. `tr.before` checks document identity, not the originating state. An old same-document transaction with a fresh target can pass that check while violating the contract.

Independent opt-in QuickFormat uses the public provider and upstream `toggleMark`. It supports `bold`/`strong`, including stored marks for future typing. Only its browser fixture registers it; the default app does not. See [plugin context](../plugins/context.md), the [plan](../plugins/implementation-plan.md) and the same cumulative [plugin branch entry](../plugins/change-log.md).

**Behavior reconfiguration, Part 3B.** Owner-approved `EditorState.reconfigure` changes the installed plugins without recreating the editor view. It keeps the same schema, document, selection, stored marks and history. It creates no transaction or undo entry.

Each connection owns its behaviors. A factory creates a behavior for a view. Factories and cancellation signals are per view. An optional list of view IDs restricts where a behavior is installed.

Ordering stays predictable:

- Managed plugins run before the baseline, meaning the plugins already installed by the editor.
- Higher priority runs first. Equal priorities keep insertion order.
- Baseline plugin objects and their order remain unchanged.

Plugin state is associated with a key. Surviving plugins keep that key and their state. This includes generated keys from upstream plugins that did not declare an explicit key. Surviving factories and wrapped Plugin objects also remain the same objects. ProseMirror may still recreate resources attached to plugin views.

Ordinary behavior registrations reject `nodeViews` and `markViews`. Part 3C's first slice supplies separate registration APIs for rendering existing schema types.

**Accepted transaction events.** App dispatch now uses `applyTransaction`. The root is the transaction sent to dispatch. A filter can reject it. Plugins can also append transactions after accepted changes.

Events follow this order:

1. ProseMirror calculates the accepted transactions. If the root is rejected, there is no `PreUpdate` event or DOM update.
2. Every accepted root or append emits `PreUpdate`. PageObserver reads each transaction's own before/after documents and positions. It must not interpret appended positions against the root's starting document.
3. One final update changes the rendered DOM.

The unchanged `normalizePageIndexes` helper moved to `view/page-indexes.ts`. Optional synchronous `sources.prepareTransaction` prepares managed appended transactions. Preparation happens before application and the check against the current document. The app combines it with page-index and stored-mark normalization. This is not schema migration or a pagination redesign.

**Behavior lifetime and failures.** Reconciliation brings installed behaviors into line with current registrations and editor sources. It runs in a microtask, after the current synchronous work finishes. It runs outside plugin hooks. This also happens when sources arrive without ordinary subscribers.

Before applying changes across views, staging checks whether sources, lifecycle or input state changed. It preserves transactions dispatched during plugin-view setup or update. If reconciliation does not settle within 16 passes, it quarantines all still-active registrations. Quarantine stops their callbacks immediately. Removal of the installed plugins happens later.

Runtime failures also stop a registration's callbacks immediately across views. The temporary fallback behavior is specific:

- A filter that fails first rejects the transaction. Later calls through the inactive filter allow it.
- An inactive append hook returns null, adding no transaction.
- Plugin state application temporarily retains its previous value.
- Guarded plugin properties use safe fallback values. Plugin-view cleanup failures are contained.

These measures cannot roll back arbitrary callback effects. They cannot interrupt CPU loops or unlimited ProseMirror append cycles.

Failure reporting stays separate from removal:

- Optional source observers and connection `reportError(error)` receive independent reports.
- The host attributes a report only to the exact consuming plugin activation while it is live.
- Late reports and reports from revoked connections are ignored.
- Reports use phase `provider`. Reporting does not disable the plugin.

Official and third-party features use the same APIs. They do not provide privileged built-in access or a security sandbox. See [behavior contracts](../plugins/context.md#lifecycle-owned-behaviors-part-3b-implemented).

**Renderer geometry, Part 3C first slice.** The app's word-processing sources now implement optional `invalidateLayout(viewId)` by calling `PageObserver.invalidate`. Renderer installation/removal requests invalidation after reconfiguration. One lazy resize observer per view tracks registered renderer resources. Inline renderers include a containing layout box. A shared child-list observer refreshes those targets after mounting and page reparenting. The work visits registered resources, not the document model.

Initial size delivery establishes a baseline. Later dimensions and installed-set changes are coalesced into an animation frame. Source notifications, selection changes and renderer reconstruction do not themselves invalidate layout. Provider disposal preserves a final fallback invalidation for live, identity-matching sources. Schema fallback and Svelte boundary recovery preserve document content and history. Pagination algorithms and schema remain unchanged. See the [renderer contracts](../plugins/context.md#existing-content-renderers-part-3c-first-slice-implemented).

**Editorial clarity.** The pagination and docking guides also explain their terms and event flow in shorter sentences.

#### Tests and recorded validation

Queue regressions remain at the compatibility path. Added library and host tests cover task ownership. A separate production-built fixture uses `e2e/tasks.test.ts`, `e2e/fixtures/tasks/` and `playwright.tasks.config.ts`. It checks emitted module workers, transfers, cancellation after startup, errors/recovery and shared queue ownership. `pnpm test:tasks` is separate from app smoke/e2e. Browser Smoke CI runs it for the selected engine. The worker helper imports no Svelte, app or DOM runtime code.

The Part 3A fixture uses the actual app adapter, generic host, real ProseMirror views/history and a bundled worker. It does not import or register Basic Menu. Its six scenarios cover formatting, focus, orientation remounting, undo, stale/cancelled/closed-view results, independent same-document views, cascade revocation and reactivation. The initial 12 Chromium/WebKit cases passed with the fixture build. The app manager regression also verifies manuscript, formatting and undo preservation through provider disable/re-enable.

Part 3B adds three [opt-in proof consumers](../../src/lib/editor/prosemirror/behaviors/README.md) with public command IDs:

- Upstream ellipsis/em-dash input rules and `undoInputRule` test that plugins without explicit keys keep their original state identity.
- A selection example uses transaction metadata associated with a plugin key. It maps visual decorations to new document positions without adding authored marks.
- A worker example captures at most 32,768 selection model positions and 1,024 chunks. It does not scan the full manuscript or join tokens across nodes. Per-view cancellation signals and exact targets reject stale output. Accepted output is applied through fresh transaction metadata.

`BehaviorFixture.svelte` extends the existing fixture behind explicit opt-in, not on the default route. Six new scenarios/twelve cases join the existing twelve for 24 word-processing cases across Chromium/WebKit. Existing CI includes both files; main app e2e excludes the new file.

Earlier cumulative renderer validation passed:

- 1,191 unit tests in 52 files. These include 79 behavior cases, 53 existing service cases and five actual-dispatch regressions.
- Final Chromium/WebKit app and smoke suites: 116 and 22 cases. They retain pagination geometry, caret/reflow/undo, docking, stylesheet and provider lifecycle coverage.
- Dedicated word-processing, provider and task fixtures: 50, 8 and 8 cases, with production builds. The word-processing suite includes six real-pagination geometry cases for renderer installation, block UI resizing, inline mark font changes, removal, caret/undo preservation and stable idle revisions.
- Lint, local Markdown target checks and whitespace checks.

`pnpm check` reported only the existing Modal type error and five old DnD warnings. There were no changed-file diagnostics. See the [plugin entry](../plugins/change-log.md) for cumulative outcomes and [docking](../dnd/change-log.md) for layout work. These results were verified during implementation. The earlier editorial revision did not rerun runtime tests. The Part 3C rendering work reran these suites.

The earlier editorial-only validation passed Oxfmt, heading-anchor, local file-link, fragment and whitespace checks without rerunning runtime tests.

Latest foundation validation (Node 26.8.1):

- `pnpm test:unit:ci` passed 1,207 app tests in 54 files, 35 SDK tests in two files and package-local TypeScript checking. The root CI script now runs all three.
- 160 focused extraction regressions passed. A Node-environment structure test verifies no DOM dependency, positions, selections and continuations. Existing pagination tests preserve behavior.
- `pnpm build` passed with existing alias/chunk warnings. Chromium and WebKit smoke each passed all 11 tests (22 total).
- Repository formatting and Oxlint passed through `pnpm lint`, with zero warnings/errors. Focused changed-code lint also passed.
- `pnpm check` failed on the existing Modal `$props` generic error (`Expected 0 type arguments`) and five preexisting DnD warnings, not changes from this slice.
- Offline lockfile-only installation succeeded for the `prosemirror-model` peer declaration; no new runtime dependency was downloaded.
- Local Markdown file-target checks and staged/unstaged whitespace checks passed. Heading fragments were not all checked.

These results validate the source extraction and existing application, not external-profile or packaged-plugin integration. The earlier cross-engine totals above remain historical evidence for their own changes.

#### Limits and follow-up

Initial app validation and a focused repeat hit an intermittent Chromium collapsed-selection timeout while establishing the caret regression's range. Pre-3B dispatch and current dispatch each passed five isolated caret runs. Part 3C's first full app run also encountered the caret timeout: 115 cases passed and one failed. A full repeat passed all 116 cases, and smoke passed all 22, without helper or assertion changes. This does not establish the cause or prove selection timing fixed.

The behavior fixture's structural split is not pagination geometry verification; the separate renderer pagination fixture uses real production geometry. No native or real-IME checks were run. Local validation used Node 24.6.0, below the repository's supported Node 24 range. Trusted callback guards are not security isolation. Part 3C's new-content/schema work and Part 4's loading/security design remain separately gated.

### 2026-11-08 — [#64: Break prose mirror into pages](https://github.com/benyakirten/writers-ide/pull/64)

#### Context

The owner described document page mutation as the quickest straightforward starting point. This PR established that initial pagination implementation.

#### What changed and why

Pagination changed the model using `doc → page+ → block+`. Each document held pages containing blocks. Overflow and underflow moved content between pages. Explicit breaks constrained movement. Estimated line counts enforced widow/orphan settings. Peer paragraphs represented one paragraph across page boundaries. They were reunited before reflow, and formatting commands accounted for the fragments.

Per-view observation tracked a valid prefix through the furthest visible page plus one. A layout revision identified obsolete work. Edits invalidated from the preceding page so content could flow backward. Document and view IDs were separate. Same-document views did not synchronize their edits.

A shared cooperative generator queue added scoped cancellation, priorities, progress and a dismissible catch-up dialog. DOM measurement stayed on the main thread. Automatic reflow did not enter user history.

#### Tests and limits

Numbered sample cases, mocked-geometry unit tests and real-browser checks covered geometry and content markers. Browser cases used standard and Retina pixel densities and independently scrolled panes.

Yielding between steps could not interrupt an individual measurement or guarantee the soft frame budget. History exclusion did not establish correct undo mappings in every case; #76 later addressed mappings. This PR did not establish complete selection/undo fidelity, general non-text layout, footnotes, headers/footers, collaboration or whole-document virtualization.

Merge evidence: [GitHub API](https://api.github.com/repos/benyakirten/writers-ide/pulls/64), `merged_at: 2026-11-08T13:23:10Z`, merge commit `b11d0d6`.

### 2026-11-12 — [#74: Add docs, remove custom editor attempt](https://github.com/benyakirten/writers-ide/pull/74)

#### Context and changes

This PR established the pagination source/test map and explained transaction flow, scheduling and limitations. It separated current implementation from accepted future direction. It also removed the abandoned custom-editor attempt.

The guide recorded ProseMirror rich text as the live model and retained model-mutating pagination. Derived per-view boundaries remained a research/prototype direction requiring owner approval. They were not an implemented migration or permission to rewrite pagination.

Footnotes were to reduce body height, not sheet size. Future collaborative views were to default to pagination off, with an override.

#### Validation and limits

Neither footnotes nor collaboration shipped in this documentation PR. Print fidelity and responsiveness on an 8 GB baseline remained goals, not verified guarantees. This entry records no runtime test result.

Merge evidence: [GitHub API](https://api.github.com/repos/benyakirten/writers-ide/pulls/74), `merged_at: 2026-11-12T04:03:49Z`, merge commit `46ff1b3`.

### 2026-11-12 — [#75: Use binary search to detect where pages overflow](https://github.com/benyakirten/writers-ide/pull/75)

#### Context and changes

Production text splitting previously probed every character. Hybrid search tested the first ten UTF-16 offsets in order, used binary search to narrow the rest to at most ten offsets, then finished in order. UTF-16 offsets are JavaScript string positions. Production and benchmarks shared a DOM text-node/range mapper.

The change preserved the rounded line-count test and an exclusive end marker that was not measured. It relied on a monotonic fit test: once an offset failed, later offsets could not fit.

#### Tests and limits

A focused real-Chromium benchmark compared sequential and hybrid searches with an independent old-loop baseline. Correctness and probe bounds gated changes. Timings were diagnostic, with no wall-clock thresholds.

Bounding probes did not bound DOM collection, mapper construction or browser layout time inside a synchronous step. This was not a replacement for page-geometry tests or evidence of end-to-end responsiveness. See [browser-performance context](../browser-performance/context.md).

Merge evidence: [GitHub API](https://api.github.com/repos/benyakirten/writers-ide/pulls/75), `merged_at: 2026-11-12T05:23:49Z`, merge commit `e842b17`.

### 2026-11-12 — [#76: Update dependencies](https://github.com/benyakirten/writers-ide/pull/76)

#### Context and changes

Reflow had replaced whole pages or deleted and reinserted text. It changed to structural splits and joins. ProseMirror step maps could then preserve logical selection positions and user undo/redo mappings.

Peer reunion joined page and paragraph boundaries, then restored the page boundary. A temporary empty paragraph kept a sole-peer page valid under the one-or-more-block schema rule. Reflow and dispatch-time index normalization preserved stored typing marks. Selection mapped inside synchronous transactions rather than being restored from a stale value after a cooperative yield.

#### Tests and limits

Production-schema tests used mocked geometry for selection/history regressions. Chromium/WebKit tests covered carets through overflow and new pages. They also covered forward/reversed ranges through formatting reflow, reunion and undo, with exact text and marked-text preservation. Browser helpers waited for `selectionchange` before formatting so ProseMirror could process it.

App smoke and existing pagination/stylesheet checks expanded to both engines. They required fitting, preserved content in each engine, not identical breaks. They were not native Tauri/WebView or minimum-macOS validation. Structural selections still used ProseMirror's fallback when their selected node was split or merged. Non-text layout and print fidelity were not exhaustively covered.

The model-mutating architecture stayed intact. Dependency/toolchain policy remains in [dependencies.md](../dependencies.md). Benchmark details remain in [browser performance](../browser-performance/context.md).

Merge evidence: [GitHub API](https://api.github.com/repos/benyakirten/writers-ide/pulls/76), `merged_at: 2026-11-12T13:44:11Z`, merge commit `16b722a`.

### 2026-11-12 — [#77: Upgrade macos runner](https://github.com/benyakirten/writers-ide/pull/77)

#### Context and changes

The macOS WebKit smoke CI job moved from macOS 14 to macOS 15. It kept browser-engine smoke coverage, including pagination selection regressions, on the updated runner. Pagination behavior and the app's macOS 13.3 minimum did not change.

#### Validation and limits

Runner coverage was not packaged-app validation or proof of compatibility with the oldest supported native WKWebView. Windows Chromium and Linux WebKit remained in the engine-family matrix. This entry records no additional test-run count.

Merge evidence: [GitHub API](https://api.github.com/repos/benyakirten/writers-ide/pulls/77), `merged_at: 2026-11-12T13:54:56Z`, merge commit `87b67fa`.

### 2026-11-14 — [#80 — Safe peer-group queries for formatting](https://github.com/benyakirten/writers-ide/pull/80)

**Status: Merged 2026-11-14.** Branch: `bh/add-plugin-interface-js`.

#### Context and changes

The host formatting bridge reused peer-paragraph rules to calculate command availability without trial edits. The helper now ran during ordinary state refreshes, so its unconditional document-node console log was removed.

Peer lookup was corrected for ordinary selection updates. It traversed adjacent blocks and page wrappers explicitly and resolved blocks at their actual depth. Nonempty selections excluded the end boundary. Document-end positions and leaf `pageEnd` nodes were not treated as textblock interiors. A page's last block was identified by index, not equality with an identical node.

The previous fixed traversal offset could throw `Index … out of range` during formatting snapshots. Those exceptions could interrupt reflow and undo updates. The fixes did not change the page model, geometry rules or history policy.

#### Tests and recorded validation

Production-schema model and service regressions covered multi-page forward/reversed ranges, peer pairs, final paragraphs, full-document selection, final `pageEnd`, document-end lookup and identical blocks. Large-selection snapshots also checked that document nodes were not logged.

759 unit tests passed. The exact `CI=true pnpm test:smoke` command passed all 16 cases. Three full repeats passed across Chromium/WebKit for 48 cases, including reflow/undo selection regressions and production builds.

#### Limits

A one-off Chromium caret-range assertion did not recur in five focused and three full repeats. The selection helper stayed unchanged. This did not establish a new geometry benchmark or native-runtime validation. See the [plugin PR entry](../plugins/change-log.md) for cumulative outcomes and limits. These historical results were not rerun for this editorial revision.

Merge evidence: [GitHub PR metadata](https://api.github.com/repos/benyakirten/writers-ide/pulls/80), verified by the parent agent: `merged: true`, `merged_at: 2026-11-14T19:08:58Z`, merge commit `4b39895c5218498fd1c0e79c99b1ea8012f1b67a` (recorded as matching `main` HEAD at verification).
