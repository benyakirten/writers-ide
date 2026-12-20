# Project storage and history

This guide explains what Writer's IDE needs to save, what already works, and what needs a decision before implementation. The proposals below do not define a file format or an API.

## Accepted product direction

- **Projects own their writing material.** Documents used by a project belong inside it. The project also holds its supporting material. Editing standalone files, including other formats, is a later goal. The design does not yet specify where project-like metadata would go for standalone files.
- **Authors organize projects at their own levels.** A series might contain books, sections and chapters, but authors can skip levels or invent new ones. A chapter can contain its own introduction and three separately editable scenes. **Work** is a provisional label for a major writing deliverable. It need not mean a book.
- **Supporting material can serve several items.** A note or photo can belong to one chapter, several chapters, a book or any other level. Replacing a shared map updates all references in the current draft. Removing a reference from one chapter does not delete the map from another. Authors can make an independent copy when needed.
- **Start with a project folder.** A compressed copy can serve for sending or archiving later. One app instance writes to a given local project folder initially. This limits disk access, not who can edit in a future shared session. The layout and live store inside the folder are not selected.
- **Support manual Save and autosave through the same save operation.** Autosave is on by default. An official plugin can decide when to request an automatic save. The project save operation owns what commits and reports the outcome. Saving must leave the UI responsive and the live document mutable. On normal close, save pending edits. If the write fails, keep the project open with its pending edits and offer a retry or a recovery copy if possible.
- **Preserve undo across closing and reopening.** Keep alternate paths and include project actions such as moving and deleting chapters. Cmd/Ctrl+Z undoes the last item on the active branch. Focus follows the result of the undo. Distinguish major and minor points, and retain both unless explicitly removed.
- **Compare and selectively apply alternate versions.** Authors can review alternatives without changing either and choose what to bring into the draft. If an author has two versions of Chapter 5, both could become separate chapters, or the author could choose just one. Leaving the other out of the current draft is different from erasing it from history. Two authors could also contribute changes to different chapters without replacing the rest of the manuscript. These examples do not require live co-editing.
- **Use ProseMirror for official editing features.** Leave room for plugins that use other editors. If an editor is unavailable, opening and saving the project must preserve its unfamiliar content. Do not require a general editing or merge contract for every format before building project storage.
- **Design offline exchange as a path to live collaboration.** Offline and online workflows should share the same underlying model for project items and changes. They need not deliver changes at the same speed or granularity. No protocol or merge engine is selected.

These requirements build on the [project model](../project-context.md#project-and-content-model) and [history direction](../project-context.md#history-and-collaboration). They do not select a file format, history engine or plugin API.

## What works today

- [`ProseMirrorView.svelte`](../../src/lib/editor/prosemirror/view/ProseMirrorView.svelte) opens sample content. [`editor.ts`](../../src/lib/editor/prosemirror/view/editor.ts) installs ProseMirror's session undo and redo in each editor state. There is no durable branching undo. Views do not share a synchronized document state.
- [Pagination](../pagination/context.md#paragraph-continuity-history-and-indexes) changes the live document tree. It adds page wrappers, splits paragraphs into continuation fragments and normalizes page indexes. Automatic reflow does not create user undo entries. An explicit page break is authored content and must not be confused with automatic reflow.
- The normal app has no project content store, project save/load path, durable project history or collaboration implementation. The existing plugin registry stores host-management data, not manuscripts. The [approved file metadata index](../plugins/file-index-plan.md#approved-responsibilities) is a separate, rebuildable directory index. It is not the catalog of authored project items.
- The [missing-plugin policy](../project-context.md#missing-plugins-and-data-preservation) requires preserving saved data when the plugin is absent. Opening a project must not install or execute code or grant permissions because the project requests it. Runtime support for arbitrary new editor/content types and their storage is not implemented.

**Current prototype:** The [standalone SQLite fixture](../../prototypes/save-reopen/README.md) saves and reopens generated projects. It demonstrates that an earlier captured revision can commit while the editor continues to change. The project-session mode also saves and restores a small [Undo tree](project-session-design.md#durable-undo-experiment). This does not choose a permanent format, history engine or plugin storage API.

## Proposed model for review

### Organization and identity

Test an ordered tree with familiar labels in templates. An **editable scene** is a separately openable piece of writing within a chapter, not just a heading or separator in the chapter text. A chapter may have text of its own, editable children, or both. A passage that belongs between two scenes is a separate editable item in that order. There is no need to split the chapter's own text around its children. Editing a group and its descendants in one continuous view is a separate feature.

Give each item a stable identity independent of its title, path and editor tab. This lets a revision still refer to a chapter after an author renames or moves it. Keep the hierarchy separate from reference links. For example, an image may have one place in the tree and be referenced by several chapters. Independent copies and shared references have different editing and deletion behavior. Copying an item to a different project and importing a collaborator's changes to the same item also have different identity requirements. These are open policies, not schema decisions.

### Content and editors

Test versioned ProseMirror-compatible JSON for the built-in rich-text editor. It is close to the live document model and does not require importing HTML or DOCX for each open. A document's JSON is not the editor session: it does not by itself restore selection, undo or arbitrary plugin state.

The [authored-content investigation](authored-content.md) compared raw and normalized JSON with the current editor schema. It recovered formatted paragraphs and explicit breaks across two real layouts and reopened them for pagination. It also showed that the model cannot always distinguish an automatic filler from an authored blank, or a split heading from separate authored headings. Do not use the test codec in the app. A layout-independent save needs additional information or a separate authored document model. The [isolated layout marker experiment](pagination-provenance-design.md) distinguishes filler and joins verified paragraph and heading fragments. The fixture repairs a verified chain when Undo removes a split paragraph's entire authored contents and restores the filler. Redo survived an intervening width change in the browser. An ordinary replacement across a page boundary still leaves a stale token, including on Redo. The reader refuses those snapshots. Production save integration needs broader evidence; the application is unchanged.

Consider storing a content format and version with each document's saved data. The project can then manage identity, relationships and revisions without assuming all content is ProseMirror JSON. For example, a project might contain a timeline created by a plugin that is missing on another computer. The user should still be able to open and save the project without losing the timeline's saved data. The app could show a placeholder or a saved preview. Editing the timeline would require a compatible editor. This is preservation, not conversion or an extension API. A plugin might later add validation, migration, preview or merge support. Those contracts and permissions need separate approval.

### Live storage and portable copies

DOCX is a useful example of a document made from related parts in a package. A single file for sharing does not have to be the representation the editor writes on every save.

| Option                                                      | Benefit                                                                    | Cost or question                                                                                                                              |
| ----------------------------------------------------------- | -------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| Working directory with a catalog and separate content files | Loads parts independently. Makes assets accessible and is easy to inspect. | Must make related updates recoverable as a unit. External edits and file sync can expose incomplete or mixed states.                          |
| Transactional database, with files where needed             | Groups structured updates in a transaction and supports selective reads.   | If assets live outside the database, transactions do not cover them automatically. Backup and portability must account for all required data. |

Compare separate content files and a transactional store within the project folder. This fits the existing directory-oriented file index without making that index authoritative. The app should be able to open a project summary without loading every book, image or historical revision. Test archive creation separately. A portable copy must reflect a complete revision, not a mixture of files read while the project was being saved. No backend or archive format is selected.

### Save, undo and history

Treat these as distinct actions while defining how they interact:

| Action                      | Question it answers                                                                        |
| --------------------------- | ------------------------------------------------------------------------------------------ |
| Editing undo and redo       | Can I reverse an edit or revisit a different path, including after reopening?              |
| Save and crash recovery     | Which edits are on disk? What can I recover after an interruption?                         |
| Named checkpoint and branch | Which project state do I want to keep, compare or develop as an alternate draft?           |
| Selective apply or restore  | Can I use a particular chapter or set of changes without replacing the rest of this draft? |

A short pause after an edit can avoid saving for every keystroke. A maximum interval can request a save even if the writer never pauses. The automatic trigger requests the same save as the manual action. No timing, configurability or public plugin API is approved. A save does not clear undo or create a named checkpoint by itself.

#### Snapshot and background work

A save needs a **snapshot**: a stable view of one project revision. If a save starts and the writer then moves a chapter or undoes an edit, the running save must not accidentally pick up part of that newer state. It reports the revision it actually committed. Newer changes remain pending unless another save commits them. Completion must not switch the active branch, move focus or overwrite the live editor state.

A logically complete snapshot does not require a full copy in memory. A proposal is to capture immutable references to changed items and the versions of unchanged items they depend on. Assets that can still change need stable versions too. Do the expensive serialization and disk writes away from the UI thread where practical. Time spent preparing or transferring inputs also counts against responsiveness. Compare a Rust background task or worker with any separate-process design once the data flow is clear. A separate process is not a requirement. Define what happens when another save is requested during an in-flight save so an older write cannot replace a newer committed revision.

#### History and close

Writer's IDE owns project history. It may reuse editor machinery, but Cmd/Ctrl+Z uses the active branch's last undo item, not the currently focused document or panel. One project action can include both a text edit and a change to another project item. Restoring plugin-owned project data does not imply reversing external effects, such as messages sent by a plugin. The [authored project history experiment](authored-project-history.md) tests a combined text and note action in memory. It also routes one real cross-page keyboard replacement to authored history. Its full projection remeasures every page. The same fixture now tests [reusing pages after an explicit break](authored-project-history.md#reuse-after-an-explicit-break) at the same width when the later authored content is unchanged. For example, if the writer edits Chapter 2, moves Chapter 3, then returns to Chapter 2, Undo reverses the move if it is the latest undo item on that branch. Switching to a different branch changes which item is next. After undo, restore focus somewhere that fits the result. The exact selection, fallback target and redo rules are open.

Importance is separate from retention. Grouped typing, named checkpoints and structural edits can have different visibility in the history UI without losing points. A numeric importance scale is an option. The default is to keep every undo point, including points on inactive branches. Removal must be explicit. The owner wants a user or an authorized plugin to be able to request removal. That does not grant plugins deletion authority now. Permission, dependency checks and what removal does to branches and shared assets need approval.

Normal close saves pending edits. Returning to an older point is an alternative to throwing away newer writing. If a save fails on close, leave the project open with the work still in memory. Explain the failure and offer a retry. Offer a recovery copy if the app can write one. Do not report an edit as recoverable unless it is known to be on disk. Recovery after a crash or forced exit needs separate rules.

### Offline exchange and live collaboration

Use offline exchange as a first workflow for testing stable item identity, revision ancestry and selective apply. **Revision ancestry** records which earlier version a change was based on. A later live session can deliver smaller changes more often while relying on the same underlying model. Offline success does not prove live merge or synchronization correctness.

A hosted session is one option. Several participants edit through the session, while the host receives their changes and saves the accepted state to its project folder. Guests do not write directly to that same folder. The one-writer rule protects a particular copy on disk. It does not imply one editor per session or rule out participants keeping their own local copies later.

A **conflict-free replicated data type (CRDT)** is one way to merge supported concurrent edits so that copies that receive the same changes converge. A host can relay and persist CRDT changes. Hosting does not by itself require a CRDT, and a CRDT does not define the saved project format. It also does not decide how to handle a host disconnect, report whether a received edit is durable, merge all project actions, or undo one writer's work without undoing another's. These choices remain open.

The [selective apply experiment](project-session-design.md#preview-and-apply-an-alternate-chapter) replaces Chapter Five from another history point without overwriting Chapter Six. It is a local trial, not a transfer across project copies. The [offline share fixture](project-session-design.md#offline-share-copy) then returns an edit from a detached file. The original compares it with a known saved starting point and refuses conflicting changes to Chapter Five. The file includes its linked note, not Chapter Six or project history. An exchange system for real projects still needs rules for deletions, moves, shared assets and plugin data. Neither fixture chooses Git, a synchronization engine or a rich-text merge algorithm.

## Open decisions before implementation

1. **Folder ownership.** Define how an instance acquires and releases the right to write to the folder. Decide whether a second instance opens read-only or refuses to open, and how to detect and report an external change rather than overwriting it. Live collaboration will not depend on multiple apps writing the same folder.
2. **Save timing and crash recovery.** Define what autosave settings to expose, how much work may be lost after a crash, and how committed or recoverable state is detected after reopening. Normal-close failure handling is distinct from forced exit or power loss.
3. **Undo details and explicit removal.** Decide how edits are grouped into undo items, how redo chooses among paths, and what focus to restore when an item no longer exists. Decide whether named checkpoints and structural actions receive different importance. Define who may remove points and how to protect branches, assets and earlier states that other points still reference. Active-branch undo in a single-user session does not yet define multiplayer undo.
4. **Alternates and review.** Can a chapter alternate exist without a named project branch? Recommend starting with comparison, choosing either whole version, or keeping both as separate chapters. Review how to handle references when a version becomes a new chapter. Accepting individual changes within a chapter can follow.
5. **Exchange and privacy.** Recommend separate backups and share copies. A share copy can include selected content, the items it needs, and enough identity and ancestry to return edits to the same items. Decide what information may identify a private revision without including its contents. No automatic export of deleted drafts is assumed.
6. **Other editors.** The format needs to preserve unfamiliar content. The exact payload envelope, any preview rules and any cross-editor integration are open. No cross-editor conversion is assumed.

## Fixture and next decisions

The [prototype design](prototype-plan.md) records the SQLite baseline, revision ordering and local writer lock. The fixture uses two works, a chapter with its own prose and editable scenes, a shared map and an unfamiliar payload. The [run guide](../../prototypes/save-reopen/README.md) explains how to hold a transaction open, edit the live state and reopen the saved records. The [validation record](change-log.md) distinguishes native, browser and actual desktop evidence.

The [standalone project-session mode](project-session-design.md) connects authored editing, project Undo and reopen. Its frontend session owns two generated chapters and a linked note. The SQLite worker commits the captured revision. Reopening reads both chapters, the optional note and history together. The fixture uses manual Save and stores a full copy of its sample content at each history point. It restores the active point and its alternate paths in a fresh editor. The existing storage baseline can also inform a later comparison with separate content files. The original storage fixture uses a narrow ProseMirror schema and does not model automatic pagination. The project-session mode measures and paginates its authored chapter for display, but stores only the authored blocks, including formatting and explicit page breaks. The separate [round-trip investigation](authored-content.md) identifies what must be resolved before saving from the application's full document schema. Before exposing real manuscripts to a first format, specify migration, backups, failure handling, version compatibility and durability tests. A public plugin storage API, manuscript-scale history, general draft comparison, rich-text merge and live collaboration remain open.

The separate [history storage comparison](history-storage-comparison.md) reopens a larger generated Undo tree with both full snapshots and per-item versions. Sharing unchanged items reduces repeated content without replaying changes. The experiment measures in-memory JSON, not disk or editor costs. A [separate SQLite trial](history-storage-comparison.md#sqlite-selective-reopen) opens metadata in a fresh process and loads one exact historical body only when requested. Incremental saves and editor integration still need testing.
