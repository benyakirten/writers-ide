# Project storage and history change log

## In progress

### `bh/initial-save-reopen-prototype` — Initial design and standalone save/reopen fixture

**In progress / unmerged.** No PR is identified.

- Established the current baseline: sample content, per-editor session undo and redo, and no project content persistence. Identified automatic pagination as a risk for storage and history because it changes the live document without creating an undo entry.
- Recorded flexible project levels, items with their own text and editable children, and shared material whose updates affect all current references. Passages between scenes are separate editable items. Documents live inside the project before standalone editing. Official editors use ProseMirror. Saving must preserve unfamiliar content without promising universal compatibility.
- Recorded a working project folder with one local writer and later compressed copies. Manual Save and default-on autosave share the same operation. A save captures one project revision while the UI stays usable and edits continue. If saving on close fails, the project stays open with pending edits. The store, snapshot representation and background execution mechanism are open.
- Recorded active-branch undo, durable alternate paths, project-wide undo items, and default retention unless explicitly removed. Importance does not control retention. Plugin removal authority and exact focus and redo behavior remain open. Comparing or applying versions must not erase unselected alternatives.
- Recorded offline exchange as a path toward a shared model with live collaboration. Explained how a hosted session can allow multiple editors without allowing concurrent writes to the same project folder. A hosted session and a CRDT are candidates, not chosen designs. Updated the private save/reopen prototype proposal to cover edits during a delayed save, shared material and nested editable items. No storage engine or API is approved by this entry. No application behavior changed.
- Implemented the approved standalone SQLite fixture with the pinned dependency and generated sample data. One Rust worker commits snapshots in transactions and refuses stale revisions. A fixed operating system lock excludes a second cooperating writer. Fresh readers reopen the catalog separately from payloads. The editor coalesces pending save requests and checks disk before retrying a save whose outcome is uncertain.
- Added a ProseMirror and Tauri test window with a deliberate pre-commit pause, rollback injection and fresh disk reads. It preserves unfamiliar bytes and authored formatting and breaks in its narrow test schema. It does not exercise automatic pagination, autosave policy, real manuscripts or the production close flow.
- Local macOS validation passed eight native checks, including subprocess interruption and writer ownership. The ignored subprocess entry is a helper exercised by the parent test. The desktop build and real WKWebView smoke passed on macOS 27.0.1: fresh reads observed revision 2 without the later edit or move, then revision 4 with both. Native formatting and Clippy passed. Strict frontend typechecking, lint and formatting passed. All eight Chromium and WebKit browser cases passed with a mocked bridge. The browser tests check UI behavior, not the desktop transport. No power-loss qualification or other desktop platform coverage is established.

## Merged PRs

None recorded.
