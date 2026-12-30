# Autosave and recovery trial

**Implemented in the standalone fixture.** The [autosave mode](../../prototypes/save-reopen/README.md#try-autosave-in-the-project-session) uses generated projects. The ordinary fixture mode still uses manual Save. This trial does not set the app's autosave interval, recovery policy, or plugin API.

## What we already know

[Manual Save](project-session-design.md#save-and-reopen-rules) captures one accepted project revision. Rust writes the captured chapter data and history in one SQLite transaction. Editing can continue while that revision is written. The fixture keeps one pending save request instead of a queue of snapshots. It captures new data when the writer is ready. A failed or uncertain write stops the queue. An explicit retry first checks which snapshot actually reached disk.

The [native exit test](project-session-design.md#reopen-the-paste-after-a-native-writer-exits) reopens the old revision after exit before commit and the new revision after exit just after commit. It did not recover changes that were never submitted. It also did not test power loss. These are separate questions from when to request a save.

The [approved product direction](context.md#accepted-product-direction) calls for autosave by default and the same save operation for manual and automatic requests. Autosave does not replace Undo. A save records the current project and its history; it does not create a new Undo point.

## When the fixture requests Save

The fixture requests Save after one second without an accepted project change, or after five seconds from the first accepted change not yet covered by a save request, whichever comes first. These are fixed test values. They do not promise that work will be on disk within five seconds. A busy writer or a delayed timer can make the actual commit later.

| Policy                                   | Benefit                                                       | Cost                                                                      |
| ---------------------------------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------- |
| After a pause only                       | Avoids most writes while typing.                              | A writer who never pauses can go indefinitely without a save request.     |
| Fixed interval while changes are pending | Requests a save even during continuous editing.               | It can write during short bursts that would be cheaper to save together.  |
| After a pause, with a maximum wait       | Groups short bursts without waiting indefinitely for a pause. | Needs to distinguish edits already covered by a request from later edits. |

The trigger counts accepted project changes, such as a chapter or note edit. Undo, Redo, and a move to another history point also count because the fixture saves the working point. Ignore caret movement, view changes, automatic reflow, and edits that remain in a control's unsubmitted draft. Those don't change the accepted project revision. No save request changes the history point or focus by itself.

Manual Save requests a save now. It uses the same lane and covers only the revision actually captured. When later edits arrive during a write, they still need a save request. If an automatic request becomes due while the writer is busy, record one pending intent. Do not copy another snapshot at that point. If the write succeeds, the lane captures the latest accepted state for the pending intent. A receipt for an older revision must not mark later edits as saved or restart their maximum wait. If the save fails or its result is uncertain, suspend the automatic trigger. Keep editing available and show that a retry is required. Resume after the explicit retry resolves the disk state and succeeds. Do not retry automatically in a loop.

## What recovery means in this experiment

Reopen the last committed project revision. If SQLite committed a save before the process exited, the new revision can be present even though the editor never got the receipt. Edits that existed only in memory are not recoverable by this experiment. Keep `Saving` distinct from `Saved` and keep pending edits visible when a prior revision commits.

An additional recovery log could protect some work between commits. It would need its own rules for what is recorded, how a recovered draft is presented, and when a record can be removed. The fixture does not write a separate recovery log. Normal close still has the approved requirement to save pending edits and stay open on failure. It is not part of this trial. The default manual-save mode has a separate [Save and close trial](project-session-design.md#save-and-close). It reloads the fixture after confirming the requested accepted revision. Settling pending browser input and closing a native window still need separate tests.

## What the tests cover

The [project-session tests](../../src/lib/testing/persistence/save-reopen-project-session.test.ts) advance a fake clock for the two deadlines. They check that repeated notifications at the same revision do not postpone the idle deadline. They verify that a manual capture covers its revision, later edits still get an automatic request, and a receipt for earlier work leaves their deadline intact. They also distinguish the captured and queued snapshots and check the disk read before retry after a lost receipt.

The browser test checks that a Chapter Six draft does not request a save until the project accepts it. The macOS smoke pauses the first automatic write, edits the chapter and note, and queues a follow-up. A fresh read during the pause still sees the original project. After release, SQLite reopens the latest accepted state and the receipt leaves the live view and focus alone. The smoke also forces a rollback and verifies that a later edit remains pending until manual retry. The [changelog](change-log.md) records the validation results.
