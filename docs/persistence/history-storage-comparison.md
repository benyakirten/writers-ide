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
node --test prototypes/save-reopen/history-storage/*.test.mjs
```

The harness generates its inputs in memory and does not write a project to disk. At five checkpoints, it measures the bytes in an uncompressed UTF-8 JSON snapshot. It also reopens both representations and verifies that every point matches the input. This covers authored content, item IDs, order, links, parent points and the active point.

The final timing table reports the median of five samples after a warm-up. The order alternates between the two representations.

- **Prepare** builds the representation, serializes it and makes the UTF-8 byte buffer. This is CPU work that a synchronous capture could put on the UI thread. It is measured in Node, not in the editor.
- **Reopen** converts bytes to text, parses and checks the complete snapshot, and retrieves the active point. Both representations read all retained history in this trial.
- **Switch** alternates between the active and older alternate points in the already parsed history. It averages 2,000 lookups per sample. The full snapshot returns an existing item list. The per-item snapshot reconstructs that list from references without decoding the chapter again.

## What the result supports

Sharing unchanged item versions reduced the serialized history from about 47.65 MiB to 1.38 MiB for this workload. It also reduced preparation and reopen time. Switching took more time to resolve the list of references, but both switch measurements were below a microsecond in this test. This does not predict branch-switch latency in the app. See the [validation record](change-log.md) for the local timings.

This is one uncompressed workload. It does not measure physical disk usage, SQLite transactions, compression, transfer to the native process, peak memory or editor rendering. Both encoders rebuild their output for each save. Editing many versions of one very large chapter could still dominate storage even with per-item snapshots. The result supports testing an incremental store next: write new item versions as a unit with the history update, and reopen one point without loading all chapters or all branches. That would test the costs omitted here before choosing whether to investigate change replay.
