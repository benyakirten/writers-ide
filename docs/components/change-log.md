# Shared UI component change log

## In progress

### `bh/write-wide-combobox` — replace external UI primitives

**In progress / unmerged.** The app and component package use plain CSS. The bar position menu uses the shared dropdown for action and radio items. The dropdown keeps keyboard focus separate from caller-supplied visual highlights. A private positioning helper keeps open popups near their anchors. The ShadCN wrappers, Bits UI, Tailwind tooling, and unused styling helpers are removed. The app retains its theme variables, drag-and-drop library, and Phosphor icon library. See the [docking change log](../dnd/change-log.md) for the bar integration.

`Select` and `Combobox` support single and multiple selection over local options. The caller owns selected IDs. Search text and keyboard navigation do not commit a value. Multiple selection keeps the popup open and exposes removable chips without adding Tab stops. Read-only mode blocks changes without preventing inspection. The list mounts a fixed-height window of rows and only points `aria-activedescendant` at a mounted option. Typed snippets customize content without taking ownership of roles, focus, or event handlers. Async loading is deferred.

The shared package now includes the controlled dialog and toast presentation. The app still owns toast timers, actions, and tooltip context. Editor pagination stays in the app. The approved external plugin-profile exports are unchanged. Public component data and snippet types live in plain TypeScript modules so profile tooling does not need a Svelte-aware type resolver.

Every package component appears in at least one Storybook story. The typed iframe fixture drives Playwright interaction and axe tests. Browser Smoke CI is configured to run these tests on its Chromium/WebKit matrix. The app CSS regressions now exercise the actual plugin manager, demo layout, and workbench focus styling. The manifest-runtime test uses its dedicated fixture runner rather than the main app preview.

**Validation:** On Node 26.8.1, 38 component tests, 140 app browser tests, and both dedicated manifest-runtime browser tests passed across Chromium and WebKit. The complete `pnpm test:unit:ci` pipeline passed. Repository lint and whitespace checks passed. `pnpm check` still reports the pre-existing `KeyboardEvent` listener type error in `e2e/pagination-selection.test.ts` and five DnD warnings. The old `Modal.svelte` props error is gone. These browser results do not qualify packaged Tauri runtimes or replace manual screen-reader checks. Remote CI and native webview validation were not run for this update.

## Merged PRs

None recorded.
