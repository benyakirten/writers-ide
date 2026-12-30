# Organizing source code by API

The [contributor standard](../../CONTRIBUTING.md#organize-code-around-apis-and-ownership) applies to TypeScript, Svelte and Rust. Organize files around the operations that callers use. Group private implementation files with the API that owns them. A folder can show that a coordinator calls smaller modules. It cannot show every runtime call.

## Current ownership map

The working branch groups these files by API. These moves do not change public SDK exports or grant native access.

- **Reusable plugin code:** [package exports](../../packages-js/plugins/package.json) remain at the root, `/native` and `/svelte`. The [component host](../../packages-js/plugins/host/command-component-host.ts) coordinates `host/api/`, `host/projects/` and `host/workers/`. `dispatch/` handles invocation, payload validation and resource accounting. `commands.ts` defines author contracts. `providers/` supplies the facade used by both hosts. Internal imports from the workspace do not publish these APIs.
- **Application plugins:** [bundled sessions](../../src/lib/plugins/bundled/bundled-application-session.ts) use `host/` for application adapters and `enablement/core/` for planning and execution. `manifest/` owns catalog parsing and component assembly. `session/` owns startup and close clients. The legacy host and manager live in `legacy/`. Both paths use `presentation/`.
- **Enablement:** the [planner](../../src/lib/plugins/enablement/planner/planner.ts) calculates impact. Its model and snapshot helpers have independent callers in `core/` and `live/`. Keep these imports explicit. The [clean-copy parity test](../../prototypes/application-integration/enablement-parity.test.mjs) must include the planner and manifest catalog. Rust and TypeScript both consume the [bundled descriptor](../../src/lib/plugins/bundled/bundled-catalog.json).
- **Workspace:** `src/lib/editor/state/` groups [docking](../dnd/context.md), [pagination](../pagination/context.md) and [tabs](../../src/lib/editor/state/tabs/tab-state.svelte.ts). Shared events, scheduling and the workspace discard fence remain at their common level. The [local project workspace](../../src/lib/editor/local-project/LocalProjectWorkspace.svelte) coordinates `outline/`, `revision-history/`, `file-menu/`, `file-updates/` and `insert-elements/`. These features share the project client and presentation slot.
- **Integration tests:** `src/lib/testing/` groups persistence, presentation, task and word-processing tests with their fixtures. Keep cross-feature tests at the level they exercise.
- **Rust:** [startup](../../src-tauri/src/startup/mod.rs) exposes mode validation, the opt-in Linux driver and selected test helpers. Its evidence, exit, status and work modules stay private. [Project storage](../../src-tauri/src/local_project/storage.rs), [plugin management](../../src-tauri/src/plugin_management/mod.rs) and the [registry](../../src-tauri/src/plugin_registry/mod.rs) keep their existing ownership.

Do not mirror the whole application tree inside each package. ProseMirror views, the Basic Menu, translation services and the shared layout, task and word-processing packages already have distinct entry points. Preserve framework routes, generated sources and standalone fixture boundaries. Review changes to public contracts or ownership before implementing them.

## Checking future moves

Trace relative imports, aliases, test discovery, build scripts, embedded Rust assets and documentation links. Compare the discovered tests before and after each move. Run the [repository checks](../../CONTRIBUTING.md#validation). For package changes include the [portable SDK sample](../plugins/portable-sdk.md) and [runtime profile](../plugins/runtime-profile.md). For Rust changes check formatting, tests, Clippy and relevant feature builds. Browser tests exercise layout and mounting. They cannot establish native authorization.

See the [change log](change-log.md) for validation and the [native services plan](../plugins/native-services-plan.md) for the next design review.
