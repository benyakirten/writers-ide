# Durable choices for bundled plugins: planning review

## Status and goal

**Storage-and-identity direction approved; detailed contracts and implementation remain unapproved.** The owner approved using the existing registry, explicit bundled identities without fabricated artifacts, one-time defaults with preserved choices, and continued production startup/qualification gates. The current application uses the [approved session-only design](enablement-application-review.md). Editor integration and Basic Menu start Enabled on each document reload. The goal of this proposed next slice is to preserve their choices across application restarts.

This proposal does not enable external packages, native plugin services or installation. It does not authorize a second preferences store or bypass the registry publication gate. The [plugin changelog](change-log.md#durable-bundled-plugin-planning) records planning status and validation.

## Current implementation and the missing connection

The browser owns `BundledApplicationSession`. It creates a fixed catalog, an in-memory choice source and a coordinator. The application route acquires a session lease when the workspace mounts. The editor, document and history remain application-owned.

The Rust registry already stores application choices and offers coherent reads and atomic writes. However, its enablement reads select accepted package artifacts. Its write targets require an exact selected artifact and its component declaration. Bundled static imports have neither accepted artifacts nor verified package-file provenance. They cannot use those APIs unchanged.

The underlying `component_enablement_defaults` table references stable component identities rather than artifacts. Reusing those rows may avoid a separate choice table. Native code still needs a trusted way to register and validate bundled identities. Artifact acceptance currently creates the stable package/component rows. A row with a matching name is not proof of bundled catalog membership.

The production Rust entry point has no registry lifecycle owner or enablement IPC. Opening an existing selected database is implemented internally. Production first creation and generation publication remain blocked because no platform/storage configuration is qualified. This is separate from the ordinary SQLite transaction contract.

## Decision 1: approved storage direction

Add explicit internal bundled operations in the existing registry. This keeps plugin choices under one storage owner and reuses its transaction, revision and recovery contracts. It still requires bundled identity registration and validation. It does not resolve production first-run publication. Reuse existing choice rows if the identity review supports it. Keep installed-package APIs strict. Do not fabricate artifacts, fingerprints or accepted installations for bundled code.

A schema change is not yet selected. The implementation review must check identity ownership and strict validation before choosing between compiled catalog rules and additional persisted metadata. Any required schema change must use the ordered migrations and update initialization, bounds, backup, restore and expected-schema validation together.

## Decision 2: identity and default semantics

**Approved direction:** recognize bundled identities explicitly, initialize the existing defaults once and preserve saved choices. The following policy details describe that direction. Exact catalog representation, ownership enforcement and initialization mechanisms still need review:

- Rust recognizes only the two compiled application-scoped identities. The renderer cannot register arbitrary bundled identities through IPC.
- The frontend and native owner must agree on an explicit application catalog identity before activation or management. Package names and the current `0.1.0` labels alone do not prove that agreement.
- Reserve these identities for bundled implementations in this slice. Reject conflicting installed ownership rather than silently replacing an implementation or transferring permissions.
- On first successful configuration, initialize both missing choices to Enabled in one transaction. Preserve every saved explicit choice on subsequent startup.
- A missing choice after successful initialization is not permission to silently re-enable a feature. Define and test the initialization marker or equivalent invariant before implementation.
- Retain saved choices through application updates when the supported identities and scope remain unchanged. Do not key preferences by the application release number.
- Adding, removing, externally replacing or changing the scope of a bundled component requires a later catalog-transition contract. Unknown catalog state must not be guessed or reset.

This approval is not inherited from artifact selection or scope review. It is a separate approval of the bundled storage-and-identity direction. The exact catalog representation and initialization invariant still need approval before coding.

## Decision 3: native ownership and live execution

**Recommended direction:** one native application owner controls registry access and management writes. A browser workspace continues to own its component host, activations and editor. The manager receives reviewed operations, not a raw database setter.

The current bundled manager shares the workspace document. Unlike the isolated native fixture, it is not a separate plugin-free manager WebView. The production caller boundary therefore needs its own explicit review. Existing fixture broker code is useful implementation evidence, not permission to copy its caller assumptions.

The detailed contract review must specify:

1. Which actual workspace documents may attach and issue management requests. Frontend labels or a supplied window ID cannot establish authority.
2. Whether this delivery enforces one managed workspace or coordinates several. The browser singleton prevents overlap only within one document; it is not an application-wide lock.
3. Who captures authoritative runtime observations, computes the review and authorizes execution. The existing native-owned management direction should be preserved unless a different boundary is explicitly approved.
4. How a confirmed review binds the native service, catalog, durable revision, workspace lifetime and live generation. Do not hold a database transaction while a user reads a dialog.
5. How all live writers invalidate reviews and distribute committed state. A shared revision alone is not a notification mechanism.
6. How startup obtains saved intent before managed feature activation. Avoid briefly activating a feature that was saved Disabled.
7. How shutdown closes admission, drains admitted saves, stops consumers before providers and awaits registry shutdown. Failed cleanup must remain owned.

The durable revision must retain its full range across IPC as a canonical string. Native stamps remain native-owned. Do not substitute the session source's JavaScript number or association string for a native stamp.

## Behavior to preserve and failure decisions to settle

The first durable delivery should preserve the current dependency and editor behavior. Disabling Editor integration keeps Basic Menu's Enabled intent but stops its activation. Re-enabling a healthy provider can restore the menu. Disabling either feature must not destroy the document, selection or undo history. Formatting shortcuts remain Basic Menu-owned.

A confirmed database commit means choices were saved, not that activation succeeded. Show durable and runtime outcomes separately. Setup exceptions require explicit Retry. Conflicts require renewed acquisition and review. An uncertain write must never be replayed automatically or presented as a confirmed rollback.

**Recommended failure policy:** if durable state cannot be acquired safely, keep the app-owned editor available but withhold managed feature startup and management writes. Explain the failure. Do not silently reset choices, create another store or switch to session-only edits. This policy changes feature availability during storage failure and needs owner approval. An explicit temporary-session mode is an alternative, but would require separate rules to prevent confusing temporary and durable state.

Keep the routine-confirmation checkbox session-only unless separately approved. It is a UI preference, not an enablement choice. The persisted Automatic/Manual blocked-activation policy is separate. A later delivery review must decide when its real management toggle and runtime distribution ship; session-only fixed Automatic behavior does not complete that requirement. Command-resource settings remain a separate integration item and must not become an independent writer that bypasses review invalidation.

## Delivery sequence and approval checkpoints

1. **Storage and identity direction — approved.** Use the existing registry with explicit bundled identities, one-time defaults and preserved choices. Detailed bundled versus installed ownership enforcement, catalog agreement and initialization representation remain part of the next contract review.
2. **Approve a bounded internal native model slice.** Specify exact operation shapes, catalog representation, schema impact, transaction outcomes and budgets. Test against explicitly owned disposable databases. Do not wire normal startup or use fixture seeding as a production path.
3. **Review the production lifecycle and management protocol.** Settle decision 3, the failure policy, transport limits, multi-window admission and policy/settings scope. Reuse existing planner/coordinator semantics rather than inventing a second activation algorithm.
4. **Complete storage qualification and startup prerequisites.** Obtain the evidence required by the existing publication contract before enabling first-run persistence. Windows work remains deferred but required; no platform is currently qualified.
5. **Implement and verify the real application integration after approval.** Read saved choices before activation, retain reviewed management and test restart behavior in packaged applications. Updating the session-only notice is part of this delivery, not planning.

Steps 2 and 3 can advance internally while qualification is incomplete if their specific contracts are approved. They must not be presented as shipped durable preferences. If the priority is immediate cross-platform persistence instead, the owner must explicitly review a different storage architecture and its guarantees before implementation.

## Acceptance plan

These are proposed checks, not results from this planning pass:

- Fresh configuration establishes both defaults atomically. Reopening preserves explicit Disabled choices and performs no default overwrite.
- A saved provider disable preserves dependent intent across restart. The menu remains blocked until its provider becomes available.
- Malformed, missing, mismatched and conflicting catalog state refuses safely. No fabricated artifact or permission record is created.
- Stale service, revision and live-generation reviews reject, including changes away and back. Maximum revision values survive transport without precision loss.
- A late invalid edit rolls back the entire batch. Confirmed commits, conflicts, rollback, transaction uncertainty and completion uncertainty remain distinct.
- Startup does not activate saved-Disabled features. Save or runtime failures preserve the document and honest result reporting.
- Shutdown and replacement do not overlap owners or lose admitted work. Additional windows are either correctly coordinated or explicitly refused under the approved contract.
- Browser tests retain typing, formatting, placement, shortcut and undo assertions. Packaged restart tests establish persistence on qualified configurations.
- Unsupported storage is refused without deleting or replacing user state. Qualification evidence remains separate from unit, browser and process-restart tests.

## Source and contract entry points

- [`bundled-application-session.ts`](../../src/lib/plugins/bundled-application-session.ts), [`bundled-session-source.ts`](../../src/lib/plugins/bundled-session-source.ts) and [`bundled-catalog.ts`](../../src/lib/plugins/bundled-catalog.ts): current frontend ownership, memory choices and catalog.
- [`enablement_model.rs`](../../src-tauri/src/plugin_registry/enablement_model.rs), [`store/enablement.rs`](../../src-tauri/src/plugin_registry/store/enablement.rs) and [`store/decisions.rs`](../../src-tauri/src/plugin_registry/store/decisions.rs): current artifact-targeted native operations.
- [`20261205122619_create_registry.sql`](../../src-tauri/src/plugin_registry/migrations/20261205122619_create_registry.sql): stable identities, artifact declarations and choice tables.
- [`src-tauri/src/lib.rs`](../../src-tauri/src/lib.rs): current native startup; no registry owner is connected.
- [Native consistency contract](enablement-persistence-review.md): coherent reads, selected-artifact batches, revisions and uncertainty.
- [Native fixture review](enablement-native-review.md): tested broker, capture and live-coordination boundaries; not production caller approval.
- [Publication qualification](registry-publication-investigation.md#approved-platform-and-storage-contract): first-run publication requirements that this proposal leaves unchanged.
