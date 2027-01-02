# Enablement registry consistency and policy persistence

## Status and scope

**Owner-approved S1–S6; implemented internally.** The owner approved all six decisions and their bounded implementation after the [planner-only stage](enablement-plan.md). Its P1–P7 remain approved. This guide describes the private Rust storage contract. Earlier native and unit validation is recorded in the [cumulative record](change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning). Current T1–T2 results and incomplete broader runs are recorded in the [bundled validation entry](change-log.md#durable-bundled-plugin-planning).

The existing planner previews choices and runtime impact from complete fixture inputs. The registry already stores component choices, project overrides, permission decisions and scope reviews. It now supplies one coherent enablement read, a revision covering those facts, an atomic multi-choice save and persisted automatic/manual retry policy.

This stage adds private Rust registry operations and tests. It does not connect them to the TypeScript planner, expose IPC, import plugins, execute lifecycle callbacks or change normal startup. Live review, window coordination, policy distribution and production integration remain later work.

## Internal Rust caller setup and owned results

These APIs are `pub(crate)` host operations. They are not Tauri commands, frontend adapters or plugin SDK methods. Trusted application Rust code must first obtain a ready `RegistrySession` through the [owned opening contract](registry-implementation-review.md#application-lifecycle-owner). Supply a `LocationLease`, an existing selected current-schema database, finite `RegistryLimits` and `RegistryCapacity::with_observers(queue, lifecycle_reader_cap, validity_reader_cap)` with all three caps positive. Unleased create/open helpers are test-only. The application keeps the lifecycle owner, shares the cloneable `RegistryHandle`, and awaits owner shutdown before tearing down its runtime. Enablement adds no coordinator task, subscription or additional owner.

For installed-artifact edits, call `handle.read_enablement().await` before preparing edits. The returned `EnablementSnapshot` owns all its strings, vectors and records. The read transaction has ended before delivery. It is not a cursor, live view or frozen TypeScript planner input. It may already be stale when received.

| Record                          | Fields and meaning                                                                                                                                                                                                                         |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `EnablementSnapshot`            | `namespace: [u8; 16]`, `stamp`, `packages`, `projects`, `permission_mode`, `blocked_activation_policy`.                                                                                                                                    |
| `EnablementPackage`             | `canonical_id`, `artifact: ArtifactFacts`, `components`. Artifact facts contain `package: PackageId`, `id: ArtifactId`, full `version` and 32-byte `fingerprint`.                                                                          |
| `EnablementComponent`           | `id`, `local_id`, `scope`, effective `requirements`, raw `application_choice`, expanded `project_overrides`, optional `baseline`, derived `blocker`, matching `acknowledgement` and explicit `decisions`. S1 defines their coverage rules. |
| `EnablementProject`             | Internal `id: ProjectId`, namespace-bound `public_id: PublicProjectId` and `display_name`. No native path or live opening reference.                                                                                                       |
| `EnablementOverride`            | `project: ProjectId`, raw `enabled: Option<bool>`. Only project-scoped components have expanded rows.                                                                                                                                      |
| `EnablementEdit`                | `package: PackageId`, `target: ArtifactId`, `component: ComponentId`, `project: Option<ProjectId>`, `expected: Option<bool>`, `enabled: Option<bool>`. Use identities and raw before-values from the acquired snapshot.                    |
| `EnablementBatchResult`         | New committed `stamp` and `edits`, preserving the submitted edit records, including their original `expected` values. It is not a fresh snapshot or runtime outcome.                                                                       |
| `BlockedActivationPolicyResult` | New committed `stamp` and saved `policy`. No fresh snapshot, notification or runtime reconciliation result.                                                                                                                                |

`ScopeBaseline` contains `scope` and its independent `revision`. `ScopeBlocker` is `InitialReview` or `ScopeChange`. `ScopeAcknowledgement` contains `component`, `target_version`, `target_scope` and optional expected `baseline`. These are scope-review records, not the shared enablement stamp.

`PermissionDecision` contains `key` (component, permission and coverage), optional active `approval`, `denied`, and optional `recovered` explicit/automatic approval flags. A record can report both approval and denial; denial wins when evaluating coverage. Recovered flags are inactive evidence. The projection does not issue credentials.

Raw choices are scope-dependent. Do not convert missing application choices to false or project inheritance to an effective boolean before constructing `expected`:

| Location                                             | `None`                                                  | `Some(true)`     | `Some(false)`     |
| ---------------------------------------------------- | ------------------------------------------------------- | ---------------- | ----------------- |
| `application_choice`, or edit with `project: None`   | Unconfigured before-value; invalid as desired `enabled` | Explicit Enabled | Explicit Disabled |
| Override `enabled`, or edit with `project: Some(id)` | Inherit; desired `None` deletes the override            | Explicit Enabled | Explicit Disabled |

Both project and application components can have an application choice. Only project components accept project overrides. `expected` always compares the raw stored choice, not inherited/effective enablement. The batch cannot clear an application choice back to Unconfigured.

Submit a nonempty owned `Vec<EnablementEdit>` with `handle.apply_enablement_batch(snapshot.stamp.clone(), edits).await`. For policy, call `handle.set_blocked_activation_policy(snapshot.stamp.clone(), snapshot.blocked_activation_policy, desired).await`. Both consume their stamp argument. Cloning preserves provenance; it does not refresh the revision. After either successful write, the old snapshot stamp is stale. Use the result stamp only with independently valid expected values, or acquire a new snapshot. No method automatically refreshes a conflict.

`EnablementStamp` is cloneable native-owned provenance. Its private fields hold an `Arc<()>` association and `EnablementRevision`; checks use `Arc::ptr_eq` plus revision equality. Each fresh `Store` owns a fresh association for its service, including reopen and replacement. The stamp is not serializable or constructible by ordinary callers. `stamp.revision()` exposes the revision, not the association. `EnablementRevision` spans `0..=i64::MAX`; `value()` returns `i64`. Its serde representation is a canonical nonnegative decimal string, with no leading zeros except `"0"`. Never route it through a JavaScript number. Neither the revision nor the namespace can reconstruct a valid stamp.

A stamp comes from the exact store executing the read or write. Do not obtain another handle's current service identity after an await and attach it to an older result. Historical reads retain their original association. A replacement service rejects them even if namespace and revision match. See S6 for admitted writes, shutdown and unknown outcomes.

## Why another consistency contract is needed

`package_details` and `project_details` each use a transaction. Calling them separately can combine facts from different database states. The existing single-choice setter checks an installation snapshot and an expected old value. Choice and permission writes do not advance installation revision. A choice can therefore change away and back without invalidating an earlier expected boolean.

A database commit cannot be atomic with JavaScript activation or with window creation and closure. This stage must return a coherent **durable slice**: the database facts for a later complete plan. It must not present that slice as a complete runtime snapshot or a permission credential.

## Approved and implemented contracts

### S1. Add one complete, bounded durable read

`RegistryHandle::read_enablement()` reads all selected packages and all persistent project registrations in one SQLite read transaction. Return owned data and its review stamp together. Do not compose existing per-package and per-project calls.

The [shared requirements reader](content-authorization-review.md#b1-prove-the-full-declaration-path-first) counts a pair declared by both package and component once. It accepts all four distinct catalog pairs and probes for a fifth row to detect overflow.

The projection contains:

- Registry namespace and a service-bound stamp as described in S2.
- Exact selected artifact IDs, canonical package identities, full versions and fingerprints.
- Selected component identities, scopes and effective declared native requirements already stored by the registry.
- Explicit application choices, including Unconfigured when no saved choice exists.
- All persistent project registrations, including unopened registrations. Include public identity and display name, but not native filesystem paths.
- Explicit Inherit/Enabled/Disabled values for every selected project-component/registration pair. Expand absent override rows to Inherit inside the transaction. Retained overrides for application-scoped components remain inactive.
- Scope and permission records under the exact projection rules below, plus permission mode. Missing approvals are missing coverage, not permission grants.
- The installation-wide retry policy from S4.

The registry does not store the full dependency graph. Do not synthesize one from component rows. A later adapter must obtain validated manifests and resolver output for these exact artifacts. Likewise, this read contains no windows, live openings, activation IDs, setup history or entry-availability claims.

For each selected component, return its optional scope baseline and the current `InitialReview`/`ScopeChange` blocker computed by the existing scope rule. Return an acknowledgement only if its full target version, scope and expected baseline match the selected declaration and current baseline. A staged or stale acknowledgement is not selected coverage. Selection-time application of acknowledgements remains unchanged.

For each selected component's effective native requirement, return one decision record for application coverage. For project components, also return one per supplied registration. Each record includes explicit/automatic active approval or no approval, denial, and separately labeled inactive recovered-approval flags. Empty decisions must be explicit. Recovered flags never count as approval; a matching denial overrides approval. Ignore decisions for unselected components, no-longer-required permissions and project coverage of application-scoped components in this projection. Retain their underlying records unchanged. This is policy data, not authorization or a new permission evaluator.

This internal slice enforces these approved limits:

| Quantity                              | Cap                                                 |
| ------------------------------------- | --------------------------------------------------- |
| Selected packages                     | 4                                                   |
| Selected component declarations       | 8 total                                             |
| Persistent project registrations      | 4 total, including unopened registrations           |
| Expanded project override rows        | 32                                                  |
| All returned collection rows combined | 1,024                                               |
| Aggregate returned field payload      | 2 MiB                                               |
| Choice edits in one batch             | 40: at most 8 application choices plus 32 overrides |

Existing registry text, integrity and review limits still apply. Before acquiring the slice, the read checks whole-registry population and payload bounds, then validates selected-artifact relations. Projection limits do not replace these checks. Retained unselected records and inactive overrides still count toward whole-registry limits. Use selected-row queries, not repeated full package-detail/integrity materialization. Check persisted string/blob sizes before decoding or copying their contents. Check batch item counts before expensive validation or additional copies. Check count and byte budgets while acquiring data and before allocating expanded collections. Each package, component, project, application-choice, expanded override, permission decision, requirement, baseline and acknowledgement record consumes one combined row; repeated nested records are charged separately. Charge expansions before allocation. The byte cap covers UTF-8 text, binary fields and fixed-width scalar payloads; it is not a promise about allocator overhead or a serialized IPC size. Count limits separately bound record overhead. Fetch at most the relevant cap plus one row to detect excess. Return an error rather than a partial snapshot.

These are internal test/implementation caps, not production defaults. Requiring the complete bounded population is simpler than acquiring a dependency-relevant subset. The tradeoff is explicit refusal when an installation exceeds the caps. Larger or paged coherent acquisition needs a later reviewed contract.

### S2. Add a durable revision and a separate service association

`EnablementRevision` stores one nonnegative signed-64-bit registry review revision. Keep it separate from installation, project-location, command-resource and lifecycle revisions. A ready service issues a private association identity. Every read stamp binds both association and durable revision. A stamp from another service is rejected, even when namespace and revision match.

The association is fresh for each ready service lifetime, including reopen, restore and replacement. It uses native-owned opaque provenance, not renderer-supplied data. There is no serializable stamp or IPC credential in this stage. Bind the association to the exact service executing the operation and return it with that operation's revision. Never fetch whichever association is current after awaiting a read. A delivered old-service read is a historical observation, not proof that its service remains ready. Submitting its stamp through a replacement handle must fail.

The implementation conservatively advances the revision **once for every successfully committed ordinary registry mutation request**, including an accepted no-op. This includes:

- Acceptance and artifact cleanup.
- Installation selection, staging, repair, cancellation and uninstall, with their implicit choice/scope/permission changes.
- Single-choice and new batch updates.
- Permission decisions, host settings and scope reviews.
- Project registration, relink and label refresh.
- Command-resource settings and the new retry-policy setter.

Apply the increment in the shared transaction boundary. Nested helpers must not increment separately. Audit all mutation entry points, including paths that return early, so a successful mutation cannot evade it. Failed or rolled-back requests do not advance it. Reads and backup creation do not advance it.

This is deliberately broader than the planner's semantic fingerprint. Labels, unrelated command budgets and accepted no-ops can invalidate a durable review. The benefit is a smaller, auditable coverage rule with no hidden choice/permission ABA. Conservative invalidation keeps the mutation coverage rule small and auditable.

Existing setters retain their existing preconditions; they do not acquire a shared-stamp precondition merely because their transactions advance the shared revision. In particular, a successful resource-setting no-op advances the new shared revision but leaves `command_resource_revision` unchanged. Resource-setting conflicts still use that setter's own expected resource revision.

Use checked increments. Exhaustion rejects mutation requests without partial changes; reads and recovery remain available. This adds a failure condition to existing mutation APIs, including a resource no-op that its own revision logic would otherwise accept. Do not wrap, saturate or silently reset a live service's revision. Where revision serialization is needed, use canonical decimal strings as in `CommandResourceRevision`. Never convert the full signed-64-bit range through a JavaScript number. The current planner's numeric fixture revision remains unchanged and is not a native adapter.

Fresh creation sets the revision to zero. Upgrades from SQLite schema 1 or 2 preserve the stored revision. Backup preserves the value. Restore prepares a new database baseline and preserves the backed-up value; restoration sanitization is not an ordinary live mutation. A fresh service association prevents old stamps from becoming valid against that baseline. The existing service invalidation and recovery rules remain required.

### S3. Add one atomic selected-artifact choice batch

`RegistryHandle::apply_enablement_batch(stamp, edits)` accepts a stamp issued by the same ready service and a bounded nonempty list of choice edits. Each edit identifies the exact selected artifact, component, optional persistent project registration, expected raw choice and desired raw choice.

Inside one write transaction, the operation must:

1. Validate the originating service association and expected durable revision before treating anything as already saved. Association identity is distinct from lifecycle readiness: normal closure does not retroactively cancel an admitted write that existing drain rules allow to execute. Store invalidation still rejects unstarted work. A full worker queue rejects before admission with `LimitExceeded`; malformed edits use `InvalidInput`, absent project registrations use `NotFound`, and stale stamps, raw before-values or nonselected targets use `Conflict`.
2. Reject duplicate component/scope keys, unknown identities and excessive input.
3. Validate every edit against the original transaction state before applying any edits.
4. Require exact current selection, package/component ownership and valid project scope. Staged-only targets are rejected.
5. Check raw before-values. Application Unconfigured is distinct from Disabled. Project Inherit is distinct from explicit Enabled or Disabled.
6. Apply all edits, deleting a project override for Inherit. An application choice cannot become Inherit or Unconfigured.
7. Validate whole-registry population and payload bounds after the tentative edits. Excess retained overrides or other records roll back the entire batch.
8. Advance the durable revision once and return a commit-confirmed result with the new stamp and saved edits.

A stale request conflicts even if its desired values happen to be present. Under S2, a current-stamp batch containing only no-op edits still commits a new revision. Empty batches are invalid; Retry and recheck do not use this write operation.

This operation validates storage consistency. It does not recompute dependency consent, grant permissions, acknowledge scope review or prove that live impact was reviewed. Only trusted internal callers use it in this stage. A later management boundary must establish actual caller authority and bind the complete review, including live observations, to the save protocol.

Keep the existing low-level single-choice operation for its existing trusted selected/staged workflows. It must participate in S2 so it cannot silently evade freshness. The new management-oriented batch must not call it repeatedly through the worker API or inherit its staged-target policy. No new UI or production caller is added for either operation.

### S4. Persist automatic/manual retry policy separately from permission settings

`BlockedActivationPolicy` has strict `Automatic`/`Manual` variants and one installation-wide persisted value. Default to Automatic on fresh creation. Preserve saved policy on current-schema opening and restoration. Keep the existing permission-oriented `HostSettings` type unchanged. A constrained column in the existing settings singleton holds the value without making it part of permission-review comparisons.

S1 reads the policy. The private setter checks the expected service stamp and expected old policy in one transaction. It returns the new committed stamp and policy. It validates whole-registry bounds after the tentative update, then advances S2's revision once, including an accepted no-op. Policy text counts toward stored payload limits. A limit failure rolls back the policy and preserves the shared revision. There is no separate policy revision, and this operation does not use `command_resource_revision`.

Automatic means event-driven rechecking after relevant prerequisite changes, not periodic retries. Manual requires explicit Retry after blockers resolve. Neither mode retries activation-code exceptions automatically. Changing policy does not modify choices, retry failed setup or stop healthy instances. This stage only saves it. Subscription, event-driven reconciliation, UI and cross-window distribution remain stage 3.

Restore policy from the current schema-3 backup as ordinary saved configuration. Preserve existing permission sanitization: restore still forces Secure mode and quarantines recovered approvals. Retry policy grants no authority. Missing or invalid policy is invalid state, not an instruction to silently reset to Automatic.

The [approved bundled project read design](bundled-content-review.md#b4-read-and-update-one-consistent-view) uses compiled declarations and existing permission decisions. It is not implemented. It requires neither a change to installed selection nor an artifact for the counter.

The separate approved [N1–N6 bundled storage slice](enablement-bundled-durable-review.md) is implemented with private runtime-compiled ensure/read/atomic-batch APIs and no production callers. It reuses the shared revision and existing application-choice rows. S1/S3 retain their selected-artifact meaning; bundled reads and edits do not fabricate artifacts or bypass ownership checks. T1–T2 are also implemented internally. A trusted native caller uses `handle.read_bundled_management().await` to acquire `Option<BundledManagementRead>` containing `choices` and `blocked_activation_policy` in one transaction. The stamp in `choices` covers both; it is not an installed-artifact projection. See the [T1–T2 contract](enablement-bundled-durable-review.md#next-contract-checkpoint-coherent-acquisition-and-catalog-agreement) for validation, unconfigured handling and the shared build-time descriptor. No production IPC, native planner adapter, startup or shutdown integration is wired. The default application remains session-only. See the [parent validation entry](change-log.md#durable-bundled-plugin-planning) for current evidence.

### S5. Use the shared schema and migration path

SQLite schema 3 has 21 tables. Schema 1 introduced the shared revision and retry policy. Schema 2 added `bundled_catalog_state` without seeding identities or choices. Schema 3 adds only `project.content.read` with resource `project` to `native_permissions`. The validator checks the exact catalog for each version: three pairs for versions 1 and 2, four for version 3. Fresh creation and definition checks use the same ordered migrations. Rust initializes the namespace and settings in the creation transaction.

Ordinary opening accepts only schema 3. Explicit upgrade opening validates the source and checks that the entire chain fits the configured limits. It makes one non-overwriting SQLite backup and validates it at the original version. It then rechecks the source inside a write transaction, applies `1 → 2 → 3` or `2 → 3` and validates the result before commit. No intermediate registry becomes ready. A valid schema-3 registry needs no backup even when the backup inventory is full. Unknown versions and invalid catalogs fail without reset.

Upgrades preserve identities, history, allocation counters, artifacts, project registrations, scope records, decisions, bundled choices, settings and revisions. They add no approvals, even in Trust mode. File access does not cover content. If commit or rollback is uncertain, retain the evidence, await cleanup and inspect the database under exclusive ownership before reopening. Do not retry automatically.

Direct restore accepts only a schema-3 backup. For a valid schema-1 or schema-2 backup, trusted Rust code can use `stage_legacy_backup` to make an independent SQLite copy in fresh, exclusively owned staging. It upgrades the copy with a separate backup and closes it before returning its path. Only a successful result can go to `prepare_restore`. Neither step publishes a registry. Keep the original backup unchanged.

Restore checks the current registry’s history and allocation evidence separately. A readable noncurrent registry blocks restore even with loss acknowledgement. Upgrade a valid legacy registry separately first. Restore preserves backed-up bundled ownership, choices and denials. It forces Secure mode and quarantines recovered approvals, including content approvals. It does not import current approvals. See [content permission compatibility](content-permission-compatibility.md).

### S6. Preserve confirmed outcomes and require recovery for unknown writes

The operations use the existing registry transaction and worker completion rules.

| Outcome                               | Meaning and caller action                                                                                                                                                                                          |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Confirmed commit                      | Choices or policy are saved. Runtime application is not part of this result.                                                                                                                                       |
| Conflict                              | The transaction rejected stale input. Preserve the draft and acquire a fresh durable slice for renewed review.                                                                                                     |
| Known failure with confirmed rollback | No batch edits were committed. Preserve the existing typed failure category.                                                                                                                                       |
| Transaction outcome unknown           | Commit or rollback could not be established. The store is poisoned and its service invalidated. Require controlled recovery; never replay blindly.                                                                 |
| Delivery outcome unknown              | Completion of an admitted write was lost. Discard the caller's pending review and do not replay. This reporting path alone does not establish that the store was poisoned or automatically invalidate the service. |

The shared internal `OutcomeUnknown` error retains an `UnknownOutcome` payload. Its `kind` is `OutcomeUncertainty::Transaction`, `Completion`, or `Publication`. The storage mutation/migration code tags uncertain commit or rollback as `Transaction`. Worker completion loss is `Completion`. The separate gated publisher uses `Publication` for uncertain generation selection. These tags are set at the origin and survive later service invalidation. Settings forwarding preserves them. Display text and existing frontend outcome codes are unchanged. See [native uncertainty handling](enablement-native-review.md#approved-typed-native-uncertainty).

The raw batch/setter returns `Conflict` without performing follow-up acquisition. Its caller may separately request S1. Abandoning that caller may prevent this later read; it does not change the confirmed rejection. A later read after a conflict is another observation, not the state atomically returned by the conflicting transaction. If that read fails, keep the confirmed conflict and report the read failure separately. Do not turn it into an unknown write.

Do not reread a poisoned service after an uncertain transaction. Reopening can establish current state, but does not prove whether an earlier operation happened before another edit. There is no exactly-once receipt or idempotency-key store.

An admitted write continues if its caller abandons the future. Service shutdown follows existing drain/invalidation rules. A confirmed commit remains saved even if delivery subsequently fails. No new coordinator, notification stream or background task owner is needed in this stage. Existing bounded FIFO worker admission and explicit registry budgets remain in force.

## What this stage does not certify

A stamp certifies only the durable read and save contract. It does not certify current manifests outside the registry, browser profile compatibility, entry delivery, windows/openings, activation state, failure history or native authorization.

Before enabling live management, a separate design must join exact validated catalog provenance and durable facts with authoritative live-owner observations. It must revalidate changed impact and consent without pretending a SQLite transaction locks the JavaScript world. The existing TypeScript fixture association/revision is not that protocol.

Package-wide controls remain excluded. So do executable loading, native credentials, arbitrary IPC access, lifecycle execution and registry-backed application integration. The separate [bundled application slice](enablement-application-review.md) uses session-only choices and does not change this storage contract.

## Acceptance and validation scope

The following are the approved acceptance requirements, not a claim that this documentation pass ran them. The cumulative changelog records native results separately from the earlier 98 planner/capture tests and the later full JavaScript pipeline run.

- One read transaction returns complete matching artifacts, choices, override expansion, scope/permission facts and retry policy despite interleaved writes.
- Exact caps pass. One-over-cap, excessive aggregate payload and incomplete/duplicate input reject without truncation.
- Every ordinary mutation category advances the shared revision once. Multi-part transactions do not advance it twice. Rollback preserves it.
- Choice and permission ABA conflict with old stamps. Another service with the same namespace/revision rejects an old stamp.
- Accepted no-op writes advance the shared revision. Stale shared-stamp requests conflict even when no-ops; legacy setters retain their own freshness preconditions. Shared-revision exhaustion returns `LimitExceeded` without partial changes, including when the resource revision would otherwise permit a no-op.
- Batch edits validate against original state. A late invalid entry, mismatched artifact, duplicate key, stale before-value or wrong project scope commits nothing. Whole-registry bounds include retained inactive overrides. Batch growth and policy-text growth beyond those bounds roll back both data and the shared revision.
- Selected targets pass; staged-only targets fail the new batch. Existing single-choice behavior remains tested and revision-covered.
- Automatic is initialized once. Manual survives reopen and backup/restore. Invalid stored policy fails validation. Policy changes affect no choices or runtime state.
- Current-schema opening preserves choices, overrides, permission records, resource settings/revision, retry policy and the shared revision. Unknown versions and nonmatching development databases reject without reset.
- Current-schema backup restore preserves Manual and the backed-up shared revision, forces Secure and quarantines approvals. Validate current history/allocation evidence independently from the backup source. Original backup/current databases remain unchanged.
- Backup failures, migration failures and uncertainty preserve evidence and withhold readiness. Current-schema opening does not create needless backups.
- An admitted stamped batch completes during normal drain. Store invalidation rejects an unstarted batch as known-not-run. Abandoned admitted writes, caller-owned conflict-readback failure, transaction uncertainty and delivery uncertainty retain their distinct outcomes. No test invokes plugin callbacks or claims production IPC authority.

## Source entry points

Paths are relative to the repository root. These are private implementation entry points, not SDK exports.

- `src-tauri/src/plugin_registry/bundled_model.rs`, `store/bundled.rs`, `store/bundled_tests.rs` and `worker/bundled_tests.rs`: bundled management acquisition and its coherence, stamp, bounds and invalid-state regressions. `bundled_catalog.rs` validates the shared `src/lib/plugins/bundled/bundled-catalog.json` descriptor.
- `src-tauri/src/plugin_registry/enablement_model.rs`: owned snapshot/edit/result types, canonical revision serde and opaque stamps.
- `src-tauri/src/plugin_registry/store/enablement.rs` and `store/enablement_tests.rs`: bounded projection, selected-artifact batches, policy operations and focused regressions.

- `src-tauri/src/plugin_registry/model.rs`: identity types, installation snapshots, two-field `HostSettings`, command-resource revision encoding and `EnablementChange`.
- `src-tauri/src/plugin_registry/store/mod.rs`: transactional reads, mutation boundary, installation and project operations.
- `src-tauri/src/plugin_registry/store/decisions.rs`: selected/staged single-choice checks, permission review and scope transitions.
- `src-tauri/src/plugin_registry/store/command_settings.rs` and `store/command_settings_tests.rs`: separate settings persistence, canonical revisions and conflict tests. Its resource-revision no-op semantics remain distinct from the shared stamp.
- `src-tauri/src/plugin_registry/worker/mod.rs`, `worker/lifecycle/mod.rs` and `error.rs`: bounded admission, service lifetime, abandoned writes, invalidation and transaction outcomes.
- `src-tauri/src/plugin_registry/schema/mod.rs`, `migrations/mod.rs` and `migrations/20261205122619_create_registry.sql`: the initial definition. `migrations/20261206065512_add_bundled_catalog_state.sql` adds table 21. `migrations/20270102000906_add_project_content_read.sql` adds the fourth permission pair. See `migrations/tests/migrate_add_bundled_catalog_state_2.rs` and `migrations/tests/migrate_add_project_content_read_3.rs` for the individual steps and full chain. Put migration tests in `migrations/tests/`. Name a migration-specific file `migrate_<migration_name>_<target_version>.rs`. Use the SQL migration name without its timestamp or extension.
- `src-tauri/src/plugin_registry/recovery/mod.rs`, `recovery/command_settings_tests.rs` and `upgrade_backup/mod.rs`: current-schema backup/restore, permission sanitization and retained backup-attempt safeguards.
- `src-tauri/src/plugin_registry/command_resource_settings/mod.rs` and its tests: confirmed conflict versus failed readback, poisoned-service handling and completion ownership.
