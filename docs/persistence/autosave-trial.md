# Autosave and recovery trial proposal

**Decision pending.** This proposal is for the generated [save/reopen fixture](../../prototypes/save-reopen/README.md), not the normal editor. Approval would cover a private experiment. It would not set the app's autosave interval, recovery policy, or plugin API.

## What we already know

[Manual Save](project-session-design.md#save-and-reopen-rules) captures one accepted project revision. Rust writes the captured chapter data and history in one SQLite transaction. Editing can continue while that revision is written. The fixture keeps one pending save request instead of a queue of snapshots. It captures new data when the writer is ready. A failed or uncertain write stops the queue. An explicit retry first checks which snapshot actually reached disk.

The [native exit test](project-session-design.md#reopen-the-paste-after-a-native-writer-exits) reopens the old revision after exit before commit and the new revision after exit just after commit. It did not recover changes that were never submitted. It also did not test power loss. These are separate questions from when to request a save.

The [approved product direction](context.md#accepted-product-direction) calls for autosave by default and the same save operation for manual and automatic requests. Autosave does not replace Undo. A save records the current project and its history; it does not create a new Undo point.

## Recommended first experiment

Add a private automatic trigger to the standalone project-session fixture. Request Save after one second without an accepted project change, or after five seconds from the first accepted change not yet covered by a save request, whichever comes first. Use these numbers to make the experiment concrete. Do not expose them as settings or promise that work will be on disk within five seconds. A busy writer or a delayed timer can make the actual commit later.

| Policy                                   | Benefit                                                       | Cost                                                                      |
| ---------------------------------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------- |
| After a pause only                       | Avoids most writes while typing.                              | A writer who never pauses can go indefinitely without a save request.     |
| Fixed interval while changes are pending | Requests a save even during continuous editing.               | It can write during short bursts that would be cheaper to save together.  |
| After a pause, with a maximum wait       | Groups short bursts without waiting indefinitely for a pause. | Needs to distinguish edits already covered by a request from later edits. |

For this trial, count accepted project changes, such as a chapter or note edit. Undo, Redo, and a move to another history point also count because the fixture saves the working point. Ignore caret movement, view changes, automatic reflow, and edits that remain in a control's unsubmitted draft. Those don't change the accepted project revision. No save request changes the history point or focus by itself.

Manual Save requests a save now. It uses the same lane and covers only the revision actually captured. When later edits arrive during a write, they still need a save request. If an automatic request becomes due while the writer is busy, record one pending intent. Do not copy another snapshot at that point. If the write succeeds, the lane captures the latest accepted state for the pending intent. A receipt for an older revision must not mark later edits as saved or restart their maximum wait. If the save fails or its result is uncertain, suspend the automatic trigger. Keep editing available and show that a retry is required. Resume after the explicit retry resolves the disk state and succeeds. Do not retry automatically in a loop.

## What recovery means in this experiment

Reopen the last committed project revision. If SQLite committed a save before the process exited, the new revision can be present even though the editor never got the receipt. Edits that existed only in memory are not recoverable by this experiment. Keep `Saving` distinct from `Saved` and keep pending edits visible when a prior revision commits.

An additional recovery log could protect some work between commits. It would need its own rules for what is recorded, how a recovered draft is presented, and when a record can be removed. Do not add one in this trial. Normal close still has the approved requirement to save pending edits and stay open on failure. It needs separate tests for settling pending browser input and closing, and is not part of this trial.

## Evidence to collect

- Use a controllable clock for the idle and maximum waits. Verify no request for a clean project or for selection and layout changes. Verify one request after a short edit burst and a request during continuous editing.
- Click manual Save before the timer is due. Verify there is no redundant write for the same revision and that an edit made after capture still gets an automatic request.
- Pause the native writer, make later chapter and note edits, and let an automatic request become due. Check that there is only one pending intent. On release, verify that the first commit contains the earlier capture and the follow-up contains the latest accepted state. Confirm that save completion leaves the live content and focus alone.
- Inject a failure or lose a receipt. Verify that advancing time does not start another write. Check that the explicit retry reads disk before deciding what to capture. Reopen from SQLite and compare both the committed project and its history point.

**Approval requested:** Add this bounded autosave trigger to the standalone fixture with test-only one-second and five-second thresholds. Leave a recovery log, normal close, and a public plugin contract for separate decisions.
