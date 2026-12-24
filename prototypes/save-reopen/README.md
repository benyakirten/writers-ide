# Save and reopen fixture

This standalone Tauri app saves generated sample data in a temporary SQLite project folder. It does not open user projects or change Writer's IDE. It tests whether you can keep working while an earlier revision saves. See the [prototype design](../../docs/persistence/prototype-plan.md) for the storage model, tradeoffs and limits.

## Build and run

Use the [repository toolchain](../../CONTRIBUTING.md#toolchain) and the Tauri build prerequisites for your platform. Run these commands from the repository root. The offline Cargo commands require cached dependencies for the fixture's lockfile.

```sh
pnpm exec vite build --config prototypes/save-reopen/frontend/vite.config.ts
cargo build --offline --locked --features desktop --manifest-path prototypes/save-reopen/src-tauri/Cargo.toml
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture
```

On Windows, use `save-reopen-fixture.exe`. If you set a custom Cargo target directory, run the binary from that directory instead. Launching with no arguments creates a fresh sample project. The separate [path-based sample mode](#open-a-sample-project-by-path) can reopen a generated project. The **Disk inspection** controls use fresh read-only connections to reopen the project on disk during the session. Quitting is not a save action for this disposable fixture. There is no autosave policy or production close prompt.

## Try a delayed save

1. Select **Chapter One** and type a short sentence. The current revision advances, but the stored revision does not.
2. Select **Pause next native write** and click **Save snapshot**. Click **Check native status** until it reports a paused write. SQLite has staged the transaction, but a fresh reader still sees the previous revision.
3. Type a second sentence and click **Move Scene One to Book Two**. These edits advance the current revision again. Click **Resume native write**. The stored revision advances only to the one captured before the pause.
4. Click **Read stored catalog** and **Read selected payload from disk**. The first edit is present, but the second edit and the move are not. Click **Save snapshot** again and repeat the disk reads. Both later changes should now be present.
5. To test rollback, make a new edit, select **Fail next native write**, and save. The failure is reported and disk stays at its previous revision. Click **Retry save** to save the live state.

Select **Unknown timeline** to see the placeholder for an unfamiliar format. Its stored byte preview is available for inspection; the fixture never interprets it as an editable document. The timing display separates frontend preparation, the whole invoke round trip, and native transaction time with the deliberate pause excluded. Neither the invoke round trip nor the fixture size establishes general performance.

## End-to-end project session

After the same desktop build, open the separate mode:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --project-session
```

1. Select **Replace and add linked note**. Undo and redo the action to see the chapter reference and research note change together.
2. Select **Pause next native write** and **Save project**. Use **Check native status** until the transaction reports that it is paused.
3. Select **Try keyboard replacement** and type one printable ASCII character. This replaces a supported selection across an automatic page boundary in the authored chapter. Change the research note and click **Apply note edit**. Both edits advance the live revision while the writer is paused.
4. **Reopen stored revision for inspection** reads both committed chapters and the optional note together. **Resume native write**, then reopen again to see the just-saved capture without the later edits. Save once more and reopen to see both later edits. Reopen leaves the live editor and its Undo path alone.

The note field is a draft until **Apply note edit**. The **Inspect live session and reopened revision** display shows revision numbers, authored text and undo depth. The fresh verification model reports the Undo depth captured on disk. The mode does not use real project paths, autosave, the application close flow or external plugins. See the [session design](../../docs/persistence/project-session-design.md) for scope and outcomes.

### Try Save and close

Launch with `--project-session`, not the separate `--project-session-autosave` mode. Edit Chapter Six and select **Apply Chapter Six edit**. Select **Save and close** to save the accepted revision and reload the editor from the same temporary project folder.

To see why the editor might stay open, try these cases:

- Leave an unapplied Chapter Six or note draft, or arm Chapter Five keyboard input. **Save and close** explains what needs attention and preserves the pending input.
- Select **Pause next native write**, then **Save and close**. While the write is paused, make another edit. Select **Resume native write**. The write can finish, but the fixture stays open because editing resumed. Select **Save and close** again when ready.
- With an accepted edit pending, select **Fail next native write**, then **Save and close**. The fixture keeps the editor and its history. Select **Retry Save and close** to check which revision is on disk and save any remaining accepted changes before reloading.

This does not close the native window or handle Quit. See the [close rules and test coverage](../../docs/persistence/project-session-design.md#save-and-close).

### Observe a real input method

After the [desktop build](#build-and-run), launch the separate observation fixture from the repository root:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --input-observation
```

This mode opens a small, unpaginated ProseMirror editor. It does not open a project, write a database, or save the text. Use short sample text only. The trace displays what you type in this window and stays in memory.

On macOS, switch to an input method that shows composition candidates, such as Japanese Romaji. Click after **Sample text:** and start composing a short word. Run each case from a reset sample:

1. Confirm a candidate and check that the expected text appears once in the model.
2. Cancel a candidate and check that the sample returns to its original text.
3. While a candidate is visible, try the keyboard window-close command if available. Try the title-bar close button in a separate run. The fixture prevents the native window from closing. If the WebView still sees active composition when it receives the request, the status asks you to confirm or cancel the candidate. Finish the composition in the editor, then click the title-bar close button again. The status should now say that no active composition was observed. This does not certify that the input reached the model, and the fixture still stays open. Do not use Cmd+Q for this test.
4. While a candidate is visible, click **Move focus here**. This is an ordinary focus change, not a close request.

Use the mouse to select **Show trace** after each case. The button does not take focus on mouse click. Compare `compositionend`, `model-edit`, and `native-close-delivered` in sequence order. The last marker means the WebView received the notification, not that this was the first event caused by the native action. If there is no marker, record that the trace did not observe the request. Record the macOS version, WebView user agent from the report, input method, expected text, and final model text. Do not reset until you have captured the trace and finished the composition. If the trace reaches its 128-entry limit, repeat with a shorter sample. Use Ctrl+C in the launching terminal to stop the fixture when finished.

This is a manual test of real input. The [input settlement notes](../../docs/persistence/project-session-design.md#input-settlement-evidence) explain what it can establish.

### Try autosave in the project session

After the [desktop build](#build-and-run), run the opt-in mode from the repository root:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --project-session-autosave
```

Edit Chapter Six and select **Apply Chapter Six edit**. The fixture requests a save after one second without another accepted edit, or after five seconds of continuous pending edits. The Chapter Six draft does not count until Apply. Watch the save status to distinguish pending edits from a committed revision. **Save project** can request a save sooner. A failed write stops autosave until a manual retry succeeds.

Run `--project-session-autosave-smoke` instead to test queued saves, rollback, explicit retry, and reopening in the macOS WebView. The [autosave design](../../docs/persistence/autosave-trial.md) explains what the clock measures and what can be recovered.

### Reopen after making an alternate edit

1. In a fresh project session, choose **Replace and add linked note**, then **Undo project action** to return to the starting point.
2. Choose **Try keyboard replacement** and type a character. You now have two separate changes from the starting point. **Save project**.
3. Choose **Close and reopen saved editor** once the save completes. This reloads the editor in the same WebView and opens the same temporary project through SQLite. It does not quit the fixture; a new launch creates a new project.
4. Check that the keyboard edit reopened without a note. Use Cmd/Ctrl+Z to undo it. At the fork, choose **History point 1** to restore the original chapter edit, link and note. Undo from there reverses both parts together.

The restart control is unavailable while the editor has unsaved work, an unapplied Chapter Six or note draft, an armed keyboard edit or an unfinished write. The fixture has a 16-point limit and does not prune history. See [why this experiment stores full copies](../../docs/persistence/project-session-design.md#durable-undo-experiment).

### Save and reopen a cross-page paste

After the [desktop build](#build-and-run), open the dedicated generated project from the repository root:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --project-session-paste
```

1. Select **Paste sample rich text**. The fixture replaces a selection that spans two paragraphs and an automatic page boundary. It parses its own sample HTML without reading the clipboard.
2. Select **Save project**, then **Close and reopen saved editor** once the save completes. This reloads the WebView on the same temporary SQLite project.
3. Select **Undo project action** to recover the original chapter. Select **Redo project action** to restore the paste. The saved chapter stays at the version from step 2 unless you save again.

Run the same command with `--project-session-paste-smoke` to automate the walkthrough and verify the stored chapter and history. See the [session design](../../docs/persistence/project-session-design.md#save-and-reopen-a-cross-page-paste) for what the smoke checks.

### Check paste recovery across native processes

From the repository root, run:

```sh
cargo test --offline --locked --manifest-path prototypes/save-reopen/src-tauri/Cargo.toml paste_snapshot_and_history_reopen_together_after_writer_exit
```

This native test writes a prepared paste snapshot in an owned temporary folder. It exits the writer once before commit and once just after commit. For each case, a fresh native process opens the project and checks the chapter and its history together. It does not launch a WebView or simulate power loss. See the [recovery design](../../docs/persistence/project-session-design.md#reopen-the-paste-after-a-native-writer-exits) for the exact boundaries.

### Apply Chapter Five without replacing Chapter Six

1. In a fresh project session, choose **Replace and add linked note** to create history point 1. Then choose **Undo project action** to return to the starting point.
2. Change the text in **Chapter Six** and choose **Apply Chapter Six edit**. You are now on a different path from point 1.
3. Choose **Preview Chapter Five at point 1**. The side-by-side preview shows the source chapter and note without switching paths. Choose **Use this Chapter Five**. The current draft gains the alternate chapter and its linked note. Your Chapter Six edit stays in place.
4. Undo, then redo the apply. Save and choose **Close and reopen saved editor** to verify that both chapter edits and the note reopen together. Point 1 is still available.

If the current draft has different text for the same note, the apply stops without changing either draft. The comparison shows text only. The saved chapter still retains formatting and explicit breaks. See the [selective apply rules](../../docs/persistence/project-session-design.md#preview-and-apply-an-alternate-chapter) for the other note cases.

### Return an edit from a share copy

1. Create and save a Chapter Five edit, for example with **Replace and add linked note**. Choose **Export Chapter Five share copy**. The JSON file includes the chapter and its optional note. It does not include Chapter Six or the Undo tree.
2. In **Detached share editor**, choose **Open detached share file**. You can use the panel in another fixture window. Enter a paragraph and choose **Append paragraph to copy**, then **Download detached copy**. This only edits the copy.
3. In the original project, edit Chapter Six and select **Apply Chapter Six edit**. Under **Offline share copy**, choose the returned JSON file and select **Review returned copy**.
4. Compare the saved starting point, the current chapter and the return. Select **Apply returned Chapter Five**. Undo reverses only the apply. Use **Save project** to keep the combined result.

To try a conflict, make a different Chapter Five edit in the original after export, then review the return. The fixture shows both versions and does not offer Apply. If Chapter Five changes after review, Apply checks again. A different project or a missing starting point is rejected without altering either copy. See the [exchange rules](../../docs/persistence/project-session-design.md#offline-share-copy).

## Try the incremental desktop session

After the [same desktop build](#build-and-run), open the opt-in incremental mode:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-session
```

1. Check the outline and Chapter Five. Choose **Preview Chapter Five at point 1** to read the older body without switching the current editor. Choose **Read disk note** to fetch the current note separately.
2. Select **Stage both edits and move Chapter Six to Book Two**. You can save immediately and reopen to test Undo. To try a delayed save, select **Pause next native write** before **Save**. Wait for **Check native pause** to show that the writer is paused, then type another edit in Chapter Five.
3. **Read disk Chapter Five** still shows the previous save during the pause. Select **Release native write** and read the disk chapter again. It shows the captured edit. The later typing stays in the live editor and is still pending.
4. To test Undo after reopening, start a fresh fixture, stage and save a group without later edits, then choose **Reopen fresh editor**. Select **Undo** and inspect the working chapter, note and placement. The disk still points at the saved group. Select **Save** to record the parent pointer without rewriting body or placement versions.

**Startup and save measurements** separates capture, native work and the full invoke round trip. See the [session design](../../docs/persistence/project-session-design.md#incremental-desktop-mode) for how to interpret the timings. The mode uses generated data and manual Save. Launching a fresh process creates a new temporary project.

## Try the desktop writing preview

After the [desktop build](#build-and-run), launch the opt-in incremental scenario from the repository root:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-writing-preview
```

1. Select **Narrow page preview** and **Wide page preview**. The preview reflows while the project stays clean. Only the unpaginated Chapter Five editor accepts edits.
2. Type `A` at the start of the heading. Select **Pause next native write**, then **Save**. Use **Check native pause** to confirm that the writer is paused.
3. Change the preview width and type `B` before `A`. **Read disk Chapter Five** still shows the original chapter. Select **Release native write** and read again. Disk now shows `A`, while the editor and preview still show `BA`.
4. Select **Save** and then **Reopen fresh editor**. The editor and preview open with `BA`. Select **Undo** to open the stored parent with `A`. This changes only the working draft until you save again.

The image is a placeholder. The sample's attributes are stored, but the fixture does not load or import image data. Run `--incremental-writing-preview-smoke` instead to automate the walkthrough with the macOS WebView and SQLite. See the [trial design and coverage](../../docs/persistence/project-session-design.md#desktop-writing-trial).

## Check incremental folder restart

Run the native subprocess tests from the repository root. They do not need a WebView or desktop build.

```sh
cargo test --offline --locked --manifest-path prototypes/save-reopen/src-tauri/Cargo.toml --lib incremental_session::restart_tests::
```

The harness creates a temporary folder and starts a writer. Another process checks that the lock prevents a second writer even when the owner is idle. After the owner exits, a new process reopens that folder, verifies the stored chapter and its parent, and appends another revision. Separate tests check that an invalid folder stays unchanged. See the [folder restart design](../../docs/persistence/prototype-plan.md#incremental-folder-restart-trial). The ordinary desktop fixture still opens a new generated project on launch.

## Check desktop restart

In a macOS desktop session, build the frontend and run the ignored smoke test from the repository root:

```sh
pnpm exec vite build --config prototypes/save-reopen/frontend/vite.config.ts
cargo test --offline --locked --manifest-path prototypes/save-reopen/src-tauri/Cargo.toml --features desktop-restart-trial --test desktop_restart -- incremental_desktop_restart --ignored --exact --nocapture
```

The test launches the standalone app twice. It creates a generated project, edits and saves a chapter, and waits for the first process to exit. The second process reopens the saved chapter and its page preview. It loads the stored parent through Undo without saving that Undo. The harness checks the saved chapter directly in SQLite after each launch. The feature and generated folder belong to the smoke test. Neither adds a user-facing project-open path. See the [desktop restart design](../../docs/persistence/prototype-plan.md#desktop-restart-smoke).

## Open a sample project by path

Use the standalone fixture to create a generated project at a location you choose. From the repository root, build the fixture with the additional feature:

```sh
pnpm exec vite build --config prototypes/save-reopen/frontend/vite.config.ts
cargo build --offline --locked --features desktop-sample-project --manifest-path prototypes/save-reopen/src-tauri/Cargo.toml
```

Choose a new folder name in an existing local directory. For example, on macOS, this creates a project if `/tmp/WIDE Sample Project` does not exist:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --create-sample-project "/tmp/WIDE Sample Project"
```

Edit Chapter Five. Click **Save** and wait for **Saved.** before quitting. The native title shows the resolved project path. After the first process exits, open the same folder:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --open-sample-project "/tmp/WIDE Sample Project"
```

The editor and preview should show the saved text. **Undo** opens the stored parent in the working editor. It does not change disk unless you save again. Opening the folder while its first writer is still running reports that the project is busy. **Create** refuses an existing folder, even if it is empty. **Open** refuses missing or unsupported fixture stores and does not seed a replacement.

The fixture leaves the project folder in place when it exits. Use a disposable local path and generated sample text. It does not support real manuscripts or save on Quit. See the [scope and validation](../../docs/persistence/prototype-plan.md#manual-sample-project-workflow).

## Try bulk Undo with selective chapter loads

After the [desktop build](#build-and-run), run:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-bulk-undo
```

Chapter Five opens at saved point 62 and shows the paragraph added by the bulk edit. Choose **Undo** to return to point 61. The outline switches to the parent versions of all 72 chapters. The editor loads only the selected chapter. Choose a different chapter to load it from the same parent point. The fixture is read-only on disk, so the saved point stays at 62.

A status label appears during each read. If it is still pending after 150 ms, a spinner appears next to the label. With reduced motion enabled, it stays still. The outline stays visible and no overlay covers the window.

Run `--incremental-bulk-undo-smoke` in place of the interactive flag to hold the parent outline and Chapter Five responses. The smoke checks that both loading indicators become visible, then switches to Chapter Six and checks that the late body is ignored. See the [bulk Undo design](../../docs/persistence/project-session-design.md#bulk-undo-and-late-chapter-loads) for where the smoke holds the responses.

### Measure Undo responsiveness

After the same build, run these commands from the repository root. Each launches a fresh generated project, runs one Undo in the desktop WebView, prints a JSON report and exits.

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-bulk-undo-benchmark baseline
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-bulk-undo-benchmark outline
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-bulk-undo-benchmark chapter
```

The `outline` profile adds 2,000 unchanged rows. The `chapter` profile enlarges only Chapter Five. All profiles undo the same 72-chapter edit. The report separates time to mount the chapter from delays in running a WebView timer. It also records animation-frame callbacks before and after mount. Keep the fixture window visible during each run. See the [measurement design](../../docs/persistence/project-session-design.md#bulk-undo-responsiveness) for how to interpret the results.

To compare the same Undo without mounting the restored chapter, add `--skip-mount` after the profile. For example:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-bulk-undo-benchmark chapter --skip-mount
```

This still opens the saved chapter normally. After Undo, it reads and decodes the older chapter and prepares its ProseMirror editor state, but leaves the pane empty below the title. Compare the frame and timer measurements with the same profile without `--skip-mount`. See the [controlled comparison](../../docs/persistence/project-session-design.md#compare-mounting-with-editor-state-only) for what stays the same and what the results can tell us.

Use `--detached-mount` instead of `--skip-mount` to build the historical view without adding it to the displayed page:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-bulk-undo-benchmark chapter --detached-mount
```

The chapter pane still shows only the title after Undo. The report includes the time to build the ProseMirror view and the number of elements it created. See the [detached-view comparison](../../docs/persistence/project-session-design.md#compare-attached-and-detached-chapter-views) for how to compare it with a normal mount.

Use `--cap-layout` to keep the full chapter in the editor but initially lay out only its first 40 blocks:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-bulk-undo-benchmark chapter --cap-layout
```

Compare the initial Undo measurements with the same profile without the flag. The `reveal` section reports a separate measurement for laying out the rest of the chapter in one operation. See the [layout cap design](../../docs/persistence/project-session-design.md#cap-the-initial-chapter-layout) for how the benchmark separates the two phases.

Use `--scroll-layout` to lay out the same chapter in batches as a scroll pane reaches the end of the currently visible blocks:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-bulk-undo-benchmark chapter --scroll-layout
```

The runner performs the scrolls, checks that each batch keeps the previously visible text in place, and prints the `scrollReveal` measurements. See the [scroll comparison](../../docs/persistence/project-session-design.md#reveal-more-chapter-blocks-while-scrolling) for the workload and its limits.

## Measure the desktop session with a longer history

After the [desktop build](#build-and-run), run either bounded benchmark from the repository root:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-session-benchmark 61
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-session-benchmark 601
```

Each launch generates three books, 72 chapters and two notes. It opens the active chapter, previews its older version and checks edits during paused saves. It prints timings and logical storage counts, then exits. Do not interact with the window during the timed run. See the [benchmark design and limits](../../docs/persistence/project-session-design.md#manuscript-scale-desktop-benchmark).

## Measure desktop load phases

After the [desktop build](#build-and-run), run the read-only profiles from the repository root:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-load-benchmark baseline
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-load-benchmark chapter
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-load-benchmark outline
```

The `chapter` profile increases Chapter Five to about 1 MiB. The `outline` profile increases the catalog to 2,077 items and keeps the chapter unchanged. All profiles open the active chapter and preview the old one. The default uses JSON for the body. Add `--raw` after a profile to use the same reader and editor with raw UTF-8 chapter bodies. The report shows native reads, complete bridge calls, frontend decode and DOM phases separately. Do not interact with the window during the run. See the [benchmark design](../../docs/persistence/project-session-design.md#desktop-load-phase-benchmark) for timing boundaries and results.

## Compare desktop bridge responses

After the [desktop build](#build-and-run), run the isolated response comparison from the repository root:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-transfer-benchmark
```

The runner sends the same cached small and large chapter bodies as JSON text and as raw UTF-8 bytes. It verifies the text, prints each sample and its timing summary, then exits. It does not open an editor or read SQLite during the timed requests. See the [response benchmark design](../../docs/persistence/project-session-design.md#desktop-bridge-response-benchmark) for timing boundaries and results. To measure the complete open and preview, use the [editor load A/B benchmark](../../docs/persistence/project-session-design.md#json-and-raw-editor-loads) instead.

## Compare history storage

The [history storage comparison](../../docs/persistence/history-storage-comparison.md) runs in Node without building the desktop fixture. It uses the same generated manuscript and Undo tree for full project snapshots and per-item versions. It measures JSON size, preparation, reopen and switching between parsed points.

```sh
node prototypes/save-reopen/history-storage/run.mjs
```

The [SQLite selective-reopen trial](../../docs/persistence/history-storage-comparison.md#sqlite-selective-reopen) uses the same sample. A fresh reader opens the saved catalog without chapter bodies, then reads one chapter and its older version. Use Node.js 26 for this trial and the full history-storage test set:

```sh
node prototypes/save-reopen/history-storage/run-selective.mjs
node --test prototypes/save-reopen/history-storage/*.test.mjs
```

The [incremental SQLite save trial](../../docs/persistence/history-storage-comparison.md#incremental-sqlite-save) uses the same sample and Node.js version. It pauses a one-chapter append before commit and checks what fresh readers see during commit and rollback. It reports changed rows and new body bytes separately from SQLite file growth.

```sh
node prototypes/save-reopen/history-storage/run-incremental.mjs
```

The [grouped save and Undo trial](../../docs/persistence/history-storage-comparison.md#grouped-save-and-undo) uses the same setup. It saves a chapter edit, linked note edit and separate chapter move as one point. It reopens the result and checks that Undo restores all three changes and keeps the saved branch available.

```sh
node prototypes/save-reopen/history-storage/run-grouped.mjs
```

## Validation commands

```sh
cargo test --offline --locked --manifest-path prototypes/save-reopen/src-tauri/Cargo.toml
pnpm exec tsc --project prototypes/save-reopen/frontend/tsconfig.json
pnpm exec playwright test --config prototypes/save-reopen/frontend/playwright.config.ts
```

The native tests do not need frontend assets or the desktop feature. They check SQLite rollback, stale saves, coherent history reads, selective reads, writer exclusion across processes, and recovery after an interrupted writer. The Playwright tests use real browser input with a mocked Tauri bridge. They check the editor and save coordinator, not SQLite or Tauri. The share-copy cases exchange real JSON downloads between separate browser contexts.

After a desktop build, run the bounded WebView smoke check in a desktop session:

```sh
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --smoke
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --project-session-smoke
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --project-session-paste-smoke
./prototypes/save-reopen/src-tauri/target/debug/save-reopen-fixture --incremental-session-smoke
```

The smoke checks use scripted WebView input, the real Tauri bridge, and the actual SQLite database. The project-session smoke pauses a capture, accepts a controlled keyboard edit and a note edit, reopens the old and captured revisions, then verifies both later edits. It also saves a fork, reloads the WebView, and applies Chapter Five from one path while keeping Chapter Six from the other. It reopens the result from SQLite. It also exercises the share-copy model through fresh sessions and saves a return. The browser cases, not the desktop smoke, cover the file controls. The other smoke uses the original narrow editor and scene move scenario. It exits with a pass only after fresh reads observe the captured revision without later changes, followed by the newer revision with both the text edit and the scene move. It also checks that the authored page break, formatting and unknown bytes survived. The incremental smoke checks selective startup and preview, edits during a paused write, an injected failed follow-up and one Undo after a fresh session reads the saved point. It also checks that saving the Undo changes only the pointer. The watchdog stops the smoke check if it cannot finish. This is not a benchmark, power-loss test, or proof that the main editor can normalize automatic pagination for storage.
