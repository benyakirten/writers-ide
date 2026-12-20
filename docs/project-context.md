# Project context

Writer's IDE is a word processor with an extensible workspace. Writers can use rich-text documents, movable toolbars and multiple views of their work. Fiction authors are the first audience. Other writing uses are welcome.

This page is the starting point for contributors. It separates working code from planned features. Read the relevant topic guide before changing a subsystem.

## Status vocabulary and maintenance

The documentation uses four status labels:

- **Current:** implemented in the documented scope. Say whether it works in the app, an opt-in path, or a test fixture. This does not imply that every use case has been tested or that the work has merged.
- **Accepted direction:** approved by the owner, but not necessarily implemented.
- **Open:** still needs a decision.
- **Tentative priority:** a preference, not a release commitment.

Ask the owner before making an important architectural change. Approval of a long-term goal does not approve every migration needed to reach it.

For documentation updates:

1. Read this overview and the relevant topic's `context.md`.
2. Read only the history needed for the task.
3. Update the topic's description in the same PR as the behavior change. Mark finished work as implemented for its actual scope. Do not wait for merge.
4. Keep one entry per pull request (PR) in each affected `change-log.md`. Update that entry as the work develops.
5. Keep unmerged entries under **In progress**. Use the branch name until a PR is known.
6. After a confirmed merge, move the entry to **Merged PRs** and finalize its merge metadata. Use the verified PR link and merge date.

Write the explanation before merge. Do not use changelogs as session transcripts or repeated test logs. Preserve historical decisions as records of their time. Explain later changes in a new entry.

[AGENTS.md](../AGENTS.md) contains the full update rules. [CONTRIBUTING.md](../CONTRIBUTING.md) covers code style and validation. [docs.md](../docs.md) is the documentation index. GitHub issues provide ideas and history, not authoritative specifications.

## Topic index

| If you are working on…                                    | Read…                                                                                                                               |
| --------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| Bars, floating toolbars and drag-and-drop                 | [Docking context](dnd/context.md) and [change log](dnd/change-log.md)                                                               |
| Pagination, footnotes, page geometry or shared scheduling | [Pagination context](pagination/context.md) and [change log](pagination/change-log.md)                                              |
| Plugins, public APIs or reusable packages                 | [Plugin context](plugins/context.md), [implementation plan](plugins/implementation-plan.md) and [change log](plugins/change-log.md) |
| Browser benchmarks or Storybook test fixtures             | [Browser-performance context](browser-performance/context.md) and [change log](browser-performance/change-log.md)                   |
| Shared UI components or component accessibility           | [Components context](components/context.md) and [change log](components/change-log.md)                                              |
| Toolchain upgrades or dependency checks                   | [Dependency guide](dependencies.md)                                                                                                 |
| Project storage, history or collaboration                 | [Storage and history context](persistence/context.md) and [change log](persistence/change-log.md)                                   |
| Import/export conversion                                  | [Import/export and compatibility UX](#importexport-and-compatibility-ux)                                                            |

Use an existing topic for related work. New substantial topics need a context page and a changelog. Existing standalone guides can move into this structure when relevant work requires it.

## Product and principles

**Accepted direction:** essential writing workflows must run locally, offline and without an account. A project should remain usable without a cloud service.

A useful first release should let an author:

- Import existing work.
- Organize and write chapters.
- Prepare print and ebook versions.
- Export material for an editor.

Scrivener, Ulysses, Novlr, Word and Pages are references, not specifications to copy. This is a personal project with no fixed release deadline. Do not reduce the intended architecture merely to create an artificial minimal release.

The application and official features will remain free. There are no planned paid tiers or official paid-plugin marketplace. Cooperation and creativity guide the project.

This is not a restriction on commercial reuse. Preserve the MIT license and the freedom to fork, modify and redistribute the software.

Optional cloud integrations may be useful later. Collaboration should preferably connect users directly rather than require a central account service.

## Accepted technology and platform boundaries

The technology choices are settled:

- **Tauri** provides the desktop application and system integration.
- **Svelte 5** provides the user interface.
- **ProseMirror** provides the baseline rich-text document model and editing behaviors. The word-processing layer and plugins build on that baseline.
- **Rust** provides backend functionality.

Old exploratory issues do not reopen these choices.

The macOS minimum is **13.3 Ventura**. Tauri's configuration enforces this requirement. The application uses the operating system's browser engine, not a bundled engine version. Page layout may therefore differ between platforms.

Keep the application core small. It provides shared workspace, translation, import/export and plugin-hosting infrastructure. The accepted direction is to implement word processing and feature interfaces as plugins. Official and third-party features must use the same public extension APIs.

Reusable code should live in cohesive packages. Do not create a package for every small helper. Package publication and broader extraction still need decisions.

## Project and content model

### Accepted direction

A project can hold several manuscripts and their supporting material. Authors can skip or invent organization levels. An item can have its own prose and editable children. Supporting material can be shared across items at any level. Documents used in a project belong inside it. Standalone editing, including other formats, is a later goal. Large media collections should load incrementally. See the [accepted storage and history direction](persistence/context.md#accepted-product-direction).

Use ProseMirror for official rich-text editing features. Preserve room for other editors without promising a shared editing or conversion contract. Other views can operate on project organization and metadata. Do not translate the entire manuscript into another rich-text model after every edit.

Stored content will need versioning and migration rules. An import/export format may use a separate intermediate representation: a model used to convert between file formats rather than to edit the live document.

**Current pagination changes the ProseMirror document.** It stores page nodes and splits paragraphs across them. Keep this implementation working.

The future direction is to separate calculated page boundaries from authored content. Text, formatting and explicit page breaks would remain stored content. Calculated layout could differ between views. That redesign needs research, a prototype and owner approval. See [pagination context](pagination/context.md).

### Open storage decisions

Start with a working project folder and one app instance writing to that folder. Compressed copies for transfer and archiving can follow. The content format and storage engine inside the folder are open.

SQLite is implemented separately for the internal host plugin-management registry, with owner approval. This foundation is not connected to application startup or management. That registry stores installation records, component choices, project permission associations and staged-update/recovery metadata. Package files remain in separate directories; activation credentials are not persisted. This does not select the project content or plugin-owned data format.

A project-scoped SQLite file/metadata index is also approved direction, not implemented. It stores no file contents and is not an authoritative application-document catalog. Filesystem notifications and periodic reconciliation maintain it; query pages must not retain native enumeration or database resources between requests. Subscribers receive coalesced invalidation after committed index updates. Queries may return cached/partial results with explicit status and revision. The [status shape](plugins/file-index-plan.md#approved-status-shape) is approved. Async `subscribeIndex()` with initial status delivery and paged `queryIndex()` are approved. The host maintains indexing while the project is open and combines reconciliation requests into one pending pass per running scan. Plugins cannot request scans initially. Store each computer's rebuildable index in application-managed local storage outside the project folder, separate from the host-management database. Exact local directory and schema are implementation details. Corrupt or incompatible index caches rebuild automatically, without changing project files, grants or host settings. Recovery reports status/diagnostics, does not serve unusable records and exposes partial replacement results as uninitialized until initialization succeeds. Failed rebuilds remain visible; retries are bounded. Timer, bounded scan/recovery mechanics and native integration remain open. See the [file-index plan](plugins/file-index-plan.md). Project content storage remains undecided.

The content-storage design must address stable IDs, assets, incremental loading, transactions, migrations and recovery. Do not describe a content format or history engine as chosen merely because it has been discussed.

## Workspace and extension UX

**Accepted direction:** use tabs and resizable split panes. Separate views should be able to scroll independently, including views of the same content. The exact default layout is still open.

Toolbars can sit at any edge of the workspace or float inside it. Plugins can supply central views and toolbar items. Both bars and individual items can move. A move must preserve their contents.

The [docking guide](dnd/context.md) explains the three-unit capacity model and current transfer rules. Layout undo, persistent placement and general component-state transfer are not implemented.

Possible future views include storyboards, sticky-note canvases, print layouts and reflowable ebook previews. Analysis features might identify narrative inconsistencies. These are ideas, not selected implementations. They do not imply an LLM or cloud dependency.

## Plugin safety and capability access

### Accepted requirements, not current guarantees

Frontend plugins are trusted code running in the application's JavaScript environment. They may use ordinary Svelte, supported ProseMirror APIs and external network requests.

Frontend DOM isolation is deferred. Plugins are not currently prevented from reaching the application's DOM. Public APIs describe supported integrations; they are not a security sandbox.

A plugin that can read manuscript text and make network requests can send that text elsewhere. Installation disclosures must state this risk. External installation and its review interface are not implemented.

Backend access must remain much more restrictive. Frontend trust must not imply unrestricted filesystem access, process execution, native libraries or Tauri IPC. IPC is the communication mechanism used to call the Rust side of a Tauri application. Narrow system APIs need actual enforcement and packaged-app tests before external loading is enabled.

**Approved direction, not implemented:** native services will attach private, host-issued activation tokens to requests. Rust will resolve the token's plugin/component identity and grants, validate each operation, and reject invalid or revoked credentials. Native calls made during synchronous activation setup wait behind an approved activation gate; Rust permits execution only after successful setup confirmation. Failure/revocation rejects pending calls. Rust-authorized pending activations with one-use, WebView-bound attachment tickets are approved for credential delivery. Redemption checks current authorization and rejects replay or stale package/grant/project-opening associations. The gate and ticket flow are not implemented; exact wire/confirmation and failure handling remain open. Tokens identify whose authority is used; they do not prove which JavaScript code initiated a call in the shared frontend environment. See [native request identity](plugins/context.md#native-request-identity-and-token-enforcement) for the lifecycle, manifest direction and remaining design decisions. Logging is deferred.

A separate application-owned management/recovery WebView with no plugin imports is implemented in the isolated settings fixture, not the normal app. Rust checks the actual calling WebView, fixed entry, role capability and document-lifetime session. The [approved integration guide](plugins/application-integration-plan.md) covers the implemented fixture and shared selected-opening/cleanup adapters. All design choices and fixture budgets are approved; they are not release defaults. The [fixture README](../prototypes/application-integration/README.md) provides commands and scope. Its replacement campaign prepares current schema-2 inputs through library-backed seeding. See [registry schema status](plugins/application-integration-plan.md#registry-schema-status). The earlier schema-1 baseline passed local macOS native, Node and packaged default/normal/faults validation. See the [current validation record](plugins/change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for evidence and remaining limitations. The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed. This does not establish production or storage qualification. Separate [schema-opening cases](plugins/application-integration-plan.md#fixture-schema-opening-scenarios) exercise current-state preservation and unknown-version refusal without publication calls. Its explicit replacement campaign creates fresh frontend hosts against a fresh service at revision `0`. The native fixture does not change normal app-data paths, registry startup, CSP or capabilities. The separate bundled session uses no registry. The approved [fixture shutdown interface](plugins/application-integration-plan.md#implemented-fixture-shutdown-interface) is implemented in a separate plugin-free fixed-entry WebView. It defaults to Keep waiting and requires separate warning confirmation for native Force quit; it never forces automatically. Its expected forced-exit test preserves failed/incomplete native evidence, not successful cleanup or rollback. Full production shutdown UX remains planned. Plugin credential delivery and native permission grants remain separate work. This is not isolation between plugins in an editor.

Part 4 will load frontend packages; executable backend components will be designed later. The package model must leave room for multiple frontend/backend components. Mandatory permissions can be declared per package and/or component. Project components use per-project acknowledgement, with an explicit application-wide option. Application components require explicit application-wide approval for their own native requirements; execution scope grants nothing by itself. Initial installation is local, updates are manual, and fresh installs include default feature packages. These are approved plans, not current loading or permission guarantees. See [package direction](plugins/context.md#package-loading-updates-and-defaults). The [consolidated contract draft](plugins/package-api-proposal.md#10-consolidated-review-decisions) identifies the remaining author API, native control, runtime-delivery and Basic Menu decisions. The author SDK assembly and initial structure helper API are approved and source-exported. Remaining native wire/schema details and production integration still need review. The [resource-loading investigation](plugins/resource-loading-investigation.md) records a separate standalone fixture prototype. Its integrated unsigned packaged debug run passed 27 normal and seven recovery checks on macOS 27.0.1 arm64, including native pool stages. Direct worker loading failed; a verified-byte Blob worker succeeded. This is not production loading or native authorization validation. Other platforms and macOS 13.3 remain untested.

Prebuilt packages and SHA-256 integrity verification are approved direction. The internal [Rust integrity module](../src-tauri/src/plugin_integrity/mod.rs) now builds candidate per-file records and returns exact owned bytes after verification against a supplied trusted record. It rejects unsafe file types/paths and bounds resource use. The internal [snapshot pool](../src-tauri/src/plugin_resources/mod.rs) now shares verified buffers, enforces host-supplied limits and checks opaque WebView-lifetime associations. The internal [resource route](../src-tauri/src/plugin_resources/route.rs) now provides canonical snapshot URLs, exact encoded-path lookup, GET/HEAD and read-only response headers. The separate fixture exercises both shared helpers through real Tauri requests and window closures. It verifies shared retention, distinct accepted snapshot IDs, unassociated-request denial and release after the last associated window closes. Packaged checks also cover encoded filenames, response metadata, binary MIME and WebAssembly in the main WebView and Blob worker. JavaScript evaluation and ordinary remote script loading remain blocked in that fixture. Recovery imports no packages and retains no snapshots. These are fixture results, not a production URL or lifecycle API contract. The production application still has no runtime pool owner, requester adapter or close-event wiring. Production numerical defaults remain deferred. Accepted-record persistence is implemented in the separate internal registry. Installation, registered application resource routes, browser loading and native-request enforcement remain unimplemented. Future loading must consume verified bytes, not reopen source paths. Hashes detect changes against trusted records; they do not authenticate publishers or establish code safety. Publisher signing remains separate. See [package integrity](plugins/context.md#package-integrity-and-publisher-identity).

No arbitrary native-plugin loading is approved. Frontend plugins currently run in the application's JavaScript environment without isolation.

Project files must not automatically install code, execute plugin requirements or grant permissions. This also matters when receiving data from collaborators.

Project writes should participate in recoverable history. History can help recover damaged content. It cannot undo data theft or protect the user's computer from unrestricted system access.

### Missing plugins and data preservation

When a plugin is disabled or unavailable:

- Preserve its saved data.
- Keep unrelated project content usable.
- Show a placeholder or saved preview where possible.
- Offer inspection, enabling a trusted plugin or conversion of a copy.
- Make destructive removal a separate, explicit action.

A plugin may eventually supply migrations or fallback exporters. Basic preservation must not require executing the missing plugin.

### Current plugin APIs

The internal Rust [`plugin_manifest` module](plugins/manifest-resolution.md) implements strict manifest parsing and deterministic static dependency resolution. It validates approved byte/field/count rules and exact entry/style membership in verified snapshots. It reports profile and required-dependency blockers without blocking healthy siblings. It has no app commands or production runtime callers. A private fixture producer invokes it for the [internal manifest-to-runtime integration](plugins/manifest-runtime-plan.md). Static eligibility is not enablement, active availability, a permission grant or authority to import code.

The private workspace SDK now exports approved `FrontendContext`/entry/contribution contracts, alias-based provider/endpoint types, identity/project/locale types, four-role command types and definition/error helpers. `/svelte` adds frontend aliases; `/native` exports approved native service/data/error contracts and a guard. The root still includes legacy bundled types. Legacy `PluginContext` remains for opt-in examples. The default bundled session uses the internal component assembly, which supplies a complete typed `FrontendContext` with frozen `{ projectFiles: null, externalLinks: null }` native groups and no native authority. Native project services and application registration are not implemented. Persistent registration records exist in the internal registry, with only test constructors for native project-location prerequisites. Registry-root leasing is implemented separately. The [runtime profile fixture](plugins/runtime-profile.md) generates curated artifacts and tests an independently compiled plugin against the same runtime graph as its trusted host. Its 27 exact mappings and runtime exports are browser-tested. Its runtime-builder type facades still use workspace source. The separate [portable SDK builder](plugins/portable-sdk.md) now emits five private declarations-only packages with exact curated exports and Svelte props/snippets/generics. A standalone sample checks them outside the checkout with real dependencies and build tools, strict Svelte checking and an audit of every compiler source. The same sample builds and runs against the current shared profile. The internal SQLite registry foundation is implemented but not application-integrated. A production release profile, loader, native authorizer and installer remain unfinished. See the [execution checklist](plugins/implementation-plan.md#foundation-slice-and-remaining-execution-checklist).

An [isolated command dispatcher](plugins/command-dispatcher.md) now implements dependency-bound execution, availability, validation, copies, reservations, cancellation and safe diagnostics. It uses internal payload/accounting primitives. An internal component lifecycle harness now validates API/command publication, creates activation-owned command bindings and provider connections, and plans required-consumer activation/removal for host-selected slots. Its complete no-native context includes frozen identity, alias-based provider APIs with endpoint metadata, managed tasks and activation-owned UI locale delivery. Internal `createApplicationComponentHost` defaults to real bar/tab registries, the shared application `workQueue` and `createApplicationLocale` over `LocaleManager` (`en`/`fr`, both `ltr`). It now also implements [in-memory project references, scope routing and independent leases](plugins/project-connections.md). Project/application context combinations stay fixed, and copied/foreign/stale references are rejected. It also stages toolbar/view registrations with component-scoped runtime identities and stable placement identities. Project selection changes visibility without retargeting or stopping activations. Opt-in production adapters use one shared workspace that filters project-owned UI while retaining placement, capacity and open-tab records. Registering a view does not open a tab. See [UI routing](plugins/command-dispatcher.md#ui-contributions-and-workspace-mounting). The opt-in browser fixture uses production `MainView`, docked and floating bars. Production project-registration integration, layout/settings persistence, manifest-to-runtime integration and native access remain unimplemented. A separate trusted fixture implements bounded manifest-to-runtime integration; it does not change normal application startup. Internal registry records are separate from the in-memory references. The default bundled session uses this assembly without project registrations or openings. There is no author-facing host-construction entry point. Typed arrays use approved [binary-only semantics](plugins/command-contract.md#typed-array-binary-semantics-and-inspection-limits), excluding custom properties without enumerating indices. General reflection and responsiveness limitations remain. The SDK exports `CommandInvocationError` as an `Error` subclass with a required diagnostic ID; diagnostic storage and application integration remain separate work.

The generic host manages activation, cleanup, toolbar/view/command contributions and task utilities. It does not contain formatting commands or a formatting service.

A **provider** is a plugin exposing an API that other plugins can use. Consumers declare the provider, contract name and exact API-major version they need. Required providers activate first. Optional integrations can be absent. Removing a required provider needs confirmation because its consumers must stop first.

Provider API objects become unusable when either plugin stops. This prevents retained API methods from acting after cleanup. It does not restrict arbitrary browser JavaScript. See [provider contracts](plugins/context.md#cross-plugin-contracts-and-dependencies) for versioning, notifications and error-reporting rules.

The word-processing provider lets consumers inspect live editor state and build edits inside synchronous callbacks. It validates the chosen view and revision before dispatch. Background results use the same validation. Changed state, including a selection change, makes an old target stale. Results are discarded rather than applied to another location.

Do not retain a mutable transaction across `await` or a cooperative yield. The provider cannot prove where a retained transaction came from if its original document is unchanged. It also cannot undo direct edits made through a raw `EditorView`.

Plugins can register ProseMirror **behaviors**, such as input rules, decorations and transaction hooks. Registration updates the existing editor state with the same schema. It preserves the document, selection, history and state of surviving plugins. Managed behaviors run before the existing host plugins. Failed behaviors are disabled and reported. These guards cannot interrupt arbitrary loops or undo callback side effects.

Basic Menu now uses this provider. Its formatting rules remain part of the feature. Quick Format and the [behavior examples](../src/lib/editor/prosemirror/behaviors/README.md) demonstrate independent consumers. They are opt-in examples, not enabled in the default application.

Plugins can register node and mark renderers for existing schema types. This first Part 3C slice is implemented. Dedicated APIs own conflicts, connection cleanup, and registration-wide quarantine with schema fallback. An optional Svelte adapter supports ordinary components and stable ProseMirror-owned editable content. Ordinary behaviors still cannot supply renderer maps. Optional layout invalidation connects renderer-set and dimension changes to PageObserver without invalidating on every source notification.

Read the [plugin context](plugins/context.md#existing-content-renderers-part-3c-first-slice-implemented) and [word-processing guide](../packages-js/word-processing/README.md#part-3c-renderers-for-existing-content) for complete rules. The [renderer examples](../e2e/fixtures/word-processing/README.md) are opt-in, not enabled in the default app. The current editor still uses the existing schema and pagination model. New node/mark types, schema lifecycle, and missing-content preservation need separate approval.

The [runtime profile guide](plugins/runtime-profile.md) explains the generated artifacts, independent plugin build and fixture limits. It links the tooling and browser source. Ordinary `FrontendContext.tasks` now accepts module-only worker requests. The internal host binds exact per-activation package URLs to trusted byte reads, and the library owns Blob Worker cleanup. Explicit service construction returns `AdvancedTaskService` with synchronous factory support; legacy bundled `PluginContext` retains that advanced service. Production native authorized byte-source and profile integration remain separate work.

The owner approved P1–P7 for [enablement and activation planning](plugins/enablement-plan.md). The internal planner-only stage is implemented in `src/lib/plugins/enablement-planner.ts`, `enablement-planner-model.ts` and `enablement-planner-snapshot.ts`, with two focused test files. It captures complete bounded fixture inputs, previews scope-aware choice changes and ordered runtime impact, preserves dependent choices during cascade, and compares issued reviews using fixture association/revision. Read [caller setup](plugins/enablement-plan.md#internal-fixture-setup-and-complete-snapshot) before using these private APIs. The planner saves no choices, imports no component entries and invokes no callbacks or native authority. The owner also approved S1–S6 in the [registry consistency and policy persistence guide](plugins/enablement-persistence-review.md), now implemented internally. Rust supplies coherent bounded durable reads, service-bound shared revisions, atomic selected-artifact choice batches and retry-policy storage. The earlier schema-1 baseline passed local macOS native, Node and packaged default/normal/faults validation. See the [current validation record](plugins/change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for evidence and remaining limitations. The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed. This does not establish production or storage qualification. The pure bundled native planner adapter is implemented internally. Complete production durable/live acquisition and application integration remain absent; the bounded 3B fixture is separate. The owner approved L1–L7 and stage-3A implementation with “Yes.” The [live execution guide](plugins/enablement-live-review.md) describes the implemented private in-process coordinator, explicit fake source and logical-window owners. It documents [setup and operations](plugins/enablement-live-review.md#internal-caller-setup-and-inputs), stable slots, exact-instance Retry history, structured setup/publication observation, source/live review freshness and separate memory-write/runtime outcomes. Planner instances require `unavailableRequiredPublications` arrays, including empty arrays. The [implemented browser fixture](plugins/enablement-live-review.md#browser-fixture-and-preservation-scope) uses a synthetic graph and two logical owners in one page. Each has independent injected real workspace registries, with activation-independent ProseMirror document/history ownership for preservation checks. It is not the full singleton workbench or a real multi-WebView test. Core review corrections are complete. Final local focused tests, full unit pipeline, repeated live browser tests, fixture Svelte checking and repository lint passed. The existing whole-app typecheck limitation remains separate. The [3B native/multi-WebView bridge](plugins/enablement-plan.md#delivery-stages-and-remaining-approval-gates) is separately approved and implemented in the isolated fixture. Durable production migration still requires separate approval. Registry-backed startup and external loading remain gated. The separate bundled application slice below is session-only.

The owner-approved bounded [native enablement bridge](plugins/enablement-native-review.md) is implemented in the isolated fixture. It includes Rust planning, selected-artifact capture, broker-owned saves, real manager/workspace adapters and scoped aggregate encoded accounting. The [approved shared-native fault adapter and stable replacement router](plugins/enablement-native-review.md#approved-shared-native-fault-adapter-and-replacement-routing) are implemented. The prototype enables the adapter through a fixture-only Cargo feature; normal production builds exclude it. The earlier schema-1 normal and faults campaigns passed locally on macOS. They exercise real transaction/completion uncertainty and controlled retirement, draining and service replacement. See the [validation record](plugins/change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for exact results. This is bounded fixture validation, not production readiness. The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed. Registry-backed startup, native credentials, external loading and durable rollout remain gated. The owner approved all A–D contracts in the [application review](plugins/enablement-application-review.md). Their implementation in the current application uses source-neutral shared planning/execution, a real bundled session source, a browser-mounted singleton lease and reviewed management. Word processing and Basic Menu are application-scoped and both default to Enabled. Basic Menu's bundled declaration also defaults to Enabled. Choices reset on reload. The editor remains app-owned. No public SDK contract, persistence or native authority changes. The review records local automated validation, the owner-confirmed macOS packaged walkthrough and passing CI. Existing typecheck and packaged-platform limitations remain.

**Implemented internally:** the owner approved N1–N6 in the [durable bundled-choice review](plugins/enablement-bundled-durable-review.md). Schema 2 records bundled ownership, and private native operations initialize, read and atomically save choices using existing registry transactions and stamps. Production implementation, IPC, live management integration and storage qualification remain separate gates. The normal application still uses session-only choices. Earlier schema-1 packaged results do not establish schema-2 packaged coverage; see the [current implementation record](plugins/change-log.md#durable-bundled-plugin-planning).

**Accepted direction:** the owner approved L1–L6 behavior in the [production lifecycle review](plugins/enablement-bundled-durable-review.md#production-lifecycle-proposal-for-review): one managed workspace, trusted-document authority, editor-independent startup, native-owned actions and explicit failure handling. Hide-first shutdown shows status after five seconds or on failure; reopening waits for cleanup and explicit Quit wins. macOS retains only the application process after last-window cleanup; Windows/Linux exit unless reopening. Production wiring remains gated separately from the approved internal protocol. The owner-approved [T1–T2 acquisition/catalog slice](plugins/enablement-bundled-durable-review.md#next-contract-checkpoint-coherent-acquisition-and-catalog-agreement) is implemented internally: one native choices/policy read and one shared build-time structural descriptor, with trusted callback registration and no new native planning API. The [W1–W8 protocol review](plugins/enablement-bundled-protocol-review.md) now covers message families, bounded receipts, reconnect and native lifetime evidence. Its W1–W4 ownership and request/receipt flow is approved. W5 capacities, retention and timers are also approved. W6–W7 lifetime-model contracts are approved, but native platform checks are still required before real window wiring. W8's typed contract and bounded internal implementation are approved and implemented in [`src-tauri/src/plugin_management/`](../src-tauri/src/plugin_management/). Pure submodels provide typed primitives, native caller/attachment/renewal authority, protected capacity accounting, a closed wire codec, receipts and lifecycle transitions with typed effects. The pure bundled planner now shares unchanged private semantic code with the strict artifact fixture adapter. It accepts coherent native choices/policy, fresh observations and current issued targets, retains the original stamp, and returns typed plan/work/write intent without effects. Choice no-ops retain write intent; Retry does not write. Policy review has no runtime actions and needs a separate later recheck. System rechecks cannot write or grant Retry. Internal `Value` graphs are adapter-created only, not a public JSON input path. An internal management owner now joins these models to request dispatch and an original-session registry driver. Its [renewal bootstrap and protected full-read contract](plugins/enablement-bundled-protocol-review.md#renewal-bootstrap-and-protected-full-reads) is approved and implemented: attachment replies supply the initial renewal challenge, and full status/result reads share a protected reply slot. The overall protocol payload limit remains 1 MiB. No production durable broker, window driver or durable Save-and-close mutation fence is implemented. `lib.rs` declares only the internal module; `run()` and normal session-only behavior are unchanged. The preceding W8 slice passed 83 focused model tests. Current implementation results and remaining limitations are in the [cumulative changelog](plugins/change-log.md#durable-bundled-plugin-planning). Limited local macOS smoke attempts are recorded below; no complete native platform campaign has passed. Production integration and platform/storage qualification remain separate gates.

The [bundled lifecycle fixture plan](plugins/bundled-lifecycle-fixture-plan.md) describes the implemented plugin-free campaign. The original smoke set and recovery/hidden-progress extension include the approved [manual readiness notification](plugins/bundled-lifecycle-fixture-plan.md#manual-status-readiness). The [six-case replacement foundation](plugins/bundled-lifecycle-fixture-plan.md#implemented-replacement-foundation-slice) now implements its approved bootstrap, staged effects and per-lifetime evidence contract. Exclusive opt-in selectors choose smoke, all or an exact ID without changing default campaigns.

The catalog marks **26 of 47 variants implemented**; 21 remain unimplemented and explicitly not-run. There are now 26 distinct historical passing local macOS variants across separate invocations. The two new L10 results provide current runtime evidence for their tested pre-final-documentation snapshot. The older 24 variants remain historical evidence for their tested snapshots. Smoke stays frozen at the original ten IDs. The earlier approved 11-case sequence reran the six replacement-foundation cases, then ran the five L09 Quit-race cases. All 11 passed sequential exact-selector runs without runtime code changes or retries. Eight verified graceful exit code 0 and scratch removal. `l07-completion-loss`, `l07-destroy-during-create` and `l09-show-uncertain` verified expected-incomplete exit code 2 with retained scratch, not graceful cleanup. Native report assertions and supervisor process-tree cleanup were verified for all 11.

The earlier 11 have desktop evidence for their tested pre-L10 source snapshot, not the current L10 implementation. They share one native/frontend source-hash pair, but have distinct rebuilt executable hashes; they are not one binary artifact. The older 13 results, including the coordinated manual switch-away case and expected-incomplete L05 cases, remain historical evidence with varying source hashes. Four distinct historical failed cases remain retained: the earlier three and the prior `l10-last-window` failure. This is not a single clean smoke aggregate, full-matrix PASS or common-source 26-variant run. The five-case desktop authorization is consumed and complete. No further desktop execution is approved.

The six replacement-foundation cases have approved exact contracts and completed portable implementation. They are `l06-old-incarnation-replay`, `l07-completion-loss`, `l07-destroy-during-create`, `l08-reopen-frontend`, `l08-reopen-native` and `l09-before-create`. All six are automatic exact-ID cases. Four require graceful exit code 0. The two L07 creation-negative cases require expected-incomplete exit code 2 and scratch retention. **All six passed separately approved local macOS desktop runs.** The four graceful cases verified cleanup and scratch removal. The two L07 cases verified expected-incomplete termination with unfinished ownership and retained scratch, not successful cleanup. Native and JavaScript validators independently check multiple lifetimes. The report root and trace schemas are unchanged.

The fixture uses no registry, real feature host or manuscript data. Qualification remains false, and the full selector cannot PASS. The [implemented Quit-race slice](plugins/bundled-lifecycle-fixture-plan.md#implemented-quit-race-slice) covers five additional L09 cases under an [approved exact contract](plugins/bundled-lifecycle-fixture-plan.md#approved-exact-quit-race-contract). The shared internal model now separates `ReadyToShow` from `Showing` through native-only `begin_show`. Native code aborts never-shown candidates only through exact model effects and actual destruction. Successful Show after Quit requires fresh empty generation-zero consent and the frontend acknowledgement, without initialization or starts. Cancellation retains the visible disabled child and cannot pass the automatic case. All five passed in the earlier approved 11-case local macOS sequence above. Portable integration checks, including L10, passed for the pre-fix baseline; see the [cumulative validation record](plugins/change-log.md#durable-bundled-plugin-planning). No production wiring, public SDK or permissions change. Renderer-crash triggering, actual creation refusal, platform-native Quit/Reopen, complete navigation evidence and minimum-version/architecture coverage remain gates. Production integration, further execution, broader desktop campaigns, VM execution and new privileges remain separately gated. Manual reruns require coordination.

The [two-case L10 slice](plugins/bundled-lifecycle-fixture-plan.md#implemented-last-window-and-fixture-quit-slice) and its [exact contract](plugins/bundled-lifecycle-fixture-plan.md#approved-exact-last-window-and-fixture-quit-contract) are approved and implemented. The catalog includes `l10-last-window` and `l10-fixture-quit`. They add five seconds of macOS Idle observation between two native UI acknowledgements, separately attributed fixture Quit and exact one-shot permit finalization through status retirement. The approved assertion is `fixture-native-quit-intent`, not menu activation. The inspected public Tauri menu API has no portable activation method. Actual application-menu/Dock routes remain separate and unimplemented. Before the validator fix, full portable integration checks for L10 passed; see the [cumulative validation record](plugins/change-log.md#durable-bundled-plugin-planning). The full main native library suite and main Clippy results remain prior evidence and were not rerun. The earlier six-case sequence stopped at the failed `l10-last-window` attempt after four passing regressions; `l10-fixture-quit` was not run in that sequence. The failed attempt remains failed with retained evidence. The owner then approved both validator fixes and portable checks. The native and Node validators now accept the [optional, strictly bound `exit-source-gate-retained` observation](plugins/bundled-lifecycle-fixture-plan.md#optional-unclassified-exit-observation). It grants no Quit or exit authority and replaces none of the required L10 evidence. Full portable final checks for this fix passed: the static frontend build, combined Node checks, fixture all-target native suite, fixture Clippy with warnings denied and formatting checks. See the [durable validation record](plugins/change-log.md#durable-bundled-plugin-planning) for verified results and scope. The owner separately approved local macOS `l10-last-window`, then `l10-fixture-quit`, with inspection between launches, a stop on the first unexpected result and no automatic retry. Both passed in separate invocations without runtime changes or retries between them. Both verified native code 0, all assertions, graceful cleanup, supervisor process-tree cleanup and scratch removal, without exceeding the deadline. They share one tested native/frontend source pair, not a verified identical rebuilt binary. See the [completed two-case results and evidence limits](plugins/bundled-lifecycle-fixture-plan.md#completed-two-case-local-macos-sequence). The two-run approval is consumed and complete. No further desktop execution is approved. The earlier results for the original 24 variants remain evidence for their tested pre-L10 snapshots. Smoke selection, production wiring, public APIs, permissions and qualification gates are unchanged.

The approved read-only [native macOS route investigation](plugins/bundled-lifecycle-fixture-plan.md#native-macos-route-investigation-and-proposed-next-scope) found a public Reopen callback, but no cancellable AppKit termination-request bridge in the locked Tao delegate. Code-absent ExitRequested also occurs after last-window destruction and cannot identify explicit Quit. The two manual Dock Reopen cases remain a provisional recommendation, not the selected next task. Their exact contracts, the application-menu route choice and any new termination hook still need approval. No implementation or additional desktop run is authorized.

After the [production-versus-laboratory lifecycle review](plugins/enablement-bundled-durable-review.md#lifecycle-complexity-and-readiness-review), the owner approved session-only real-application close safety as the next planning scope. Reuse existing internal ownership models and keep laboratory proof machinery out of the application driver. Whole-workspace always-prompt Cancel/Discard consent and opt-in development/verification delivery are also approved while actual Quit routing remains unresolved. The [native responsibility boundary](plugins/enablement-bundled-durable-review.md#proposed-native-integration-boundary) is also approved: controlled creation, separate workspace/status permissions, retained-state recovery and native-only destruction. The [bounded implementation contract](plugins/enablement-bundled-durable-review.md#bounded-close-safety-implementation-contract) is also approved, including admitted-action settlement, read-only workspace fallback on status failure and reload refusal during opt-in verification. The design checkpoint is complete. The separately authorized [first session-preparation slice](plugins/enablement-bundled-durable-review.md#implemented-first-slice-reversible-session-preparation) is implemented internally. It blocks new managed actions and automatic starts, retains admitted work and safety stops, and supports current-handle resume after fresh observation. Normal startup does not call it. The owner authorized editor/pagination fencing and the [revised discard-only ordering](plugins/enablement-bundled-durable-review.md#discard-confirmation-cutoff-and-model-capture). Input and pagination remain live before confirmation. Cancel resumes session admission without dropping pending editor input. Confirm Discard establishes an irreversible model cutoff. The opt-in Discard mode synchronizes the fence without requesting native acceptance. The private session cleanup bridge is implemented. Pending input transactions after that cutoff may be rejected. Composition settlement does not block this discard-only path; a future Save and close still needs it. Application-level closing interface intent is approved. The [exact local fence contract](plugins/enablement-bundled-durable-review.md#approved-and-implemented-exact-fence-contract) is owner-approved and implemented internally. It retains one confirmation promise, waits for entered updates, rejects later roots including selection changes, pins mounts/membership and cancels pagination jobs. Cleanup permits only plugin-subset removal that preserves model state and retains every constructor-original state plugin, including baseline history. Capture checks owner membership pinning. The default provider forwards its real private `whenCleanupSettled()` result through the bundled catalog to session-owned cleanup. Public disposal remains synchronous. SDK contracts are unchanged. Session shutdown awaits coordinator shutdown and pending physical removals before closing the source, even after assembly disposal fails. Cleanup failure makes management unavailable and prevents lease replacement. Retained preparation handles recheck session availability before resume, so delayed failure cannot release preparation or restart automatic work. Duplicate-handle and settlement-promise identity and stale-handle rules are preserved. Real-manager integration tests verify held-gate waiting, preserved model/history/mount state and an actual `updateState` failure. The normal route does not invoke confirmation. The [default-off Linux startup adapter](plugins/enablement-bundled-durable-review.md#opt-in-linux-startup-adapter) connects the private startup gate and receiver for the fixed packaged workspace. The opt-in adapter has compiled and passed selected desktop checks on Ubuntu. See the [shutdown readiness checklist](plugins/enablement-bundled-durable-review.md#shutdown-readiness-checklist) for the verified scope and remaining release gates. A risk-based readiness table is not a change to acceptance scope. Durable qualification, existing product promises and the approved test/platform gates remain in force.

The [private Rust session-close controls](plugins/enablement-bundled-durable-review.md#implemented-private-rust-close-controls) now implement the strict codec, serialized close core and bounded in-process transport. The core's one-shot dispatch check does not make the later platform call atomic. The opt-in Linux adapter registers startup enrollment and gates workspace attach/read. Its [manual Linux workflow](plugins/enablement-bundled-durable-review.md#ubuntu-build-and-optional-startup-verification) offers separate default-off checks for startup, same-URL reload refusal, and revoked-binding refusal. Both reload cases require the original document and editor to survive a native denial. The revoked-binding case also requires explicit attach and read refusals through the existing IPC command and checks editor survival again. An explicit [Ubuntu Close/Cancel verification mode](plugins/enablement-bundled-durable-review.md#ubuntu-close-and-cancel-verification) adds native Close veto and reversible session preparation. The owner reported a passing packaged Ubuntu run. A separate, default-off [pre-acceptance Discard mode](plugins/enablement-bundled-durable-review.md#ubuntu-pre-acceptance-discard-verification) freezes the workspace only on confirmation. It verifies the exact retained native fence and leaves the workspace open. A separate default-off [accepted-close mode](plugins/enablement-bundled-durable-review.md#ubuntu-accepted-close-verification) requires confirmed GTK hiding of the registered window before it allows awaited frontend host cleanup. Native drain stays pending in that case. The owner reported a passing packaged Ubuntu accepted-close check; the artifact has not been independently reviewed. A separate default-off [native drain and exit mode](plugins/enablement-bundled-durable-review.md#ubuntu-native-drain-and-exit-verification) waits for owned native work, requires the registered workspace’s actual destruction, and gates normal Linux exit on a one-shot model permit. The owner reported a passing packaged Ubuntu run. The [validation record](plugins/change-log.md#durable-bundled-plugin-planning) distinguishes reported passes from independently reviewed evidence. Ordinary startup does not enable close safety.

The [default-off Linux slow cleanup case](plugins/enablement-bundled-durable-review.md#ubuntu-slow-cleanup-status-verification) holds the real workspace lease while Core requests status at least five seconds after acceptance. The status WebView has a separate read-only command and readiness gate. The verifier authorizes lease release only after native Close hides the exact status window. Normal exit requires destruction callbacks for both windows. The owner reported a passing Ubuntu workflow run. The artifact has not been independently reviewed. A [standalone Ubuntu workflow choice](plugins/enablement-bundled-durable-review.md#standalone-ubuntu-status-readiness-check) measures fixture request and callback order without activating application IPC.

The [default-off Linux injected failure case](plugins/enablement-bundled-durable-review.md#ubuntu-injected-host-cleanup-failure-verification) requests status from Core’s failed barrier instead of its timer. The real lease is not released. Native Close hides status without clearing failure. The supervisor requires expected incomplete termination of the process group, not graceful exit. The supplied Ubuntu artifact confirms this verdict.

The [default-off Linux status show failure case](plugins/enablement-bundled-durable-review.md#ubuntu-injected-status-show-failure-verification) exercises fallback only after status registers and connects. It waits for the original fenced workspace to map and for its page to become visible before installing a failure banner. Status remains hidden, with reads revoked. Both window obligations remain and the supervisor expects incomplete termination. The owner reported that the packaged Ubuntu rerun passed. Its artifact has not been independently reviewed.

The [default-off Linux status creation failure case](plugins/enablement-bundled-durable-review.md#ubuntu-injected-status-creation-failure-verification) injects known non-creation before status registration or native construction. It keeps the real lease and shows the original fenced workspace using the same banner. It requires no status window and expects incomplete external termination. The opt-in executable passed on Ubuntu ARM64 in a local VM. See the [validation record](plugins/change-log.md#durable-bundled-plugin-planning) for the GitHub run and its evidence limits. The separate [uncertain creation fixture](plugins/enablement-bundled-durable-review.md#ubuntu-uncertain-status-creation-verification) reports failure before the status page connects while retaining the hidden native window. The separate [retirement fixture](plugins/enablement-bundled-durable-review.md#ubuntu-uncertain-status-retirement-verification) lets cleanup finish and checks that the retained window is destroyed before normal exit is authorized.

## Plugin developer experience

**Accepted direction:** ordinary Svelte should be easy to use. Other UI frameworks should remain possible. Do not require Svelte for every future third-party interface. Current editor renderer APIs accept standard ProseMirror constructors, with an optional Svelte adapter. Broader cross-framework UI integration still needs design.

Developer tooling priorities are:

- A scaffolding command.
- A development host with hot reload.
- Typed APIs and sample projects.
- Automated integration tests.
- Packaging and compatibility tools.
- Documentation for both people and agents.

The optional shared UI library should provide useful components without forcing every author to use it. Grafana's plugin workflow is a reference, not a dependency decision.

Translation support belongs to the core platform. Approved direction is for the host to supply selected locale, text direction and change notifications through the same public API for official and third-party plugins. Plugins own their messages and fallbacks, but may reuse supported translation libraries or provider APIs. The [`context.locale` snapshot/subscription contract](plugins/package-api-proposal.md#4-the-activation-context) has exported `LocaleSnapshot` and `PluginLocale` types and activation-owned delivery. The opt-in component assembly reads the real `LocaleManager`; English and French both use left-to-right direction. An optional shared translation provider service is a future candidate, not a Part 4 requirement; its API and catalog behavior are undecided. Paraglide is connected to the app; its private generated messages are not the plugin API. The default bundled session now receives this locale service through the component assembly.

## History and collaboration

**Accepted direction:** durable project history with named branches and alternate versions. It should cover text, formatting, organization, notes, research, assets and plugin data. Workspace layout and preferences may be tracked separately or optionally.

Preserve abandoned undo paths across reopening. Include actions such as moving and deleting chapters. Cmd/Ctrl+Z follows the active branch, not the focused panel. Distinguish major points from minor edits and keep all undo points unless explicitly removed. Support comparing and selectively applying alternate versions without erasing versions that are not selected.

Support manual Save and default-on autosave through the same save operation. A save captures a revision and must not prevent further editing. If a save fails on normal close, keep the project open with its pending edits. Crash recovery, undo grouping and explicit removal rules are open. Git is a candidate, not a selected history engine. See [open storage and history decisions](persistence/context.md#open-decisions-before-implementation).

Design offline exchange and later live collaboration around a shared model for project items and changes. Collaboration should work between users' computers where possible. One writer per local folder does not limit a future session to one editor. [Hosted sessions and CRDTs](persistence/context.md#offline-exchange-and-live-collaboration) are options, not selected designs. Identity, transport, conflict handling and shared data structures are not selected. Neither simultaneous editing nor durable branching project history is implemented.

Pagination should default off in future collaborative sessions, with an explicit override. Different views may need different layouts. This policy is not implemented because collaboration is not implemented.

## Import/export and compatibility UX

**Accepted direction:** use a conversion model between file formats. Visual fidelity is the main priority. No conversion framework is selected.

Potential formats include DOCX, EPUB, LaTeX, OpenDocument and Typst. Supported subsets and priorities still need validation. ProseMirror's extensibility does not guarantee faithful editing or export of every layout.

The intended workflow is:

1. Choose an output format and profile.
2. Check compatibility.
3. Export directly when supported.
4. Otherwise explain recommended conversions and offer detailed review.
5. Distinguish exact preservation, visual approximation, reduced editability and omitted content.
6. Apply lossy changes to a copy or output, not the original project.
7. Offer previews, reusable profiles and an expandable report where practical.

For unsupported imported content, preserve source data where feasible. Explain the limitation and offer a usable fallback. Do not silently discard content. The exact fallback representation is still open.

Link users to [GitHub issues](https://github.com/benyakirten/writers-ide/issues) for concrete format requests. Ask for small, non-sensitive examples, not private manuscripts.

Conversion decisions should be repeatable for the same content, profile, converter version and resources. Font availability and browser layout can still produce different page breaks.

## Performance requirements

**Accepted target:** responsive operation on a computer with **8 GB RAM**, including large books and multi-book projects. This is a target, not a verified capacity claim.

- Start quickly and make useful content editable early.
- Load offscreen content incrementally.
- Render only needed items in large collections where practical. This is called virtualization; full document virtualization is not implemented.
- Keep DOM measurement work close to the visible area. Current pagination focuses on visible pages, but that is not full virtualization.
- Split main-thread work into short cooperative steps. Other edits and cancellation can occur between steps.
- Use one shared scheduler for pagination and plugin tasks. Do not give each plugin a separate frame allowance.
- Encourage task helpers, but do not require a generator for every action. Short commands and synchronous hooks stay immediate.
- Use Web Workers for suitable CPU-heavy frontend work. Promises alone do not move computation off the UI thread.
- Use asynchronous request/result workflows for backend work. The backend must also avoid blocking the UI through synchronous calls.

No end-to-end startup or latency target has been verified. No maximum project size is established. The [browser performance suite](browser-performance/context.md) checks paragraph split search and limits measurement probes. It does not enforce timing thresholds or measure the whole editor.

## Current implementation map

Paths are relative to the repository root. They are source entry points, not stable plugin APIs.

### Application and workspace

| Area                        | Start here                                                                                        |
| --------------------------- | ------------------------------------------------------------------------------------------------- |
| Startup and app composition | `src/routes/+page.svelte`, `src/routes/+layout.svelte`, `src/routes/+layout.ts`, `vite.config.ts` |
| Workspace shell             | `src/lib/editor/Editor.svelte`, `src/lib/editor/MainView.svelte`, `src/lib/editor/Tab.svelte`     |
| Central views and tabs      | `src/lib/editor/state/tab-state.svelte.ts`, `src/lib/editor/state/tab-state-registry.svelte.ts`   |
| Bars and floating placement | `src/lib/editor/state/`, `src/lib/editor/bars/`, `packages-js/layout/`                            |
| Plugin host and manager     | `packages-js/plugins/`, `src/lib/plugins/`                                                        |
| Shared UI and tooltips      | `packages-js/components/`, `src/lib/components/`, `src/lib/services/tooltip.svelte.ts`            |

The route acquires `BundledApplicationSession` in browser `onMount`. That session owns the application-scoped editor-provider and Basic Menu slots and exposes a reviewed facade to `BundledPluginManager`. The provider is displayed as Editor integration. The default desktop window is 1200 × 800 and resizable. Both choices start Enabled and reset on reload. The route still registers the editor view directly. The provider owns API resources, not editor views. Feature toggles do not remount the editor. Failed final cleanup retains the singleton lease instead of admitting an overlapping host.

The workspace shows central windows side by side. A complete tab/split interface is not finished. Bars retain placement and capacity information while a plugin is disabled. Layout persistence and restoring minimized floating bars remain incomplete.

App state files provide compatibility access to the layout library. Toolbar registries use explicit component props. Unknown toolbar IDs show placeholders. In the opt-in component assembly, project visibility ownership survives disablement. Inactive tabs, item controls/gaps and all-invisible non-empty bar shells are hidden without changing IDs, insertion indexes or costs. Truly empty bars and selected-project disabled placeholders remain visible. Separate full per-project layouts remain a [deferred investigation](plugins/implementation-plan.md#deferred-work-and-future-candidates), not a promised feature.

### Editor and extension implementation

Most editor source is under `src/lib/editor/prosemirror/`:

| Area                           | Entry points                                                                                        |
| ------------------------------ | --------------------------------------------------------------------------------------------------- |
| Registered editor views        | `prose-mirror-editor.svelte.ts`                                                                     |
| View, schema and dispatch      | `view/ProseMirrorView.svelte`, `view/editor.ts`, `view/schema.ts`, `view/nodes.ts`, `view/marks.ts` |
| Editing compatibility wrappers | `view/actions.ts`, `view/selection.ts`                                                              |
| Provider adapter               | `word-processing.svelte.ts`                                                                         |
| Default formatting             | `menu/basic/`                                                                                       |
| Independent examples           | `menu/quick-format/`, `behaviors/`                                                                  |
| Existing plugin assembly       | `plugins.svelte.ts`, `view/editor.ts`                                                               |

The editor currently loads sample content. View IDs differ from document IDs. Multiple views of one document do not synchronize edits. Enter, page-aware Backspace and history shortcuts remain app-owned. Basic Menu owns formatting shortcuts for its activation lifetime. Backspace outdents paragraph starts before deletion and handles automatic page boundaries and explicit breaks. See [pagination contracts](pagination/context.md#paragraph-continuity-history-and-indexes) for selection, Unicode and scope limits.

`packages-js/word-processing/` contains public editor contracts and reusable service code. It supports synchronous access, commands, strict result validation, behavior registration, and dedicated existing-type node/mark renderers. Its `svelte` entry supplies component adapters. Its public `/structure` entry exports read-only block grouping extracted unchanged from PageLayout, whose old methods delegate to it. Basic Menu owns formatting actions, selection coverage and policy; legacy app wrappers delegate to them. `splitParagraph` remains app-owned. Basic Menu still uses private UI translations/icons/string utilities and is not separately packaged. Package implementation starts in `src/rendering-manager.svelte.ts`, `src/renderers.ts`, `src/svelte-views.svelte.ts`, and `src/renderer-layout.ts`. Renderer service, adapter, and layout tests are linked in the [plugin source map](plugins/context.md#editor-and-feature-integrations). New behaviors update existing editor states. Accepted root and appended transactions pass through app dispatch; `view/page-indexes.ts` normalizes page indexes.

Pagination lives in `src/lib/editor/state/page-layout.svelte.ts`, `src/lib/editor/state/page-observer.svelte.ts` and `src/lib/components/pagination/`. The app's `src/lib/editor/state/work-queue.svelte.ts` exports its shared queue from `packages-js/tasks/`.

### Other platform code

- Rust startup is in `src-tauri/src/lib.rs` and `src-tauri/src/main.rs`. The backend currently has the Tauri greeting command and opener plugin, not project storage or conversion services. Internal `src-tauri/src/plugin_integrity/` and `plugin_resources/` implement verified bytes and resource helpers. `src-tauri/src/plugin_manifest/` contains normalized declarations, strict parsing, limited SemVer matching and static resolution, with parser/resolver tests. These modules do not implement production installation, loading or native authorization.
- The owner-approved internal `src-tauri/src/plugin_registry/` foundation implements typed async operations, a bounded FIFO SQLite worker, schema 2 with 21 tables, including bundled catalog ownership, transactional installation/permission/scope records, backup and restore staging. Resource-settings Stage A is implemented internally: eight safe-integer limits and a separate canonical-decimal revision, atomic resource operations, shared migration-backed initialization and current-schema restore. The permission `HostSettings` remains two fields. The [approved settings design](plugins/resource-settings-plan.md) also includes authorized Stage B, implemented internally as a fake-source, transport-independent coordinator/client fixture with opt-in application assembly ledger integration. The client reads/subscribes without a setter and preserves existing counters and admitted-call limits. Its 16-operation/64-subscriber defaults are fixture bounds, not approved production transport budgets. See [internal setup and lifetime](plugins/resource-settings-plan.md#internal-fixture-setup-and-lifetime). The owner also approved all decisions and bounded implementation of the [internal real-registry Rust coordinator](plugins/resource-settings-plan.md#internal-rust-coordinator-and-remaining-production-integration), now implemented. It uses an injected ready `RegistryHandle` with explicit caps and a supplied Tokio runtime. Awaited settings shutdown drains operations, delivery and its validity watcher before registry/runtime teardown; owner drop only initiates closure. Already-selected callbacks may run after closure. [Internal lifecycle observation and live-store invalidation](plugins/registry-implementation-review.md#lifecycle-invalidation-and-observation--current-implementation) are implemented. Every opener requires explicit positive queue, lifecycle-reader and validity-reader caps through `RegistryCapacity::with_observers`. A per-service atomic latch and one bounded settings watcher invalidate idle native associations. Confirmed saves/conflicts retain their outcomes; late standalone reads are withheld after invalidation. The separate application-integration fixture adds frontend transport, settings IPC/UI and saved-settings loading. Production registry IPC, registry startup and saved-settings UI remain absent. Internal authorization does not authorize production integration; publication and external-loading gates are unchanged. Windows persistence research remains deferred. The shared lifecycle core and generation-bound sealing are implemented internally, not application-integrated. [`location.rs`](../src-tauri/src/plugin_registry/location.rs) acquires a stable sibling lease without creating the registry root. `Registry::open_owned` validates an existing current-schema database beneath that root; it does not select or initialize a generation. Internal `Registry::open_owned_with_upgrade` retains an explicit host-chosen non-overwriting backup destination for the supported schema-1 to schema-2 migration. It validates current schema 2 without a backup. Explicit schema-1 upgrades require full source validation and a non-overwriting backup before mutation. Ordinary opening rejects schema 1, and both paths refuse unknown versions or nonmatching definitions. Saved settings are preserved. The shared `SelectedRegistry` adapter validates a strict selector and opens only its named generation. Its ordinary and explicit upgrade paths validate the current baseline or refuse unknown storage, with separate readiness/cleanup ownership. Separate opening-failure cleanup receipts observe worker completion; they do not retain a connection already closed by failed initial opening. Multiple `SettingsAssociation::closed().await` waiters support fixture transport closure. No production startup or automatic backup-retention policy is added. The bounded backup helper uses approved fixture limits of two retained attempts, 8 MiB per backup database and 16 MiB total evidence. It preserves failed attempts and never prunes to make room. These limits are not production retention defaults. [`worker/lifecycle/mod.rs`](../src-tauri/src/plugin_registry/worker/lifecycle/mod.rs) keeps replacement services on the same SQLite thread with fresh service epochs, stale-revision rejection, sticky shutdown and recovery-only failure retention. Maintenance request constructors remain test-only. [`generation/mod.rs`](../src-tauri/src/plugin_registry/generation/mod.rs) creates fresh generation directories and databases together and seals them with retained ownership. The strict 64-byte selector and consuming publisher are implemented internally and runtime-compiled. Generation paths derive from random physical IDs. Publication and fresh readiness are separate steps; lifecycle cleanup retains seal, publication and reopen failures on the SQLite thread. Production preflight refuses every platform because none is qualified. Production maintenance request adapters, first-run startup, recovery IPC/UI, installation and native authority remain absent. The separate 61-byte selector/fault probe remains `cfg(test)` only. New test-only qualification helpers model cache loss against the publisher sequence and capture sanitized CI filesystem observations; they do not qualify storage or enable publication. See the [registry implementation and source/test map](plugins/registry-implementation-review.md).
- Shared reactive services live in `src/lib/editor/state/` and `src/lib/services/`. Most still use module-level instances. `src/lib/utils/observable.ts` supports events and shortcuts.
- Localization uses `project.inlang/settings.json`, `messages/`, `src/lib/services/locale-manager.svelte.ts` and generated `src/lib/paraglide/` code. Browser language falls back to English. French messages still include English text, and some UI text is hard-coded. `LocaleManager` independently starts in English. Saved language preferences are not implemented.
- UI code uses plain CSS, shared Svelte controls, Phosphor icons and app-level theme variables. Theme variables are not a finished theme/settings platform.
- `pnpm-workspace.yaml` lists the root and five private packages: plugins, layout, components, tasks and word processing. None is a published SDK. Reusable library instances do not import application singletons.

### Current gaps that must not be described as completed

These features remain unfinished or unimplemented:

- Durable save/load and a project storage schema.
- Import/export conversion services.
- Branching project history and collaboration.
- Synchronized views of the same document.
- External plugin loading and enforced native permissions.
- New content-type registration, schema lifecycle, and missing-content preservation.
- Complete extraction of editor assembly into plugins.
- Frontend isolation, if pursued later.
- A complete central tab/split interface.
- Complete translations and saved workspace/settings.
- Full document virtualization for very large projects.

## Validation and topic navigation

Run checks from the repository root. [CONTRIBUTING.md](../CONTRIBUTING.md) explains the commands and supported toolchain. [Dependency maintenance](dependencies.md) covers upgrades and outstanding advisories.

```sh
pnpm check
pnpm lint
pnpm test:unit:ci
pnpm test:smoke
pnpm test:tasks
pnpm test:plugins
pnpm test:enablement-live
pnpm test:plugin-profile
pnpm test:word-processing
pnpm test:e2e
pnpm test:performance
pnpm build
```

The isolated application-integration fixture has an approved, implemented [cross-platform runner and manual Windows/Linux workflow](../prototypes/application-integration/README.md#packaged-campaign). Its default suite has eight scenarios: two resource-policy, four shutdown and current/unknown opening cases. Separate enablement selectors retain 13 normal and 18 faults stages. The earlier schema-1 baseline passed local macOS native, Node and packaged default/normal/faults validation. See the [current validation record](plugins/change-log.md#bhcreate-plugin-enablement-layer--enablement-and-activation-planning) for evidence and remaining limitations. The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed. This does not establish production or storage qualification. Historical platform results remain in the changelog for their tested snapshots. Supported-platform and storage qualification gates remain unchanged.

The separate [manifest-to-runtime fixture](plugins/manifest-runtime-plan.md) implements the approved trusted-entry mapping layer. It connects real verified Rust parser/resolver output to bounded window/project owners, closure-wide admission and unavailable optional targets. Local unit and two-page Chromium/WebKit checks passed. It changes no production loader, SDK export, native authority or default host. The owner reports passing CI and app verification for this baseline. Per-platform reports have not been independently reviewed.

For internal native registry/integrity work, run from `src-tauri`:

```sh
cargo test --locked --lib command_resource
cargo test --locked --lib opening_upgrade_tests
cargo test --locked --lib migrations
cargo test --locked --lib recovery
cargo test --lib plugin_registry
cargo test --lib plugin_integrity
cargo test --lib
cargo check --lib
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

The [registry guide](plugins/registry-implementation-review.md#source-tests-and-validation) links source, tests and evidence limits. [Native registry checks](../CONTRIBUTING.md#native-registry-checks) includes focused commands for the selector, platform candidates, consuming publisher and publication lifecycle. The [Native Registry workflow](../.github/workflows/native_registry.yml) configures stable Rust checks on macOS 15, Windows latest and Ubuntu 24.04. The [plugin changelog](plugins/change-log.md#native-registry-design) records verified per-platform CI results and remaining failures; minimum-macOS evidence is separate. Verified three-platform CI covers the gated publication implementation after its Windows import correction. The cache-aware campaign, environment collector and artifact upload also passed three-platform CI after the Windows empty-lock-file fixture correction. The [inspected storage reports](plugins/registry-publication-investigation.md#inspected-ci-storage-observations) expose remaining storage evidence gaps, including Linux journal barriers disabled without observed cache protection. The [native storage lab](../tooling/registry-lab/README.md) provides opt-in scratch-device tooling and a private Rust workload. Its safety tests are non-destructive. One separately authorized UTM prefix-replay campaign and cleanup completed. Reviewed evidence supports the normal acknowledgment cases but leaves two directory-barrier controls masked and host-cache behavior unobserved. New native attempts still need explicit exact-device approval. No platform/storage configuration is qualified for production publication. Windows candidate helpers return `Unsupported`; the separate test-only harness stops at an unsupported directory barrier. Resolving that barrier remains a required cross-platform plugin-management and Part 4 gate, not permanent exclusion. Library runtime/barrier tests do not prove power-loss durability, production publication or packaged native authorization. Local regression results are recorded in the changelog.

Choose checks that exercise the changed behavior:

| Check                  | What it covers                                                                                                                         |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| Unit tests             | State, transfer rules, commands, scheduling, pagination logic and plugin APIs                                                          |
| App smoke/e2e          | Real typing, selection, undo, geometry, docking, focus, locale fallback and plugin management                                          |
| `test:tasks`           | Built workers, buffer transfers, cancellation and shared queue ownership                                                               |
| `test:plugins`         | Provider dependencies, removal confirmation, API invalidation and error reporting                                                      |
| `test:plugin-profile`  | Independent plugin and portable sample builds, shared runtime identity, CSS/assets, cancellation and ordinary module task Blob workers |
| `test:word-processing` | Editor access, independent formatting, behavior registration, input rules, decorations and workers                                     |
| `test:performance`     | Focused Storybook paragraph-search benchmarks                                                                                          |

The dedicated task, plugin, runtime-profile and editor fixtures build separately from the app. Run their commands explicitly; the main app e2e configuration excludes their test files. Browser Smoke CI runs each suite for its selected engine. `test:unit:ci` also includes SDK runtime/type checks, Node profile/build/server checks and portable SDK/sample checks. Run `pnpm test:plugin-sdk` for focused declarations and external sample validation. `pnpm build:plugin-sdk` writes private declarations-only packages to `node_modules/.cache/plugin-sdk`; these are not published SDK packages. The runtime-profile fixture relies on an immutable server and trusted transport for native imports and stylesheet fetches. Its prefetch checks cannot bind later fetch bytes. It implements the ordinary `module: URL` worker API and snapshot-bound byte-source adapter, not production native resource authorization or release-profile integration.

Unit tests use jsdom, which does not calculate browser layout. Use real-browser tests for geometry. The docking suite covers pointer and keyboard moves, capacity limits, floating bars, cancellation, overlapping bars and viewport changes. Pagination tests cover page creation, content preservation, forward/reverse selections and undo.

These tests do not establish complete accessibility, real-touch behavior, native plugin permissions or packaged-app safety. Playwright Chromium and WebKit represent Tauri's engine families, not the installed WebView2, WKWebView or WebKitGTK runtimes. Firefox is outside the Tauri browser matrix. Tests also do not verify the oldest supported macOS version.

Browser timing results are diagnostic. They are not Tauri timings or comparable limits for arbitrary machines. Storybook is not yet a complete plugin development host or end-to-end performance test environment.

See the [plugin changelog](plugins/change-log.md) for recorded test results, existing diagnostics and the intermittent selection-timing limitation. Results are evidence for a particular change, not a promise that every future checkout passes.

SvelteKit configuration lives in its Vite plugin. Deployment remains static and client-only. `$lib` and `@/*` remain compatibility aliases.

## Tentative priorities and issue references

The earlier tentative sequence was pagination, drag-and-drop, then import/export. It is not a fixed milestone or release commitment.

Useful issue references include:

- Editing: [#15](https://github.com/benyakirten/writers-ide/issues/15), [#24](https://github.com/benyakirten/writers-ide/issues/24), [#72 headers/footers](https://github.com/benyakirten/writers-ide/issues/72).
- Workspace: [#20](https://github.com/benyakirten/writers-ide/issues/20), [#41 drag-and-drop](https://github.com/benyakirten/writers-ide/issues/41), [#45 central views](https://github.com/benyakirten/writers-ide/issues/45), [#71 shared-document views](https://github.com/benyakirten/writers-ide/issues/71).
- Storage/conversion: [#46](https://github.com/benyakirten/writers-ide/issues/46), [#50](https://github.com/benyakirten/writers-ide/issues/50), [#66](https://github.com/benyakirten/writers-ide/issues/66).
- Developer experience: [#36 translation](https://github.com/benyakirten/writers-ide/issues/36), [#65 shared UI](https://github.com/benyakirten/writers-ide/issues/65), [#12 Storybook](https://github.com/benyakirten/writers-ide/issues/12).

Check each issue's status and the current implementation before using it as a specification.
