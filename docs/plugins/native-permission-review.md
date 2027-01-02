# Native permissions and authorization review

**Status:** the manifest parser and internal registry recognize four permission pairs. The [native SDK](../../packages-js/plugins/native.ts) defines TypeScript contracts. The normal application does not enforce live plugin grants or supply these services. The owner approved decisions A–D below. Content requirements block activation. The four history pairs and four metadata pairs cannot be declared yet.

A permission pairs an **operation** with a **resource**. The resource describes what the operation can act on. Approval coverage answers a different question: which registered projects the decision covers. An activation is one running instance of a component. Even an approval covering every project does not let that instance switch to another project opening.

## Approved initial catalog

| Operation            | Resource     | Component scope        | What the writer authorizes                                                                                                    | What it does not authorize                                                  |
| -------------------- | ------------ | ---------------------- | ----------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| `project.files.list` | `project`    | Project                | See indexed names, kinds, sizes, modification times, index status and change notices. Names alone may reveal research topics. | File contents, raw events, rescans or SQL.                                  |
| `project.files.read` | `project`    | Project                | Read saved bytes at a known project-relative path. This may include unpublished research files.                               | Enumeration, unsaved editor state or writes.                                |
| `external.open`      | `http-https` | Project or application | Ask the operating system to open a browser link. The URL may contain data sent to the destination.                            | Local paths, other schemes, embedded credentials or access to the response. |

The host calls `activate(context)` when starting a frontend component. The planned methods on `context.native` are `projectFiles.queryIndex` and `subscribeIndex` for listing, `projectFiles.read` for saved bytes and `externalLinks.open` for links. Unavailable groups are `null`. A non-null group never grants all its methods. Calls do not open a permission prompt. A browser's ordinary `fetch` is not the native link service.

[Indexed queries](file-index-plan.md) return at most 256 entries per page. Revalidate the opening, query and grant on every page and notification. [Saved reads](context.md#saved-project-file-reads) validate the live handle rather than trusting the index. Validate the link in Rust and recheck authority immediately before OS handoff. Success means the OS accepted it, not that a page loaded. See [failure codes and resource rules](package-api-proposal.md#native-failures-and-proposed-resource-rules) for approved limits and proposed measurement defaults.

## Current content and historical access

**Recognized declaration, unavailable service:** `project.content.read` will cover the [host-owned content service](native-services-plan.md#content-freshness-and-snapshots). It allows current manuscript reads, consistent snapshots and change subscriptions in both `live` and `recorded` modes. Neither `project.history.read` nor `project.files.read` is required. WIDE selects the active revision for that opening. Reading current content does not authorize choosing a revision by ID, enumerating branches, reading revision metadata or opening arbitrary files. A file grant can still expose older manuscript text if the ordinary files lag behind the editor.

Tell writers that this permission can expose text as soon as the editor accepts it, even before an Undo step is recorded. A component choosing `recorded` mode still holds permission to request `live` content. This permission grants no edits. Do not infer it from existing grants. [C1](project-content-review.md#c1-bind-access-to-the-project-opening) specifies resource `project` for project components only. The grant covers the full manuscript, including chapters the editor has never loaded. The [native attachment check](../../src-tauri/src/plugin_native/activation/permissions.rs) refuses the entire component even if all its requirements have stored coverage.

The [Stage 3 capture fixture](content-transport-review.md#t1-separate-the-three-callers) uses a generated baseline only. Rust must reject a file-only consumer before sending an editor notice. After reload, Rust supplies a separate synthetic content grant for a new activation. This synthetic grant is independent of stored permission decisions. The [separate Rust tests](content-authorization-review.md) use a verified selection and real registry decisions instead.

## How Rust decides

These rules summarize the [approved consent policy](implementation-plan.md#permissions-and-acknowledgement) and [activation lifecycle](implementation-plan.md#native-request-attribution-and-authorization). Declaration validation and stored decision evaluation exist internally. The [isolated Rust checks](#isolated-rust-permission-checks) use registry types and test inputs. The app does not supply live decisions.

1. **Determine requirements.** Take the union of package and component declarations. Do not inherit sibling permissions. Reject application components with direct or inherited project requirements. Every effective requirement is mandatory. Enablement, a provider connection and a project reference are not grants.
2. **Check coverage.** Match the component, exact pair and applicable project or application decisions. A matching denial wins at either level. Secure mode accepts explicit approval only. Trust mode also accepts recorded automatic approval. Do not infer approval from the mode alone. Project decisions default to one registration. Application components need application-wide coverage.
3. **Bind the activation.** Rust checks the selected artifact, dependencies, WebView and project opening. Redeem a one-use attachment ticket for a private credential. Hold native calls until synchronous setup is confirmed. Failure invalidates pending work. The credential identifies whose authority is used, not which script initiated the call.
4. **Check every request.** Rust derives the required pair from the operation. Validate the caller and live credential, declaration, current coverage and bound resource before probing a path or disclosing data. Consult Rust-owned live state, not a frontend flag or a fresh SQLite query for each call. A provider uses its own grants for a declared feature. Its consumer receives the feature result, not the provider's credential.
5. **Bound work.** Reserve capacity per activation, window and process. Include setup waits in deadlines. Keep cancelled work counted until cleanup. Leave capacity for revocation and management. Check cancellation and authority before effects where possible and before delivery. Never automatically replay an ordinary native request after a lost response.
6. **Revoke without waiting for JavaScript.** Reject new and queued calls, stop subscriptions, signal running work and suppress late results. Stop the affected component and required dependents without deleting enablement choices. Reapproval or reopening requires fresh credentials. An OS handoff or data already delivered cannot be recalled.

New authority requires a durable save. If a revocation save fails, keep the live restriction and warn that it may not survive restart. If Rust cannot reconcile live authority with the registry, invalidate credentials and block protected requests. The [trusted management window](native-services-plan.md#trusted-management-window) owns review, not enforcement.

## Isolated Rust permission checks

The [activation module](../../src-tauri/src/plugin_native/activation/mod.rs) checks permissions before offering a ticket. Its Rust caller supplies an already selected component, permission mode, document and, for project components, one opening. The [registry reader](../../src-tauri/src/plugin_registry/store/enablement.rs) combines package and component requirements. The [permission module](../../src-tauri/src/plugin_native/activation/permissions.rs) uses the registry's [coverage evaluator](../../src-tauri/src/plugin_registry/model.rs) for every requirement. A component without native requirements stays on the host's synchronous path. It needs no ticket.

`Activation::authorize` checks a decoded service request against the caller, credential, opening and covered declarations. It derives the permission from the operation. Both index operations require list access. Read and link opening have separate checks. The returned authorization lets the [request owner](native-ipc-review.md#isolated-request-accounting) check the gate. During setup the gate reports `WaitForSetup`, not permission to execute. The attachment reply reports which service groups have at least one covered operation. Those flags do not authorize individual calls.

An opening is a Rust-owned lifetime, not just a project registration number. Even application-wide coverage cannot transfer an activation between openings. Dropping an opening invalidates its project activations. The owner must call `Authorization::revalidate` with the current mode and complete applicable decisions when coverage changes. Losing any requirement invalidates the entire binding. Restored coverage requires fresh authorization. The owner must also discard the binding if the selected artifact or dependencies change.

The [tests](../../src-tauri/src/plugin_native/activation/tests.rs) supply registry-shaped records and opening identities. Run `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib plugin_native` from the repository root. The tests do not establish real caller identity, select an artifact, check dependencies or synchronize revocation with registry commits. The separate [in-memory read fixture](native-ipc-review.md#in-memory-read-fixture) runs a worker under those test identities. The [packaged native services fixture](native-ipc-review.md#packaged-read-fixture) adds actual WebView checks and a direct request for an undeclared link operation. Its grants and opening are synthetic.

In the default native services fixture mode, the workspace runs three rounds. The first has only `project.files.read` and must not subscribe. The second has only `project.files.list` and must not read bytes. It receives synthetic statuses through [bounded index delivery](native-ipc-review.md#bounded-index-delivery). Rust rechecks the document, activation, opening and list grant before returning a status. A delivery ID grants no access. The third round returns to read-only access and checks that reload removed the previous subscription.

The [probe window](../../prototypes/native-services/frontend/probe.ts) expects seven Tauri denials: `fixture_enroll`, `fixture_recover`, `fixture_status`, `fixture_advance`, `plugin_activation`, `plugin_request` and `plugin_control`. The workspace uses `fixture_advance` to change synthetic statuses. It is not a plugin operation or a way to scan a project. The app still needs real caller checks and a way to stop affected components and pending work.

## Approved decisions A–D

These rules are not live enforcement guarantees. WIDE owns and translates the explanations shown to writers. Show the actual scope, data exposure and effects of each grant. Plugin-supplied descriptions cannot replace those explanations.

### A. Reserve private project storage

Exclude Git administration entries, WIDE markers, locks, staging files and private databases including journals from both listing and reading. Apply one policy to scans, cached results, notifications and live reads. Reject requests for reserved paths without exposing whether a target exists. Enforce it across platform path aliases. Keep published `project.json` and chapter files in scope. Do not hide ordinary dotfiles or apply Git ignore rules automatically.

Without this boundary, a file reader could obtain retained text through Git objects or bypass metadata permissions. The tradeoff is that repository inspection tools need a dedicated API. The [desktop storage checks](../../src-tauri/src/local_project/storage.rs) currently restrict root entries during writes. Review the location, allowed entries and backup rules before creating a metadata database. Do not loosen the root check to allow arbitrary files.

### B. Separate revision discovery, content and actions

Restrict the following pairs to project components. Use resource `project`. Application UI can connect to a project provider. Limit access to revisions WIDE retains for that opening, including inactive branches. Do not expose arbitrary Git objects, author identities, raw messages or caret fields.

| Approved operation           | Allowed result or effect                                                                        | Additional boundary                                                                                                                        |
| ---------------------------- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| `project.history.list`       | Bounded pages of revision IDs, parent relationships, timestamps and active or published status. | No historical text or mutable labels.                                                                                                      |
| `project.history.read`       | Read bounded historical chapter content at known revision and chapter IDs.                      | May reveal deleted writing. Does not enumerate revisions, navigate or restore.                                                             |
| `project.history.checkpoint` | Ask WIDE to create an explicit checkpoint against the expected active revision.                 | WIDE owns pending edits, grouping and parent selection. No arbitrary commit construction.                                                  |
| `project.history.restore`    | Request a writer-reviewed restoration of a selected revision.                                   | Show the target and impact in trusted UI. Recheck the active revision and pending edits before applying. No silent navigation or deletion. |

Separate permissions make reviews longer but let a graph viewer work without reading manuscripts. A known ID is not authorization. Ordinary authorized edits are recorded automatically without a checkpoint grant. A checkpoint label is a separate metadata change. Deletion, rewriting, publication and arbitrary file writes are outside this catalog.

### C. Separate private annotations from shared metadata

Use `project.history.metadata.read` and `project.history.metadata.write` with one of two resources: `own` or `shared`. Both require a project opening. `own` covers only the plugin namespace Rust derives from the activation. `shared` covers WIDE fields such as names, tags and importance. A write grants no general read access. Neither resource grants access to another plugin's private records.

Keep project-wide Metadata Undo and Redo as writer actions. A plugin must not reverse another plugin's annotation through the shared stack. This limits automation but preserves ownership. Follow the [metadata recording and retry rules](../persistence/revision-metadata.md#recording-and-recovery). Bound field sizes, batch sizes and retained work before exposing writes.

### D. Protect existing workspace commands

Keep management approvals exclusive to the trusted window. Reuse domain services behind Rust authorization for all equivalent native operations. Do not leave a second unguarded route through the [desktop commands](native-services-plan.md#desktop-command-inventory) or built-in opener. Do not grant the workspace an unrestricted application credential. For operations that must be exclusive to the app, require native evidence of a trusted action or move the decision to a trusted context.

This may require adapting existing workspace flows. A main-window label cannot distinguish scripts in that window. Keep external loading blocked until each route has an enforceable policy. The [IPC architecture](native-ipc-review.md) is approved. The approved wire format and fixture limits do not authorize any operation. These rules do not isolate scripts within the workspace.

## Generated saved reads

**R1–R3 are approved and implemented only in Rust tests.** The [disk worker](../../src-tauri/src/plugin_native/fixture/read/disk.rs) applies the [saved-read rules](context.md#saved-project-file-reads), [private storage exclusions](#a-reserve-private-project-storage) and [request budgets](native-ipc-review.md#w3-starting-budgets) to generated files. The [packaged fixture](native-ipc-review.md#packaged-read-fixture) still reads fixed bytes from memory. The normal app does not grant plugins disk access.

Run the [filesystem tests](../../src-tauri/src/plugin_native/fixture/read/tests/filesystem.rs) from the repository root on macOS or Linux. The tests require `mkfifo` and a local temporary filesystem that supports symbolic links and hard links. On other targets the filter selects no tests.

```sh
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib plugin_native::fixture::read::tests::filesystem
```

Under the approved API, the plugin host will supply `context.native.projectFiles` during activation when a component has a file grant. A plugin with `project.files.read` will be able to call `read(path)` for a known path. It gets the bytes in the ordinary file, not an editor draft or the active Git revision. For example, after Undo, a chapter file may still contain the previous version until [Update Project Files](../persistence/context.md#project-file-updates) runs. A read must not trigger an update, inspect Git or require `project.files.list`.

### R1. Start with a Rust-only generated project

The test generator creates a project inside a temporary directory. It binds a root handle to one synthetic opening. A weak reference identifies that exact opening without keeping it alive. The worker retains the trusted parent handle and root name to detect replacement. The [test driver](../../src-tauri/src/plugin_native/fixture/read/mod.rs) selects the source at admission. It uses the existing [request owner](../../src-tauri/src/plugin_native/requests/mod.rs) and read message. No caller supplies an absolute path.

The worker uses `cap-std` and `cap-fs-ext` on macOS and Linux. The [desktop storage helper](../../src-tauri/src/local_project/storage/disk.rs) demonstrates handle-relative opens, nonblocking Unix opens and identity checks. The [package reader](../../src-tauri/src/plugin_integrity/filesystem.rs) opens a root through its parent. Reuse those techniques, not their error strings or assumptions about trusted filenames. A check on a normalized absolute path followed by a separate open would allow a path swap between the two operations.

This tests real disk access without granting access to a writer's files. It does not qualify arbitrary volumes, network storage, mount changes or hostile concurrent directory moves. Do not enable a fallback that follows links or skips identity checks. Require a separate Windows review of reparse points, alternate names, streams and reliable handle metadata before enabling that worker. Other platforms still run the in-memory tests.

### R2. Limit names and hide private storage

Use UTF-8 paths relative to the opening, separated by `/`. Treat names literally. Do not decode URLs, normalize Unicode, expand `~` or change case to locate a file. The fixture uses the [package path validator](../../src-tauri/src/plugin_integrity/mod.rs) with explicit limits of 1,024 bytes and 16 components. Reject empty, `.` and `..` components, absolute paths, backslashes, control characters, nonportable punctuation, trailing spaces or periods and reserved device names. `.` selects the root only for directory queries. Return `invalid-input` for malformed syntax and `limit-exceeded` for exceeded bounds. This narrower test vocabulary is not a decision about all project filenames.

After checking authority, return `not-found` for a well-formed reserved path whether or not it exists. Use `permission-denied` for a missing read grant. This avoids disclosing private entries through different lookup results. Reserve `.git` at any depth, `.writers-ide-project`, the `.wide-stage-` prefix and `writers-ide.writer.lock`, including ASCII case variants. Keep `project.json`, chapter files, ordinary dotfiles and Git-ignored names eligible. The tests reserve `.wide-private` for synthetic database files and their journals. This does not choose a database location or exclude every user database or lock file.

The generator records eligible path spellings and parent identities. The table includes negative test entries for links and special files. The worker rejects unrecognized spellings before lookup. This prevents a filesystem alias from selecting a reserved entry without requiring per-read directory enumeration. It also means newly created names are not discoverable in this test. The table cannot authorize an operation or replace live checks. Production needs an alias-safe policy for arbitrary names shared with [index discovery](file-index-plan.md#subscriptions). The [desktop writer](../../src-tauri/src/local_project/storage.rs) still restricts root and chapter entries. Do not loosen it to admit test data.

### R3. Check the path again before delivery

1. The owner reserves 16 MiB before disk access. The 30-second deadline starts at admission. The owner polls a test clock and signals stops to the blocking worker. The owner dispatches work only after activation confirmation. The worker checks for stops between path components and 8 KiB chunks. The owner rechecks authority before delivery and retains capacity through cleanup. These tests do not measure real timer scheduling.
2. Open one component at a time without following links. Verify each directory identity. Reject links even when their targets are internal. Check the final entry before opening and validate the opened handle before reading. Require a regular file with exactly one link. Never infer a safe count from missing metadata. Reject prohibited entries with `unsupported-entry`. Use `io` for an unexpected inspection failure. Never return raw paths or OS errors.
3. Read through one handle in bounded chunks. Reject an oversized initial file. Check for growth without allocating a second full buffer. Compare file identity, size, modification and change times, link count and bytes read. Walk again from the trusted parent without following links. Verify that the root, parents and final path still identify the same objects. Do not read replacement bytes. Return `file-changed` for detected disappearance, substitution or modification after a valid initial observation. A stopped request cannot deliver bytes. Never retry automatically or return partial data.
4. The tests cover binary and empty files, the size boundary, hidden names, malformed paths, links, directories and a Unix named pipe. They pause the worker after one chunk to change files or directories, cancel a read, expire its deadline, close the opening or revoke access. They check the exact error instead of accepting partial bytes. Wrong-opening and list-only requests fail before worker dispatch.

These checks detect observed changes, not every race. A file can change after the final check. Do not lock writer files or promise a snapshot. Review results before expanding the fixture to packaged disk reads or connecting a real project.

## Implementation and verification gates

The [Stage 5A implementation](content-permission-compatibility.md) adds only the content pair. [Stage 5B](content-authorization-review.md) supports all four requirements in both registry readers. It tests live authorization without enabling desktop access.

- **Catalog changes:** the [parser](../../src-tauri/src/plugin_manifest/parse.rs) currently caps each permission list at four. The [registry model](../../src-tauri/src/plugin_registry/model.rs) and [schema checks](../../src-tauri/src/plugin_registry/schema/mod.rs) recognize the same four pairs in schema 3. Review list limits, compatibility and a forward migration together before adding pairs. Never reinterpret saved file grants as history grants.
- **Existing tests:** [manifest tests](../../src-tauri/src/plugin_manifest/parse_tests.rs) cover exact pairs, inheritance and invalid scopes. [Registry tests](../../src-tauri/src/plugin_registry/store/tests.rs) cover denial precedence, Trust mode, atomic reviews and dropped approvals. These are not live enforcement tests.
- **Rust integration tests:** the [in-memory read fixture](native-ipc-review.md#in-memory-read-fixture) checks failed setup, permission denial, overload and revocation during work. Test actual callers, failed saves and target access when connecting real services.
- **Service tests:** exercise list-only and read-only access independently. Verify reserved storage stays hidden after an index refresh. Check credential-bearing URLs, historical reads without navigation, stale checkpoint and restore targets, namespace isolation and retry after a partial save.
- **Packaged tests:** attempt direct IPC from the workspace, management and unrelated windows. Check built-in routes, retained handles after reopening, and confirmation after a reviewed target changes. Browser mocks cannot establish these guarantees.
