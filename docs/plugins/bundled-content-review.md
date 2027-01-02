# Stage 5D.2: durable access for the bundled word counter

**Proposal for review. B1–B5 are not approved or implemented.** The [desktop architecture](content-desktop-integration-review.md#d5-start-with-an-opt-in-bundled-word-counter) calls for a disabled-by-default project counter. This review asks how the registry should recognize it and remember decisions. It does not authorize a migration, desktop startup or access to real manuscripts.

## What the writer would see

Suppose the writer enables the counter for Project A in Secure mode. The review explains that the counter runs separately for each open project. It asks whether the counter may read Project A's authored content, including unloaded chapters and accepted edits not yet recorded. These are separate decisions. Approving the scope is not approving the read.

| Writer's choice                                                        | Project A         | Project B                         |
| ---------------------------------------------------------------------- | ----------------- | --------------------------------- |
| Fresh configuration                                                    | Off               | Off                               |
| Enable for A and acknowledge project scope, but withhold read approval | Enabled, blocked  | Off                               |
| Approve the read for A                                                 | Eligible to start | Off                               |
| Later enable by default for all projects                               | Eligible to start | Enabled, blocked without coverage |
| Deny reads for A                                                       | Enabled, blocked  | Unchanged                         |

Eligibility still requires a ready service, a validated project registration, a current opening and a confirmed activation. No saved record is a credential. Ordinary editing must work if the counter cannot start.

## B1. Recognize a third compiled identity

**Recommendation:** introduce `writers-ide.bundled/2` with exactly three members. Preserve the two existing identities, scopes, dependency and choices. Add `@writers-ide/word-count` / `counter` as a project component. Give it one mandatory pair: `project.content.read` / `project`. It needs neither file access nor permission to browse Git history.

The [current descriptor](../../src/lib/plugins/bundled/bundled-catalog.json) and [native model](../../src-tauri/src/plugin_registry/bundled_model.rs) describe only Editor and Basic Menu. Keep a closed list rather than letting a renderer register bundled code. Reserve the new canonical package name against installed ownership. Never adopt an existing installation, retained history or old decisions under that name. Report the conflict without deleting records. Review resolution separately.

Use stable package and local component IDs for choices. Use the catalog version to check structural agreement, not as a permission key or proof of caller identity. A release number alone cannot establish membership. Require matching declarations and an actual trusted entry mapping before live use. Do not change the current workspace catalog or create a dummy callback just to test storage.

## B2. Separate the database upgrade from catalog configuration

**Recommendation:** use SQLite schema 4 for the new ownership shape. The schema describes the result of running the ordered migrations. The catalog identifies the bundled components configured in that database. They change for different reasons.

Extend the [ownership singleton](registry-schema-review.md#bundled-catalog-ownership) with one counter component reference. Require it to be absent for catalog 1 and present for catalog 2. Validate distinct references, exact canonical identities, allowed records and complete choices in Rust as well as enforcing database constraints. This fixed shape costs another migration for a future member. It is easier to validate than an extensible membership system for three known components.

| Input                                       | After schema upgrade                      | After explicit catalog 2 configuration                                                     |
| ------------------------------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------ |
| No configured catalog                       | Still unconfigured                        | Create all three identities. Editor and Basic Menu start enabled. Counter starts disabled. |
| Valid catalog 1                             | Same two identities, choices and revision | Preserve both choices and IDs. Add only the disabled counter and its membership.           |
| Valid catalog 2 on schema 4                 | No upgrade                                | Validate all three. Preserve every choice.                                                 |
| Conflicting ownership or invalid membership | Refuse the affected operation             | No adoption, partial configuration or automatic repair.                                    |

Follow the [existing backup and migration rules](registry-implementation-review.md#backup-migrations-and-restore-preparation). Validate older sources under their own rules. Check for the new ownership conflict before upgrading. Take one verified source-version backup for an explicit upgrade from schema 1, 2 or 3. Apply the complete remaining chain in one transaction. Preserve IDs, namespace, revisions and unrelated data. Fresh schema creation also leaves the catalog unconfigured. Refuse unsupported versions. Restore only validated current-schema copies directly. Upgrade older backups separately without changing the originals.

A trusted owner requests catalog 2 configuration separately. Check the expected source catalog and current service association before changing membership. Use one transaction and advance the shared enablement revision once per accepted configuration request, including a validated repeat. Neither upgrade nor configuration may create overrides, scope reviews, grants or denials. Reject missing choices after configuration. Never downgrade catalog 2 to satisfy an older reader. Keep catalog 1 operations restricted to their existing domain. An older caller must not treat a partial view of catalog 2 as complete.

## B3. Keep enablement, lifecycle scope and permission separate

**Recommendation:** reuse the [existing registry tables](../../src-tauri/src/plugin_registry/migrations/20261205122619_create_registry.sql) through bundled-specific validation. Do not make installed-package setters accept arbitrary bundled IDs.

- **Enablement:** store the counter's application default in `component_enablement_defaults`. A row in `project_component_overrides` explicitly enables or disables it for one registration. No row means Inherit. Changing the default preserves overrides. Disabling ends the activation, not the stored approval. The existing two components remain application-only.
- **Lifecycle scope:** require an initial review explaining that each open project gets a separate activation. On durable confirmation for the current catalog and component, record `project` in `component_scope_state` with its initial revision. This baseline belongs to the component, not one project. Without it, block activation. Another project still needs its own applicable read coverage. Reject unsupported scope changes rather than inferring a transition.
- **Why no pending acknowledgement row:** `component_scope_acknowledgements` references an accepted package version in `package_version_history`. That supports staged installed updates. The bundled target is already selected when reviewed. Recheck the exact current descriptor and expected baseline at confirmation and record the baseline directly. Do not manufacture installed history. A future staged bundled update would need a new review.
- **Permission:** reuse approval, denial and recovered-approval records keyed by stable component, exact pair and coverage. Default to the local project registration. Require deliberate selection of all-project coverage. An application-wide approval does not change project activation scope. Preserve [Secure and Trust rules](implementation-plan.md#permissions-and-acknowledgement), including denial precedence, separate automatic approvals and inactive recovered approvals. Trust does not acknowledge lifecycle scope.

Keep Editor and Basic Menu free of native decisions, scope records and project overrides. Permit only the declared pair for the counter. Reject installed artifacts, installation records and version history for all three. Keep installed reads and writes separate. Audit validation, backup, restore, project removal and permission-mode changes so that no alternate path can grant access or lose a denial.

## B4. Read and update one consistent view

**Recommendation:** add a private Rust read for one registered project and catalog 2. Read the following together in one worker transaction:

- Registry namespace, service-bound revision stamp, catalog identity and exact member IDs.
- All three application choices, the counter's raw project override and the blocked-activation retry policy.
- The counter's compiled declaration, reviewed scope or initial blocker, permission mode and decisions for both application coverage and this registration.

Return missing coverage explicitly. Never infer approval from an enabled choice. Resolve the project from trusted host state, not a plugin's path or portable project ID. Keep reads bounded to the requested project and known members. A separate all-project management view would need a bounded design. Do not join two reads made at different revisions or load the installed package population to start a counter.

Use the existing permission evaluator, not an official-plugin exception. The bundled reader must validate membership before supplying the evaluator with the component and its decisions. The [ordinary native constructor](../../src-tauri/src/plugin_native/activation/mod.rs) must continue refusing mandatory content until the service is integrated. A valid storage projection proves neither desktop authorization nor successful setup.

A trusted management owner can present choice, scope and permission decisions in one review. Keep each decision explicit. Apply the confirmed set atomically against its original service, revision, catalog, registration and expected raw values. Reject stale, foreign or mismatched plans without partial edits. Advance the shared revision once on success. A changed all-project decision must invalidate affected openings, not just the project on screen.

Apply restrictions immediately. Keep failed denials in force for the session. Expand authority only after confirmed persistence and a coherent reread. An uncertain transaction outcome revokes credentials and requires recovery. Reuse [Stage 5B](content-authorization-review.md) and the [coordinator lifetime rules](content-desktop-integration-review.md#stage-5d1-coordinator-tests). No new public SDK or Tauri command is proposed.

## B5. Prove compatibility before connecting the workspace

**Recommendation:** keep changes opt-in and internal until the whole path is reviewed. Use these approval checkpoints:

1. **Compatibility tests first.** In Rust tests only, exercise the current two-member catalog, all four saved choice combinations and a conflicting future package name. Use disposable schema-3 registries. Verify that current reads cannot represent the counter and that installed approvals cannot establish bundled ownership. Do not change migration files, compiled catalog inputs or normal admission.
2. **Storage review.** Specify exact schema constraints, source validation, conflict outcomes, upgrade and restore paths, descriptor limits and configuration inputs before implementation. Verify rollback, injected failures, revision exhaustion, unknown versions and no automatic grants. Compare IDs, decisions and choices before and after each supported upgrade.
3. **Projection and mutation review.** Specify private Rust request and result types, transaction bounds and caller ownership. Test two registrations, inheritance, explicit overrides, missing scope review, Secure and Trust changes, recovered records, stale reviews and denial during an active read. Check parity with installed permission evaluation. Verify installed setters cannot bypass bundled rules.
4. **Desktop review.** Require production storage qualification, safe location matching, a matching frontend descriptor and implementation, a trusted management caller and verified revocation across openings. Review changes to the [existing bundled protocol](enablement-bundled-protocol-review.md) separately. Keep external loading blocked.

Approval of B1–B5 would settle the design direction only. The first test slice, schema changes, production wiring, packaging and launches each require separate authorization.
