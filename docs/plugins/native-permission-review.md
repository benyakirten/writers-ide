# Native permissions and authorization review

**Status:** the manifest parser and internal registry recognize three permission pairs. The [native SDK](../../packages-js/plugins/native.ts) defines TypeScript contracts. The normal application does not enforce live plugin grants or supply these services. The owner approved decisions A–D below. The four history pairs and four metadata pairs are not implemented. Do not declare them in a manifest yet.

A permission pairs an **operation** with a **resource**. The resource describes what the operation can act on. Approval coverage answers a different question: which registered projects the decision covers. An activation is one running instance of a component. Even an approval covering every project does not let that instance switch to another project opening.

## Approved initial catalog

| Operation            | Resource     | Component scope        | What the writer authorizes                                                                                                    | What it does not authorize                                                  |
| -------------------- | ------------ | ---------------------- | ----------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| `project.files.list` | `project`    | Project                | See indexed names, kinds, sizes, modification times, index status and change notices. Names alone may reveal research topics. | File contents, raw events, rescans or SQL.                                  |
| `project.files.read` | `project`    | Project                | Read saved bytes at a known project-relative path. This may include unpublished research files.                               | Enumeration, unsaved editor state or writes.                                |
| `external.open`      | `http-https` | Project or application | Ask the operating system to open a browser link. The URL may contain data sent to the destination.                            | Local paths, other schemes, embedded credentials or access to the response. |

The host calls `activate(context)` when starting a frontend component. The planned methods on `context.native` are `projectFiles.queryIndex` and `subscribeIndex` for listing, `projectFiles.read` for saved bytes and `externalLinks.open` for links. Unavailable groups are `null`. A non-null group never grants all its methods. Calls do not open a permission prompt. A browser's ordinary `fetch` is not the native link service.

[Indexed queries](file-index-plan.md) return at most 256 entries per page. Revalidate the opening, query and grant on every page and notification. [Saved reads](context.md#saved-project-file-reads) validate the live handle rather than trusting the index. Validate the link in Rust and recheck authority immediately before OS handoff. Success means the OS accepted it, not that a page loaded. See [failure codes and resource rules](package-api-proposal.md#native-failures-and-proposed-resource-rules) for approved limits and proposed measurement defaults.

## How Rust decides

These rules summarize the [approved consent policy](implementation-plan.md#permissions-and-acknowledgement) and [activation lifecycle](implementation-plan.md#native-request-attribution-and-authorization). Declaration validation and stored decision evaluation exist internally. The [isolated Rust checks](#isolated-rust-permission-checks) use registry types and test inputs. The app does not supply live decisions.

1. **Determine requirements.** Take the union of package and component declarations. Do not inherit sibling permissions. Reject application components that inherit project file requirements. Every effective requirement is mandatory. Enablement, a provider connection and a project reference are not grants.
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

The workspace runs three rounds. The first has only `project.files.read` and must not subscribe. The second has only `project.files.list` and must not read bytes. It receives synthetic statuses through [bounded index delivery](native-ipc-review.md#bounded-index-delivery). Rust rechecks the document, activation, opening and list grant before returning a status. A delivery ID grants no access. The third round returns to read-only access and checks that reload removed the previous subscription.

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

## Implementation and verification gates

- **Catalog changes:** the [parser](../../src-tauri/src/plugin_manifest/parse.rs) currently caps each permission list at three. The [registry model](../../src-tauri/src/plugin_registry/model.rs) and [schema checks](../../src-tauri/src/plugin_registry/schema/mod.rs) also recognize only the initial pairs. Review list limits, compatibility and a forward migration together before adding pairs. Never reinterpret saved file grants as history grants.
- **Existing tests:** [manifest tests](../../src-tauri/src/plugin_manifest/parse_tests.rs) cover exact pairs, inheritance and invalid scopes. [Registry tests](../../src-tauri/src/plugin_registry/store/tests.rs) cover denial precedence, Trust mode, atomic reviews and dropped approvals. These are not live enforcement tests.
- **Rust integration tests:** the [in-memory read fixture](native-ipc-review.md#in-memory-read-fixture) checks failed setup, permission denial, overload and revocation during work. Test actual callers, failed saves and target access when connecting real services.
- **Service tests:** exercise list-only and read-only access independently. Verify reserved storage stays hidden after an index refresh. Check credential-bearing URLs, historical reads without navigation, stale checkpoint and restore targets, namespace isolation and retry after a partial save.
- **Packaged tests:** attempt direct IPC from the workspace, management and unrelated windows. Check built-in routes, retained handles after reopening, and confirmation after a reviewed target changes. Browser mocks cannot establish these guarantees.
