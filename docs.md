# Documentation index

Start with the guide that matches your goal:

- [Project context](docs/project-context.md): what Writer's IDE is, what works today, and what is planned. It also maps the main source files.
- [Contributing](CONTRIBUTING.md): toolchain setup, code style, documentation style, and validation commands.
- [Agent instructions](AGENTS.md): the reading and update workflow for coding agents.

## Topic documentation

| Topic                                         | Current design or guide                        | Change history                                       |
| --------------------------------------------- | ---------------------------------------------- | ---------------------------------------------------- |
| Bars, docking, and drag-and-drop              | [Context](docs/dnd/context.md)                 | [Change log](docs/dnd/change-log.md)                 |
| Pagination, footnotes, and shared scheduling  | [Context](docs/pagination/context.md)          | [Change log](docs/pagination/change-log.md)          |
| Browser performance tests                     | [Context](docs/browser-performance/context.md) | [Change log](docs/browser-performance/change-log.md) |
| Plugins, libraries, and core responsibilities | [Context](docs/plugins/context.md)             | [Change log](docs/plugins/change-log.md)             |
| Dependency maintenance                        | [Guide](docs/dependencies.md)                  | Kept in the standalone guide                         |

A topic's `context.md` explains its current design, rules, reasons, and limitations. It links to the relevant source and tests. Its `change-log.md` records what each pull request changed and how it was checked.

For plugin implementation work, see the [implementation plan](docs/plugins/implementation-plan.md). The [external package specification draft](docs/plugins/package-api-proposal.md) separates implemented manifest rules and exported source contracts from remaining runtime/design work. The [internal manifest and resolution guide](docs/plugins/manifest-resolution.md) describes the pure Rust implementation; it is not an author API or production loader. The [resource-loading investigation](docs/plugins/resource-loading-investigation.md) records source findings, packaged macOS prototype results and remaining platform checks. The [shared command contract](docs/plugins/command-contract.md) explains typed named actions. The [internal dispatcher guide](docs/plugins/command-dispatcher.md) describes isolated execution, availability, cancellation, accounting and the internal command lifecycle harness. The harness checks API/command publication and required-consumer lifecycle, and supplies alias-based provider connections, endpoint metadata, activation-owned tasks and UI locale subscriptions. The [project connection guide](docs/plugins/project-connections.md) explains implemented in-memory references, scope checks and independent leases. The opt-in application assembly supplies a complete context with unavailable native services and connects the real workspace registries. The [runtime-profile guide](docs/plugins/runtime-profile.md) explains generated shared artifacts and the independently built plugin fixtures. The [portable SDK guide](docs/plugins/portable-sdk.md) explains private declarations-only packages, external type-resolution checks and the [standalone sample](examples/plugins/portable-sdk/README.md). Production package loading, native authorization and project persistence remain pending. The [file metadata index plan](docs/plugins/file-index-plan.md) describes indexed discovery, notifications and reconciliation without storing file contents. The [registry foundation guide](docs/plugins/registry-foundation.md) describes the owner-approved internal database policy. The [artifact guide](docs/plugins/registry-artifacts.md) explains implemented installation transitions. The [schema baseline](docs/plugins/registry-schema-review.md) links the authoritative 20-table SQL. The [implementation review](docs/plugins/registry-implementation-review.md) maps the implemented typed worker, transactions, integrity API, backup, private migration infrastructure and restore staging to source/tests and Cargo commands. This native foundation is not application-integrated. Real publication, generation switching, native location preparation, live authority and management integration remain pending.

The [manifest-to-runtime integration guide](docs/plugins/manifest-runtime-plan.md) describes the approved, implemented trusted-entry fixture. A private producer runs the real Rust parser/resolver, then a bounded application-owned adapter handles admission and live slots around the existing host. It includes unavailable optional dependencies and failed-opening rollback. It adds no public SDK API, native authority or production loader.

The [enablement and activation planning guide](docs/plugins/enablement-plan.md) records approved P1–P7 and the implemented internal planner-only stage. It explains [complete fixture inputs and caller setup](docs/plugins/enablement-plan.md#internal-fixture-setup-and-complete-snapshot), [review provenance and revisions](docs/plugins/enablement-plan.md#review-provenance-and-revisions), bounds and an [internal usage example](docs/plugins/enablement-plan.md#internal-usage-example). Previews neither save choices nor execute code or grant authority. The separate native persistence stage is implemented; live coordination and normal application migration remain [separately gated stages 3–4](docs/plugins/enablement-plan.md#delivery-stages-and-remaining-approval-gates).

The [enablement persistence review](docs/plugins/enablement-persistence-review.md) documents owner-approved, internally implemented S1–S6: one coherent bounded read, service-bound review stamps, atomic selected-artifact choice saves and persisted retry policy. It explains [Rust caller setup, owned result fields and raw choice meanings](docs/plugins/enablement-persistence-review.md#internal-rust-caller-setup-and-owned-results). Local native and unit validation passed. Packaged schema-3 campaigns remain unverified. Database freshness does not certify live windows, activations or native authority.

For registry startup and recovery work, read the [generation-publication investigation](docs/plugins/registry-publication-investigation.md). It separates earlier disposable Python probes from the authorized compiled test-only harness, checked sealing and worker lease regressions. Cargo tests use isolated temporary directories; no application entry point calls the adapter. Production publication remains gated. The [Native Registry workflow](.github/workflows/native_registry.yml) is configured for three operating systems, not verified as remotely executed. macOS runtime/barrier results do not establish power-loss durability or Windows/Linux support.

The [approved application-integration guide](docs/plugins/application-integration-plan.md) describes the implemented isolated fixture and its shared internal adapters. The [prototype README](prototypes/application-integration/README.md) provides build, native-test and packaged-runner commands. The guide separates fixture contracts and approved budgets from unfinished production startup, shutdown UX, supported-platform qualification and publication enablement.

For current API usage, start with these package guides:

- [Plugins](packages-js/plugins/README.md): add features, manage their lifetime, and connect plugins through declared APIs.
- [Word processing](packages-js/word-processing/README.md): read and edit documents, register commands, and add editor behaviors.
- [Tasks](packages-js/tasks/README.md): schedule incremental work, manage asynchronous operations, and run module-only activation-owned workers. The guide also explains advanced factory services and lifetime ownership.
- [Layout](packages-js/layout/README.md): reuse bar placement, capacity, and drag-and-drop logic.
- [Components](packages-js/components/README.md): reuse buttons, tooltips, and pointer components.

When updating topic documentation:

1. Update the context to describe the current design. Separate working behavior, approved plans, and open questions.
2. Create one changelog entry per pull request per affected topic when work begins. Put it under **In progress** and mark it **In progress / unmerged**. Link the pull request when known. Until then, use the branch name.
3. Update that same entry as the work changes. Describe the cumulative changes, reasons, outcomes, verified checks, and remaining work. Review the context and entry before each commit. If a commit is not authorized, leave the documentation changes in the working tree.
4. Finish the explanation before merge. After merge is confirmed, move the entry into **Merged PRs** in merge-date order. Finalize the status, date, and link using verified evidence. Never invent merge metadata.

Do not add an entry for every commit or session. Do not append conversation transcripts, intermediate-decision diaries, or repeated test logs. This page is an index, not another copy of topic histories.

Use the context/changelog pair for new substantive topics. Existing standalone guides can move to that structure when relevant work next touches them.
