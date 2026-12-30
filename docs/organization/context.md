# Organizing source code by API

The [contributor standard](../../CONTRIBUTING.md#organize-code-around-apis-and-ownership) applies to TypeScript, Svelte and Rust. Organize files around the operations that callers use. Group private implementation files with the API that owns them. A folder can show that a coordinator calls smaller modules. It cannot show every runtime call.

## Scope and order

**Approved:** do the repository-wide organization work first, in the same PR as the [plugin backend work](../plugins/native-services-plan.md). Include areas outside plugins. Use small, reviewable groups of moves. Keep mechanical changes separate from behavior changes. Finish the organization checks before starting native plugin implementation.

**Current state:** the standard is documented. The source tree has not been reorganized under this plan. The groups below are review targets, not prescribed folder names. Preserve coherent modules. Do not move files solely to meet a file count. Review any change to public contracts or responsibility boundaries before implementing it.

## Execution checklist

1. **Map callers before moving files.** Trace imports, exports, Rust visibility and shared test helpers. Record cycles and paths used by configuration, package builders, generated declarations, scripts and documentation. Identify public, workspace-only and private entry points. Check baseline tests before the first move.
2. **Pilot the enablement planner.** Start with [the planner](../../src/lib/plugins/enablement-planner.ts), its model, snapshot helpers and two test files. Try a single `enablement/planner/` folder. Check which helpers the core and live coordinator actually use. Update the browser fixture and native parity tooling alongside the application. Verify test discovery and planner parity before repeating the pattern.
3. **Group reusable plugin APIs.** Review the command dispatcher, payload checks, reservations, resource settings, project connections, provider APIs and component lifecycle. Keep [package exports](../../packages-js/plugins/package.json) stable at the root, `/native` and `/svelte`. The [application host](../../src/lib/plugins/application-component-host.svelte.ts) also imports workspace internals. Do not publish those as SDK entry points. Run the [portable SDK sample](../plugins/portable-sdk.md) and [runtime profile checks](../plugins/runtime-profile.md).
4. **Group application integration.** Review enablement planning and live execution, manifest assembly, bundled catalog and sessions, startup and close, and presentation. Keep Svelte and Tauri integration separate from reusable contracts. Check bundled startup, management and fixture consumers.
5. **Review the wider frontend and tooling.** Include editor state, local project storage clients, workspace and docking, ProseMirror, pagination, shared components, translation, other packages, test support and prototypes. Follow the [topic index](../project-context.md#topic-index) for subsystem invariants. Respect framework routes, generated files and test-runner conventions. Check browser behavior where layout or mounting is involved.
6. **Review Rust ownership across the repository.** Start with [local projects](../../src-tauri/src/local_project/mod.rs) and [plugin management](../../src-tauri/src/plugin_management/mod.rs). Inspect the remaining host, crate and fixture modules. Check command registration, module paths, feature flags and embedded assets. Preserve existing storage ownership and narrow visibility. Keep working module boundaries where they already express the API.
7. **Verify the complete pass.** Update current guides, source links and affected topic logs with each group. Record the groups moved, areas intentionally left in place and validation gaps. Review whether import or visibility checks can prevent concrete regressions. Do not add arbitrary folder limits. Then resume the native services inventory.

## Validation

Use the [repository checks](../../CONTRIBUTING.md#validation). Start with the moved module's tests. Compare discovered tests before and after moves. For frontend changes, run `pnpm check`, `pnpm lint`, `pnpm test:unit:ci`, relevant browser tests and `pnpm build`. For Rust, run `cargo fmt --check`, `cargo test` and `cargo clippy --all-targets` from each affected crate. Check feature-specific builds separately. A passing application build alone does not verify independent plugin builds or packaged IPC.
