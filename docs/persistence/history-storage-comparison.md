# History storage comparison

This experiment asks how much repeated data a branching Undo tree stores. It compares two representations of the same generated manuscript. It does not select a project or history format.

## What the experiment compares

- **Full project snapshots.** Each Undo point stores its full ordered item list, including every chapter, note and outline record. The point also stores its identity and parent. This is the same approach as the [small project-session fixture](project-session-design.md#durable-undo-experiment), not that fixture's wire format.
- **Per-item snapshots.** The file stores each immutable item version once. Each Undo point stores its identity, parent and a complete ordered list of references to those versions. Editing a chapter or moving it creates a new version of that item. Other items keep their versions. Reopening a point follows its references directly. It does not replay a list of edits.

Both representations start from the same immutable project states. The per-item encoder identifies repeated versions by JavaScript object identity during preparation. It assigns local numbers for references in the output. It does not hash content, find matching bytes in independently created versions, or reuse an index from a previous save. A chapter move still stores a new full version of the moved item, even if only its parent and position change. Each Undo point still stores a whole item list in both representations. These choices isolate the effect of sharing unchanged items. They do not imply that real project metadata and text should be stored together.

## Workload and measurements

The [generator](../../prototypes/save-reopen/history-storage/workload.mjs) creates three books, 72 chapters and two shared notes. Its generated chapters have headings, formatting and manual page breaks. The history starts with six edits before a fork. Three paths continue from that fork. They include small chapter edits, note edits and chapter moves. The final path is active, and an earlier path is the alternate used for switching. The sample has 61 Undo points including the root.

Run the [comparison](../../prototypes/save-reopen/history-storage/run.mjs) with a [supported Node.js version](../../CONTRIBUTING.md#toolchain) from the repository root:

```sh
node prototypes/save-reopen/history-storage/run.mjs
node --test prototypes/save-reopen/history-storage/representations.test.mjs prototypes/save-reopen/history-storage/workload.test.mjs
```

The harness generates its inputs in memory and does not write a project to disk. At five checkpoints, it measures the bytes in an uncompressed UTF-8 JSON snapshot. It also reopens both representations and verifies that every point matches the input. This covers authored content, item IDs, order, links, parent points and the active point.

The final timing table reports the median of five samples after a warm-up. The order alternates between the two representations.

- **Prepare** builds the representation, serializes it and makes the UTF-8 byte buffer. This is CPU work that a synchronous capture could put on the UI thread. It is measured in Node, not in the editor.
- **Reopen** converts bytes to text, parses and checks the complete snapshot, and retrieves the active point. Both representations read all retained history in this trial.
- **Switch** alternates between the active and older alternate points in the already parsed history. It averages 2,000 lookups per sample. The full snapshot returns an existing item list. The per-item snapshot reconstructs that list from references without decoding the chapter again.

## What the result supports

Sharing unchanged item versions reduced the serialized history from about 47.65 MiB to 1.38 MiB for this workload. It also reduced preparation and reopen time. Switching took more time to resolve the list of references, but both switch measurements were below a microsecond in this test. This does not predict branch-switch latency in the app. See the [validation record](change-log.md) for the local timings.

This is one uncompressed workload. It does not measure physical disk usage, SQLite transactions, compression, transfer to the native process, peak memory or editor rendering. Both encoders rebuild their output for each save. Editing many versions of one very large chapter could still dominate storage even with per-item snapshots. The [SQLite selective-reopen trial](#sqlite-selective-reopen) tests loading one version without parsing all history. The [incremental SQLite save trial](#incremental-sqlite-save) tests committing one new chapter version with its history update. The [grouped trial](#grouped-save-and-undo) tests a text edit, note edit and chapter move as one action.

## SQLite selective reopen

This separate trial answers whether an older chapter can stay out of a fresh reader's memory until requested. It uses the same generated manuscript and per-item version idea as the JSON comparison. It does not change the desktop fixture.

The [SQLite store](../../prototypes/save-reopen/history-storage/selective-store.mjs) seeds a temporary database in one transaction and closes its writer. Each history point maps item IDs to stored metadata and body versions. The two references are independent. One table holds version metadata, such as the item's title, parent and references. A separate table holds chapter and note bodies. Keeping bodies separate lets readers load the outline without reading authored content. A chapter request uses both the point ID and the item ID. SQLite looks up one version by indexed keys and returns that body. If the body is missing, the request fails instead of returning the current chapter.

The [runner](../../prototypes/save-reopen/history-storage/run-selective.mjs) starts five independent reader processes. Each reader opens the active catalog, fetches one active chapter, opens the alternate catalog, then fetches the older version of the same chapter. The reader receives the database path and selected IDs. It does not generate the manuscript or inherit the writer's in-memory history. The runner checks both catalogs and both chapter bodies against the original generated data. It also checks that each catalog step returns zero body bytes and each chapter request returns one body. An SQLite authorizer, which controls what a SQL statement can access, denies body-table reads during catalog queries. The tests verify that access rule and the indexed lookup. They also show that a missing note or invalid body on another branch does not prevent reading the selected chapter.

Run this trial from the repository root with Node.js 26. This experiment uses its built-in SQLite module and authorizer:

```sh
node prototypes/save-reopen/history-storage/run-selective.mjs
node --test prototypes/save-reopen/history-storage/*.test.mjs
```

In the [local run](change-log.md), the older version returned 11,389 bytes on demand from a database with 134 chapter and note bodies. Those are bytes returned to Node, not physical disk reads. The timing includes the SQLite query and body decoding. It excludes process launch, editor rendering and the native bridge. The operating system cache was not cleared. This establishes that the old chapter was not loaded into the reader by startup and that the exact old version can be fetched independently. It does not establish cold-disk latency, memory use at manuscript scale, or the cost of retaining more history. The selective-read runner does not modify the seeded database. A separate runner below tests appending to the same schema.

## Incremental SQLite save

The [incremental runner](../../prototypes/save-reopen/history-storage/run-incremental.mjs) asks whether saving one chapter edit can avoid writing other chapter bodies or older history. It seeds the same 61-point manuscript. The harness represents editing by adding a paragraph to an authored chapter. When Save is requested, it serializes just that chapter and sends an immutable request to a separate writer process. The request names the expected saved point, the new point and the chapter to replace.

The [writer](../../prototypes/save-reopen/history-storage/incremental-store.mjs) checks the expected point while it holds a SQLite write transaction. It inserts one body, one item version and one history point. The new point has a complete list of item-version references. Only the selected chapter refers to a new version. The other references point to already stored versions. The writer changes the active-point pointer in the same transaction. It does not rewrite earlier points, item versions or bodies. Keeping the full reference list costs one row per project item on every append. It lets the reader find the exact body without following a chain of changes.

The writer pauses after staging those changes and before commit. The harness adds another paragraph while the writer is paused. A fresh read-only connection still sees the old saved point. Once the writer commits, the new point contains only the captured paragraph. The harness attempts a second save and injects a failure at the same pause. Fresh connections still see the first successful save and can reopen older versions. The focused tests also compare the earlier rows and bodies exactly and verify that retry after rollback succeeds.

Run with Node.js 26 from the repository root:

```sh
node prototypes/save-reopen/history-storage/run-incremental.mjs
node --test prototypes/save-reopen/history-storage/*.test.mjs
```

The runner reports UTF-8 bytes for the new body and affected metadata rows by table. Those are logical write counts, not physical I/O. It reports the main SQLite file size separately, after each transaction closes. File growth reflects SQLite's use of pages and includes its indexes. The report does not measure bytes written to the rollback journal, the page cache or the storage device. See the [validation record](change-log.md) for the local run.

This single-chapter baseline copies the selected chapter's metadata as well as writing its new body. The grouped trial below reuses metadata for text-only changes. Neither trial measures recovery after process interruption or power loss.

## Matched Git and SQLite branching Undo

The [native comparison](../../src-tauri/src/local_project/manuscript_benchmark/comparison.rs) uses the same generated data and restore requests for embedded Git and SQLite. Each temporary store starts with 64 chapters and 60 earlier revisions. B and C each change two different chapter bodies from A. The benchmark returns to B and saves, reopens at B, then revisits C, A, and B. Undo from B fetches two changed bodies. Switching B → C fetches four. Reopen reads the catalog and eight chapter bodies. Neither path scans the full history.

Git keeps loose compressed objects and uses separate refs to retain both branches. SQLite stores uncompressed chapter JSON. Its history points have a complete list of references to body versions, as in the [incremental SQLite trial](#incremental-sqlite-save). SQLite uses a write-ahead log with `synchronous=FULL`. Git uses the library's default settings. The comparison does not equalize or verify crash or power-loss durability.

The table shows median native times in milliseconds from ten release trials per store on an Apple M2 Max, macOS 27.0.1, with 64 GiB RAM. No WebView runs in this measurement. The caches are warm. Reopen includes closing the old connection or repository handle and opening a new one.

| Action             | Git (ms) | SQLite (ms) |
| ------------------ | -------: | ----------: |
| Write and retain B |    2.372 |       0.215 |
| Undo B → A         |    0.098 |       0.017 |
| Mark B saved       |    0.420 |       0.039 |
| Close and reopen B |    0.646 |       2.868 |
| Switch B → C       |    0.286 |       0.029 |

After the seed, keeping 60 earlier edits and the two forks added about **159 kB with Git** and **1,634 kB with SQLite**. Total store sizes were about 186 kB and 2,511 kB. These numbers sum file lengths, not allocated disk blocks. The SQLite measurement follows a write-ahead log checkpoint. The generated chapters repeat the same passage, so Git's compression advantage here is not a prediction for real manuscripts or a comparison with compressed SQLite bodies or packed Git history.

SQLite was faster on the measured writes and switches, and Git was faster to close and reopen. Neither result selects a production history engine. The [packaged run](../browser-performance/context.md#compare-git-and-sqlite-for-multi-chapter-undo) measured the same workload with the original paginator. The native differences did not produce a clear difference in Undo or branch-switch time through the editor.

To reproduce the native results, use the repository toolchain and run from the project root on macOS. This command needs the benchmark bundle configuration but does not create a window:

```sh
TAURI_CONFIG="$(cat src-tauri/tauri.manuscript-benchmark.conf.json)" \
  cargo test --locked --release --manifest-path src-tauri/Cargo.toml \
  --features manuscript-window-benchmark --lib benchmark_matched_history_storage \
  -- --ignored --nocapture --test-threads=1
```

## Grouped save and Undo

The [grouped runner](../../prototypes/save-reopen/history-storage/run-grouped.mjs) edits Chapter Five and a note it already references. It also moves Chapter Six to the end of a different book. The harness captures those changes in one request to a separate writer process. It does not send Chapter Six's body. The [grouped writer](../../prototypes/save-reopen/history-storage/grouped-store.mjs) checks that the active point matches the captured starting point and that the requested note link and move are valid.

One transaction adds two body versions and one placement version. The text edits keep their existing metadata versions. The move changes the parent and sibling position but keeps the same body version. The writer creates one Undo point and copies the complete item reference list from its parent. It replaces just the three changed references and then updates the active point. No older point or body is rewritten. Keeping a complete list means a reader can still request a chapter by point and item ID, without replaying edits or loading other bodies.

The runner pauses after staging the transaction. Fresh readers see none of the three changes. The first attempt rolls back, and the same request can be retried. After commit, a fresh open sees all three changes. One Undo then restores the original chapter, note and placement. The committed point and an older alternate remain readable. In this runner, Undo changes the saved active pointer to its parent in a separate transaction. That tests a durable return to the exact old state. It does not set the editor's Undo or autosave policy.

Run with Node.js 26 from the repository root:

```sh
node prototypes/save-reopen/history-storage/run-grouped.mjs
node --test prototypes/save-reopen/history-storage/*.test.mjs
```

The [tests](../../prototypes/save-reopen/history-storage/grouped-store.test.mjs) compare the earlier database rows exactly. The [validation record](change-log.md) reports the new body bytes and metadata rows. The run tests one group of two text changes and a move of a different chapter. It does not expose a general multi-item save API or select a project storage format. The [incremental desktop mode](project-session-design.md#incremental-desktop-mode) tests the same approach in Rust with a smaller interactive project. It does not use this Node store. The [manuscript-scale desktop benchmark](project-session-design.md#manuscript-scale-desktop-benchmark) follows this workload's structure to test selective opening and incremental saving in the WebView. The [load-phase benchmark](project-session-design.md#desktop-load-phase-benchmark) separates the costs of a larger chapter and a larger catalog.
