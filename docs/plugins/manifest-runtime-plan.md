# Internal manifest-to-runtime integration

## Status and purpose

**D1–D6 are owner-approved and implemented in an opt-in fixture.** The implementation is internal. PR status is recorded in the changelog. It changes no public SDK export, normal application startup, native authority or publication gate. The [changelog](change-log.md#manifest-to-runtime-integration) records validation and PR status.

A package manifest describes components and their dependencies. The Rust parser validates those declarations. The static resolver determines compatibility without executing code. The TypeScript component host instead consumes executable callbacks and dependencies already bound to live component instances. The private fixture producer and application-owned integration layer now connect those boundaries.

This guide describes that bounded, opt-in integration. It does not enable third-party loading or replace the application's bundled plugin host. It is one part of the [remaining runtime integration work](implementation-plan.md#foundation-slice-and-remaining-execution-checklist), not completion of that checklist item or Part 4.

## Implementation boundaries

| Existing subsystem                                                                 | What it supplies                                                                                                          | Boundary that remains                                                                              |
| ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| [Manifest parser and resolver](manifest-resolution.md)                             | Normalized declarations, static blockers, dependency issues, possible bindings and provider-first required order          | Eligibility is not user enablement, active availability or authority.                              |
| [`ComponentDescriptor`](../../packages-js/plugins/host/command-component-model.ts) | A slot, activation identity inputs, API/command declarations, bound dependencies, capabilities and a synchronous callback | It carries no package-version policy, static blocker, saved choice or permission grant.            |
| [`CommandComponentHost`](../../packages-js/plugins/host/command-component-host.ts) | Publication checks, activation order, rollback, connections, tasks, cancellation and cascade removal                      | Its `disabled` status means inactive. It does not prohibit a required provider from being started. |
| [Application assembly](command-dispatcher.md#internal-application-assembly)        | Real bar/tab adapters, the shared work queue, locale and a complete no-native context                                     | It accepts hand-written descriptors. It is neither a manifest consumer nor a loader.               |
| [Project connections](project-connections.md)                                      | Host-issued references and independently revocable, fixed-opening leases                                                  | Serialized project fields cannot recreate a valid reference. Selection does not retarget a lease.  |

The integration layer handles four responsibilities outside the reusable host:

1. Produce a private serialized handoff from the real Rust parser/resolver, while leaving the application's native modules and IPC unchanged.
2. Map canonical declarations and their matching resolution to host-selected live slots. Resolution alone does not contain every declaration field needed for registration.
3. Apply fixed fixture enablement choices to the entire required closure before registering executable slots. The host's inactive `disabled` status is not a user prohibition.
4. Preserve statically incompatible optional edges as unavailable targets, including through selected-project leases. Runtime API/command contract matching does not replace package-version or static scope checks.

## Approved behavior to preserve

These existing requirements continue to apply:

- Resolve exact package/component identities, consumer-local aliases and API/command majors. Package-release requirements remain separate.
- Required providers start before consumers. Optional dependencies neither start providers nor impose ordering.
- Runtime setup and returned cleanup remain synchronous. The host still checks actual publication of every declared API and command.
- Healthy siblings and successfully started providers survive a different component's activation failure.
- Project components stay bound to one live opening. Application components stay bound to their host/window.
- Explicit project leases do not follow selection. Closing an opening invalidates its references and connections permanently.
- Project selection controls presentation visibility, not service activation.
- User-requested removal retains cascade consent and consumer-first cleanup. Publication loss retains the existing failure behavior.
- Both native service groups remain null. No manifest field grants native access.
- Command accounting, cancellation, safe diagnostics, task ownership and UI placement identity retain their existing implementations.

## Implemented scope

An application-owned integration owner sits above the existing assembly. It is internal and opt-in. It adds no public SDK exports.

The fixture supplies:

- A fixed catalog of repository-owned manifests and their declared files.
- Explicitly imported, trusted entry modules implementing the existing `FrontendEntry` contract.
- Complete, explicit fixture enablement choices.
- Explicit host-created project openings and activation requests.

A host-owned table matches each entry to its canonical package ID, component ID and declared entry path. Missing, duplicate or mismatched bindings prevent admission. Manifest text never selects an import URL.

Static imports can evaluate trusted module-level code before activation admission. This slice prevents inadmissible **activation callbacks** from running; it does not prove a production import gate or byte-verified execution. Fixture entries must not perform feature startup at module evaluation. External module, stylesheet, asset and worker delivery remain separate work.

This fixture does not change application startup, native registry integration or the existing packaged application-integration campaigns. The default app separately uses the approved [bundled session assembly](enablement-application-review.md), whose validation is pending.

## Approved integration contracts

The owner approved all six contracts below. They are implemented fixture contracts, not production defaults.

### D1. Use the real Rust implementation through a private fixture handoff

**Implemented contract:** a private Rust fixture producer calls the actual verified parser and resolver. Do not construct equivalent resolver results by hand in JavaScript. Do not add a production Tauri command.

For the fixed fixture packages, the producer receives developer-owned integrity expectations and retained verified bytes. Repository Git attributes keep these fixture inputs at LF line endings across platforms. The producer still verifies exact on-disk bytes; it does not normalize line endings or refresh expectations. It calls `parse_verified`, then calls `resolve` with an explicit supported-profile list. This tests declared entry/style membership without claiming an installed-package trust decision.

The producer emits one versioned JSON artifact containing:

| Data                                       | Purpose                                                                                                                                      |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------- |
| Fixture schema version and case identifier | Reject stale or mismatched generated inputs.                                                                                                 |
| Input fingerprints and supported profiles  | Record which declarations and compatibility inputs were used. These are provenance, not credentials.                                         |
| Normalized package/component declarations  | Preserve identity, version, scope, entry/styles, defaults, capabilities, effective permission requirements, APIs, commands and dependencies. |
| Matching resolution                        | Preserve blockers, dependency issues, binding classifications, required order and required-cycle groups.                                     |

[Stage 5A](content-permission-compatibility.md) keeps `schemaVersion: 1` for this catalog. SQLite registry schema 3 is independent. Rust emits the sorted union of package and component permissions. TypeScript accepts up to four distinct [operation/resource pairs](manifest-resolution.md#strict-parser-boundary). It rejects unknown operations, mismatched resources and project requirements on application components. Older readers reject `project.content.read` rather than dropping it.

Keep serialization wrappers test-only. Do not make Rust implementation structs a public wire contract. Generate the declarations and resolution together in one producer invocation.

For a file-based handoff, acquisition reads at most the JSON byte cap plus one byte and rejects overflow before UTF-8 decoding or JSON parsing. The producer also enforces that cap while writing; it does not rely on a later consumer check. The TypeScript consumer validates the schema, field types, safe integers, enum values, unique identities, reference coverage and agreement between declaration and resolution identities. Reject unknown or malformed data before constructing the host. It does not reimplement SemVer, cycle analysis or static resolution. Correctness of those results comes from the actual producer and its tests, not an adversarially authenticated JSON channel.

The build/test command must regenerate this artifact before adapter and browser tests. Checked-in hand-written JSON may test invalid-input handling, but cannot substitute for the end-to-end producer path. The producer's filesystem access is fixture tooling, not plugin authority.

**Tradeoff:** this adds a small private serialization boundary and Rust test setup. It avoids a second resolver and leaves production IPC design open.

### D2. Keep instance mapping in one owner per host/window

**Implemented contract:** the integration owner receives an immutable catalog artifact and trusted entry table. It owns a separate application assembly and slot map for each fixture window.

| Static binding                                     | Live mapping                                                                                                      |
| -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `SameWindow`                                       | The exact application-scoped provider slot in this host.                                                          |
| `SameProjectOpening`                               | The exact provider slot in the consumer's live opening.                                                           |
| `SelectedProjectLease`                             | The existing optional provider-identity declaration, resolved only through an explicit host-issued project lease. |
| No valid binding, or an incompatible optional edge | The unavailable optional-target representation in D4, with no invented slot.                                      |

Allocate opaque, bounded slot IDs. Do not concatenate unrestricted identities into slot IDs or use display names as lookup keys. Keep canonical identity and live opening metadata separately. Preserve exact command IDs, contract IDs, majors and aliases; do not trim or normalize them.

A catalog identity can therefore have one application slot per host, or one project slot per live opening. The JSON artifact carries no live references. The owner obtains those references from the existing host.

Reuse the current host's descriptor capture, lifecycle, publication, project routing, API manager and dispatcher. Do not build a second lifecycle engine. Do not expose the raw lifecycle host through plugin context or a new public `/host` export.

**Tradeoff:** a small owner must track instance identity and teardown. The reusable runtime remains independent of manifests and serialization.

### D3. Require explicit, immutable fixture intent and closure-wide admission

**Implemented contract:** supply explicit enabled/disabled choices keyed by fixture host, canonical package/component identity and stable project ID, or null for an application component. Apply the same choice to a fresh opening of that stable project; never use an activation ID as a saved-choice key. Treat those fixture choices as fixed for the fixture lifetime. An enabled choice permits activation; it does not itself start the component. Activation still requires a separate host-controlled request.

Retain `default_enabled` in metadata, but do not interpret it or implement inherit/default persistence in this slice. A missing fixture choice is a configuration error, not an implicit enablement grant. This does not replace the approved production enablement rules.

Admission requires all of the following:

- Static eligibility under the declared supported profiles.
- An enabled fixture choice for that instance.
- One matching trusted entry binding.
- Empty effective native permission requirements.
- No declared stylesheets, because this slice has no stylesheet loader.
- Admissible instances for every required dependency in the same window/opening mapping.

Components with native requirements or styles remain visible as fixture-blocked metadata. The `restricted` component in `@fixture/blocked` declares all four pairs. It passes static resolution but receives `native-services-unavailable` at admission. A content requirement alone also blocks activation. The host never starts a component with only its file requirements satisfied. Keep parser and resolver diagnostics separate from these fixture limitations.

Compute admission over the whole required closure before author activation. Register executable slots only for admitted instances. A required provider denied admission must be unreachable through provider-first activation. Keep blocked rows outside the runtime host instead of overloading its `disabled` status. Do not iterate `required_order` to activate every eligible component.

A denied component and its affected required consumers remain blocked. Unrelated components stay usable. Deactivating an admitted component is a runtime operation, not a change to its fixture choice. Delegate its cascade plan and explicit consent to the existing host.

**Tradeoff:** this proves admission enforcement without inventing settings persistence or automatic prerequisite-retry policy. Live choice changes and management UI remain later design work. The broader runtime/settings checklist stays incomplete.

### D4. Represent unavailable optional targets without synthetic slots

**Implemented contract:** captured dependency metadata has an internal unavailable-target variant. The two existing compatible target shapes are unchanged. The third shape has `binding: 'unavailable'`, `declaredBinding: 'instance' | 'selected-project'`, the declared provider package/component identity and `optional: true`. It retains the alias and requested APIs/commands. Detailed issue codes stay in the owner's diagnostic map.

Use this variant whenever the resolver reports issues on an optional edge, including package-version or scope mismatches, missing packages/components and blocked providers. Also use it when a valid direct-instance edge has no admitted provider instance under D3. No fake provider slot or provider registration is needed.

A compatible selected-project declaration keeps its ordinary identity-based target. The owner's admission policy decides which project openings actually have provider slots. Absence in one opening must not disable that alias for a different opening with an admitted provider.

Capture validates optionality, identity, alias and contract data. For a selected-project declared route, it still requires an application consumer. It does not require a live target or apply compatible-target scope checks to the unavailable variant: scope incompatibility can itself be the static reason it exists. Ordinary compatible targets retain every existing scope check. Registration order must not change this result.

Lookup first preserves consumer lifetime, declared-contract and route validation. Use `declaredBinding` to reject root-context access to a selected-project alias and project-lease access to an instance alias. Only after those checks does the common provider-resolution path return unavailable for the new variant, for both APIs and commands. It never falls back to another live provider with the same identity.

API lookup then yields null, command availability is false, and attempted execution uses the existing `unavailable` command error code. Preserve immediate subscriptions and stale-handle checks. Immutable unavailable targets stay unavailable for this catalog lifetime. Ordinary compatible optional targets can become available when their admitted providers activate; lookup and lease creation still never enable them.

Do not omit the dependency, erase requested contracts, invent sentinel identities or turn an unavailable declared alias into an undeclared author error. Required failures are handled by D3; capture rejects an unavailable target marked required.

This changes an internal host descriptor and routing helper, not `FrontendContext`, `ComponentApis`, `ProjectConnections`, manifest syntax or exported author contracts. Captured unavailable metadata must be copied and frozen like existing declarations.

**Tradeoff:** this is a narrow runtime extension, but more than a lookup boolean. It represents optional edges that have no valid static binding without weakening registration checks for executable targets.

### D5. Own project-slot cleanup and retain separate diagnostic states

**Implemented contract:** the catalog, choices and trusted entry bindings are immutable. Do not implement catalog replacement, package updates, hot re-resolution or automatic retry.

The integration owner creates and owns all fixture project openings; externally supplied openings are outside this slice. Check capacity before calling `openProject`. That call supplies the genuine host-issued reference. Compute the admitted slot set before registration and do not activate callbacks as part of opening.

If registration fails, close the newly created opening through `closeProject`, then unregister descriptors created by that attempt and discard its mappings. The failed reference must be stale, its capacity released, and the same stable project ID available for a later explicit opening. Never close a pre-existing opening or disturb existing application components. If cleanup itself fails, retain that failure and do not report a successful rollback or released capacity. A retained opening is not ready. Its snapshots report blocked admission with `project-opening-not-ready`, even if partial runtime slots remain for diagnosis. Selection, activation and deactivation operations reject it. An explicit `closeProject` retry can finish cleanup. Publish the owner's completed instance snapshot after the operation, not an apparent successful partial opening.

Closing a project first delegates to `closeProject`. That invalidates the reference and revokes affected activations and leases before callbacks. The owner then unregisters its old opening-bound descriptors and removes their slot mappings. Reopening the same stable project ID creates new references and slots. Old contexts, signals and leases never revive. Keep stable presentation placement IDs and retained tab records under the current assembly rules.

Use the existing synchronous mutation/reentry restrictions. Do not add an implicit operation queue or asynchronous activation contract. Final owner disposal tears down its assemblies and maps while leaving externally owned work queues alone.

The owner exposes read-only, host-side snapshots with separate fields for:

- Manifest/static resolution issues.
- Fixture enablement intent and admission blockers.
- Runtime status and activation identity, when a slot exists.
- Workspace adapter and command diagnostic attribution.

Do not collapse these into one boolean or change the host's existing runtime status union. Do not persist diagnostics or expose raw exceptions to plugin contexts. Adapter render failure is not automatically activation failure. Snapshot/subscription callback handling must preserve the host's existing error isolation and reentry rules.

**Tradeoff:** the owner needs an instance/status map. Keeping it separate avoids rewriting the runtime host or implying a completed production management service.

### D6. Bound the fixture and prove the integration before production use

**Approved fixture-only caps:**

| Resource                                          | Approved cap |
| ------------------------------------------------- | ------------ |
| Packages per case                                 | 4            |
| Component declarations across the catalog         | 8            |
| Host/window instances                             | 2            |
| Concurrent project openings per host              | 2            |
| Live registered component slots per host          | 16           |
| Live registered component slots across both hosts | 32           |
| Generated handoff JSON                            | 2 MiB        |

The producer rejects more than four package inputs before acquisition. It uses the existing bounded integrity reader and 65,536-byte per-manifest parser limit, then rejects more than eight total normalized component declarations before calling the resolver. Existing declaration limits still apply. Producer output and consumer acquisition enforce the 2 MiB cap as encoded bytes, not JavaScript character count.

The fixture coordinator creates at most two independent host owners. Each owner checks its project and prospective slot capacity before mutation. Two hosts, two openings per host and eight all-project declarations require at most 32 live slots. Closed-opening descriptors must be removed rather than accumulated. Capacity failure leaves existing references, registrations and activations unchanged.

Run Rust analysis in the fixture producer process, not a renderer task. The bounded TypeScript mapping must not rescan documents or clone the entire workspace. These limits support a small integration proof; they select no production catalog, transport or memory policy.

Use unit tests with independent host registries and a production-built opt-in browser fixture with two pages. Each browser page owns its assembly, so global workspace registries are not accidentally shared between simulated windows. The fixture invokes trusted callbacks; it does not import entries from catalog URLs. Existing application-integration native campaigns remain regression coverage, not evidence that this new mapping already exists.

## Acceptance criteria

### Producer and handoff

- Generate at least one end-to-end case through the real verified Rust parser and resolver. Preserve exact identities, contract spelling, versions, capabilities and binding classifications.
- Reject malformed/oversized handoffs, duplicate identities, mismatched catalog/result references and stale fixture schema/case identifiers before any activation callback.
- Test exact-limit and over-limit package/component counts and encoded JSON bytes, including multibyte text. Verify bounded acquisition, producer output rejection and no resolver/host work after the relevant cap is exceeded.
- Verify declared file membership. Show that a valid file declaration alone does not authorize a missing or mismatched trusted entry binding.
- Preserve unsupported-profile components as blocked metadata. Do not claim that trusted static imports test production import suppression.

### Admission and dependency behavior

- An enabled consumer cannot activate a disabled, statically blocked, unbound, native-requiring or stylesheet-requiring required provider. No callback in the refused closure starts.
- A healthy sibling remains usable. Runtime missing/invalid publication still triggers the existing rollback, not a new static success assumption.
- Required providers start first. Lifecycle-only required dependencies participate even without APIs or commands.
- Optional providers do not start implicitly. Missing/version-incompatible optional aliases remain declared but unavailable for APIs, commands and explicit project leases.
- Cover an optional scope-invalid direct edge, a selected-project edge targeting an application provider, missing targets and fixture-blocked instance targets. Test both registration orders with an independently admitted provider. The consumer stays usable and the affected alias stays unavailable.
- Unavailable aliases still reject wrong-route access, undeclared contracts and stale consumers before normal unavailability. A compatible selected-project alias remains usable in one admitted opening even when another opening has no admitted provider.
- Test a version-incompatible optional edge whose provider has matching API/command contracts and is active for another compatible consumer. It must still remain unavailable on the incompatible edge.

### Identity, lifetimes and presentation

- Same-window and same-opening bindings never cross the two hosts or project openings. Test maximum-length identities without truncation or delimiter collisions.
- Project selection changes visibility without stopping background activation or retargeting existing leases.
- Closing/reopening a stable project ID revokes old work, unregisters stale descriptors and creates fresh opening/activation lifetimes. Application components and unrelated leases survive.
- Inject registration failure after at least one descriptor was registered for a newly owned opening. Verify no activation callback ran, the attempt's descriptors are gone, its reference is stale and the same stable project ID can reopen. Other openings and application components remain unchanged.
- Exercise the exact host/opening/slot maxima and reject excess requests before mutation. Repeated close/reopen restores capacity rather than accumulating stale descriptors.
- User-requested provider removal requires the existing cascade consent. Cleanup remains consumer-first, with the existing batch revocation and retained-call accounting.
- Final disposal removes owned live presentations, listeners and maps. Retained workspace placement/tab records follow existing rules. Both native service groups remain null.

### Validation and scope checks

- Run producer/parser/resolver tests, adapter and existing host/project/dispatcher tests, application assembly tests and the two-page browser cases.
- Check formatting, lint and relevant TypeScript/Svelte diagnostics. Report existing unrelated diagnostics separately.
- Verify no new production Tauri command, native service, external import, stylesheet loader, registry/publication call, SDK export or default-host registration was introduced.
- Do not mark production runtime/settings integration, external package loading or Part 4 complete from these results.

## Setup and validation commands

Run these commands from the repository root after installing repository dependencies and Playwright's Chromium/WebKit engines. The Rust fetch step may access the registry. Normal fixture generation and Rust tests are offline and locked.

```sh
cargo fetch --locked --manifest-path tooling/manifest-runtime/Cargo.toml
pnpm build:manifest-runtime
pnpm test:manifest-runtime:build
pnpm exec vitest run src/lib/plugins/manifest/manifest-runtime-catalog.test.ts src/lib/plugins/manifest/manifest-component-assembly.test.ts
pnpm test:manifest-runtime
```

`build:manifest-runtime` writes the ignored `tooling/manifest-runtime/generated/catalog.json`. Each owner/catalog unit suite and the browser build regenerates that artifact through the real producer. The build check also copies source into an owned temporary directory without Paraglide or SvelteKit output and verifies standalone compilation. The browser config uses a standalone TypeScript config, canonical filesystem paths and the application's real Paraglide generation step. A cold locale build may download the compiler plugins listed in `project.inlang/settings.json`.

`test:unit:ci` includes the new unit, Rust producer and Node tooling checks. Browser Smoke runs the new fixture for each selected engine. Those CI jobs explicitly install Rust and fetch the producer's locked dependencies before tests. New remote CI results must still be verified; earlier application-integration CI runs do not validate this new fixture.

The existing unrelated `Modal.svelte` generic-props error and five DnD warnings still prevent a clean whole-app `pnpm check`. Current validation and exact counts belong to the changelog, not an assumption that all planned production work is complete.

## Internal owner usage

A trusted application fixture first decodes the producer bytes with `parseManifestRuntimeCatalog(bytes, expectedCaseId)`. It supplies that catalog to `ManifestRuntimeCoordinator`. The coordinator validates and copies the catalog before creating at most two window owners through `openWindow(options)`.

Each window supplies its own fixed `entries`, explicit `choices`, and `createAssembly` factory. The factory creates the existing application assembly and receives a command diagnostic callback. Entries bind package/component identity and the exact declared entry path to an explicitly imported `FrontendEntry`. Choices use stable project IDs, not opening or activation IDs. No manifest-controlled import occurs.

The returned owner supports `openProject`, `selectProject`, `closeProject`, `activate`, `planDeactivation`, `deactivate`, `list`, `subscribe`, `diagnostics` and `dispose`. Activation/deactivation receives a canonical component identity and either the actual owned project reference or null for an application component. A refused activation throws before author callbacks; blocked metadata remains available through `list`. Snapshot callbacks cannot synchronously mutate lifecycle state. Raw adapter errors are omitted from the diagnostic view. The owner retains only the latest command diagnostic, not an unbounded history.

For a complete runnable caller, see [`runtime.ts`](../../e2e/fixtures/manifest-runtime/runtime.ts). Playwright invokes that fixture's explicit test controls in two separate pages. This is not a production plugin-management API.

## Source and test entry points

- Private producer and generator: [`tooling/manifest-runtime/README.md`](../../tooling/manifest-runtime/README.md), [`src/lib.rs`](../../tooling/manifest-runtime/src/lib.rs), [`generate.mjs`](../../tooling/manifest-runtime/generate.mjs).
- Catalog and owner: [`manifest-runtime-catalog.ts`](../../src/lib/plugins/manifest/manifest-runtime-catalog.ts), [`manifest-component-assembly.ts`](../../src/lib/plugins/manifest/manifest-component-assembly.ts), with adjacent unit tests.
- Unavailable targets: [`component-unavailable-targets.test.ts`](../../packages-js/plugins/host/component-unavailable-targets.test.ts).
- Browser integration: [`ManifestFixture.svelte`](../../e2e/fixtures/manifest-runtime/ManifestFixture.svelte), [`plugin-manifest-runtime.test.ts`](../../e2e/plugin-manifest-runtime.test.ts), [`playwright.manifest-runtime.config.ts`](../../playwright.manifest-runtime.config.ts).
- Rust declarations and resolution: [`model.rs`](../../src-tauri/src/plugin_manifest/model.rs), [`parse.rs`](../../src-tauri/src/plugin_manifest/parse.rs), [`resolve.rs`](../../src-tauri/src/plugin_manifest/resolve.rs), [`parse_tests.rs`](../../src-tauri/src/plugin_manifest/parse_tests.rs), [`resolve_tests.rs`](../../src-tauri/src/plugin_manifest/resolve_tests.rs).
- Internal runtime model and planning: [`command-component-model.ts`](../../packages-js/plugins/host/command-component-model.ts), [`command-component-host.ts`](../../packages-js/plugins/host/command-component-host.ts), [`command-component-host.test.ts`](../../packages-js/plugins/host/command-component-host.test.ts), [`command-component-regressions.test.ts`](../../packages-js/plugins/host/command-component-regressions.test.ts).
- Project routing: [`component-project-routing.ts`](../../packages-js/plugins/host/projects/component-project-routing.ts), [`component-project-connections.ts`](../../packages-js/plugins/host/projects/component-project-connections.ts), [`project-connections.md`](project-connections.md).
- Application adapters: [`application-component-host.svelte.ts`](../../src/lib/plugins/host/application-component-host.svelte.ts), [`application-component-host.svelte.test.ts`](../../src/lib/plugins/host/application-component-host.svelte.test.ts).
- Existing browser integration: [`ApplicationFixture.svelte`](../../e2e/fixtures/plugins/ApplicationFixture.svelte), [`plugin-application-host.test.ts`](../../e2e/plugin-application-host.test.ts).
- Author contracts remain [`frontend.ts`](../../packages-js/plugins/frontend.ts). New fixture handoff and owner contracts are not author APIs.
