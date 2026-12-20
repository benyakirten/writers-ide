# Project storage and history change log

## In progress

### `bh/initial-save-reopen-prototype` — Initial storage and history design review

**In progress / unmerged.** No PR is identified.

- Established the current baseline: sample content, per-editor session undo and redo, and no project content persistence. Identified automatic pagination as a risk for storage and history because it changes the live document without creating an undo entry.
- Recorded flexible project levels, items with their own text and editable children, and shared material whose updates affect all current references. Passages between scenes are separate editable items. Documents live inside the project before standalone editing. Official editors use ProseMirror. Saving must preserve unfamiliar content without promising universal compatibility.
- Recorded a working project folder with one local writer and later compressed copies. Manual Save and default-on autosave share the same operation. A save captures one project revision while the UI stays usable and edits continue. If saving on close fails, the project stays open with pending edits. The store, snapshot representation and background execution mechanism are open.
- Recorded active-branch undo, durable alternate paths, project-wide undo items, and default retention unless explicitly removed. Importance does not control retention. Plugin removal authority and exact focus and redo behavior remain open. Comparing or applying versions must not erase unselected alternatives.
- Recorded offline exchange as a path toward a shared model with live collaboration. Explained how a hosted session can allow multiple editors without allowing concurrent writes to the same project folder. A hosted session and a CRDT are candidates, not chosen designs. Updated the private save/reopen prototype proposal to cover edits during a delayed save, shared material and nested editable items. No storage engine or API is approved by this entry. No application behavior changed.
- Specified the proposed isolated prototype boundary and a SQLite baseline using the pinned dependency. Defined revision capture, one active save and a bounded pending intent, writer refusal and native versus desktop acceptance evidence. The prototype scope is ready for review; it is not implemented.
- Checked formatting, whitespace and the guides' local link targets. No application tests were run for this documentation-only review.

## Merged PRs

None recorded.
