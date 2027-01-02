# Native services: production readiness review

**Status: design review, not approval to implement.** The [packaged manuscript campaign](word-count-packaged-measurement.md#packaged-manuscript-results) tested a generated project in the isolated fixture. The desktop app does not offer plugin access to project content. This review recommends a first integration scope. It does not authorize a database migration, SDK change, desktop launch or external package loading.

## What the campaign established

The TypeScript counter read a 200,000-word manuscript through Tauri. Only chapter 42 was mounted. Each active trial read 203 bodies from Git and one pending body from the editor. All five pairs verified that a read paused for the writer and resumed on its original revision. The editor rejected the stale total. A separate cancellation stopped a waiting read before admission.

The median cold live receipt took 329 ms. After a pending edit, the median live receipt took 11 ms. These are times for a particular counter and manuscript, not service deadlines. The fixture had one consumer, separate editor and consumer documents, and a synthetic grant. It did not test independent plugins competing for resources, a shared editor with external scripts or the full desktop permission path. Native memory samples excluded WebKit. The machine had 64 GiB, not the 8 GB baseline.

## 1. Authority before data

**Keep the [approved separation of permissions](native-permission-review.md#current-content-and-historical-access).** A project component needs only `project.content.read` with resource `project` to count the current manuscript. This includes unpublished edits. Selecting `recorded` changes the snapshot, not the grant. WIDE chooses the active revision after Undo, Redo or a revision visit. A read must not record an edit, update files or move history.

| Request                                              | Separate authority                                                                                                            | What the content reader cannot do                                                                         |
| ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Discover ordinary files or read saved bytes          | `project.files.list` or `project.files.read` respectively                                                                     | Open paths or inspect the index. Files can lag behind the draft.                                          |
| Browse retained revisions or read historical text    | `project.history.list` or `project.history.read` respectively                                                                 | Select an older revision by ID, even if WIDE still retains it.                                            |
| Create an explicit checkpoint or request restoration | `project.history.checkpoint` or `project.history.restore` respectively                                                        | Write arbitrary commits, delete history or silently restore a revision. Restoration needs trusted review. |
| Read or write annotations                            | [Metadata permissions](native-permission-review.md#c-separate-private-annotations-from-shared-metadata) for `own` or `shared` | Access arbitrary SQLite data or control the writer's independent Metadata Undo stack.                     |

Ordinary authorized edits still record automatically. They do not require checkpoint permission. None of the content, history or metadata pairs is currently recognized by the manifest parser.

**The fixture does not prove a real grant.** Its [reader](../../prototypes/native-services/src-tauri/src/capture/mod.rs) creates a file-read component and checks a separate `content_granted` flag. Its [owner](../../prototypes/native-services/src-tauri/src/capture/owner.rs) uses fixture reservations. Do not transfer that flag into the application. The [Rust operation check](../../src-tauri/src/plugin_native/activation/permissions.rs) needs to derive the content requirement from a typed operation. A plugin cannot choose its own identity, grant, project or revision.

Follow the [existing consent rules](native-permission-review.md#how-rust-decides). Check declarations, scope, denials and current coverage for the selected artifact before attachment. Recheck live authority before asking the editor for data, before starting deferred work and before delivery. On revocation, block use immediately, including when saving the restriction fails. Never restore access just because a project with the same name reopens. Already delivered copies cannot be recalled.

### Proposed first decision: one new catalog pair

I recommend reviewing a content-only catalog extension before any desktop wiring. Adding all nine planned pairs together could reduce the number of upgrades. It would also tie current reading to unfinished history actions, metadata contracts and additional resource scopes. The counter needs none of them.

- The [manifest parser](../../src-tauri/src/plugin_manifest/parse.rs) accepts three operations and at most three entries per declaration list. The [registry model](../../src-tauri/src/plugin_registry/model.rs) maps the same three pairs. Propose four entries per list so a project component can declare all four. Preserve exact pairs, duplicate checks, package inheritance and rejection of inherited project requirements on application components.
- The [schema validator](../../src-tauri/src/plugin_registry/schema/mod.rs) requires exactly three rows. It checks at most four to detect excess rows. It rejects operation names over 18 bytes. `project.content.read` needs 20. An extra row alone would make a valid database fail to open. Audit every consumer of the catalog, including restore validation, permission summaries and generated contracts. Keep bounds and exact membership checks.
- Propose a new schema version with a backed-up, explicit forward upgrade from schema 2. Preserve the [existing schema definitions](registry-schema-review.md) and validate each source against its own catalog. Add the pair, not a grant. Keep ordinary opening non-migrating. Specify older backup restore, schema 1 upgrade paths and refusal by older builds before changing code. Do not rewrite accepted manifests, decisions or fingerprints.
- Require fresh and upgraded registries to agree. Test rollback, malformed catalogs, unsupported versions, restore, existing denial precedence and project reopening. An existing file approval must not satisfy a content requirement. A new declaration must not make the component runnable before service availability and authorization are both established.

This is a compatibility proposal. The exact migration and manifest compatibility rules need owner review before implementation.

## 2. Bridge and trust boundaries

Keep the [three private Tauri routes](native-ipc-review.md#1-route-by-responsibility). `plugin_activation` establishes and ends authority. `plugin_request` carries typed operations. `plugin_control` handles cancellation, acknowledgements and disposal even under load. The host awaits attachment and confirmation around synchronous component setup. Calls made during setup wait. Do not publish contributions or release dependent starts before confirmation. The no-native path stays synchronous.

The [desktop entry point](../../src-tauri/src/lib.rs) does not register those routes. The [component host](../../packages-js/plugins/host/command-component-host.ts) supplies null native groups. The [fixture transport](../../prototypes/native-services/src-tauri/src/capture/transport.rs) has fixed roles, one reader and one paused read. Its writer, counter, display, measurement and diagnostic commands are not production plugin operations. Reuse the tested rules, not that state machine as a global desktop singleton.

Keep three responsibilities separate:

1. **Rust** binds the actual calling document, activation and project opening. It owns grants, request accounting, revision pins and delivery checks. It sends a targeted capture request only to the enrolled editor. A matching editor response supplies draft data, never authority.
2. **The workspace** supplies a consistent authored projection. It does not sign off on permissions. The [plugin-free management WebView](native-services-plan.md#trusted-management-window) reviews Rust-owned plans. Confirmation cannot come from the plugin workspace.
3. **The plugin** requests snapshots and computes its own result. A provider acts under its own grants. Review what its endpoints disclose to consumers. Do not expose a general forwarding operation. A future executable backend should use equivalent restricted services. No runtime is needed for the counter or selected by this review.

**Block external loading independently of the catalog work.** The [desktop session](../../src-tauri/src/local_project/mod.rs) checks the main window, not the script. The [default capability](../../src-tauri/capabilities/default.json) also includes core and opener permissions. A token identifies the activation whose authority is used. It cannot authenticate a script in a shared JavaScript environment or prove a structurally valid draft is truthful. The separate management page protects reviews, not every workspace operation.

For trusted bundled code, a shared editor preserves direct ProseMirror integration. For external code, isolating the editor provides a stronger draft boundary but changes how extensions interact with it. Defer that choice until the external-loading review. Require a [command inventory](native-services-plan.md#desktop-command-inventory) and packaged tests for direct app calls, built-in routes, events, alternate documents and provider delegation before allowing external code. Disclose that browser networking can transmit readable text. No native permission makes shared JavaScript a sandbox.

## 3. Snapshots and project lifetime

Keep the [C1–C6 contract](project-content-review.md). The desktop [workspace](../../src/lib/editor/local-project/LocalProjectWorkspace.svelte) advances its captured outline before recording replies arrive. Its [capture state](../../src/lib/editor/local-project/capture-state.ts) is connected through fixture paths. Reading only dirty editor bodies would miss submitted edits. Reading ordinary files would miss recorded changes too.

- Capture in project order. Pin one confirmed active revision and its outline. For `live`, include all accepted changes against that baseline, including queued edits, replacements and retirements. Exclude provisional composition. For `recorded`, exclude pending changes. Release project ordering before lengthy transfers and analysis. Never hold a session lock across a renderer wait.
- Fetch unchanged chapters lazily from the pin. Preserve authored blocks, not layout artifacts. Use body versions only for equality within one opening, mode and chapter. A rename can reuse a count. A formatting change invalidates it. A previously captured snapshot stays coherent across later edits and Undo.
- Refuse new captures in both modes after an uncertain recording until reconciled. Keep an already coherent snapshot only while authorized and retained. A failed ordinary file update alone does not invalidate the recording. Never silently substitute a fresh snapshot halfway through analysis.
- On disposal, expiry, document loss, revocation or Close, stop admission and suppress late delivery. Release reservations only after workers and private storage finish cleanup. Aborting one chapter request need not destroy the snapshot. A reopened project gets a fresh binding. Test shutdown with a stalled editor and a running Git read, not just an idle handle.

The [desktop session lock](../../src-tauri/src/local_project/mod.rs) uses `try_lock_owned`. Routing each analysis read through the ordinary chapter command can make competing writer operations fail. Keep pin selection short. Evaluate the [private pinned reader](../../src-tauri/src/local_project/storage/pinned.rs) under the real opening's lifetime and cleanup rules before reusing it. Never let analysis own the writer's session.

## 4. Capacity and fairness

Treat [request budgets](native-ipc-review.md#w3-starting-budgets) and [snapshot budgets](project-content-review.md#c5-bound-lifetime-and-work) as experimental. The [request accounting](../../src-tauri/src/plugin_native/requests/budget.rs) limits calls, reads, bytes and subscriptions. Those caps bound demand. They do not guarantee fair progress. A single consumer cannot establish fairness.

**Proposed scheduling experiment:** keep writer priority. Compare immediate admission when capacity is free with rotating among eligible activations at chapter boundaries when several admitted reads are waiting. Use only bounded, already charged work. Reject excess demand rather than adding an unbounded queue. Do not interrupt a running Git operation unsafely. Recheck authority, opening, cancellation and original deadlines before resuming. Repeated writes may still cause expiry. Report that outcome rather than delaying a writer to rescue a scan.

Use controlled clocks and generated data first. Run a continuous scanner alongside a small reader and a slow subscriber. Saturate one activation, then the window and process. Check that control messages still progress, neither reader monopolizes free turns, no expired read starts and all charges drain after cancellation or Close. Measure queue time separately from worker time. Account for retained snapshots, transient encoding, decoded JS copies, channel backlog and scratch disk use. Validate on the 8 GB baseline before choosing production limits. No new numeric limits are proposed here.

## 5. What a plugin author should see

The [planned SDK example](project-content-review.md#example-for-a-plugin-author) shows how a project component receives `context.native.projectContent` from the host. The [current SDK](../../packages-js/plugins/native.ts) does not export it. Keep credentials, capture frames, claims, Git identities and result receipts private. Use the same service for bundled and third-party components. Do not add a privileged word-count endpoint.

For word count, subscribe before the first capture. The initial notice schedules work. Keep at most one scan and a pending refresh. Read one body at a time and cache only its count and version. Release the snapshot in `finally`. Use bounded worker work for expensive analysis. An async function alone does not move CPU work off the UI thread. Discard partial results and clear the cache on loss of access.

Two gaps matter before promising a current total:

- The [capture adapter](../../prototypes/native-services/frontend/capture/adapter.ts) handles snapshot requests, not the general [content subscription](project-content-review.md#c4-notify-without-streaming-the-manuscript). Implement and test initial delivery, combined invalidations, loss of detail on overflow and disposal races separately. Index status delivery alone cannot prove that a union of changed chapter IDs is correct.
- A change can occur after a scan finishes but before its notification arrives. Comparing with the latest notification cannot prove freshness at display time. The [fixture display](../../prototypes/native-services/frontend/word-count/display.ts) observes editor changes directly and tracks the pinned attempt. A generic plugin does not have that authority. A second asynchronous version check has the same race.

**Recommendation for review:** distinguish a result for a captured version from a host-validated current display. For a current display, have the host compare the opening, mode and captured version at publication and invalidate the displayed result on the next relevant change. Test an edit between completion and display, delayed notifications, Undo back to earlier text and reopening. A snapshot-only display is simpler but must label its result accordingly. Decide the presentation contract before adding SDK methods. Do not expose fixture receipts to authors.

## Recommended order and approval gates

1. **Next: specify catalog compatibility.** Decide whether to review the fourth pair alone. Write the version, upgrade, recovery and test matrix before changing the parser or registry. No desktop command is needed.
2. **Prove live enforcement privately.** Connect real declaration and decision evaluation to typed content operations in a non-launch harness. Deny missing, inherited-invalid, revoked and wrong-opening access before any editor notice. Exercise failed saves, late replies and setup failure. Keep the desktop host unavailable.
3. **Prove concurrent service behavior.** Review and test scheduling, subscription delivery, cleanup and stale display with multiple activations. Resolve the presentation contract and production budget evidence separately.
4. **Review desktop integration.** Specify the trusted caller, editor handoff, registry readiness, management and shutdown dependencies. Require separate approval for wiring and packaged verification. Review the public service surface and author examples against the implemented behavior before exposure.
5. **Keep external loading and executable components separate.** Neither follows from a bundled integration. Each needs its own trust, runtime and platform review.
