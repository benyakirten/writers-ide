# Embedded Git comparison

Writer's IDE must be able to save a project without asking the writer to install Git. This standalone trial compares three libraries that can read and write Git repositories. The [standard desktop Git trial](prototype-plan.md#edit-and-save-a-git-sample-in-the-desktop-workspace) still invokes the `git` executable. An [embedded workspace mode](prototype-plan.md#run-the-editable-git-workspace-without-system-git) tests the same save rules with vendored libgit2. The [first desktop project workflow](context.md#first-desktop-project-workflow) uses vendored libgit2. This choice applies to that workflow. It does not select the long-term history engine.

## What the trial saves

One generated project has a `project.json` manifest and two chapter files. The manifest records the outline order and each chapter's file path. Save prepares a commit containing all three files. It then moves `refs/heads/main` only if that branch still points to the expected commit. This check and update must happen under the same ref lock. A separate read followed by an unconditional write could overwrite another writer's commit.

The commit is authoritative. The trial refreshes the visible files after publishing it. If the refresh fails partway through, another process can read the committed files and export them to a different folder. The adapter uses its library to write objects and update the branch. The shared harness writes the visible files. It does not implement the desktop trial's writer session, dirty-open checks, or save blocking after a refresh failure. It only uses disposable projects.

## Findings

All three pinned versions passed on Apple silicon macOS. The harness ran the same cases in separate processes with a `PATH` that contained neither `git` nor `grit`. Regular Git ran only from the test driver for the interoperability checks. The built macOS comparison binary did not link to a shared `libgit2`; the trial built its own copy.

| Library                                                        | How it checks the expected branch tip                                                                                                                                                                 | Tradeoff for Writer's IDE                                                                                                                                                                                                                                                                |
| -------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [`git2` 0.22.0](https://docs.rs/git2/0.22.0/git2/)             | Locks the branch through a libgit2 transaction. The adapter reads the tip while holding the lock and updates it through the transaction.                                                              | The trial builds libgit2 from bundled C source. The crate declares Rust 1.87. This is not a build of the full dependency graph with the app's minimum toolchain.                                                                                                                         |
| [`gix` 0.91.0](https://docs.rs/gix/0.91.0/gix/)                | Passes the expected tip to the reference transaction. The adapter also rejects an already-present identical tip when it expected an unborn branch, meaning the branch has no commit yet.              | A Rust Git implementation. This version declares Rust 1.95, above the app's current 1.90 minimum.                                                                                                                                                                                        |
| [`grit-lib` 0.5.33](https://docs.rs/grit-lib/0.5.33/grit_lib/) | Passes an explicit expected object ID or a missing-ref expectation to the reference transaction. The files backend takes the lock before checking the expectation and retains it through publication. | A Rust Git implementation with a direct expected-value API. This version declares Rust 1.95. Its [API policy](https://docs.rs/crate/grit-lib/0.5.33/source/API.md) allows pre-0.6 breaking changes. The pinned test is evidence for this version, not a guarantee about future releases. |

For each adapter, one writer saved a heading edit and an outline move. A new process reopened the saved snapshot. The tests checked that the unchanged chapter and the old commit were still readable. Two processes tried to publish different commits against the same tip. Exactly one succeeded, and a subsequent stale attempt was refused. Another test used ordinary Git to advance the branch between preparation and publication. The adapter refused the stale write. Ordinary Git could read the adapter's commits, and each adapter could reopen and save after Git packed the objects and refs.

In the failure tests, a controlled exit before publishing left the old commit intact. An obstruction during the visible-file refresh left the new commit available to export, with some visible files still out of date. These tests do not simulate power loss or a process stop at an arbitrary point in library code. They also do not prove that multiple processes can safely refresh the visible files at the same time.

**Git's staging index is a separate decision.** The staging index records what ordinary Git would include in its next commit. The adapters intentionally leave it alone. When the test starts with an index matching the old commit, regular Git reports the two saved paths as `MM` after Save. One `M` is for the difference between the new commit and the index. The other is for the difference between the index and the visible file. This happens with all three libraries. A separate [staging-index experiment](#staging-index-experiment) checks a guarded update. The [editable desktop trial](prototype-plan.md#edit-and-save-a-git-sample-in-the-desktop-workspace) applies that rule to generated samples. The embedded package checks still leave the index alone.

**Recommendation:** Use `git2` as the first desktop packaging baseline, not as the selected backend. The [macOS package check](#run-the-macos-package-check) exercises `git2` in the application binary. The [Windows ARM64 check](#run-the-windows-arm64-check) also passed on a separate runtime VM. A clean-machine run of the macOS bundle is still open. Verify the actual application toolchain and other target platforms before choosing. Keep Grit and `gix` as candidates. This experiment does not compare package size across libraries, large-project performance, library update costs, synchronization, or the relationship between Git commits and project Undo.

## Staging-index experiment

This experiment asks whether a save can leave the project clean in ordinary Git without replacing staged work. It uses the same generated project and a standard Git index that matches the original commit. The test driver uses ordinary Git to create the starting index, stage outside edits, and inspect the results. The save worker uses `git2` to read and encode index data and a Git-compatible lock from `gix` to publish the index. It runs with no `git` on `PATH`. This combination does not select a library for the app.

1. Prepare the next commit without moving the branch. Encode its index in a private temporary file.
2. Take the same index lock that `git add` uses. While holding it, read the current index and compare its entries to the old commit. Refuse if they differ or if the visible project files changed. An atomic file write alone would not protect the check from a competing writer.
3. Under that index lock, publish the commit only if the branch still points to the expected base. Refresh the visible files, then publish the index. The ordinary fixture writes no index unless the test calls this separate path.

| Case                                                      | Result                                                                                                                                                                                                                             |
| --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Index and visible project files match the saved commit    | Save publishes the new commit, refreshes the visible files, and updates the index. `git write-tree` matches the new commit's tree. Ordinary Git reports no changes for the saved paths. An unrelated untracked file is left alone. |
| Someone stages a change after the next commit is prepared | Save refuses publication. The tested cases include the edited chapter, an untouched chapter, and a newly staged file. The exact index bytes and staged content survive.                                                            |
| A visible chapter changes without being staged            | Save refuses publication and leaves the outside edit and index unchanged.                                                                                                                                                          |
| The index lock is busy or the branch moved                | Save refuses publication. It does not remove someone else's lock or replace their branch, index, or files.                                                                                                                         |
| Visible-file refresh fails after the branch advances      | The saved commit is still available. The old index stays in place and the trial reports the incomplete refresh.                                                                                                                    |

The branch, files, and index are separate updates. The experiment does not make them one transaction. It does not handle a tool that edits visible files during the refresh or bypasses Git's index lock. It does not establish behavior for special index formats or unmerged repositories. The separate [native interruption test](prototype-plan.md#interrupt-an-embedded-workspace-save) checks what remains after the embedded workspace writer stops. The [embedded recovery view](prototype-plan.md#inspect-and-copy-a-blocked-embedded-git-sample) lets the writer inspect the saved revision or recover it and its reachable history into a new editable folder. A separate [confirmed action](prototype-plan.md#create-an-editable-copy-without-history) starts a new editable folder with one commit and a clean index. Neither action repairs the original index. The staging experiment itself starts with an existing index.

**Approved for the editable desktop trial:** Refresh an index that still matches the saved commit. Refuse Save if there is already staged work. The [workspace trial](prototype-plan.md#edit-and-save-a-git-sample-in-the-desktop-workspace) follows this rule in both its system Git and [embedded Git](prototype-plan.md#run-the-editable-git-workspace-without-system-git) modes. It does not stage or reconcile outside changes. No index policy has been selected for real projects.

## Measure the visible-file layout at manuscript scale

The [standalone Rust benchmark](../../tooling/git-backend-trial/src/layout_benchmark.rs) creates disposable projects. Each has a readable `project.json` with chapter IDs and paths in outline order. Each chapter has one visible JSON file. Embedded `git2` provides Git operations for this measurement. The benchmark does not choose a library for the app.

Each measured save changes one chapter heading and swaps the first two outline entries. The writer uses the previous tree entries for unchanged chapters. It writes the changed objects, publishes a commit against the expected branch tip, then refreshes only that chapter and the manifest. Reopen reads from the saved commit, not the visible files. Seven runs per fixture verify the saved bytes, the unchanged chapters, and the visible files after Save. A separate check counts the final ancestry. Those checks are outside the timings.

### Results

Local Apple silicon macOS 27.0.1 debug run. The figures are medians of seven saves and reopens per fixture. The history column counts commits before the measured saves. Every reopen uses a fresh repository handle in the same process. The operating system's file cache is not cleared.

| Chapters | Bytes per chapter | Initial commits | Save (ms) | Open catalog (ms) | Read selected chapter (ms) | Reopen all (ms) |
| -------: | ----------------: | --------------: | --------: | ----------------: | -------------------------: | --------------: |
|       24 |            15,970 |              61 |     3.607 |             0.314 |                      0.191 |           3.939 |
|       96 |            15,970 |              61 |     3.756 |             0.348 |                      0.233 |          22.563 |
|       24 |           126,850 |              61 |     4.779 |             0.314 |                      1.048 |          24.002 |
|       24 |            15,970 |             601 |     3.531 |             0.311 |                      0.186 |           3.892 |

**Open catalog** includes opening the repository and reading the committed manifest. **Read selected chapter** is the additional time to read one chapter from that same commit. **Reopen all** is the elapsed time from opening the repository through reading every chapter. These are byte reads, not JSON decoding or editor startup.

In these fixtures, reading only the catalog and one chapter avoided most of the cost of a full read. A larger edited chapter increased the cost of Save and the selected read. The deeper history showed no clear increase in these timings. Neither measured path walks the ancestry. This is not a claim that history depth has no cost for recovery or history browsing.

The benchmark does not measure the desktop writer's staging-index maintenance, visible-file checks, or durability work. It only tests loose Git objects and generated text on one machine. It does not measure packed history, external edits, cold process startup, or UI responsiveness. It does not change the desktop trial's chapter count or recovery limits.

### Run the benchmark

Use the toolchain in [Run the comparison](#run-the-comparison). Run from the repository root. The test generates and removes its own repositories. It does not start the app or invoke ordinary Git.

```sh
cargo test --locked --manifest-path tooling/git-backend-trial/Cargo.toml \
  benchmark_visible_git_layout -- --ignored --nocapture
```

## Measure branching Undo with Git objects

This [standalone Rust benchmark](../../tooling/git-backend-trial/src/layout_benchmark/branch_history.rs) tests whether embedded Git can store alternate Undo paths without reading or copying the whole manuscript. It uses pinned `git2` 0.22.0 with vendored libgit2 in a temporary bare repository. A bare repository has no working copy of the chapter files.

Each sample starts at revision A. It writes B by changing the first chapter, returns to A, and writes C by changing the last chapter. B and C have separate retained refs. A ref is a named pointer that keeps a commit and its ancestors reachable. The test returns to B and saves by moving a separate saved ref. It does not check out Git `HEAD`. It drops the repository handle and opens a new one. The saved ref opens B, and the test revisits C, A, and B without changing that ref. It also verifies that earlier forks remain reachable and that unchanged chapters keep their Git object IDs.

### Branching Undo results

Two local release runs on an Apple M2 Max with 64 GiB of RAM, macOS 27.0.1, and Rust 1.99.1. Each workload ran 51 fork scenarios per run and wrote two retained revisions per scenario. The first three workloads use the same generated novel, about 92,000 words. The last uses about 461,000 words. The edit changes only a heading, but the benchmark writes the full chapter JSON. The table shows the first run. All times are in milliseconds, as median / 95th percentile.

| Workload               | Chapters already loaded / total | Earlier edits | Write and retain revision |    Undo B → A |  Mark B saved | Reopen catalog | Read first body |  Switch B → C |
| ---------------------- | ------------------------------: | ------------: | ------------------------: | ------------: | ------------: | -------------: | --------------: | ------------: |
| Novel, nearby chapters |                          4 / 64 |            60 |             2.721 / 2.983 | 0.063 / 0.073 | 0.479 / 0.600 |  0.260 / 0.354 |   0.113 / 0.134 | 0.197 / 0.238 |
| Novel, all chapters    |                         64 / 64 |            60 |             2.848 / 3.353 | 0.069 / 0.096 | 0.516 / 0.680 |  0.271 / 0.339 |   0.117 / 0.135 | 0.208 / 0.243 |
| Novel, deeper history  |                         64 / 64 |           600 |             2.695 / 3.026 | 0.067 / 0.079 | 0.490 / 0.578 |  0.269 / 0.366 |   0.116 / 0.132 | 0.207 / 0.245 |
| Larger manuscript      |                       128 / 128 |           600 |             2.888 / 3.067 | 0.193 / 0.227 | 0.494 / 0.569 |  0.269 / 0.347 |   0.179 / 0.216 | 0.328 / 0.384 |

In the second run, write and retain was 2.94–3.06 ms at p95 across workloads and B → C was 0.22–0.35 ms. Across both runs, the worst p95 was 3.35 ms to write and retain, 0.23 ms for Undo, and 0.38 ms for B → C, rounded to two decimal places. The novel did not show a consistent penalty from 600 instead of 60 earlier edits. These operations use known revision IDs, not a history listing or an ancestry walk.

Undo and branch switching compare object IDs for already loaded chapters. B → A reads one changed body. B → C reads two because B and C edit different chapters. For B → C, the benchmark loads the starting bodies before timing the switch. These counts track body fetches, not physical disk reads. Reopen catalog includes opening a fresh repository handle and reading the saved manifest bytes. The first body read follows separately. Mark B saved measures updating the pointer to an already written revision, not the cost of a production Save.

The novel's chapter JSON is about 14.4 kB per chapter. Loose repository files grew by about 4.0 kB per earlier edit and per retained fork edit. For the larger manuscript, each chapter is about 35.8 kB and growth is about 8.3–8.4 kB per edit. These are compressed file lengths, not allocated disk space. The generated prose is repetitive, so this is not a capacity estimate for real projects.

**Conclusion:** Git remains a viable storage candidate for grouped Undo points. This is not evidence for committing every keystroke or selecting a production history engine. Reopen uses the same process and warm operating system caches. The test does not cover cold startup, visible-file and staging-index checks or refresh, packed history, crashes, or power loss. The [packaged desktop follow-up](../browser-performance/context.md#measure-branching-undo-with-the-original-paginator) measures the native bridge, chapter decoding, editor mounting, selection restoration, viewport pagination, and frame gaps for one loaded chapter. A [matched storage comparison](history-storage-comparison.md#matched-git-and-sqlite-branching-undo) compares Git and SQLite for several changed chapters. The [matched packaged run](../browser-performance/context.md#compare-git-and-sqlite-for-multi-chapter-undo) found little difference in editor timing for Undo or switching. The [Git snapshot prototype](authored-project-history.md#git-snapshot-prototype) uses edits from the paginated editor instead of benchmark-generated revisions. A measurement closer to the project's 8 GB target remains open.

### Run the branching Undo benchmark

Run from the repository root with Rust and the native C toolchain described in [Run the comparison](#run-the-comparison). These tests generate and remove their own repositories. They do not require Python, system Git, or a running app. The first command checks correctness on a small project. The second prints the timing and file growth results as CSV.

```sh
cargo test --locked --release --manifest-path tooling/git-backend-trial/Cargo.toml \
  branching_history_keeps_both_alternates_after_save_and_selective_reopen
cargo test --locked --release --manifest-path tooling/git-backend-trial/Cargo.toml \
  benchmark_branching_undo_git_objects -- --ignored --nocapture --test-threads=1
```

## Open the catalog before reading chapters

Two [standalone native tests](../../tooling/git-backend-trial/src/layout_benchmark.rs) check a three-chapter project. Open pins the commit named by `main` and reads `project.json` from its tree. The test supplies a generated chapter path when it requests a body. The reader uses the pinned tree and does not read the visible chapter file. This tests the storage reads, not catalog parsing or an editor API.

The first test withholds every chapter body from the temporary Git repository before Open. The catalog still opens. After restoring only the body for the selected chapter, the reader returns that body. A request for either missing chapter fails rather than reading a visible file.

The second test selects one chapter, then saves a change to a different chapter and reorders the outline through a separate repository handle. The open reader returns the old contents when it first selects the changed chapter. Its catalog stays unchanged. A fresh Open sees the new catalog and committed body, even when the visible file has an unsaved edit.

These tests run with the comparison crate's regular Rust tests. The separate [read-only desktop catalog trial](prototype-plan.md#open-a-git-catalog-in-the-desktop-workspace) exercises this read order with the real workspace and generated two-chapter samples. The desktop trial checks the visible files and staging index in the background. That check never enables writing. The [Enable Editing trial](prototype-plan.md#enable-editing-from-a-git-catalog) only hands off to the existing editor after a separate check under the writer lease. The editable trial's Save checks are unchanged. The tests do not define reload behavior, how long an old commit stays available, or how to recover if its objects disappear.

## Save from a pinned revision

A [standalone native test](../../tooling/git-backend-trial/src/layout_benchmark.rs) opens two readers on the same saved commit. Each save uses the commit pinned at Open as its expected base. The first save changes a chapter and reorders the outline. The second reader then tries to save a competing draft of that chapter from the old base.

The branch update refuses the stale save while holding the ref lock. It does not retry against the new tip or refresh the visible files. A fresh Open reads the winning chapter and outline. The old reader stays pinned, and the caller still has its draft in memory. Preparing the refused save may have written Git objects, but no branch points to the refused commit.

The test does not change desktop behavior. It does not define a reload or merge flow, or preserve drafts after the caller closes.

## Run the comparison

Run these commands from the repository root. Use Rust 1.95 or newer, a native C build toolchain for the bundled libgit2, and Python 3.11 or newer. The first build downloads the locked dependencies if they are not cached. Regular Git is optional for the basic library checks, but install it on the test driver to include the interoperability cases.

```sh
cargo build --locked --manifest-path tooling/git-backend-trial/Cargo.toml
python3 -B tooling/git-backend-trial/verify.py
```

The [Python driver](../../tooling/git-backend-trial/verify.py) creates and removes its own temporary folders. It runs the [Rust comparison executable](../../tooling/git-backend-trial/src/main.rs) once per operation, so reopen does not reuse in-memory state. The driver locates the ordinary Git executable separately and uses it only as an independent reader and writer. This standalone `PATH` check is not a clean-machine test.

## Run the macOS package check

The opt-in build produces `WIDE Git2 Packaging Trial.app`. It embeds `git2` with vendored libgit2. It does not include `gix` or `grit-lib`. The ordinary build does not enable this dependency. The package runs two native Tauri startup phases. The first creates a disposable sample and saves an edited heading and a moved chapter. The second opens the saved commit in a fresh process. It checks both chapter files and the outline against the commit, and checks that the parent commit still contains the original project. It does not open the project workspace or use a picker. It does not decide how to maintain the staging index.

Build from the repository root on macOS. Use the [project toolchain](../../CONTRIBUTING.md#toolchain) and a macOS C build toolchain. The build toolchain is needed only on the build machine.

```sh
pnpm exec tauri build --debug --ci --bundles app \
  --config src-tauri/tauri.project-save-trial.conf.json \
  --config src-tauri/tauri.git2-package-trial.conf.json -- --locked
sh tooling/git-backend-trial/verify_package.sh \
  'src-tauri/target/debug/bundle/macos/WIDE Git2 Packaging Trial.app'
```

The [shell driver](../../tooling/git-backend-trial/verify_package.sh) launches the executable inside the `.app` twice. Each launch uses an empty directory for `PATH`. The driver verifies both success messages and removes its temporary sample when it exits. For a clean-machine check, copy only the `.app` and `verify_package.sh` to a machine or VM that matches the bundle's architecture and has no Git or developer tools installed. In Terminal, run `sh verify_package.sh '/path/to/WIDE Git2 Packaging Trial.app'`. No Cargo, Node.js, Python, or Git is needed there. This is a local debug bundle, not a signed and notarized distribution test.

On the Apple silicon test host, both launches passed with an empty `PATH` and with a macOS test sandbox that denied execution of `git` and `grit` by name. As a control, the same sandbox denied an explicit `/usr/bin/git --version` that worked outside the sandbox. The bundle did not link a shared libgit2. This verifies the tested native save and reopen path on that host. It does not verify a clean installation, the minimum Rust compiler, or other platforms.

## Run the Windows ARM64 check

Use a Windows ARM64 VM that has WebView2 but no Git or build tools. Keep the build on a separate machine. The [GitHub Actions workflow](../../.github/workflows/git2_windows_package_trial.yml) builds the debug executable with its frontend embedded on a Windows ARM64 runner. It uploads the executable and a PowerShell verifier as `git2-package-trial-windows-arm64`. This checks a portable executable, not an installer or code signing.

This workflow does not run on push. Once it is on the repository's default branch, start it manually from GitHub Actions. Download the artifact and copy `writers-ide.exe` and `verify_package.ps1` to the VM. Run the verifier in PowerShell with the path to the copied executable:

```powershell
.\verify_package.ps1 -Binary .\writers-ide.exe
```

The verifier checks that the executable is ARM64. It starts it twice, each time with an empty directory on `PATH`. It requires a success message and a zero exit code from each process. It removes the temporary project afterward. The verifier uses only Windows PowerShell and the runtime required by the executable. Like the macOS package probe, it checks native startup save and reopen. It does not open the workspace or exercise the picker, recovery, catalog, or editing handoff.

The verifier passed on the GitHub runner and in an interactive PowerShell window on a separate Windows 11 ARM64 VM. Git was absent from the VM's `PATH` and the standard installation directories. Running over SSH on that VM produced both storage success messages, but neither process exited on its own. The verifier treats that as a failure. Use an interactive PowerShell window for the runtime check. The cause of the SSH shutdown timeout is not established.
