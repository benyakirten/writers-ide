# Revision metadata and separate Undo actions

**Approved direction, not implemented.** WIDE currently uses [Git revisions for desktop Undo](context.md#git-undo-in-the-desktop-workspace). The planned metadata service adds a separate history for information about those revisions. It does not replace project history.

## What belongs where

- **Project content:** Git owns revision identity, ancestry and authored changes. A character biography written in a plugin is project content. Editing it belongs in project history. Keep immutable facts about an edit, such as the [before and after caret positions](../../src-tauri/src/local_project/storage/history_caret.rs), with the edit.
- **Mutable revision metadata:** Store project-owned information such as names, tags, importance and annotations in SQLite alongside the project. Associate it with the Git commit ID. Editing a label must not rewrite that commit or create a manuscript revision. Keep versions of most project metadata, not just the latest values. SQLite owns this version history independently of Git.
- **Plugin metadata:** Give plugins their own namespaces through [host services](../plugins/native-services-plan.md#file-and-history-boundaries). The host determines ownership. Disabling a plugin must not discard its data. Version user-authored annotations. Treat recalculable results such as word counts as caches.
- **Local state:** Keep machine-specific settings such as expanded panels separate from portable project data. Do not assume every preference or cache needs version history.

A revision can exist without annotations. Git remains authoritative for whether it exists. Treat missing optional metadata differently from a failed database read. Include metadata history explicitly in project copies, backups, exports and exchange. A Git clone alone does not carry it.

## Recording and recovery

WIDE automatically records ordinary authorized project edits. A plugin does not need a second permission to record its accepted edit. Require separate authorization for explicit checkpoints, restoration and changes to shared metadata. The [approved metadata rules](../plugins/native-permission-review.md#approved-decisions-ad) separate read and write permissions for `own` and `shared` records. Writing does not grant general read access. Neither resource grants access to another plugin's private namespace. Reserve project-wide Metadata Undo and Redo for the writer.

Git and SQLite do not share a transaction. If WIDE creates a revision but cannot save its label, keep the revision. Tell the writer what succeeded and offer to retry only the metadata change. A retry must not duplicate the revision, label or Undo step.

## Undo and shortcuts

Project Undo and Metadata Undo are distinct actions with independent stacks. `Cmd/Ctrl+Z` invokes Project Undo, even in the history view. It must never fall through to Metadata Undo when project history is empty. Metadata Undo must not move the active Git revision.

Use one Metadata Undo stack for the whole project. A revision can belong to several branches. Switching branches or selecting a revision must not change which metadata action is next. Include built-in labels and user-authored plugin annotations. Group each deliberate action into one step, even when it tags 50 revisions. Regenerated analysis and local view changes never add steps.

For example, a writer edits Chapter 2 and then names an earlier revision “First draft.” Project Undo reverses the chapter edit and leaves the name intact. Metadata Undo reverses the rename without changing the chapter. Test both orders.

Define actions independently of their keyboard bindings. Menus, toolbars and keyboard shortcuts can invoke the same action. Build on the [shortcut service](../../src/lib/services/shortcuts.svelte.ts), which already maps command names to shortcuts.

| Action            | Planned default    |
| ----------------- | ------------------ |
| Project Undo      | `Cmd/Ctrl+Z`       |
| Project Redo      | `Cmd/Ctrl+Shift+Z` |
| Metadata Undo     | Unassigned         |
| Metadata Redo     | Unassigned         |
| Create checkpoint | Unassigned         |

These are planned defaults. The [current shortcut map](../../src/routes/shortcuts.ts) uses `meta-y` for Redo. An unassigned action remains available without a key binding.

## Details for implementation review

- Decide where Metadata Undo and Redo resume after reopening. Preserving versions does not by itself determine the next action.
- Define how a retry detects a metadata write that succeeded before its reply was lost.
- Review the database location, project root checks, backup rules and limits on fields and batches. Exclude the database and its journals from plugin file access.
- A chord is a sequence of key combinations that invokes one action. Decide when to support chords and how to handle conflicting bindings and incomplete sequences.
