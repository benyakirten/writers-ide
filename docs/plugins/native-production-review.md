# Native services: production readiness review

**Status: Stage 5A implemented. Stages 5B and 5C verify authorization and concurrent readers in Rust tests only. The Stage 5D architecture is approved. Desktop wiring is not.** The [packaged manuscript campaign](word-count-packaged-measurement.md#packaged-manuscript-results) tested a generated project in the isolated fixture. The desktop app does not offer plugin access to project content. The catalog extension does not authorize an SDK change, desktop launch or external package loading.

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

Ordinary authorized edits still record automatically. They do not require checkpoint permission. The parser recognizes content reads but not the history or metadata pairs.

**The packaged fixture does not prove a real grant.** Its [reader](../../prototypes/native-services/src-tauri/src/capture/mod.rs) creates a file-read component and checks a separate `content_granted` flag. Its [owner](../../prototypes/native-services/src-tauri/src/capture/owner.rs) uses fixture reservations. Do not transfer that flag into the application. The [test-only Rust gate](content-authorization-review.md#b3-authorize-operations-not-a-test-flag) checks content separately from files and links. A plugin cannot choose its own identity, grant, project or revision.

Follow the [existing consent rules](native-permission-review.md#how-rust-decides). Check declarations, scope, denials and current coverage for the selected artifact before attachment. Recheck live authority before asking the editor for data, before starting deferred work and before delivery. On revocation, block use immediately, including when saving the restriction fails. Never restore access just because a project with the same name reopens. Already delivered copies cannot be recalled.

### Stage 5A: one new catalog pair

The approved [compatibility rules](content-permission-compatibility.md) add `project.content.read` alone. The counter does not require history actions or metadata. The registry can store decisions. Native attachment blocks any component that requires the unavailable content service.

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

**[Rust scheduling experiment](content-concurrency-review.md#m2-give-writers-priority-and-rotate-admitted-reads):** three independently approved components share an opening. Rotation gives a short reader a turn before a scanner gets a second chapter. Only already admitted work participates. Two full read reservations exhaust a window under current byte limits. During recording or navigation, no new chapter starts on the affected opening. An admitted worker can finish. A wait may expire rather than delay the writer.

The tests use generated data and separate queue time from worker time on a controlled clock. They check cancellation, stale results, expiry and cleanup across openings. Before choosing production limits, measure Git contention, retained snapshots, transient encoding, decoded JavaScript copies, channel backlog and scratch disk use. Validate on the 8 GB baseline.

## 5. What a plugin author should see

The [planned SDK example](project-content-review.md#example-for-a-plugin-author) shows how a project component receives `context.native.projectContent` from the host. The [current SDK](../../packages-js/plugins/native.ts) does not export it. Keep credentials, capture frames, claims, Git identities and result receipts private. Use the same service for bundled and third-party components. Do not add a privileged word-count endpoint.

For word count, subscribe before the first capture. The initial notice schedules work. Keep at most one scan and a pending refresh. Read one body at a time and cache only its count and version. Release the snapshot in `finally`. Use bounded worker work for expensive analysis. An async function alone does not move CPU work off the UI thread. Discard partial results and clear the cache on loss of access.

Two gaps matter before promising a current total:

- The [capture adapter](../../prototypes/native-services/frontend/capture/adapter.ts) handles snapshot requests, not the general [content subscription](project-content-review.md#c4-notify-without-streaming-the-manuscript). [Rust tests](content-concurrency-review.md#m4-deliver-bounded-changes-independently) cover initial delivery, combined invalidations, overflow and disposal. A renderer adapter still needs separate review and tests. Index status delivery alone cannot prove that a union of changed chapter IDs is correct.
- A change can occur after a scan finishes but before its notification arrives. Comparing with the latest notification cannot prove freshness at display time. The [fixture display](../../prototypes/native-services/frontend/word-count/display.ts) observes editor changes directly and tracks the pinned attempt. A generic plugin does not have that authority. A second asynchronous version check has the same race.

The [Rust publication tests](content-concurrency-review.md#m5-check-freshness-at-publication-and-prove-cleanup) model a current display. **Recommendation for the public API review:** distinguish a result for a captured version from a host-validated current display. For a current display, have the host compare the opening, mode and captured version at publication and invalidate the displayed result on the next relevant change. Test an edit between completion and display, delayed notifications, Undo back to earlier text and reopening. A snapshot-only display is simpler but must label its result accordingly. Decide the presentation contract before adding SDK methods. Do not expose fixture receipts to authors.

## Recommended order and approval gates

1. **[Stage 5A](content-permission-compatibility.md) is implemented.** The catalog extension adds no desktop command.
2. **[Stage 5B](content-authorization-review.md) is implemented privately.** The registry reads all four requirements. Rust tests check saved decisions, setup, revocation and late replies with generated content. The desktop host does not supply the service.
3. **[Stage 5C](content-concurrency-review.md) is implemented in Rust tests.** The tests check scheduling, bounded delivery, cleanup and stale display with multiple activations. Resolve the public presentation contract and production budgets separately.
4. **Follow the [approved Stage 5D architecture](content-desktop-integration-review.md).** D1–D5 cover ownership, project lifetime, editor capture, trusted callers and the first bundled counter. The [Stage 5D.1 Rust tests](content-desktop-integration-review.md#stage-5d1-coordinator-tests) verify coordinator ordering with controlled dependencies. Production registry creation remains blocked. The [bundled catalog transition](bundled-content-review.md) is approved in principle, not implemented. Require separate approval for wiring and packaged verification. Review the public service surface and author examples against the implemented behavior before exposure.
5. **Keep external loading and executable components separate.** Neither follows from a bundled integration. Each needs its own trust, runtime and platform review.
