# Save and reopen prototype plan

This plan covers a standalone SQLite fixture and opt-in trials in the desktop workspace. All use generated samples. They are separate from the [first desktop project workflow](context.md#first-desktop-project-workflow), which creates and saves user projects from the regular desktop app. The trials do not select a long-term project format. See [project storage and history](context.md#accepted-product-direction) for the product requirements and the [fixture README](../../prototypes/save-reopen/README.md) for commands and test scope.

## What the prototype should answer

Can the app save a coherent project revision, keep the editor usable while that revision is written, and open exactly what committed? The original mode tests these questions without history, portable archives or another editor. It should also make it possible to compare storage options without rewriting the editing side of the test.

## Boundary and storage recommendation

Use a standalone fixture with an owned temporary project folder. Use a native test harness for storage and a separate, minimal Tauri editor fixture for interactive evidence. Do not open real manuscripts, accept arbitrary paths from the WebView, register production commands, or load plugins. The native fixture chooses the folder. The frontend requests a save for its current fixture project and never supplies a filesystem path. Requests are private to the fixture. Any public save or plugin API needs separate review.

Start with a SQLite database inside the folder. Store project metadata and sample payloads in the same transaction. The pinned [`rusqlite` dependency](../../src-tauri/Cargo.toml) already provides bundled SQLite. This is a useful baseline because a failure during a transaction should not expose half of a change, and a reader can load selected records. Use the same dependency version. Do not reuse the host plugin registry, its schema or its startup path. The [standalone Tauri probes](../../prototypes/document-navigation/README.md) are a precedent for keeping native and desktop validation separate from the normal app.

A catalog plus separate content files remains a candidate. It would help with large assets and inspection. It would also need a protocol that makes the catalog and all required files visible together after an interrupted save. Start with small inline payloads so the first experiment does not have to solve that extra problem. Do not implement both storage engines at once or claim that inline media will scale to production projects.

The fixture uses two works and a chapter with its own introduction and ordered scene items. One map is referenced from multiple items. The catalog records stable item IDs, parent and order, content type and content version, and references. Names and paths do not determine item identity. The built-in document sample uses ProseMirror JSON. A second sample uses bytes in an unknown content format; a save must preserve them exactly. Opening the catalog must not decode either sample until requested. Cite this layout as fixture data only. Refuse unknown fixture schema versions without modifying the folder. The original mode keeps only the current committed state. The separate project-session mode also stores a small Undo tree. No retention behavior for real projects is implied.

## Snapshot, ordering and folder ownership

1. **Capture one revision.** The fixture owner captures the current catalog state and stable references to the content it will save. Changing the live catalog or an asset after capture must not change that input. Use persistent ProseMirror document nodes and immutable fixture data. Do not freeze editing or walk and copy an entire project's content on the UI thread. Measure the front-end preparation and transfer separately from the native write. Any necessary serialization on the UI thread is work to account for, not a benefit of moving the write off-thread.
2. **Save on a single background lane.** Use one Rust worker that owns the writable database connection. Commit the captured revision in a transaction. The native side returns the revision only after commit. The request includes the expected committed revision. Refuse a stale base rather than writing over a different committed state. Compare with a separate process only if the fixture shows a reason to need one.
3. **Bound overlapping requests.** Keep one save in flight and at most one pending save intent. A request during an active save records that the latest state should be captured after the current save completes; it does not enqueue another full snapshot. Pending requests may combine. If no further save was requested, later edits remain unsaved until the next manual or automatic request. Failure leaves unsaved work in memory and visible. The next explicit retry captures current state after confirming which revision is on disk. A retry must not overwrite a newer commit or count an unconfirmed completion as proof of failure to commit.
4. **Separate live and committed state.** For example, Save starts on revision 12. The author then edits and moves items in revision 13. Completion for 12 marks only 12 as stored. It does not replace the live state, selection or focus. If another save was requested, capture 13 or a later current revision once the lane is ready. The private fixture does not set the product's autosave timing.
5. **Refuse a second writer.** Hold an operating system file lock in the project folder from writable open until the writer has drained and closed. Use a fixed lock file that is not deleted and recreated during normal open and close. A second fixture process reports the project is busy rather than opening writable or falling back to read-only. Test a fresh process acquiring the lock after the owner exits. This is mutual exclusion for cooperating local processes. It is not protection against programs that ignore the lock, network shares, or manual replacement of the folder. Live collaboration can send edits to a project owner without bypassing the lock.

## Incremental folder restart trial

**Implemented in the native test harness.** The [desktop writing trial](project-session-design.md#desktop-writing-trial) reloads the WebView while the same native writer stays running. This trial opens the same incremental project with a new native writer after process exit. The test harness owns a disposable folder and keeps it alive between child processes. The ordinary desktop fixture still creates a new temporary project at startup.

- **Create and reopen are separate.** Creation requires an empty folder. It creates a fixed `writer.lock` file and seeds the existing incremental schema. The SQLite header stores an experiment-specific identity and version. Reopen requires both existing files. It reads the header directly before opening SQLite for writing, so a rejected header does not create SQLite sidecar files. It refuses a missing file, wrong identity, or unsupported version without migrating or reseeding the folder.
- **Only one cooperating writer can open the folder.** The worker acquires an operating system lock on `writer.lock` before opening a writable SQLite connection. A contender gets a busy result even if the owner has no active transaction. The worker keeps the lock until the connection closes. The lock file stays in place after release.
- **A fresh writer continues the saved history.** The [subprocess tests](../../prototypes/save-reopen/README.md#check-incremental-folder-restart) save a chapter edit and verify that a refused contender leaves it intact. After normal owner exit, a fresh process checks the stored revision, chapter bytes, and saved parent. It then appends a new revision to the existing history. The refusal tests also compare directory entries and file bytes before and after invalid opens and an attempt to create over an existing project.

The tests isolate folder admission from WebView reload and OS Quit. They do not exercise desktop process handoff, power loss, network shares, or programs that ignore the lock. They do not select a production project format, directory picker, migration policy, or read-only fallback.

## Desktop restart smoke

**Implemented in the feature-gated standalone fixture.** The [desktop restart smoke](../../prototypes/save-reopen/README.md#check-desktop-restart) uses the native folder restart path in two separate Tauri processes. The `desktop-restart-trial` Cargo feature enables this path in the standalone test binary. The harness creates and owns the temporary folder. It supplies the path through the native process environment. The WebView receives only the test phase, not the path. The ordinary desktop build has no restart modes or project-open command.

1. **First launch:** Create the generated writing project. Open the editor and read-only preview, make a controlled edit, and save it. Verify the saved chapter and its parent. Exit through the existing smoke completion path. The harness waits for the entire process to exit before launching again.
2. **Second launch:** Open the existing folder without a creation fallback. Before any input, check the exact saved chapter, point, and regenerated preview. Undo loads the stored parent and rebuilds the preview. This changes only the working editor.
3. **Independent verification:** The harness reads SQLite after each launch and checks that both reads name the same saved revision and parent and contain the same authored chapter bytes. The saved seed stays intact. The harness bounds both launches and cleans up its temporary folder after the child processes exit.

The smoke passed on macOS. It does not test normal window Close, OS Quit, an interrupted save, or a user-chosen folder. The native tests cover busy and invalid folders separately. Creating or opening real projects remains a separate design decision.

## Manual sample project workflow

**Implemented in the feature-gated standalone fixture.** The [manual sample commands](../../prototypes/save-reopen/README.md#open-a-sample-project-by-path) take a folder path on the native command line. Unlike the [desktop restart smoke](#desktop-restart-smoke), they let a person choose the location and edit the chapter through the normal fixture controls. There is no folder picker or WebView path command. The ordinary fixture and app startup are unchanged.

- **Create** takes an absolute path for a new directory inside an existing local directory. It refuses every existing entry at that path, including an empty directory. The generated project persists after exit. If seeding fails after creating the directory, the error reports the partial folder's resolved path. The command does not delete it or attempt to open it.
- **Open** takes an absolute path to an existing sample directory. It refuses symlinks at the selected entry and symlinked or nonregular project files, including SQLite sidecars. The worker acquires the existing writer lock and checks the fixture identity and version. It validates the active catalog and chapter payload using a private temporary copy of the database and any journal needed for that read. This avoids writing SQLite sidecars into a rejected folder. It never reseeds as a fallback. This validation copies data on disk and is not a large-project open strategy.
- **One folder per launch.** The native title shows the resolved folder. The editor, read-only preview, manual Save, and stored-parent Undo are the same controls as in the desktop writing trial. Save explicitly and wait for confirmation before quitting. Window Close and Quit do not save.

Native tests save and reopen the sample and verify that refusal leaves existing files intact. The macOS launch check opens windows through both commands and checks missing-folder, duplicate-create, and busy refusals. In a separate manual run, the owner edited the heading, saved, and reopened the same folder after quitting. The edit survived. Undo removed it in the working editor. Quitting again without saving the Undo left the edited heading on disk. The desktop restart smoke covers a separate scripted edit and reopen. The manual fixture does not support untrusted project folders, concurrent external changes, network shares, or real manuscripts. The production project picker, format, migrations, and recovery remain open.

## Editable workspace trial

**Implemented as an opt-in path in the main workspace.** The trial tests an editable project chapter beside the existing editor. It uses one generated chapter in memory. The [manual sample workflow](#manual-sample-project-workflow) verifies disk persistence separately, in the standalone fixture.

1. Run `pnpm dev` from the repository root. Open `/?project-workspace-trial=1` on the local URL printed by Vite.
2. Select **Open sample project**. The outline shows _Harbor series → Book One → Chapter Five_ as the current chapter.
3. Edit the title under **Authored chapter**. The **Page preview** updates, but it does not accept edits. The explicit chapter break starts the next passage on a new page.
4. Focus the original editor to switch back. The sample outline and draft stay mounted, but the preview is removed. Focus the authored chapter or select **Show sample project** to rebuild the preview from the current draft.
5. Select **Close sample project** to end the sample session and return focus to its launcher. The app warns that nothing is saved. Reopening starts with the original generated chapter. The existing editor stays mounted and keeps its own edits throughout.

The [sample tab](../../src/lib/editor/project-workspace-trial/SampleProjectTab.svelte) owns the draft for the lifetime of the open sample. ProseMirror dispatches edits to that draft. The [trial schema](../../src/lib/editor/project-workspace-trial/draft.ts) supports headings, paragraphs, bold and italic marks, and explicit page breaks. It has no page wrappers or paragraph continuation attributes. The [preview](../../src/lib/editor/project-workspace-trial/SamplePagePreview.svelte) builds a separate document from the current authored blocks and paginates it without writing back to the draft. This keeps the authored draft independent of both preview reflow and the original editor.

The preview rebuilds on authored document changes while the sample is active. It uses a bounded synchronous pass with both a document size limit and a pagination step limit. Exceeding either limit hides the pages without stopping draft edits. Neither view is registered with the normal editor provider or uses the shared pagination queue. The [browser test](../../e2e/project-workspace-trial.test.ts) checks draft edits, preview isolation, pane switching, and session reset in the real workspace.

The default route and managed close-verification startup do not load the trial. The browser simulation does not open folders or write files. It adds no project Undo, native Close behavior, or public plugin API. It does not select a storage schema. The original editor still cannot reliably distinguish [authored content from calculated layout](authored-content.md#where-the-live-model-is-ambiguous), so do not use its paginated tree as a save source. Direct editing on pages needs separate review. The [limited replacement trial](authored-content.md#browser-and-model-selection-at-the-replacement-hook) does not establish general typing, selection, or input settlement on displayed pages.

### Simulate a save while editing

1. Make a change in **Authored chapter**, then select **Start simulated save**. The status names the captured revision. The write stays paused until you choose an outcome.
2. Keep editing or switch panes. Only another save request is blocked. Selecting **Complete simulated save** acknowledges the captured revision. The preview still reflects the working draft, and any newer revision is still pending. Expand **Last simulated write** to inspect the captured authored document for a small draft.
3. Select **Fail simulated save** on a subsequent request to test failure. The draft and the last completed receipt are unchanged. Starting another simulated save captures the current draft. Closing the sample cancels a paused request and discards the session, including its receipt.

The sample tab counts document changes, not selection changes. At the start of a simulated write, it captures the current revision number and a reference to the immutable ProseMirror document. Later edits produce a different document. The [simulated writer](../../src/lib/editor/project-workspace-trial/simulated-writer.ts) only receives that captured snapshot. It cannot read the live draft or the preview. Completion updates the save status and receipt, not the editor. The optional JSON receipt is a diagnostic, not a storage format. Snapshot capture does not serialize the document.

This checks revision capture, acknowledgement, and failure handling at the workspace boundary. It does not measure serialization, transfer, or disk-write latency.

### Desktop workspace save trial

**Implemented behind the `project-save-trial` feature.** This mode requires a packaged frontend, not `tauri dev`. It uses a dedicated local WebView and cannot be combined with `session-close-safety`. The [desktop harness](../../tooling/project-save-trial/verify.py) starts the packaged workspace with two generated chapters in the outline. Chapter Five is editable. Chapter Six can move in the outline and its text stays unchanged. The harness creates a fresh temporary folder and gives its path to the native process only. The WebView captures both authored chapter bodies, their outline order, and one project revision number. It sends that snapshot, never a path. The [native writer](../../src-tauri/src/project_save_trial.rs) holds one SQLite write transaction at a time and runs it off the UI thread. The browser simulation remains available separately.

From the repository root, build and run the automated trial on a desktop with Tauri prerequisites installed:

```sh
pnpm exec tauri build --debug --no-bundle --ci --config src-tauri/tauri.project-save-trial.conf.json -- --offline --locked
python3 tooling/project-save-trial/verify.py --binary src-tauri/target/debug/writers-ide
```

The build command assumes Cargo dependencies are already cached. Omit `--offline` if Cargo needs to fetch them. The command shown uses the macOS executable path. On Windows, use `writers-ide.exe`. The plain trial configuration shares the normal app identifier. Use a disposable OS account for plain-trial runs on Windows or Linux to avoid sharing the normal WebView profile. The harness drives the workspace automatically. It runs an initial save, a competing writable open, an editable restart, a read-only reopen, and three invalid-data refusal cases. There is no folder to choose or button to press.

The workspace pastes edit A into Chapter Five, then moves Chapter Six before it. It captures both actions in project revision 2 and serializes that snapshot for the bridge. Rust validates and stages the entire revision in a single SQLite transaction, then pauses before commit. While the write waits, the workspace switches to the original editor and back, adds edit B to Chapter Five, and moves Chapter Six back. These changes stay in memory as project revision 4. The preview and outline continue to show the live state after revision 2 commits.

The harness opens a fresh read-only SQLite connection at each checkpoint. It sees no project during the first pause. After release it verifies that revision 2 contains edit A, both chapter bodies, and Chapter Six before Chapter Five. The authored page break is present, but calculated pages are not. The harness leaves the writer running after the commit and tries to open the same folder for editing in a second process.

### Refuse a competing writer

Creation makes one fixed `writer.lock` file. Rust takes an operating system lock on it before opening SQLite for writing. A writable reopen must lock that same file. The native writer holds the lock for the lifetime of its SQLite connection, including when no write is pending. It closes the connection before releasing the lock. It does not delete the lock file on handoff.

The harness attempts a writable reopen while the first process is idle. The second workspace shows **Project is already open for editing.** It does not open an editor or fall back to a read-only view. The harness confirms that revision 2 and the project files are unchanged. It stops the refused process, then stops and reaps the original owner. A fresh editable launch can then take the lock. The final read-only launch is explicit and does not take the writer lock.

The lock coordinates cooperating Writer's IDE processes in this fixture. It does not prevent another program from modifying the folder, qualify network shares, or test the normal Close lifecycle.

### Resume editing after a restart

After the owner exits, a fresh process opens the existing trial database for editing. It checks the expected schema, project row, and committed revision. It does not create a new database or fall back to the generated sample on failure. The workspace starts with edit A and the saved outline order at revision 2, with no pending changes. Neither edit B nor the later move returns.

The workspace adds edit D and captures revision 3 with the same outline order. Before writing, Rust checks inside the transaction that revision 2 is still committed. The harness reads the complete revision 2 during the pause and verifies the complete revision 3 after release. It stops the new writer before the final read-only launch. The trial does not open user folders.

### Reopen the saved chapter

The final process opens the existing database read-only. Rust validates both authored bodies and requires the outline to list each chapter ID exactly once. The WebView validates the saved snapshot before mounting the outline or either view. Chapter Six still appears before Chapter Five. The read-only chapter and separate preview show the text from revision 3. The explicit break still starts the next page.

The harness checks the complete snapshot again after the workspace acknowledges reopening. It compares the project folder entries and file bytes before and after the launch. Isolated refusal cases cover a missing project row, invalid chapter content, and duplicate outline IDs. The workspace displays an error without loading generated chapter text, chapter entries in the outline, or a preview. The harness confirms that all three refusals leave project files unchanged. It removes the temporary folders when the run ends.

The one-row test database is not a project format. Only the dedicated local trial window has the test commands. Rust refuses writes in the final read-only phase. The regular desktop build does not expose the commands. The automated trial does not choose a folder. It does not add autosave or project Undo or change native Close. Stopping the first process after a confirmed commit is not a crash-recovery test. The trial verifies that a small project snapshot restores text and outline order together. It does not select a format for real projects or establish manuscript-scale responsiveness or other desktop platform behavior. Opening user projects needs separate review.

### Manual workspace Save and Reopen

**Implemented in the feature-gated desktop workspace.** This mode lets you choose where to create a generated sample and reopen it later. It does not open real manuscripts or the automated harness database. It allows one sample project per launch.

1. Build the app with the [desktop trial build command](#desktop-workspace-save-trial). On macOS, launch it from the repository root:

   ```sh
   WIDE_PROJECT_SAVE_TRIAL_PHASE=manual ./src-tauri/target/debug/writers-ide
   ```

2. Select **Create Sample Project**. In the native folder dialog, choose an existing parent folder for your sample. The app creates a child named `WIDE Sample Project` and saves the generated chapters as revision 0. It does not replace any existing entry with that name.
3. Edit Chapter Five. You can also move Chapter Six in the outline. Select **Save Sample Project** and wait until the status says there are no pending edits. The workspace can keep accepting edits during the save. If you make another change while it is saving, that newer change remains pending.
4. Quit, then run the same launch command again. Select **Open Sample Project** and choose the `WIDE Sample Project` folder itself, not its parent. The saved text and outline order return. You can also make an edit without saving before quitting to confirm that it does not return. Quitting does not save pending edits in this trial.

[Rust opens the folder dialog](../../src-tauri/src/project_save_trial/manual.rs) and keeps the selected path. The WebView cannot pass a path or call the dialog plugin directly. The database header identifies the manual sample and its version. Open takes the writer lock and verifies the marker, schema, and content. It refuses a busy or invalid folder instead of creating another database or loading generated text. Canceling the dialog does not open a project. If Create claims the child folder but cannot initialize it, it reports the failure and leaves the partial folder in place.

Each save updates both authored bodies and their outline order in one transaction. It compares the database revision with the last acknowledged revision before updating. If the app cannot confirm the save, it leaves the draft open and disables Save until you select **Check Save**. The check reads the saved project without changing it. If the original revision is still on disk, you can select Save again to capture the current draft. If that exact save committed, the workspace confirms only the captured revision. Later edits stay pending. If the saved project changed and the check cannot confirm your attempt, Save stays disabled. The trial does not recover unsaved drafts after exit. It has no autosave, migration, or save-on-close behavior. Use a disposable local parent folder, not a real manuscript or a network share.

### Git-backed project layout trial

**Implemented as an isolated Python test.** The [Git trial](../../tooling/project-save-trial/git_snapshot.py) creates disposable repositories with the same two authored chapters used by the SQLite trial. The SQLite path stays unchanged. This test does not connect Git to Writer's IDE or open a user's repository.

```text
project.json
chapters/
  chapter-five.json
  chapter-six.json
.git/
```

The manifest lists chapter titles and their files in outline order. After an uninterrupted save, a person can find the current chapter by following its path in `project.json`. There is one visible file per chapter. Git keeps the previous versions, and the unchanged chapter refers to the same stored content across the two commits.

The writer captures both chapters and the outline together. It builds a Git commit using a private staging area, not the visible files. It publishes the commit by advancing the saved branch reference only if it still points to the expected base. A branch reference names the current commit. Reopen reads the manifest and chapters from that one commit. It does not mix visible files into the saved revision.

The test stops a separate writer process at three points:

| Stop point                                        | Revision that reopens | What a person sees in the folder  |
| ------------------------------------------------- | --------------------- | --------------------------------- |
| Before publishing the commit                      | Previous revision     | Previous files                    |
| After publishing, before refreshing visible files | New revision          | Previous files                    |
| During the visible file refresh                   | New revision          | Some new files and some old files |

The trial does not automatically replace visible files that differ from the committed snapshot. Reopen leaves them alone, and the next save attempt refuses the mismatch. The test does not handle a simultaneous outside write during file replacement. It also does not test power loss or Git history integration with Undo. A separate [manuscript-scale benchmark](git-backend-comparison.md#measure-the-visible-file-layout-at-manuscript-scale) measures saving and reading this layout with more chapters, larger chapter files, and deeper history. A [catalog-first test](git-backend-comparison.md#open-the-catalog-before-reading-chapters) reads selected chapters from the revision pinned at Open, even if `main` later advances. A [stale-save test](git-backend-comparison.md#save-from-a-pinned-revision) checks that an older reader cannot replace a later save. These tests do not change desktop Open or Save.

#### Inspect and copy a saved Git revision

The test reader opens one saved commit and reports which expected paths have changed, are missing, or are not regular files. The report does not guess why. After a stop during refresh, it can report only `project.json` if the chapter files already match. It also reports a chapter changed outside the test writer without replacing that chapter.

The test can copy the inspected commit into a new folder outside the original project. It writes both chapter files and the matching `project.json`. It uses the commit from the report even if a newer save has advanced the branch. It refuses an existing destination, including an empty folder. The copy contains no Git history. It is for inspecting or recovering one saved revision, not a project backup or an in-place repair. An interrupted copy can be incomplete. The tests verify that the original project stays unchanged.

Run the Git and SQLite harness tests from the repository root with Git 2.28 or newer and Python 3.11 or newer installed:

```sh
python3 -B -m unittest discover -s tooling/project-save-trial -v
```

### Inspect a Git sample in the desktop workspace

**Implemented in the feature-gated desktop workspace.** This mode opens a generated Git sample read-only next to the original editor. The browser simulation and SQLite trial remain separate. A launch opens one sample. It cannot edit, save, repair the original folder, or open a general Git repository.

1. Build the app with the [desktop trial build command](#desktop-workspace-save-trial). With Git on your `PATH`, generate the samples in an existing disposable parent folder. Replace the path in the first command with that folder. On macOS, run these commands from the repository root:

   ```sh
   python3 -B tooling/project-save-trial/make_git_samples.py --parent "/absolute/path/to/disposable-parent"
   WIDE_PROJECT_SAVE_TRIAL_PHASE=git-inspect ./src-tauri/target/debug/writers-ide
   ```

2. Select **Open Git Sample**. In the native picker, select `WIDE Git Samples/Clean Sample`. The workspace shows Chapter Six before Chapter Five in the outline. The authored chapter and page preview show the saved heading `A: Harbor approach`. The status says the visible files match the saved revision.
3. Quit and launch the trial again. Select `WIDE Git Samples/Different Visible File`. The visible `chapters/chapter-five.json` says `Unsaved visible heading`. The workspace names that path under **Visible File Differences**, but its chapter and preview still show `A: Harbor approach` from the saved commit. The warning describes what differed when the sample was opened. It does not guess why.
4. Select **Copy Saved Revision** and choose an existing parent folder outside the sample. The app creates a new child named `WIDE Saved Revision`. Open its `project.json` and follow the Chapter Five path to see the saved heading. The original folder is unchanged. The copy contains no Git history and does not replace any existing entry. A failed copy can leave a partial folder.

The [native reader](../../src-tauri/src/project_save_trial/git_inspect.rs) owns both picker paths. It requires the generated sample marker and the known two-chapter layout. It reads the saved commit into a separate temporary Git store without loading the selected repository's configuration. It only accepts the small loose object layout created by the sample generator, not packed objects, linked worktrees, or general repositories. Copy uses the manifest and chapters cached from the inspected commit, even if the source branch has moved. The trial does not modify visible files or rebuild the project in place.

### Open a Git catalog in the desktop workspace

**Implemented in the opt-in embedded trial.** **Open Git Catalog** accepts the existing marked two-chapter samples. It pins the commit named by `main` and shows the outline from its committed `project.json`. It does not load either chapter body at Open. Selecting a chapter reads and validates that body from the pinned commit. A missing or invalid body reports an error without closing the outline. The trial never uses the visible chapter file as a fallback.

After the outline opens, the view checks the visible manifest, both chapter files, and the Git staging index in the background. You can select chapters while the check runs. Verification uses separate scratch space. It does not write to the source or take locks there. It reports **Verified** when the files and index match the pinned commit during the check. **Differences found** lists mismatched files and reports an index mismatch or unsupported format. **Check interrupted** means the check could not finish, for example because `main` advanced, the index changed, or a Git lock was present.

Verification is a point-in-time check, not a guarantee that the folder will stay unchanged or that it is safe to write. The view has no Save, outline editing, copy, or recovery controls. A later source save does not change the open catalog. Quit and reopen to see a newer commit. The editable and eager inspection modes are unchanged.

The view reports the native catalog and chapter read times. The chapter response time also includes the request to Rust and decoding in the WebView. It excludes rendering. The catalog number starts after the folder picker returns.

#### Native read timings

A [native comparison](../../src-tauri/src/project_save_trial/git_inspect/tests.rs) used a generated sample with two chapter bodies of about 560 KB each. In seven local Apple silicon macOS debug runs, the medians were 1.74 ms for the catalog, 19.35 ms for the selected chapter, 44.37 ms for eager embedded inspection, and 46.39 ms for background verification. Eager inspection reads both bodies and compares the visible files before it returns. In the catalog trial, that work stays off the Open path. Verification reads both committed bodies, compares the visible files and the index, then checks the branch and index again. These timings do not measure picker latency, cold startup, or rendering. The separate [manuscript-scale benchmark](git-backend-comparison.md#measure-the-visible-file-layout-at-manuscript-scale) varies chapter count and history depth.

#### Manual catalog picker walkthrough (macOS)

Use the current debug bundle from the [macOS package guide](git-backend-comparison.md#run-the-macos-package-check). Run from the repository root. Ordinary Git generates the disposable sample, but the app launches with an empty `PATH`.

```sh
mkdir -p "$HOME/projects/wide-samples"
trial_dir=$(mktemp -d "$HOME/projects/wide-samples/git-catalog.XXXXXX")
python3 -B tooling/project-save-trial/make_git_samples.py --parent "$trial_dir"
source_sample="$trial_dir/WIDE Git Samples/Different Visible File"
clean_sample="$trial_dir/WIDE Git Samples/Clean Sample"
trial_app='./src-tauri/target/debug/bundle/macos/WIDE Git2 Packaging Trial.app/Contents/MacOS/writers-ide'
printf 'Open first: %s\nOpen second: %s\n' "$source_sample" "$clean_sample"
env PATH= WIDE_PROJECT_SAVE_TRIAL_PHASE=git-catalog-embedded "$trial_app"
```

Click **Open Git Catalog** and select `Different Visible File`. The outline should show **Chapter Six** then **Chapter Five**, with neither body displayed. Select **Chapter Five**. It should show the saved heading `A: Harbor approach`, not the unsaved visible heading. Select **Chapter Six** to check that the body changes. The verification result should say **Differences found** and list `chapters/chapter-five.json`. Neither selection should offer Save or recovery controls. Quit the app, check the original, and relaunch:

```sh
git -C "$source_sample" status --short
grep -oF 'Unsaved visible heading' "$source_sample/chapters/chapter-five.json"
env PATH= WIDE_PROJECT_SAVE_TRIAL_PHASE=git-catalog-embedded "$trial_app"
```

The source should still show its original unstaged Chapter Five change and its unsaved heading. In the relaunched app, open `Clean Sample`. The verification result should say **Verified**, and the catalog should still have no Save or recovery controls.

### Enable editing from a Git catalog

**Implemented in a separate opt-in embedded trial for marked two-chapter samples.** The catalog opens read-only and verifies the visible files and staging index in the background. Once the check reports **Verified**, the view offers **Enable Editing**. That result does not grant write access by itself.

When the writer clicks **Enable Editing**, the app acquires the existing WIDE writer lease. It checks that `main` still points to the pinned commit, the visible files still match it, and the staging index is clean. It refuses Git branch or index locks. A refusal keeps the catalog and any selected chapter open read-only. It does not advance the pinned commit, change files, or clear locks. A successful check opens the existing sample editor on Chapter Five and holds the lease until the app exits. Every Save still runs the existing Save guards. The separate read-only catalog mode never offers this action.

#### Manual Enable Editing walkthrough (macOS)

Use the current debug bundle. Run the blocks in order in the same Terminal from the repository root. The app launches with an empty `PATH`. Ordinary Git is only used to generate and check the disposable samples.

**1. Open, enable editing, and save on a clean sample.**

```sh
mkdir -p "$HOME/projects/wide-samples"
trial_dir=$(mktemp -d "$HOME/projects/wide-samples/catalog-edit.XXXXXX")
mkdir "$trial_dir/success" "$trial_dir/refusal"
python3 -B tooling/project-save-trial/make_git_samples.py --parent "$trial_dir/success"
python3 -B tooling/project-save-trial/make_git_samples.py --parent "$trial_dir/refusal"
success_sample="$trial_dir/success/WIDE Git Samples/Clean Sample"
refusal_sample="$trial_dir/refusal/WIDE Git Samples/Clean Sample"
trial_app='./src-tauri/target/debug/bundle/macos/WIDE Git2 Packaging Trial.app/Contents/MacOS/writers-ide'
printf 'Open first: %s\nOpen second: %s\n' "$success_sample" "$refusal_sample"
env PATH= WIDE_PROJECT_SAVE_TRIAL_PHASE=git-catalog-edit-embedded "$trial_app"
```

Click **Open Git Catalog** and select `Clean Sample` inside `success/WIDE Git Samples`. The Terminal prints this path after `Open first:`. Wait for **Verified** and check that there is no Save button yet. Click **Enable Editing**. The Chapter Five editor should open with `A: Harbor approach`. Change it to `Enabled: Harbor approach`, click **Save Git Sample**, wait for **There are no pending edits.**, and quit.

**2. Check the save and open the second clean sample.**

```sh
git -C "$success_sample" status --short
git -C "$success_sample" rev-list --count HEAD
grep -ioF 'Enabled: Harbor approach' "$success_sample/chapters/chapter-five.json"
refusal_tip=$(git -C "$refusal_sample" rev-parse HEAD)
env PATH= WIDE_PROJECT_SAVE_TRIAL_PHASE=git-catalog-edit-embedded "$trial_app" &
```

The status command should print nothing. The commit count should print `2`, and the heading check should print `Enabled: Harbor approach`. In the relaunched app, open `Clean Sample` inside `refusal/WIDE Git Samples`. The Terminal prints this path after `Open second:`. Wait for **Verified** and leave the app open without clicking **Enable Editing** yet.

**3. Stage an outside file after verification.**

```sh
printf 'Outside staged note\n' > "$refusal_sample/outside.txt"
git -C "$refusal_sample" add -- outside.txt
```

Switch back to the app and click **Enable Editing**. The app should report that the staging index differs. The catalog should stay read-only with no Save controls. Quit the app.

**4. Check that the refusal preserved the commit and staged file.**

```sh
test "$(git -C "$refusal_sample" rev-parse HEAD)" = "$refusal_tip" && printf 'Saved commit unchanged.\n'
git -C "$refusal_sample" status --short
```

The check should print `Saved commit unchanged.` and Git should report `A  outside.txt`.

### Edit and save a Git sample in the desktop workspace

**Implemented in the system-Git `git-edit` mode.** The app holds a writer lock for one generated sample until it exits. It opens the sample for editing only when `project.json` and both visible chapter files match the saved commit. In this mode, a mismatch refuses Open without replacing files or falling back to read-only. Use the [inspection mode](#inspect-a-git-sample-in-the-desktop-workspace) to view or copy a commit without editing it.

1. Build the app with the [desktop trial build command](#desktop-workspace-save-trial). Generate new samples in an existing disposable parent folder. Use a fresh parent if you already have a `WIDE Git Samples` folder. Generate a fresh sample if an older one lacks a writer lock or an index that matches its saved commit.

   ```sh
   python3 -B tooling/project-save-trial/make_git_samples.py --parent "/absolute/path/to/disposable-parent"
   WIDE_PROJECT_SAVE_TRIAL_PHASE=git-edit ./src-tauri/target/debug/writers-ide
   ```

2. Select **Open Git Sample** and choose `WIDE Git Samples/Clean Sample`. Edit Chapter Five's heading and move Chapter Six after Chapter Five. Chapter Six's body is preserved, but only Chapter Five is editable in this workspace.
3. Select **Save Git Sample**. Wait for the new saved commit and the message that there are no pending edits. Open `project.json` in the sample folder to check the order. Follow the Chapter Five path to `chapters/chapter-five.json` to check the heading. Run `git status --short` from the clean sample folder. The saved paths should not be listed as changed.
4. Quit and rerun the `git-edit` launch command. Open the same folder. Check that the saved heading and outline return in the workspace. If you make more changes and quit without saving, they should not return on the next launch. To check a refusal, launch again and select `WIDE Git Samples/Different Visible File`. No editor should open for that sample.

Save captures both chapter bodies and the current outline. Rust checks the expected base commit and the visible files before advancing the saved revision. It checks the Git staging index under the same lock that `git add` uses. If staged entries differ from the saved commit, Save refuses without changing the branch, index, or visible files. The draft stays open and pending. The editor remains usable while the save runs. Changes made after capture remain pending and are not added to the running save.

The commit is authoritative. After publishing it, the app refreshes the visible files, then updates the staging index to match. These steps are not one transaction. If the app cannot confirm Save, select **Check Save**. The check reads the current branch tip without changing it. If the original commit is still current, you can select Save again to capture the current draft. If the tip matches the commit from that exact save, the workspace confirms only that capture and reports how the file and index refresh went. Later edits stay pending. If the tip changed and the check cannot confirm your attempt, Save stays disabled and the draft stays open. This also applies when using embedded Git or after enabling editing from the catalog. If the commit succeeds but refreshing the files fails, the workspace reports **“Saved, but the visible files are out of date.”** and leaves the old index in place. If only the index update fails, it reports **“Saved, but the Git staging index is out of date.”** Both warnings disable Save for that session and offer **Copy Saved Revision**. The copy contains the newly committed manifest and chapters. It does not include pending edits or Git history, repair the original, or open as a sample.

The [native writer](../../src-tauri/src/project_save_trial/git_inspect/edit.rs) uses the sample's fixed `main` branch and loose Git objects. It uses the system Git executable in an isolated temporary repository to compare index entries and build the replacement index. It does not update the reflog. Do not use outside tools to modify the sample while the trial has it open. The index lock coordinates staging operations that honor it. It does not coordinate other changes to the branch or visible files. This trial does not add autosave, project Undo, normal-close saving, or support for real manuscripts. How Git commits relate to Undo remains open.

The [embedded Git comparison](git-backend-comparison.md) runs the same basic save and reopen checks through `git2`, `gix`, and `grit-lib` without a Git executable on the worker's `PATH`. Its [macOS package check](git-backend-comparison.md#run-the-macos-package-check) tests `git2` in a separate startup probe. It does not open the workspace or choose a backend.

### Run the editable Git workspace without system Git

**Implemented in the opt-in Git2 Packaging Trial build.** Generate fresh samples on a machine with Git, using the [same sample generator](#edit-and-save-a-git-sample-in-the-desktop-workspace). The generator needs Git. The embedded workspace does not. Copy the generated sample folder to the runtime machine if needed.

Build with the [macOS package command](git-backend-comparison.md#run-the-macos-package-check). Then run this command from the repository root on macOS:

```sh
env PATH= WIDE_PROJECT_SAVE_TRIAL_PHASE=git-edit-embedded \
  './src-tauri/target/debug/bundle/macos/WIDE Git2 Packaging Trial.app/Contents/MacOS/writers-ide'
```

For a clean sample, use **Open Git Sample** and **Save Git Sample** as in the [editable workspace walkthrough](#edit-and-save-a-git-sample-in-the-desktop-workspace). Check the visible chapter and manifest, then quit and reopen. For `Different Visible File`, expect the separate [read-only recovery view](#inspect-and-copy-a-blocked-embedded-git-sample) instead of the system-Git Open refusal. To inspect the repository with ordinary Git on a machine that has it, run `git status --short` in a separate terminal.

The embedded path uses vendored libgit2 to read, write, and validate objects and to prepare the staging index in a private scratch repository. It never opens the selected repository through libgit2. It shares the existing writer's locks, commit publication, visible-file refresh, and copy behavior. It accepts the generated sample's ordinary index format. Unsupported index layouts may be refused even if ordinary Git reports no changes. It does not fall back to the `git` executable. The `git-edit` and `git-inspect` phases still use system Git and remain available for comparison. The embedded picker, Save, and reopen walkthrough has passed on macOS, including a clean Git status after Save and refusal when a file was already staged. The [validation record](change-log.md) distinguishes this walkthrough from the automated checks.

### Inspect and copy a blocked embedded Git sample

**Implemented in the embedded workspace.** When the saved commit is readable but the visible files differ or a Git branch or index lock is present, **Open Git Sample** shows the saved revision read-only. The view reports the readable commit, the visible file comparison, and any Git locks separately. It does not decide whether a lock is active or left over from an interruption. It does not open the editor, allow outline moves, or offer Save.

The read-only session does not hold a writer lease. It does not switch back to editing if a lock disappears. It offers three actions. All leave the original folder and its locks in place.

- **Copy Saved Revision** exports the committed `project.json` and chapter files as plain files in `WIDE Saved Revision`. It does not include Git history or create a folder that **Open Git Sample** can open.
- **Recover Editable Project** creates a `WIDE Recovered Project` folder with the committed files, a clean staging index, and the Git history reachable from the saved `main` commit shown at Open. It preserves the original commit IDs. It does not include unsaved edits, other branch names, or unreachable commits. The trial verifies the history before creating the folder. It refuses missing objects, unsupported history, or more than 32 reachable commits rather than exporting an incomplete history.
- **Create Editable Copy Without History** starts an editable project from the saved revision shown at Open. Confirm the choice before selecting a destination. The new `WIDE Fresh History Project` folder has one new commit and a clean staging index. Earlier revisions stay in the original and are not available in the copy. See [Create an editable copy without history](#create-an-editable-copy-without-history).

Choose a destination outside the original sample. None of the actions replaces an existing folder. If writing an editable copy fails, the app may leave a partial folder without a sample marker.

To try the view, launch the [embedded workspace](#run-the-editable-git-workspace-without-system-git) and select the generated `Different Visible File` sample. The saved chapter and preview should show the commit, not the differing visible file. The view should list the difference and offer **Copy Saved Revision**. Pick a destination outside the source sample. The workspace should not show any Save or chapter move controls. The [macOS picker walkthrough](change-log.md) verified both this case and a sample whose visible files matched but whose index was locked. It verified that the copy used the saved content and that the original file and lock stayed in place.

#### Manual editable recovery walkthrough (macOS)

Run the command blocks in order in the same Terminal window, starting at the repository root. The commands build the current trial and generate a fresh disposable sample. Git is needed for generation and verification, not for the app launches.

**1. Build, generate a sample, and launch.**

```sh
pnpm exec tauri build --debug --ci --bundles app \
  --config src-tauri/tauri.project-save-trial.conf.json \
  --config src-tauri/tauri.git2-package-trial.conf.json -- --locked
mkdir -p "$HOME/projects/wide-samples"
trial_dir=$(mktemp -d "$HOME/projects/wide-samples/editable-recovery.XXXXXX")
python3 -B tooling/project-save-trial/make_git_samples.py --parent "$trial_dir"
source_sample="$trial_dir/WIDE Git Samples/Different Visible File"
recovered_sample="$trial_dir/WIDE Recovered Project"
printf 'Open this sample: %s\nChoose this recovery parent: %s\n' "$source_sample" "$trial_dir"
env PATH= WIDE_PROJECT_SAVE_TRIAL_PHASE=git-edit-embedded \
  './src-tauri/target/debug/bundle/macos/WIDE Git2 Packaging Trial.app/Contents/MacOS/writers-ide'
```

Click **Open Git Sample** and select the printed `Different Visible File` folder. It should open read-only and show `A: Harbor approach`. Click **Recover Editable Project** and choose the printed recovery parent, not the source sample. Wait for **Editable recovery project created.** Quit the app.

**2. Relaunch and save an edit in the recovered project.**

```sh
printf 'Open this recovered project: %s\n' "$recovered_sample"
env PATH= WIDE_PROJECT_SAVE_TRIAL_PHASE=git-edit-embedded \
  './src-tauri/target/debug/bundle/macos/WIDE Git2 Packaging Trial.app/Contents/MacOS/writers-ide'
```

Click **Open Git Sample** and select the printed `WIDE Recovered Project` folder. It should open for editing at `A: Harbor approach`. Change the heading to `Recovered test: Harbor approach`, click **Save Git Sample**, wait for **There are no pending edits.**, and quit.

**3. Check the new save and the original.**

```sh
git -C "$recovered_sample" status --short
git -C "$recovered_sample" --no-pager log --oneline
test "$(git -C "$recovered_sample" rev-parse 'HEAD^')" = "$(git -C "$source_sample" rev-parse HEAD)" && printf 'New save descends from the original saved commit.\n'
grep -ioF 'Recovered test: Harbor approach' "$recovered_sample/chapters/chapter-five.json"
git -C "$source_sample" status --short
grep -oF 'Unsaved visible heading' "$source_sample/chapters/chapter-five.json"
```

The recovered status should be empty. Its log should show the new save above the original history. The parent check should print its confirmation. The two heading checks should print the edited heading and the unchanged original visible heading. The original status should still show only the unstaged Chapter Five mismatch.

This does not change the separate system-Git edit or inspection modes. Another WIDE session holding the sample's writer lease still causes Open to refuse. If the saved commit cannot be read, the app reports an open failure rather than presenting a copy as recoverable. Outside changes to the staging index without a Git lock still use the existing Save-time check.

### Interrupt an embedded workspace save

The [native interruption test](../../src-tauri/src/project_save_trial/git_inspect/edit/tests/interruption.rs) uses the embedded workspace writer with disposable samples. It forcibly stops a subprocess at each boundary. A fresh subprocess reads the published revision, exports its saved files, and recovers an editable project into a separate folder. It opens the recovered folder and saves another commit. The worker subprocesses run without Git on `PATH`. The parent uses ordinary Git to check the branch and status of the tracked sample files. The test does not run the picker or simulate power loss.

| Stop point                                           | Revision that can be read and copied | Visible files and ordinary Git status                                                                                               | Embedded workspace reopen                                      |
| ---------------------------------------------------- | ------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| Before publishing the branch                         | Previous revision                    | Previous files. Git reports no tracked changes.                                                                                     | Read-only. The branch lock and the index lock are present.     |
| After publishing the branch, before refreshing files | New revision                         | Previous files. Git reports a staged-only difference because the old index still matches the visible files, not the new commit.     | Read-only. Visible files differ and the index lock is present. |
| After refreshing files, before publishing the index  | New revision                         | New files. Git reports both staged and unstaged differences because the old index matches neither the commit nor the visible files. | Read-only. Visible files match, but the index lock is present. |

The old index bytes remain unchanged at all three stop points. The interruption leaves `index.lock` in each sample. It also leaves `main.lock` when the branch was not published. These files remain even though the native writer lease ends when its process exits. Inspection and copy do not remove the locks or change the original sample. A clean-looking `git status` does not prove that Save can continue. The [read-only recovery view](#inspect-and-copy-a-blocked-embedded-git-sample) explains these states. The trial does not decide when it is safe to clear locks or finish an interrupted refresh.

### Measure editable Git recovery

The [standalone native benchmark](../../src-tauri/src/project_save_trial/git_inspect/edit/tests/recovery_benchmark.rs) varies the number of commits and the size of the edited chapter. It creates disposable two-chapter projects through the embedded writer. After the seed commit, each save changes only a short revision label in Chapter Five. Chapter Six stays unchanged. The benchmark reuses the workspace's history verification and folder writer. Only the test can run with a limit of 512 commits. The workspace still refuses more than 32.

The benchmark times three runs per fixture without a byte budget. It then reuses each fixture to try 16 MiB and 32 MiB alongside the 512-commit limit. It counts the decoded bytes in each verified object body, including repeat reads of shared objects. This estimates verification work, not elapsed time, peak memory, or disk use. The test charges each read after decoding and before processing the body. The read that crosses the budget can still decode up to that object's existing size limit, such as 1 MiB for a chapter. The workspace does not use either byte budget.

#### Commands (macOS)

Run from the repository root with the project toolchain, a C compiler for vendored libgit2, and Git for the fixture and independent checks. The commands build the frontend, run the regular budget boundary test, and then run the ignored benchmark explicitly. It does not launch an app or access a real manuscript.

```sh
pnpm build
TAURI_CONFIG="$(cat src-tauri/tauri.project-save-trial.conf.json)" \
  cargo test --manifest-path src-tauri/Cargo.toml --locked \
  --features git2-package-trial recovery_byte_budget_counts_repeat_reads_and_accepts_exact_total
TAURI_CONFIG="$(cat src-tauri/tauri.project-save-trial.conf.json)" \
  cargo test --manifest-path src-tauri/Cargo.toml --locked \
  --features git2-package-trial benchmark_embedded_editable_recovery \
  -- --ignored --nocapture
```

#### Results

Local Apple silicon macOS 27.0.1 debug run, median of three recoveries per fixture. Recovery time is the sum of verifying and staging history and publishing the new folder. It excludes fixture generation, the picker, Git checks, and scratch cleanup. Scratch size is the sum of temporary file lengths measured after the destination is written and before cleanup. It is not peak allocated disk space or memory use.

| Reachable commits | Saved Chapter Five size | Recovery | Temporary files | Recovered folder | Open  | Next Save |
| ----------------- | ----------------------- | -------- | --------------- | ---------------- | ----- | --------- |
| 32                | 255 B                   | 64 ms    | 16 KiB          | 17 KiB           | 4 ms  | 34 ms     |
| 512               | 256 B                   | 802 ms   | 259 KiB         | 259 KiB          | 4 ms  | 45 ms     |
| 32                | 842 KiB                 | 1,071 ms | 4.26 MiB        | 5.08 MiB         | 38 ms | 73 ms     |
| 64                | 842 KiB                 | 2,174 ms | 8.65 MiB        | 9.47 MiB         | 38 ms | 75 ms     |

All samples in the timing runs opened and accepted an outline move. Ordinary Git confirmed that each new commit retained the complete prior ancestry and that the saved files showed no changes. The 32-commit large chapter took longer to recover and required more decoding than the 512-commit small chapter. Larger chapter blobs add verification work and temporary files even when each revision changes only a few characters.

| Reachable commits | Saved Chapter Five size | Total decoded bytes | 16 MiB budget | 32 MiB budget |
| ----------------- | ----------------------- | ------------------- | ------------- | ------------- |
| 32                | 255 B                   | 30,802              | Accepted      | Accepted      |
| 512               | 256 B                   | 496,814             | Accepted      | Accepted      |
| 32                | 842 KiB                 | 26,742,231          | Refused       | Accepted      |
| 64                | 842 KiB                 | 54,346,359          | Refused       | Refused       |

Each accepted budget run published a folder with the original saved `main` commit and its complete ancestry. Refused runs left the destination empty. The source file paths and bytes stayed unchanged. The regular boundary test uses ordinary Git to calculate the decoded total independently. The exact budget succeeds, and one byte less is refused.

These are local measurements of synthetic text in loose Git objects. They do not predict performance for real manuscripts, packed histories, assets, or other machines. The benchmark does not measure UI responsiveness or power-loss durability. Neither budget is selected for the app. [Creating an editable copy without history](#create-an-editable-copy-without-history) is a separate action. It does not change either limit.

### Create an editable copy without history

**Implemented in the embedded workspace for generated samples.** When the workspace shows a readable saved revision in its [read-only recovery view](#inspect-and-copy-a-blocked-embedded-git-sample), the writer can choose **Create Editable Copy Without History**. The confirmation explains what is left behind before **Choose Destination** opens the folder picker. Canceling either step creates nothing. The action is never an automatic fallback.

Embedded Git starts a separate repository with one commit on `main`, the saved files pinned at Open, and a clean staging index. It does not read the ancestors or copy the original commits. Restart the trial and select `WIDE Fresh History Project` to edit and save the copy. The read-only source session does not switch to the new folder.

A [native test](../../src-tauri/src/project_save_trial/git_inspect/edit/tests/recovery.rs) confirms that history-preserving recovery refuses a sample with more than 32 commits while a separate fresh-history request succeeds. The new folder contains the pinned files even after a later source save and visible changes. It reopens, saves a child commit, and reopens again. The original files, Git history, and index lock stay unchanged. The trial does not cover real manuscripts, packed histories, or recovery after power loss.

#### Manual copy without history walkthrough (macOS)

Run these blocks in order in the same Terminal from the repository root. Use the current debug bundle from the [macOS package guide](git-backend-comparison.md#run-the-macos-package-check). Ordinary Git generates and checks the disposable sample. The app launches with an empty `PATH`.

**1. Generate the sample and launch.**

```sh
mkdir -p "$HOME/projects/wide-samples"
trial_dir=$(mktemp -d "$HOME/projects/wide-samples/fresh-history.XXXXXX")
python3 -B tooling/project-save-trial/make_git_samples.py --parent "$trial_dir"
source_sample="$trial_dir/WIDE Git Samples/Different Visible File"
fresh_sample="$trial_dir/WIDE Fresh History Project"
trial_app='./src-tauri/target/debug/bundle/macos/WIDE Git2 Packaging Trial.app/Contents/MacOS/writers-ide'
printf 'Open: %s\nChoose this destination parent: %s\n' "$source_sample" "$trial_dir"
env PATH= WIDE_PROJECT_SAVE_TRIAL_PHASE=git-edit-embedded "$trial_app"
```

Open `Different Visible File`. It should show `A: Harbor approach` read-only. Click **Create Editable Copy Without History**. The confirmation should explain where earlier revisions stay. Click **Cancel** and check that no picker opens. Open the confirmation again, click **Choose Destination**, and cancel the picker. No success message should appear. Quit the app.

**2. Check cancellation and relaunch.**

```sh
test ! -e "$fresh_sample" && printf 'Canceled copy left no folder.\n'
env PATH= WIDE_PROJECT_SAVE_TRIAL_PHASE=git-edit-embedded "$trial_app"
```

The cancellation check should print its confirmation. Open the same source again. Choose **Create Editable Copy Without History**, confirm, and select the printed destination parent. Wait for **Editable copy without history created.** Quit the app.

**3. Check the new root and reopen the copy.**

```sh
git -C "$fresh_sample" status --short
git -C "$fresh_sample" rev-list --count HEAD
test "$(git -C "$fresh_sample" rev-parse 'HEAD^{tree}')" = "$(git -C "$source_sample" rev-parse 'HEAD^{tree}')" && printf 'Copy starts from the saved files.\n'
env PATH= WIDE_PROJECT_SAVE_TRIAL_PHASE=git-edit-embedded "$trial_app"
```

Status should be empty, the commit count should be `1`, and the saved-files check should print its confirmation. Open `WIDE Fresh History Project`. It should open for editing at `A: Harbor approach`. Change the heading to `Fresh copy: Harbor approach`, click **Save Git Sample**, wait for **There are no pending edits.**, and quit.

**4. Check the save and the original.**

```sh
git -C "$fresh_sample" status --short
git -C "$fresh_sample" rev-list --count HEAD
grep -ioF 'Fresh copy: Harbor approach' "$fresh_sample/chapters/chapter-five.json"
git -C "$source_sample" status --short
grep -oF 'Unsaved visible heading' "$source_sample/chapters/chapter-five.json"
```

The copy should be clean with `2` commits and the new heading. The source should still show its unstaged Chapter Five change and its unchanged visible heading.

## Acceptance evidence

| Check                          | Evidence to collect                                                                                                                                                                                                                                                                                                                                                          |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Identity and selective loading | Create, save and reopen with a fresh reader. Rename or move a chapter without breaking references. Observe that the initial catalog read does not load document or asset payloads.                                                                                                                                                                                           |
| Content preservation           | Round-trip authored text, formatting and an explicit page break. Check byte-for-byte preservation of unfamiliar content. The separate [codec experiment](authored-content.md) tests two automatic layouts. A raw JSON round trip is not evidence that layout noise has been removed. Keep live pagination unchanged.                                                         |
| Responsive save                | Delay the native write after capture. Type, move an item and use another UI control before releasing the write. A fresh reader sees the captured revision, not later changes. Trigger the next save and verify that it writes the latest requested state. Record preparation, transfer and commit timing; a small fixture does not establish performance for large projects. |
| Failure and ordering           | Inject a pre-commit failure and reopen the previous complete revision. Test a stale base and save requests that arrive during a write. Observe an interrupted writer in a disposable subprocess. Distinguish an interruption before commit from a committed save whose acknowledgment was lost.                                                                              |
| Writer ownership               | Use independent processes to show that the second writer is refused while the first holds the lock and a fresh writer is admitted after release or process exit. Test on the platforms actually available; do not claim support on untested platforms.                                                                                                                       |

Begin with deterministic native tests in owned temporary directories. Then exercise the real frontend and native boundary in the isolated Tauri fixture, under an explicitly delayed write. Run code checks and report desktop evidence separately. This experiment does not qualify recovery after power loss, prove general responsiveness, or make the format ready for real manuscripts.

## Approved scope and remaining work

The approved private fixture uses SQLite, a single native save lane and a coalesced pending intent in the frontend. A second cooperating writer is refused. The Tauri fixture is isolated from the main app. It uses a narrow ProseMirror schema with authored breaks and does not exercise the main app's automatic pagination. The separate [authored-content investigation](authored-content.md) compares automatic layouts with the current application schema. It identifies limits that prevent the test codec from becoming a production save path. The [end-to-end project session mode](project-session-design.md) combines this writer with authored editing and history. It reads two chapters, the optional note and bounded Undo tree in one transaction. It can preview and apply one chapter from an alternate point or a returned share file without replacing the other chapter. The original fixture is still available. The separate [history storage comparison](history-storage-comparison.md) tests sharing unchanged item versions in serialized history. Its SQLite trials [read one historical chapter](history-storage-comparison.md#sqlite-selective-reopen) without loading bodies at startup and [append one chapter version](history-storage-comparison.md#incremental-sqlite-save) without rewriting old history. A [grouped save trial](history-storage-comparison.md#grouped-save-and-undo) stores two text changes and a chapter move as one Undo point. These Node trials use a separate writer. The [incremental desktop mode](project-session-design.md#incremental-desktop-mode) tests selective bodies and grouped writes with a local Rust worker and a small interactive project. Its [desktop benchmark](project-session-design.md#manuscript-scale-desktop-benchmark) repeats the save at two history depths with 77 items in each project. No trial selects a history representation for the app. The [Git layout and backend trials](git-backend-comparison.md) supply evidence for visible files. The production backend, authored-content format, and project history representation remain open. Public plugin hooks, external file editing, backups, migrations and live collaboration are out of scope.
