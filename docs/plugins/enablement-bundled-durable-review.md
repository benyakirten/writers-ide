# Durable choices for bundled plugins: internal storage and integration review

## Status and goal

**Owner-approved N1–N6; implemented internally on this branch.** The owner approved using the existing registry, explicit bundled identities without fabricated artifacts, one-time defaults with preserved choices, and continued production startup/qualification gates. The current application uses the [approved session-only design](enablement-application-review.md). Editor integration and Basic Menu start Enabled on each document reload. The remaining application integration goal is to preserve their choices across application restarts. Native storage is implemented, but it is not yet connected to that application session.

This internal implementation does not enable external packages, native plugin services or installation. It does not authorize a second preferences store or bypass the registry publication gate. The [plugin changelog](change-log.md#durable-bundled-plugin-planning) records planning status and validation.

## Current implementation and the missing connection

The browser owns `BundledApplicationSession`. It creates a fixed catalog, an in-memory choice source and a coordinator. The application route acquires a session lease when the workspace mounts. The editor, document and history remain application-owned.

The Rust registry already stores application choices and offers coherent reads and atomic writes. However, its enablement reads select accepted package artifacts. Its write targets require an exact selected artifact and its component declaration. Bundled static imports have neither accepted artifacts nor verified package-file provenance. They cannot use those APIs unchanged.

The existing `component_enablement_defaults` table holds bundled choices against stable component identities. `bundled_catalog_state` records exact ownership and completed initialization. The private ensure operation creates these identities without artifact acceptance. Installed-package operations remain artifact-targeted. A matching name alone never establishes bundled ownership.

The production Rust entry point has no registry lifecycle owner or enablement IPC. Opening an existing selected database is implemented internally. Production first creation and generation publication remain blocked because no platform/storage configuration is qualified. This is separate from the ordinary SQLite transaction contract.

## Decision 1: approved storage direction

Add explicit internal bundled operations in the existing registry. This keeps plugin choices under one storage owner and reuses its transaction, revision and recovery contracts. Bundled identity registration and validation are implemented under N1–N6. It does not resolve production first-run publication. Reuse the existing choice rows. Keep installed-package APIs strict. Do not fabricate artifacts, fingerprints or accepted installations for bundled code.

The owner also approved persisted bundled ownership and initialization metadata, reuse of the existing choice rows, and separate initialize/read/atomic-write responsibilities. Initialization must reject conflicting ownership and must not repair missing post-initialization choices. The owner approved the exact fields, signatures, no-op revision behavior and schema-2 upgrade policy below, including their bounded internal implementation. The schema change must use ordered migrations and update initialization, bounds, backup, restore and expected-schema validation together.

## Decision 2: identity and default semantics

**Approved direction:** recognize bundled identities explicitly, initialize the existing defaults once and preserve saved choices. The following policy details describe that direction. The native representation, ownership enforcement and initialization mechanisms are implemented as specified below. Frontend/native agreement remains a later integration contract:

- Rust recognizes only the two compiled application-scoped identities. The renderer cannot register arbitrary bundled identities through IPC.
- The frontend and native owner must agree on an explicit application catalog identity before activation or management. Package names and the current `0.1.0` labels alone do not prove that agreement.
- Reserve these identities for bundled implementations in this slice. Reject conflicting installed ownership rather than silently replacing an implementation or transferring permissions.
- On first successful configuration, initialize both missing choices to Enabled in one transaction. Preserve every saved explicit choice on subsequent startup.
- A missing choice after successful initialization is invalid state. The ownership singleton records successful initialization; validation never recreates a missing choice.
- Retain saved choices through application updates when the supported identities and scope remain unchanged. Do not key preferences by the application release number.
- Adding, removing, externally replacing or changing the scope of a bundled component requires a later catalog-transition contract. Unknown catalog state must not be guessed or reset.

This approval is not inherited from artifact selection or scope review. It is a separate approval of the bundled storage-and-identity direction. The persisted-metadata approach and atomic initialization semantics are approved. N1–N6 are approved and implemented internally. Production caller and live-execution contracts remain unapproved.

## Detailed native storage contract: approved and implemented

These APIs are private Rust methods on `RegistryHandle`, not Tauri commands. A trusted native caller first obtains an already-ready registry session with explicit limits and positive queue/observer capacities through the [owned opening contract](registry-implementation-review.md#application-lifecycle-owner). It retains the lifecycle owner and awaits shutdown. The SQLite worker executes the operations. Tests use disposable databases; normal application startup obtains no registry and calls none of these methods.

### N1. One fixed catalog and explicit ownership record

Use a compiled native enum `BundledComponent` with exactly `EditorIntegration` and `BasicMenu`. Map these variants to `@writers-ide/word-processing` / `editor` and `@writers-ide/basic-menu` / `toolbar`. Both are application-scoped and have no native requirements. Callers cannot supply arbitrary catalog declarations or override default values.

Use the exact catalog identity `writers-ide.bundled/1`. This identifies the supported structural contract, not an application release, artifact fingerprint or authentication credential. Preserve it across application updates that retain this contract. Frontend/native catalog agreement still needs a later integration contract; this string alone does not prove agreement.

The strict `bundled_catalog_state` table has these fields:

| Field                 | Constraint and meaning                                                                                              |
| --------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `singleton`           | Primary key; only value `1`.                                                                                        |
| `catalog_id`          | Nonempty text. Rust accepts only the supported catalog identity. Unknown values require recovery rather than reset. |
| `editor_component_id` | Required unique foreign key to `components(id)`, with restricted deletion.                                          |
| `menu_component_id`   | Required unique foreign key to `components(id)`, with restricted deletion; must differ from the editor key.         |

One row records both initialization and exact bundled membership. A per-component membership table is unnecessary for this fixed two-component slice. Generalizing the catalog later requires a separately reviewed schema/transition design.

Domain validation must check that both references resolve to the exact compiled package/local-component pairs and that both existing `component_enablement_defaults` rows are present. Reject extra components in either reserved package, installed version history/artifacts/installation state for those packages, and project overrides or scope/permission records for these bundled components. Do not create installed scope acknowledgements or permission records to make bundled components runnable.

Reserve the two package identities even before bundled initialization. Artifact acceptance must reject either reserved package. Audit other mutation paths so they cannot attach installed state, remove bundled membership or mutate its choices through an unrelated setter. Generic installed-package listing/read APIs retain their selected-artifact meaning; bundled state uses its own read.

### N2. Initialization and read operations

Call `handle.ensure_bundled_configuration().await` to obtain `Result<BundledConfigurationResult>`. The result owns `initialized: bool` and a complete `snapshot: BundledChoicesSnapshot`.

With no catalog row and no reserved package records, create both package/component identity pairs, both Enabled choices and the catalog row in one transaction. If either reserved package already exists without the catalog row, reject with `Conflict`; do not adopt those rows or reinterpret their history. If the catalog row exists, validate its complete state and preserve both choices. Missing choices or mismatched membership return `RecoveryRequired`, not automatic repair.

Treat ensure as an ordinary mutation request: every successful call, including validation of an existing configuration, advances the shared enablement revision once. It uses the existing transaction boundary and checked increment. `initialized` reports whether this call created the configuration, not whether its revision advanced. This preserves the registry's accepted-no-op rule; a future startup owner should call ensure before admitting management reviews.

Call `handle.read_bundled_choices().await` to obtain `Result<Option<BundledChoicesSnapshot>>`. A pristine unconfigured bundled catalog returns `None`. Conflicting reserved records or invalid initialized state return an error. Read both choices and their service-bound stamp together in one read transaction. Reads never initialize or advance the revision.

`BundledChoicesSnapshot` owns `namespace: [u8; 16]`, `catalog: BundledCatalogId`, `stamp: EnablementStamp`, `editor_enabled: bool` and `menu_enabled: bool`. `BundledCatalogId` has one supported variant for this slice, mapped to the persisted catalog identity above. It is not a caller-created artifact ID. Fixed fields avoid partial or duplicated snapshot rows.

### N3. Atomic choice updates

Call `handle.apply_bundled_choice_batch(stamp, edits).await` with an owned `EnablementStamp` and `Vec<BundledChoiceEdit>` to obtain `Result<BundledChoiceBatchResult>`. Each edit owns `component: BundledComponent`, `expected: bool` and `enabled: bool`. The result owns the new `stamp` and the submitted `edits`, retaining their original expected values. It is a confirmed save result, not a fresh snapshot or runtime result.

Require one or two edits, with no duplicate component. Reject an empty, duplicate or oversized batch before worker admission where possible, and validate again at the storage boundary. Reject unavailable services through existing lifecycle rules. Within one transaction, check the original stamp association/revision, complete supported bundled configuration and every expected value before changing either choice. A stale stamp or expected value returns `Conflict`. Unconfigured state also conflicts. Invalid persisted state returns `RecoveryRequired`.

Apply all changes or none. Recheck whole-registry bounds and advance the shared enablement revision once, including accepted no-op edits. Shared revision exhaustion returns `LimitExceeded` with no changes. Installed-artifact, resource-setting and other successful ordinary mutations continue to invalidate old bundled stamps through the existing shared revision.

This operation does not compute dependency consent or enable a provider implicitly. A later reviewed management owner must supply the complete authorized batch. It grants no native authority and starts no components.

### N4. Bounds and outcomes

The bundled population is exactly two packages and two components when configured, one catalog-state row, two application-choice rows and at most two edits per batch. These rows and stored catalog text count toward the existing whole-registry row/payload limits. Charge persisted text lengths before decoding or copying them. Validate exact membership rather than allocating arbitrary stored collections. Do not copy the fixture's four-package/eight-component caps as production defaults.

Reuse `EnablementStamp`, `EnablementRevision`, `RegistryError` and existing worker transaction/completion handling. `InvalidInput` covers malformed batches. `Conflict` covers stale reviews or conflicting preexisting identity ownership. `RecoveryRequired` covers unsupported or internally inconsistent persisted bundled state. Preserve transaction versus completion uncertainty at the origin. Admission limits and shutdown behavior remain the existing registry service contracts; no new background owner or unbounded queue is introduced.

### N5. Schema evolution, backup and restore

The unchanged schema-1 SQL is followed by `20261206065512_add_bundled_catalog_state.sql`, which adds schema 2. Fresh creation executes both migrations. The schema migration creates the metadata table but does not configure the bundled catalog or insert feature defaults. Explicit ensure performs that later operation.

Support schema-1 to schema-2 upgrade only through the existing backed-up upgrade path. Validate the recognized source before mutation, preserve the required non-overwriting SQLite-aware backup, apply transactional schema changes, and validate the target before readiness. Ordinary opening must not silently upgrade. A valid unconfigured schema-2 registry is allowed. Unknown versions remain refused without reset. This is a new supported compatibility step, not permission to open arbitrary older databases.

Current-schema backup/restore preserves the ownership row and both choices. Retain the existing namespace, allocation, Secure-mode and recovered-approval rules. Do not broaden restore to older-schema backups in this slice. Old binaries must reject schema 2 rather than discard its metadata. This expands migration/validation coverage but does not enable generation publication or production startup.

### N6. Internal acceptance and exclusions

The owner approved N1–N6 together and authorized their internal implementation. Native regression coverage includes fresh ensure, repeated ensure, reopen, all choice combinations, missing membership/choices, foreign identity references, conflicting installation history, reserved-name artifact rejection and bypass setter attempts. Coverage also includes exact and excessive batch sizes, late edit failure, stale/foreign stamps, no-op revisions, revision exhaustion, bounded validation, rollback, caller abandonment and uncertainty. Migration tests cover schema-1 backup/upgrade, fresh schema-2 equivalence, current-schema restore preservation and old/unknown-version refusal.

Use existing test-owned registry opening and bounded worker infrastructure. Add no production startup, IPC, frontend adapter, native planner change, policy toggle or external loading. Production lifecycle, management authority, multi-window behavior and user-facing failure policy remain a separate review. Approval covers this internal native storage implementation and its tests only. It does not approve the separate production lifecycle or user-facing failure policy.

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

1. **Storage and identity direction — approved.** Use the existing registry with explicit bundled identities, one-time defaults and preserved choices. Persisted ownership/initialization metadata, existing choice rows and separate initialize/read/atomic-write responsibilities are also approved. The exact N1–N6 contract is approved and implemented internally.
2. **Bounded internal native model slice — approved and implemented.** N1–N6 specify the operation shapes, catalog representation, schema impact, transaction outcomes and budgets. Native tests use explicitly owned disposable databases. Do not wire normal startup or use fixture seeding as a production path.
3. **Review the production lifecycle and management protocol.** Settle decision 3, the failure policy, transport limits, multi-window admission and policy/settings scope. Reuse existing planner/coordinator semantics rather than inventing a second activation algorithm.
4. **Complete storage qualification and startup prerequisites.** Obtain the evidence required by the existing publication contract before enabling first-run persistence. Windows work remains deferred but required; no platform is currently qualified.
5. **Implement and verify the real application integration after approval.** Read saved choices before activation, retain reviewed management and test restart behavior in packaged applications. Updating the session-only notice is part of this delivery, not planning.

Steps 2 and 3 can advance internally while qualification is incomplete if their specific contracts are approved. They must not be presented as shipped durable preferences. If the priority is immediate cross-platform persistence instead, the owner must explicitly review a different storage architecture and its guarantees before implementation.

## Acceptance plan

These requirements cover both the implemented storage slice and future application integration. Passing native tests does not establish live-management or packaged restart behavior. See the [cumulative validation record](change-log.md#durable-bundled-plugin-planning) for verified results:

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

- [`bundled_model.rs`](../../src-tauri/src/plugin_registry/bundled_model.rs), [`store/bundled.rs`](../../src-tauri/src/plugin_registry/store/bundled.rs) and [`store/bundled_tests.rs`](../../src-tauri/src/plugin_registry/store/bundled_tests.rs): fixed native catalog, operations and storage regressions.
- [`worker/mod.rs`](../../src-tauri/src/plugin_registry/worker/mod.rs) and [`worker/bundled_tests.rs`](../../src-tauri/src/plugin_registry/worker/bundled_tests.rs): async admission, draining and uncertainty regressions.
- [`20261206065512_add_bundled_catalog_state.sql`](../../src-tauri/src/plugin_registry/migrations/20261206065512_add_bundled_catalog_state.sql), [`migrations/schema2_tests.rs`](../../src-tauri/src/plugin_registry/migrations/schema2_tests.rs) and [`recovery/bundled_backup_tests.rs`](../../src-tauri/src/plugin_registry/recovery/bundled_backup_tests.rs): schema evolution, validation and backup regressions.

- [`bundled-application-session.ts`](../../src/lib/plugins/bundled-application-session.ts), [`bundled-session-source.ts`](../../src/lib/plugins/bundled-session-source.ts) and [`bundled-catalog.ts`](../../src/lib/plugins/bundled-catalog.ts): current frontend ownership, memory choices and catalog.
- [`enablement_model.rs`](../../src-tauri/src/plugin_registry/enablement_model.rs), [`store/enablement.rs`](../../src-tauri/src/plugin_registry/store/enablement.rs) and [`store/decisions.rs`](../../src-tauri/src/plugin_registry/store/decisions.rs): current artifact-targeted native operations.
- [`20261205122619_create_registry.sql`](../../src-tauri/src/plugin_registry/migrations/20261205122619_create_registry.sql): stable identities, artifact declarations and choice tables.
- [`src-tauri/src/lib.rs`](../../src-tauri/src/lib.rs): current native startup; no registry owner is connected.
- [Native consistency contract](enablement-persistence-review.md): coherent reads, selected-artifact batches, revisions and uncertainty.
- [Native fixture review](enablement-native-review.md): tested broker, capture and live-coordination boundaries; not production caller approval.
- [Publication qualification](registry-publication-investigation.md#approved-platform-and-storage-contract): first-run publication requirements that this implementation leaves unchanged.
