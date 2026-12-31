# Native services and backend components

**Approved direction. Only the [native services fixture](../../prototypes/native-services/README.md) connects plugin requests to Tauri.** The [ownership map](../organization/context.md) identifies the application, SDK and native modules. The stages below describe the order of work. They do not authorize new permissions, public APIs, a runtime, or external loading.

## Two kinds of backend work

Start with host-provided services. A plugin asks WIDE to perform a specific operation. WIDE owns the Rust implementation and checks each request. Official and third-party plugins should use the same public contracts.

Later, a package may supply executable backend components for work such as language analysis. Investigate WebAssembly first. No runtime has been selected. Backend execution must not grant filesystem, network, process or native library access by default.

## What exists

The frontend host calls a component's activation function with a context. The [native SDK](../../packages-js/plugins/native.ts) describes services on that context. The bundled host supplies unavailable services. Importing the SDK grants nothing. The [internal registry](registry-implementation-review.md) stores permission decisions. It does not authorize live plugin calls today.

The desktop app already uses Tauri interprocess communication (IPC). Its [project client](../../src/lib/editor/local-project/project.ts) calls `invoke`. The [Rust handlers](../../src-tauri/src/local_project/mod.rs) register commands with `generate_handler!`. For example, the app requests retained revisions with `local_project_history_revisions`. `Session::access` checks the main window and session state. It cannot distinguish two plugins in that window.

## Desktop command inventory

This is a source review, not a packaged authorization test. The normal [desktop entry point](../../src-tauri/src/lib.rs) installs the opener plugin. The [project handler](../../src-tauri/src/local_project/mod.rs) installs the dialog plugin and registers the following app commands. Except for `greet`, the names below omit the `local_project_` prefix.

| Commands                                                       | Current access or effect                                  | Boundary to review                                                                                               |
| -------------------------------------------------------------- | --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `create`, `open`, `copy_saved`                                 | Native picker, project selection or copy                  | Keep user-directed filesystem operations separate from project reads.                                            |
| `chapter`, `history_revisions`, `preview_history`              | Chapter content, retained graph or historical preview     | Distinguish current content, metadata and historical text.                                                       |
| `record_history`, `move_history`, `save_history`, `check_save` | Record an edit, navigate, publish files or verify a write | A read grant must not move the active revision or publish changes.                                               |
| `file_update_interval`, `set_file_update_interval`             | Read or change scheduling preferences                     | Do not infer settings access from file access.                                                                   |
| `close`, `finish_exit`                                         | Release the project or exit the app                       | Keep lifecycle authority separate from editing.                                                                  |
| `file_menu_state` on macOS                                     | Change native menu availability                           | The [menu handler](../../src-tauri/src/local_project/file_menu.rs) checks the window label, not plugin identity. |
| `greet`                                                        | Demo string response                                      | Review whether this belongs in a plugin-bearing window.                                                          |

The [workspace](../../src/lib/editor/local-project/LocalProjectWorkspace.svelte) uses `save_history` for Git Undo file updates. The client's separate `local_project_save` call belongs to its non-Git path. It is not registered in the normal Rust command list.

The [main capability](../../src-tauri/capabilities/default.json) lists `core:default` and `opener:default`. The [build script](../../src-tauri/build.rs) selects custom command permission files for the save trial and close-safety builds, not the default app. The [Linux verification driver](../../src-tauri/src/startup/linux.rs) registers separate workspace startup, workspace close and status commands. Neither verification permissions nor the isolated management fixture protect the normal workspace.

Before loading third-party code, verify effective permissions for direct app and built-in plugin calls, event delivery, alternate windows and calls through other components. Use separate Rust authorization paths for plugin, workspace and management calls. Require a trusted action for app-only effects. Do not give the workspace an unrestricted credential. Adding a checked plugin request path alone cannot establish that boundary.

## Trusted management window

**Approved for the desktop app, not yet integrated.** WIDE will open a separate window on demand for package installation and update approvals, native permissions, Secure/Trust mode changes and recovery. Use a Svelte interface in an application-owned WebView instead of system confirmation dialogs. This lets the writer review the package, affected projects and requested permissions together. Ordinary workspace settings and native file pickers keep their existing roles.

The management window loads a fixed application page. It may reuse trusted UI components, styles and translations. It must not start the plugin host, import plugin code or render plugin-supplied components. Recovery must work without starting the plugin workspace.

1. The workspace can request a review. Rust controls the management window and prepares the review from authoritative package and permission records. The workspace cannot approve its own request.
2. The management page obtains the review summary and an opaque plan ID from Rust over Tauri IPC. The writer reviews the effects in that window. Confirmation sends the ID, not a replacement set of grants.
3. Rust checks the actual calling WebView, fixed page, role permissions and current document session. It rechecks the plan before applying it. Changed effects require another review. The workspace can learn the outcome without receiving management authority.

The [isolated settings fixture](application-integration-plan.md) exercises caller and session checks. It does not implement production package approvals. Test direct workspace calls, stale sessions and changed plans in packaged builds before enabling external loading. A separate management window does not isolate plugins from each other or protect ordinary workspace commands by itself.

## Request path

**Approved direction:** reuse Tauri IPC rather than introduce another transport. Keep plugin authors on typed services. The [private TypeScript adapter](native-ipc-review.md#private-typescript-adapter) attaches the activation credential and translates replies into SDK results in tests and in the standalone fixture. In production, Rust must validate the caller, activation, current grant, operation and project opening before calling an existing domain service. The plugin must not choose its identity, project root or an arbitrary Rust command.

The [approved IPC design](native-ipc-review.md) separates activation, service requests and control messages. The host awaits Rust attachment and confirmation around synchronous plugin setup. The private Rust codec checks message shapes and sizes. It does not grant access. WIDE's [plugin command dispatcher](command-dispatcher.md) routes named actions between components. It does not authorize Tauri calls.

Frontend plugins share the application's JavaScript environment. A credential identifies the authority used, not which script initiated a call. A frontend wrapper or a window allowlist alone cannot protect privileged app commands. Review direct calls, calls through other components and management access. If an app-only operation cannot be protected in a shared window, keep external loading blocked pending a boundary decision. Disclose that trusted frontend code can send readable data over the network.

## Host-owned project content service

**Test model only.** A plugin that needs the current manuscript should ask WIDE for authored content. The host chooses the source for the authorized project opening. Frontend and future backend components should not have to reconstruct a manuscript from files or inspect Git. No backend runtime or public content API is available yet.

The [desktop editor](../persistence/context.md#git-undo-in-the-desktop-workspace) records authored edits automatically in Git. The active revision is the durable starting point for current content. It is not necessarily the newest commit or the revision on `main`. Undo, Redo and Visit revision can change which revision is active without updating ordinary files. A content read must not create an Undo step, force a commit or run **Update Project Files**.

For example, a writer updates the files at revision B, records C and D, then undoes D. A request for current recorded content should see C. A file read returns the bytes on disk, which may still represent B. Selecting D by revision ID requires history access. If the writer uses Redo, D becomes current again. The distinction is what the plugin may select, not where WIDE stores the bytes.

### Content freshness and snapshots

**Approved for both modes.** The same [project.content.read permission](native-permission-review.md#current-content-and-historical-access) covers both modes, consistent snapshots and change subscriptions. The mode determines which content a plugin requests. It does not expand the plugin's authority.

| Mode             | What a new read sees                                                               | When subscribers need to refresh                                          |
| ---------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| `live` (default) | The current authored manuscript, including accepted edits not yet recorded in Git. | When the authored content changes, without waiting for a commit.          |
| `recorded`       | The active recorded revision, excluding pending edits.                             | When recording, Undo, Redo or Visit revision changes the active revision. |

If the writer types a sentence after undoing D, a new `live` read includes the sentence. A `recorded` read still sees C until the edit records. Recording that sentence changes the recorded version. It does not apply the sentence a second time to the live manuscript. Updating ordinary files alone does not change either version. Filesystem notifications are separate from content notifications.

A snapshot captures one consistent version in the requested mode. The plugin can retrieve chapters lazily. If the writer edits, reorders chapters or uses Undo while an analysis runs, later reads from that snapshot must still agree with its original outline. A fresh snapshot tracks the new state. The host must bound retained resources. A live read must not silently fall back to older files or omit pending edits.

The [private Rust model](project-content-review.md#first-implementation-and-verification) captures the active revision and pending authored changes together. It includes edits still being recorded. The [project-wide word counter](project-content-review.md#project-wide-word-count) reads generated chapters without editor views. It uses opaque body versions to skip unchanged chapters. The [approved capture design](content-capture-review.md) orders capture with history operations and transfers only pending bodies. Browser and native tests exercise the two sides separately. The approved [Stage 3 transport](content-transport-review.md) is implemented in the fixture's `--capture` mode. It uses a generated baseline instead of the desktop editor or Git. The packaged capture checks passed locally on macOS. The approved [Stage 4 design](word-count-review.md) has [separate counting and Git identity tests](word-count-review.md#stage-4a-evidence). The [Stage 4B fixture protocol](word-count-ipc-review.md) awaits approval. The end-to-end count is not connected. Write access remains separate.

## File and history boundaries

- `project.files.read` covers saved contents at a known project-relative path. `project.files.list` covers indexed metadata, status and invalidation notices. Neither implies the other. Exclude Git internals and WIDE's private storage from reads, discovery and notifications.
- Expose WIDE revisions, not raw Git commands, repository paths or arbitrary objects. The [desktop history model](../persistence/context.md#git-undo-in-the-desktop-workspace) distinguishes the active revision, published `main` and pending editor changes. A saved file can differ from the active draft.
- Apply the [approved history permissions](native-permission-review.md#approved-decisions-ad). Discovery covers the retained graph, including inactive branches. Reading historical text needs its own grant because it can reveal deleted writing. Restoration requires the writer to confirm the specific change in trusted UI. SDK signatures remain open. Listing or previewing must not visit a revision, move a reference, alter Undo or write files.
- Authorized plugins may request new revisions through WIDE. The host coordinates pending edits, parent selection and reference updates. Do not expose raw Git writes, history rewriting or revision deletion. Record ordinary authorized edits automatically. Do not require an extra history grant to record them. Require separate authorization for explicit checkpoints, restoration and edits to shared metadata.
- Use [versioned revision metadata](../persistence/revision-metadata.md) for mutable annotations. Rust derives the plugin namespace from the activation. Authorize reads and writes separately for `own` and `shared` data. Reserve project-wide Metadata Undo and Redo for the writer. Expose neither arbitrary SQL nor the database file. Authored plugin content belongs in project history, not the metadata stack.

## Execution and review checkpoints

1. **Inventory native access.** Trace commands from each WebView through Tauri registration, [capabilities](../../src-tauri/capabilities/default.json), Rust checks and project storage. Include app commands, built-in plugins and management routes. Record each caller, data returned, effect and possible bypass.
2. **Apply the [approved permission matrix and authorization rules](native-permission-review.md).** Only the initial three pairs are recognized. Review parser limits and registry migration before adding `project.content.read` or the eight approved history and metadata pairs. Reuse [existing consent rules](implementation-plan.md#permissions-and-acknowledgement). Package requirements apply to each component. Siblings do not inherit one another's grants. Project approvals default to one project. Application scope grants nothing by itself. Explicit denials take precedence, including in Trust mode.
3. **Apply the [approved wire format and fixture limits](native-ipc-review.md#wire-format-and-fixture-limits).** Rust and TypeScript tests share the error vocabulary. The [isolated Rust gate](native-ipc-review.md#isolated-activation-state) checks ticket redemption, setup confirmation, abandonment, expiry and revocation. The [isolated permission checks](native-permission-review.md#isolated-rust-permission-checks) use supplied registry records. The [isolated request accounting](native-ipc-review.md#isolated-request-accounting) covers W3 limits, deadlines and cancellation. Live registry integration and production worker scheduling remain pending.
4. **Exercise Rust authorization without manuscript data.** The [in-memory read fixture](native-ipc-review.md#in-memory-read-fixture) runs a worker through the request owner. It uses Rust channels, not Tauri. Reject replayed tickets, wrong windows, failed setup, stale credentials, wrong openings and overload. Revoke before frontend cleanup. Reject queued calls, cancel running work cooperatively and suppress late success. Reopening or renewing a grant must not revive old handles.
5. **Verify the private frontend adapter over Tauri.** The [packaged native services fixture](native-ipc-review.md#packaged-read-fixture) implements F1–F3. It checks document enrollment, denied direct calls, recovery, reload and control at full read capacity. The approved [bounded index delivery protocol](native-ipc-review.md#bounded-index-delivery) (S1–S3) extends this fixture, not the application. The three workspace rounds use read-only access, list-only access with synthetic statuses, then read-only access after reload. The middle round tests independent progress and newest-only delivery while one acknowledgement is held across 10,000 updates. Verify packaged runs separately. The application still needs to bind the adapter to the component lifetime.
6. **Separate current content from disk reads.** The [isolated content model](project-content-review.md#first-implementation-and-verification) tests generated manuscripts separately from disk access. Follow the [approved read rules](context.md#saved-project-file-reads). The approved [Rust-only fixture](native-permission-review.md#generated-saved-reads) tests generated files, links, replacement, cancellation and bounded results on macOS and Linux targets. Review platform containment and arbitrary filenames before connecting real projects. Report detected changes with the SDK code `file-changed`.
7. **Add history services after API review.** Reuse project storage and its operation ordering. Bound traversal and result sizes. Test metadata-only access, unpublished revisions and inactive branches. Verify that reads leave state unchanged. Test authorized creation, stale parents, denied writes and independent metadata Undo. Test [partial failure and metadata-only retry](../persistence/revision-metadata.md#recording-and-recovery). Review the [remaining contract details](../persistence/revision-metadata.md#details-for-implementation-review) before implementing the affected operations.
8. **Add [indexed discovery](file-index-plan.md).** Verify independent list and read permissions, pagination, stale results, reconciliation and subscription cleanup.
9. **Integrate management.** Review consent, updates, Secure and Trust mode changes, dependent shutdown and visible blockers. Test revocation during work. Require packaged platform evidence and existing registry and lifecycle readiness checks before production use. A fixture pass does not enable external loading.
10. **Investigate executable components separately.** Compare WebAssembly, isolated JavaScript and separate processes. Evaluate typed endpoints, versioning, interruption, isolation, packaging and memory on the 8 GB baseline. Test whether the existing provider model can carry bounded requests without transferring authority. Review the runtime choice before adoption.
