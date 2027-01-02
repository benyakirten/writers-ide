# Enablement and activation planning

## Status and purpose

**Owner-approved P1–P7; planner-only stage implemented internally.** The planner captures bounded fixture inputs, previews choice and runtime impact, and compares review freshness. It does not save choices or execute the preview. The separate native storage stage is also approved and implemented under [S1–S6](enablement-persistence-review.md). The [L1–L7 live fixture](enablement-live-review.md) is also approved and implemented for in-process execution with an explicit in-memory source. The separately owner-approved bounded [3B native/multi-WebView fixture](enablement-native-review.md) is also implemented. The [bundled application slice](enablement-application-review.md) has approved A–D contracts and is implemented in the current application with session-only choices. Its review records passing local validation, owner-confirmed passing CI and remaining packaged-platform checks. Durable application integration still requires separate approval. The [durable bundled-choice review](enablement-bundled-durable-review.md) records approved N1–N6 and their implemented private native storage APIs. These runtime-compiled APIs have no production callers. T1–T2 now add coherent bundled choices/policy acquisition and a shared build-time structural descriptor internally. See the [acquisition/catalog review section](enablement-bundled-durable-review.md#next-contract-checkpoint-coherent-acquisition-and-catalog-agreement) and [current validation status](enablement-application-review.md#approval-and-validation-status). No production IPC, native planner adapter, registry startup or shutdown behavior is wired. SQLite schema 3 retains the bundled ownership table from schema 2 and adds the content permission pair. Explicit upgrades accept schemas 1 and 2. The application remains session-only. See the [parent validation entry](change-log.md#durable-bundled-plugin-planning) for verified results; those results do not establish packaged coverage for SQLite schema 2 or 3.

This guide concerns application-owned management, not a new plugin-author API. A saved choice says that a component should be enabled. It does not say that its prerequisites pass or that an instance is running. The internal planner turns supplied choices, selected package declarations and current prerequisites into a reviewable change plan.

The existing [manifest-to-runtime fixture](manifest-runtime-plan.md) connects verified declarations to live slots with fixed choices. It does not implement editable choices, inheritance, reviewed dependency changes or durable multi-window management. The [implementation checklist](implementation-plan.md#foundation-slice-and-remaining-execution-checklist) keeps those production tasks open.

## Approved policy to preserve

These policies are already approved. They are not requests to decide them again. See [component defaults and required dependencies](implementation-plan.md#component-defaults-and-required-dependencies), [component scope](implementation-plan.md#component-activation-scope) and the [current package policy](context.md#package-loading-updates-and-defaults).

- Project components have an application-wide default and a per-registration choice of Inherit, Enabled or Disabled. Application components have only an application-wide choice.
- Project choices belong to persistent local registrations. Runtime instances belong to host-issued live openings. Reopening never revives an old reference or activation.
- Initial manifest defaults do not override saved choices. Updates do not silently enable newly added components. Native requirements still need the applicable approvals.
- Blocked prerequisites preserve saved choices. Compatibility, required dependencies, native coverage and scope review remain separate checks.
- Enabling disabled required providers requires a reviewed plan and consent. Optional dependencies do not enable providers.
- Disabling a provider requires review of affected required dependents and cascade consent. Stop dependents before providers.
- Recheck before execution. Changed impact requires renewed review. Reject required cycles before invoking component callbacks.
- Successful unrelated components and already-started healthy providers need not roll back when a consumer fails.
- Automatically recheck prerequisite blockers on relevant host events by default. One installation-wide expert preference can instead require manual Retry. Neither mode retries activation-code exceptions automatically. Changing the preference does not stop running instances or alter saved choices.
- Application instances are per window. Project instances are per opening within that window. Changing the selected project does not retarget an instance or its independent leases.
- Package-level controls are conveniences over component management. Disabling and re-enabling a package must preserve its component selections.

## Existing implementation and gaps

| Area                          | Implemented                                                                                                                                                                           | Missing for this layer                                                                                                                                          |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Durable choices               | The Rust registry stores application choices and explicit project overrides. A missing registry override means Inherit. The planner requires explicit fixture coverage.               | A complete production planning snapshot joining durable and live observations. The native coherent read and atomic batch are implemented under S1–S6.           |
| Default initialization        | Selection initializes missing choices. Initial selection can use manifest defaults; update-added components start disabled. Existing choices survive updates and uninstall.           | Production application review and reconciliation. The live fixture requires explicit choices, not default fallback.                                             |
| Single-choice updates         | `EnablementChange` checks installation identity, a selected or staged declaration, and the expected old value.                                                                        | Live consent binding. The new selected-artifact batch uses a shared revision to reject intervening mutations, including changes away and back.                  |
| Scope and permissions         | The registry stores scope baselines/reviews, permission decisions and denials.                                                                                                        | Application activation enforcement and live native authorization. Stored approval is not an activation credential.                                              |
| Blocked-activation preference | Rust persists Automatic/Manual separately from `HostSettings`. The live fake source and coordinator implement policy writes and rechecks in memory.                                   | Production distribution, runtime integration and a persistent management toggle.                                                                                |
| Manifest analysis             | Rust validates verified manifests and resolves required/optional compatibility.                                                                                                       | A production owner supplying those results for the exact selected accepted artifacts. Registry declarations alone do not contain the complete dependency graph. |
| Runtime execution             | The host orders required activation and removal, validates publication and reports structured setup. The live fixture reconciles reviewed memory choices with exact-instance history. | Production saved-intent management and durable/live coordination across actual windows.                                                                         |
| Window/project mapping        | The original manifest fixture retains immutable choices. The separate live fixture updates admission around stable slots and genuine openings.                                        | Native-window lifecycle, complete production acquisition and distributed consent.                                                                               |

Two consistency limits are important:

1. `package_details` and `project_details` are each transactional, but separate calls are not one coherent planning read.
2. Installation revision does not advance when choices or permission decisions change. An expected old boolean cannot detect a choice changing from Enabled to Disabled and back to Enabled.

For installed artifacts, `read_enablement` supplies one transactional durable slice. A fresh service-bound stamp and shared revision cover both choices and permissions. See the [native caller and owned result contract](enablement-persistence-review.md#internal-rust-caller-setup-and-owned-results). That slice does not join live owners or validated dependency graphs. Bundled management instead uses the separate `read_bundled_management` read described in the [native setup guide](enablement-persistence-review.md#internal-rust-caller-setup-and-owned-results); it does not materialize the installed projection.

The existing registry remains the durable choice store. The planner adds no parallel frontend database and does not persist runtime activation IDs.

## Approved responsibility boundaries

P1–P7 approve the pure planner. S1–S6 approve the separate implemented storage contract. L1–L7 approve the internal in-process live fixture. These boundaries remain in force:

- A private application planner consumes a captured input and returns data describing impact. It does not import modules, write settings or invoke callbacks.
- The registry remains authoritative for durable choices and policy records. The internal stamped batch validates selected-artifact choices and saves them in one transaction. It does not certify live consent.
- The internal live coordinator associates an explicit fake source with logical windows and genuine project openings. It reconciles after confirmed memory writes. The separate approved bounded 3B fixture connects real durable records and actual WebViews; it does not change this in-process contract.
- The existing component host remains the execution engine. It does not learn persistence, package-version policy or management consent.
- Application-owned management UI would display a plan and collect the appropriate consent. A plan object is not a permission grant or native credential.

A SQLite commit and JavaScript lifecycle callbacks cannot be one transaction. The design must report saved intent separately from per-instance runtime outcomes.

## Approved decisions

### P1. Start with a planning-only implementation

**Approved and implemented:** a pure, internal TypeScript planner uses bounded, explicit inputs and the existing real manifest/resolver fixture data. It produces previews and compares a reviewed preview with fresh captured inputs. It does not save choices or execute activation.

The planning-only stage is not a completed production service. Its input is supplied by trusted application test code, not an authoritative production IPC source. Later stages must not trust renderer-supplied prerequisites as native authorization.

**Implemented first-stage input contract:** capture one complete, immutable test snapshot containing:

- A source-association identifier and a monotonically advancing fixture revision. These are test provenance, not adapters to the separate native registry revision.
- The full supplied selected catalog and matching resolution, bound to exact artifact identity, complete release version and fingerprint. Fixture artifact labels do not claim production installation or acceptance.
- The complete bounded set of persistent project registrations and windows. Every live opening identifies its window and persistent registration. Opening metadata is not a reconstructed `ProjectReference` that an executor may pass to the host.
- An explicit application choice for each selected component, or an explicit Unconfigured state. Unconfigured produces a configuration blocker; it does not fall back to `default_enabled`. Existing registry selection-time initialization remains responsible for first defaults.
- For every project-scoped component and supplied registration, an explicit `inherit`, `enabled` or `disabled` value. Only `inherit` means no override. Omitted or unavailable input is not Inherit. Retained overrides for application-scoped components remain inactive.
- Current prerequisite/review facts, the automatic/manual policy, and per-instance runtime observations. Supply previous prerequisite blockage and activation-attempt outcomes separately from the host's coarse runtime status.

Every supplied selected project component is evaluated for every supplied registration. Runtime effects are expanded only into its live openings. Snapshot completeness is an assertion by the test owner; it is not proof that production acquisition is coherent. A production adapter must establish that separately.

Requests distinguish application-choice changes, project override changes, explicit instance Retry, and automatic prerequisite recheck. Retry and automatic recheck never propose saved-choice changes. Retry cannot override Disabled intent.

### P2. Give every request an explicit target scope

**Approved and implemented:** distinguish application-default changes from changes for a specific persistent project registration. A project-local enable request proposes project overrides for project-scoped required providers. It does not silently change their application defaults.

If a required provider is application-scoped, enabling it needs an application-wide choice change. The preview must show that wider effect. A project-local action cannot conceal it.

An application-default change must account for inheriting registrations, including unopened projects. Explicit project overrides retain their precedence. Live opening IDs determine immediate execution effects, not durable choice identity.

For the first stage, consider only declarations for the supplied selected artifacts. Do not edit staged-release choices, plan package installation or switch releases. The existing low-level setter's ability to address staged artifacts is not automatically the management policy for this layer.

### P3. Preserve dependents' choices when disabling their provider

**Approved and implemented in previews:** propose the requested provider choice, but preserve the choices of its required dependents. The review lists the active instances that must stop. Those consumers remain enabled-but-blocked by the disabled provider.

Under this policy, re-enabling the provider lets eligible blocked consumers return according to the approved automatic/manual preference. The disable review must explain this. Automatic rechecking still cannot re-enable an explicitly disabled provider or retry a failed activation callback.

### P4. Separate reviewed changes, freshness and execution outcomes

**Approved and implemented:** a preview records the requested choice changes, required review, affected scopes, current blockers and planned runtime starts/stops. It also identifies the exact input association against which it was computed.

The first stage supports comparing a reviewed preview with newly captured inputs. It exposes no executable token and does not commit anything atomically.

For this stage, require the same supplied source association and fixture revision. The test owner must advance that revision whenever any fact used to compute choice or runtime impact changes, including changes away and back. A changed association or revision conservatively requires another preview/review, even if the resulting choice deltas happen to match. Differing planning facts under an unchanged revision are inconsistent input and must be rejected. These checks cannot discover an intervening change if the source supplies neither history nor a changed revision. S1–S6 separately implement native shared revision ownership. The live fixture retains its own fake-source stamp and planning generation; neither is a native stamp.

Selected-project switching is not a planning input for a request already bound to registrations/openings. Diagnostic details that do not affect review or execution eligibility can update separately. Neither event should silently retarget a plan.

The [native storage guide](enablement-persistence-review.md) defines shared revisions, service-bound stamps and atomic choice batches. The [live fixture guide](enablement-live-review.md#l4-review-freshness-and-action-admission) defines source replacement, live-generation invalidation and reviewed in-process execution. Joining these contracts across actual windows remains part of the separately gated native bridge.

Do not implement a reviewed plan by looping over `set_enablement`. A mid-loop conflict would leave a partially saved plan. Installation revision alone is not enough to validate review freshness.

After a confirmed save, runtime failure should not silently undo durable choices. Report which instances started, stayed blocked, failed or stopped. An unknown write outcome must not trigger blind replay. These boundaries constrain later stages. They do not approve a new wire protocol or schema.

### P5. Keep intent, blockers and runtime state separate

**Approved and implemented:** planning inputs and previews distinguish:

- Raw saved choice and whether a project value is inherited.
- Effective enabled/disabled intent.
- Static, scope-review and permission blockers.
- A manual-retry requirement after an otherwise resolved prerequisite blocker.
- A previous activation-code failure requiring explicit Retry.
- Each window/opening's current runtime status and identity.
- Adapter or task diagnostics that do not themselves disable the component.

A provider's failed setup can block a consumer whose callback never ran. Do not report that as the consumer's own activation exception. Conversely, a later prerequisite event must not bypass the failed provider's explicit-retry requirement.

An explicit Retry request targets one window/opening instance, not every healthy instance of the component. Its preview must identify any failed required providers that also need a new attempt. The supplied input must say whether an instance previously stopped at a prerequisite blocker or ran and failed its callback. A manual-retry latch for a resolved blocker is also explicit input; it cannot be inferred from `disabled` or `failed`. Planner tests supply these facts. The [live fixture](enablement-live-review.md#l3-structured-setup-and-required-publication-observation) derives them from structured host observations. Production acquisition remains separate.

The private catalog keeps `schemaVersion: 1`. It carries up to four distinct effective permission pairs per component. The new pair, `project.content.read` with resource `project`, is valid only for project components. The planner reports `native-unavailable` for any mandatory native requirement. Clearing a `permission` blocker does not clear that service blocker. A component requiring both content and file reads cannot start with just file access.

Preview permission and review requirements as blockers. Do not grant permissions, acknowledge scope changes or treat the fixture's null native groups as successful authorization.

### P6. Defer execution contracts rather than weakening existing owners

**Approved and preserved:** keep the immutable manifest fixture and the default bundled host unchanged in the first stage. Do not recreate window assemblies to apply choices. That would revoke healthy contexts and leases, reset services and potentially discard command-accounting lifetimes.

The [approved live fixture](enablement-live-review.md) implements stable slot reservation, compatible optional-provider transitions, exact-instance setup history, coalesced rechecks and departure during pending actions. It preserves the immutable manifest fixture and does not recreate healthy hosts. Its retry policy is stored only in memory. Real-window distribution, native acknowledgements and complete durable/live acquisition remain separate work.

Package-wide toggles also remain outside the first stage. There is no persisted package-enabled mask. Implementing Disable package by setting every component choice to false would violate preservation on re-enable. The mask or alternative composition needs its own reviewed data model.

These are required follow-ups, not optional omissions from a supposedly complete enablement layer.

### P7. Use explicit first-stage bounds

**Approved and enforced:** retain the small manifest fixture's existing bounds for the first planner, and bound persistent project inputs:

| Input                                                     | Approved first-stage cap |
| --------------------------------------------------------- | ------------------------ |
| Packages                                                  | 4                        |
| Component declarations                                    | 8 total                  |
| Window owners                                             | 2                        |
| Live openings                                             | 2 per window             |
| Live component slots                                      | 16 per window            |
| Persistent project registrations, including unopened ones | 4                        |

These are approved internal test/implementation bounds, not production defaults. Required dependency declaration limits still come from the validated catalog. There are at most 32 instance observations overall. Each context accepts at most three distinct prerequisite gates. IDs are nonempty, well-formed Unicode with a 256-byte UTF-8 limit, except canonical package IDs (514 bytes). Project/window names allow 1 KiB; artifact versions allow 64 KiB and fingerprints match the catalog's 64-character lowercase SHA-256. The catalog retains its own field/count limits and its encoded parser's 2 MiB limit. The planner takes in-memory records; it does not define a serialized whole-snapshot byte budget or production transport.

Reject incomplete or excessive input before producing a review. Do not truncate registrations, omit an affected window or invent an Inherit value for an unavailable record. A production adapter will need reviewed bounded acquisition and consistency guarantees before it can claim a complete snapshot.

## Internal fixture setup and complete snapshot

The shared planner and live coordinator now accept generic `PlanningSnapshot`/`PlanningCatalog` inputs. The bundled app uses a separate bounded capture and honest bundled catalog provenance. The fixture contract below remains strict: `EnablementSnapshot`, artifact fields, capture validation and Rust parity inputs are unchanged. See the [approved application contracts](enablement-application-review.md#b-shared-planning-session-source-and-ownership).

The caller is trusted repository test code, not a plugin or the running manager UI. It constructs an `EnablementSnapshot` as plain data before calling `new EnablementPlanner(input, expectedCaseId)`. The constructor calls `captureEnablementSnapshot(input, expectedCaseId)`. Its `snapshot` getter returns the copied, deeply frozen capture. `captureEnablementRequest(input, snapshot)` performs the separate strict request capture used by `preview()`.

For real declaration/resolution inputs, follow the [manifest fixture setup](manifest-runtime-plan.md#setup-and-validation-commands) and [catalog handoff](manifest-runtime-plan.md#internal-owner-usage). The behavior suite calls the private `generateManifestRuntimeCatalog` producer and `parseManifestRuntimeCatalog` reader. It also builds synthetic catalogs for individual graph cases. The capture suite uses edge-free synthetic catalogs to test validation. These test builders are local helpers, not exported production acquisition APIs. The reader validates and copies the catalog; it does not authenticate the supplied data or rerun dependency resolution in TypeScript.

The test owner supplies **every** field below. There are no implicit defaults. `ManifestRuntimeIdentity` means `{ packageId, componentId }`. A context target adds `projectId`, using `null` for application scope. An instance target adds `windowId` and `openingId`, using `null` for an application instance's opening.

| Snapshot field  | Required contents and coverage                                                                                                                                                                                                                                                                                                                              |
| --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `complete`      | Exactly `true`. This is the fixture owner's completeness assertion, not proof of coherent production acquisition.                                                                                                                                                                                                                                           |
| `source`        | `{ association, revision }`. Association identifies this fixture source lifetime. Revision is a nonnegative JavaScript-safe integer. See [review provenance and revisions](#review-provenance-and-revisions).                                                                                                                                               |
| `catalog`       | A complete `ManifestRuntimeCatalog` with `schemaVersion: 1`, matching `caseId`, `supportedProfiles`, package metadata, fingerprints, component declarations and `resolution` (`components`, `requiredOrder`, `requiredCycles`). Use the existing catalog boundary described above; do not reconstruct dependency results from registry declarations.        |
| `artifacts`     | One `{ packageId, artifactId, version, fingerprint }` per catalog package. Artifact IDs are distinct. Full version strings, including release metadata, and fingerprints must exactly match the catalog. Labels identify fixture artifacts, not accepted production installations.                                                                          |
| `projects`      | Complete supplied persistent registrations as `{ id, name }`, including unopened registrations. IDs are unique.                                                                                                                                                                                                                                             |
| `windows`       | Unique `{ id, name, openings }` records. Each opening is `{ id, projectId }` and references a supplied registration. Opening IDs are globally unique within the snapshot. A registration can open at most once per window, but can open in both windows with distinct opening IDs.                                                                          |
| `applications`  | Exactly one component identity plus `choice: 'enabled' \| 'disabled' \| 'unconfigured'` per selected component, including project components' application defaults. Unconfigured blocks configuration; it never falls back to the declaration's `defaultEnabled`.                                                                                           |
| `overrides`     | Component identity, registered `projectId` and `choice: 'inherit' \| 'enabled' \| 'disabled'`. Exactly one row is required for every project-scoped component/registration pair. `inherit` explicitly represents no saved override. Retained rows for application-scoped components may be supplied but do not create contexts or affect effective choices. |
| `prerequisites` | Exactly one context target plus `blockers` per application component or project-component/registration pair. Gates are `scope-review`, `permission` and `entry-unavailable`. An empty array explicitly means no supplied gates.                                                                                                                             |
| `instances`     | Exactly one observation per application-component/window pair and project-component/live-opening pair. See the history contract below. Unopened projects have contexts but no runtime observations.                                                                                                                                                         |
| `retryPolicy`   | Exactly `automatic` or `manual`. This supplies fixture policy; the planner neither persists it nor subscribes to host events.                                                                                                                                                                                                                               |

An instance observation contains its full instance target, `status: 'inactive' | 'active' | 'failed'`, `activationId: string | null`, **required** `unavailableRequiredPublications: { alias: string, activationId: string }[]`, and `history: { blocked: boolean, setup: 'not-run' | 'succeeded' | 'failed' }`. Active observations require a nonnull activation ID and successful setup. Inactive and failed observations require a null activation ID. The coarse `status` does not determine setup history. The caller separately records prior prerequisite blockage and whether this instance's own setup ran and succeeded or failed. A consumer blocked by its provider's failure is not automatically a consumer setup failure.

`unavailableRequiredPublications` is always present, using `[]` when none are missing. Each entry identifies a resolved required dependency alias whose exact compatible provider is active but lacks a required API/command publication. `activationId` belongs to that provider, not the consumer. Capture permits at most 64 unique aliases and validates the provider's exact window/opening and current activation. Unknown, optional, statically invalid, duplicate or stale entries reject. Inactive/failed providers are not publication observations; their absence must not block a valid provider-first cold start. The live owner derives this array from `host.unavailableRequiredPublications(slotId)`, not error strings or source prerequisite claims. This field describes a live provider activation; it is not part of the source's durable prerequisite contexts or setup history. A source-only snapshot with empty `windows` and `instances` has no instance rows to fill. See [private host observation setup](command-dispatcher.md#private-setup-and-publication-observations). Publication loss is included in planning-fact comparison.

For non-active instances, failed setup creates `activation-failed`. Otherwise, prior blockage with manual policy creates `manual-retry`. Active healthy instances ignore those retry latches. Explicit Retry includes enabled required providers in the same window/opening and bypasses these history latches for the selected closure only. It does not bypass disabled intent, static incompatibility, prerequisite gates, native requirements or styles. The planner does not create or update history. The internal live owner records it; production observation and transport remain separately gated.

Capture rejects missing/unknown fields, duplicate identities, invalid references, incomplete coverage and excess bounds. It copies/freezes nested data without freezing caller-owned inputs. It rejects non-plain records, accessors, symbols and sparse/extended arrays. Set-like planner collections are sorted for comparison; supplied catalog ordering remains significant. Descriptor inspection avoids ordinary getters, but is not a sandbox for JavaScript Proxy traps. Do not pass untrusted executable objects to this internal fixture API.

## Requests and preview model

`preview(input)` captures one of these exact request shapes:

- `{ kind: 'application-choice', component, choice: 'enabled' | 'disabled' }` changes the application choice/default for a selected component.
- `{ kind: 'project-choice', component, projectId, choice: 'inherit' | 'enabled' | 'disabled' }` requires a selected project-scoped component and supplied registration.
- `{ kind: 'retry', instance }` requires a complete current instance target. Copied target fields identify the observation for planning, not a host execution reference.
- `{ kind: 'recheck' }` evaluates all supplied instances without proposing choice changes. The fixture caller invokes it; no automatic event listener is installed.

The returned `EnablementPreview` is deeply frozen. Its fields are:

| Field               | Meaning                                                                                                                                                                                                                                                                                                                |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `source`, `request` | Captured source provenance and request.                                                                                                                                                                                                                                                                                |
| `changes`           | `EnablementChoiceChange` records: `component`, `projectId` (`null` for application choice), raw `before`, proposed `after`, and `reason` (`requested` or `required-provider`). They are proposals, not writes.                                                                                                         |
| `contexts`          | All `EnablementContextPreview` records, including unopened projects. Each has its target, `displayName`, `projectName`, proposed `applicationChoice`, proposed `projectChoice` (null for application scope), effective `before`, proposed `effective`, `blockers` and required provider context targets in `required`. |
| `instances`         | All `EnablementInstancePreview` records. Each has its target, `windowName`, original `observed` record, instance-specific `blockers`, and `action` (`start`, `stop` or `none`).                                                                                                                                        |
| `starts`, `stops`   | Instance targets in provider-first start order and dependent-first stop order. No callback runs.                                                                                                                                                                                                                       |
| `requiresConsent`   | True when additional required-provider choice edits or active required-dependent cascade stops need review. It does not record actual consent or permission acknowledgement.                                                                                                                                           |

`EnablementBlocker` uses `code`. Simple codes are `disabled`, `unconfigured`, `scope-review`, `permission`, `entry-unavailable`, `native-unavailable`, `styles-unavailable`, `manual-retry` and `activation-failed`. A `static` blocker carries the supplied catalog `reasons`. A `required-provider` blocker carries its provider context target. A `required-publication` blocker carries `alias` and `provider`, also a provider context target. It is instance-specific and cannot be bypassed by Retry. It can stop a consumer while leaving its healthy provider active. Required blockers propagate to consumers; optional edges neither enable providers nor add required starts or consent. Declared native permissions and styles remain unavailable in this planner even when the supplied prerequisite gates are empty. Adapter/task diagnostics are not planner input fields and must not be converted to invented activation failures.

## Review provenance and revisions

Call `originalPlanner.compare(issuedPreview, currentPlanner)` with the **original object** returned by that planner's `preview()`. A copied, fabricated or another planner's preview is rejected. Issuance is tracked by object identity in a private `WeakSet`; it proves only local review provenance, not execution authority.

The comparison returns `{ status, reason, preview }`. `status` is `unchanged` or `review-required`. `reason` is `same-input`, `association-changed` or `revision-changed`. `preview` is newly computed against the current captured input. A changed association requires review even if its revision restarts at zero. Within one association, a lower revision throws. A higher revision requires review even when final values match, including a recorded change away and back. Equal revisions with differing planning facts throw rather than claiming freshness. A now-invalid request, such as Retry for a closed opening, also throws during recapture.

The fixture owner must advance revision for every planning-relevant change. This includes artifacts, full versions/fingerprints, declarations, choices, prerequisites, registrations/openings, runtime status/activation identity/history, unavailable required publications and retry policy. Package/component display names and descriptions, and project/window names, are excluded from planning-fact comparison. A presentation-only update can therefore return `unchanged` with refreshed labels. Catalog ordering is retained and compared. Selected-project UI state is not an input and cannot retarget a request.

These checks cannot detect hidden intervening changes if the supplier neither advances revision nor supplies their history. Fixture association/revision values are not registry installation revisions or native service credentials. Comparison neither commits a plan nor closes the race between review and a future save/execution operation.

## Internal usage example

This helper belongs in a trusted repository test beside the planner tests, not in a plugin's activation entry. The test calls it after constructing two complete snapshots under [fixture setup](#internal-fixture-setup-and-complete-snapshot). `initialInput` is the state shown for review. `currentInput` is a later fixture observation whose owner has maintained the [revision contract](#review-provenance-and-revisions). The test supplies a selected project component identity, a registered project ID and the expected catalog case ID. It can use the local `snapshot()` and graph builders in `planner.test.ts`; those helpers are not application acquisition services.

```ts
import { EnablementPlanner } from './planner';
import type { EnablementSnapshot } from './model';
import type { ManifestRuntimeIdentity } from '../../manifest/manifest-runtime-catalog';

function reviewProjectEnablement(
	initialInput: EnablementSnapshot,
	currentInput: EnablementSnapshot,
	component: ManifestRuntimeIdentity,
	projectId: string,
	expectedCaseId: string,
) {
	const original = new EnablementPlanner(initialInput, expectedCaseId);
	const reviewed = original.preview({
		kind: 'project-choice',
		component,
		projectId,
		choice: 'enabled',
	});

	const current = new EnablementPlanner(currentInput, expectedCaseId);
	const comparison = original.compare(reviewed, current);
	return { reviewed, comparison };
}
```

A test inspects `reviewed.changes`, context/instance blockers and ordered starts/stops. It then checks `comparison.status` and the refreshed `comparison.preview`. A required-provider edit or cascade stop sets `requiresConsent`; no test helper grants that consent by calling `compare()`. There is no `execute()` or save method. Do not loop over the registry's single-choice setter or pass these copied instance IDs to a host as genuine project references.

## Worked behavior examples

### Enabling a project consumer

A project-scoped Grammar component requires project-scoped Lexicon. Both inherit an application default of Disabled. The user enables Grammar for project A.

The preview proposes Enabled overrides for Grammar and Lexicon in project A. It explains that Lexicon must be enabled too. Project B's choices do not change. Any missing scope review, native approval or compatibility remains a visible blocker. No callback runs merely to create the preview.

If Lexicon is application-scoped instead, the preview proposes an application-wide Lexicon change and shows its wider impact before asking for consent.

### Disabling an application provider

Index is an application component. Required consumers are active in project A and project B across two windows.

The preview shows the Index choice change and all affected active consumers. After consent and a confirmed save, each host must stop consumers before its Index instance. Under P3, the consumers keep their enabled choices and become blocked. A project that is not open keeps its choice too; it will remain blocked when opened while Index is disabled.

No required dependent may keep running merely because it is not in the currently selected project.

### Failure after a confirmed save

The user approves enabling Grammar and Lexicon. The durable choices are saved, but Lexicon throws during activation.

Lexicon is failed in that host/opening. Grammar is blocked by its failed requirement; its callback need not have run. Saved choices remain Enabled. Unrelated healthy components continue. An unrelated settings event must not retry Lexicon automatically. The owner must explicitly retry the failed activation. A choice-change request alone does not clear failed setup history.

The pure planner describes this distinction without executing it. The separate live fixture implements it for memory writes and logical windows. A production durable save/execution sequence remains unimplemented.

## Delivery stages and remaining approval gates

1. **Planner and review comparison — approved and implemented internally:** capture/copy inputs; resolve effective choices; compose required enablement and dependent-stop impact; report blockers and compare freshness. No writes, callbacks, public SDK exports or default-app changes.
2. **Registry consistency and policy persistence — approved and implemented internally:** [S1–S6](enablement-persistence-review.md) provide a bounded coherent durable read, service-bound revisions, atomic selected-artifact choice batches, retry-policy persistence, shared schema-backed storage and write-outcome rules. Current SQLite schema 3 preserves bundled ownership and choices during upgrade from schema 2. The earlier schema-1 baseline passed local macOS native, Node and packaged default/normal/faults validation. See the [historical schema-1 validation record](change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for evidence and remaining limitations. The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed. These results do not establish packaged coverage for SQLite schema 2 or 3. This does not establish production or storage qualification. This does not certify live runtime impact or connect the planner to Rust.
3. **Opt-in live coordination — 3A approved and implemented internally:** [L1–L7](enablement-live-review.md) define an in-process execution fixture with an explicit fake source, stable structural slots, structured setup/publication observation, exact-instance Retry history, reviewed reconciliation and bounded action ownership. The [browser fixture](enablement-live-review.md#browser-fixture-and-preservation-scope) implements controls and preservation checks with a synthetic graph and two logical owners in one page. It uses independent real workspace registries and activation-independent document/history state, not the full singleton workbench or real native windows. Core review corrections are complete. Final local focused tests, full unit pipeline, repeated live browser tests, fixture Svelte checking and repository lint passed. The existing whole-app typecheck limitation remains separate. The owner approved [B1–B9 and bounded 3B implementation](enablement-native-review.md). Rust planning, the selected catalog, distributed adapters and scoped aggregate encoded accounting are implemented in the isolated native fixture. The [approved shared-native fault adapter and stable replacement router](enablement-native-review.md#approved-shared-native-fault-adapter-and-replacement-routing) are also implemented. A fixture-only Cargo feature enables the adapter in the prototype; normal production builds exclude it. The earlier schema-1 normal and faults campaigns passed locally on macOS. They cover cutoff closures, receipt expiry, full budgets, real transaction/completion uncertainty and three controlled replacement rounds. Native errors preserve typed uncertainty at their origin. See [setup and limitations](enablement-native-review.md#implementation-status-and-caller-setup) and the [exact validation record](change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning). This is bounded fixture validation, not production readiness. The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed. These results do not establish packaged coverage for SQLite schema 2 or 3. Production registry startup, native credentials and external loading remain gated. The separate [bundled application slice](enablement-application-review.md) is session-only.
4. **Bundled application slice — A–D approved and implemented:** Editor integration and Basic Menu run in the real workspace through the component host. Both default to Enabled. Generic planning/execution preserves the strict fixture capture and native parity DTOs. A real session source, singleton lease and reviewed manager keep choices in memory and preserve app-owned editor state through toggles. See the [application contracts](enablement-application-review.md). This does not complete durable integration, external loading or native authorization.

The planner, native storage, bounded 3A fixture and bounded 3B native fixture are approved. Bundled native storage N1–N6 is also approved and implemented internally. T1–T2 acquisition/catalog work is implemented internally. Production lifecycle behavior L1–L6 is approved, but exact live-review, transport and lifetime mechanisms still need review before production migration. Internal storage approval does not authorize application startup integration.

## First-stage test coverage

- Application choices and project overrides have the approved precedence. Inherit and explicit Enabled are distinguishable in the preview.
- Explicitly disabled required providers appear in the proposed choice changes. Automatic prerequisite rechecks propose no silent choice changes.
- Project-local requests do not widen project providers to application defaults. Application providers disclose their wider scope.
- Application-default impact includes unopened inheriting registrations and excludes explicit overrides where appropriate.
- Required cycles and static incompatibility block activation. Optional edges do not add provider starts or consent requirements.
- Application-provider disablement includes required consumers from every affected opening/window. Project-provider disablement stays bound to the correct opening instances.
- Consumers retain choices under P3. Preview data explains their later automatic/manual behavior.
- Review comparison catches changed declarations, choices, prerequisite review/coverage and runtime impact through the supplied association/revision and captured facts. A changed fixture revision detects a simulated away-and-back change; identical values alone do not. Selected-project switches alone do not retarget fixed requests.
- Unconfigured application choices are blockers, not manifest-default fallbacks. Explicit `inherit` differs from omitted input. Retry preserves durable choices, respects Disabled intent and targets the selected instance. Switching automatic/manual policy does not stop active instances or edit their choices.
- Provider failure, consumer blockage and the consumer's own setup failure remain distinguishable. Adapter/task errors do not become blanket component failures.
- Input capture does not retain caller-owned mutable data. Duplicate, stale, incomplete and excessive input is rejected.
- Boundary tests cover exact caps and one-over-cap inputs. Planning performs bounded graph work and never runs author callbacks.

## Source and test entry points

Paths below are relative to the repository root.

- `src/lib/plugins/enablement/planner/model.ts`: all private snapshot/request/preview/comparison types, identity keys and approved caps.
- `src/lib/plugins/enablement/planner/snapshot.ts`: strict snapshot/request validation, coverage, copied frozen records and fixture provenance checks.
- `src/lib/plugins/enablement/planner/planner.ts`: effective choice composition, blocker propagation, ordered start/stop previews and issued-review comparison.
- `src/lib/plugins/enablement/planner/snapshot.test.ts` and `planner.test.ts`: capture boundaries, graph/choice behavior, history, freshness, exact/excess caps and real Rust catalog handoff without executable entry imports.

Run the focused suites from the repository root with the [supported toolchain](../../CONTRIBUTING.md#toolchain). Real producer generation needs the [locked Rust dependency setup](manifest-runtime-plan.md#setup-and-validation-commands):

```sh
pnpm exec vitest run src/lib/plugins/enablement/planner/snapshot.test.ts src/lib/plugins/enablement/planner/planner.test.ts
```

These are Node-environment planner tests, not browser layout, live management or packaged-runtime validation. See the [cumulative validation record](change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for verified results and scope. Existing foundation entry points follow:

- `src-tauri/src/plugin_registry/model.rs`: `EnablementChange`, installation snapshots, scope records and permission data.
- `src-tauri/src/plugin_registry/migrations/20261205122619_create_registry.sql`: `component_enablement_defaults`, `project_component_overrides` and scope-review tables.
- `src-tauri/src/plugin_registry/store/mod.rs`: `package_details`, `project_details`, `change_installation` and transaction entry points.
- `src-tauri/src/plugin_registry/store/decisions.rs`: expected-value enablement updates, scope review and permission decisions.
- `src-tauri/src/plugin_registry/store/tests.rs` and `worker/tests.rs`: retained choices, overrides, review freshness, transaction rollback and write-lifetime tests.
- `src/lib/plugins/manifest/manifest-runtime-catalog.ts` and `manifest-component-assembly.ts`: fixed fixture capture, admission, slot mapping and immutable-choice limits.
- `packages-js/plugins/host/command-component-model.ts`: internal `activationPlan` and `removalPlan` algorithms.
- `packages-js/plugins/host/command-component-host.ts`: execution, publication checks, `planDeactivation`, callbacks and teardown.
- `packages-js/plugins/host/projects/component-project-registry.ts`, `component-project-routing.ts` and `component-project-connections.ts`: live reference provenance, fixed routing and independent leases.
- `src/lib/plugins/manifest/manifest-component-assembly.test.ts`, `packages-js/plugins/host/command-component-host.test.ts` and `e2e/plugin-manifest-runtime.test.ts`: existing runtime and mapping evidence, separate from planner validation.
