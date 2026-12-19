# Shared UI component change log

## In progress

### [PR #90](https://github.com/benyakirten/writers-ide/pull/90) — replace external UI primitives

**In progress / unmerged.** The app and component package use plain CSS. The bar position menu uses the shared dropdown for action and radio items. The dropdown keeps keyboard focus separate from caller-supplied visual highlights. A private positioning helper keeps open popups near their anchors. The ShadCN wrappers, Bits UI, Tailwind tooling, and unused styling helpers are removed. The app retains its theme variables, drag-and-drop library, and Phosphor icon library. See the [docking change log](../dnd/change-log.md) for the bar integration.

`Select` and `Combobox` support single and multiple selection over local options. The caller owns selected IDs. Search text and keyboard navigation do not commit a value. Multiple selection keeps the popup open and exposes removable chips without adding Tab stops. Read-only mode blocks changes without preventing inspection. The list mounts a fixed-height window of rows and only points `aria-activedescendant` at a mounted option. Typed snippets customize content without taking ownership of roles, focus, or event handlers. Async loading is deferred.

The shared package now includes the controlled dialog and toast presentation. The app still owns toast timers, actions, and tooltip context. Editor pagination stays in the app. The approved external plugin-profile exports are unchanged. Public component data and snippet types live in plain TypeScript modules so profile tooling does not need a Svelte-aware type resolver.

Every package component appears in at least one Storybook story. The typed iframe fixture drives Playwright interaction and axe tests. Browser Smoke CI is configured to run these tests on its Chromium/WebKit matrix. The app CSS regressions now exercise the actual plugin manager, demo layout, and workbench focus styling. The manifest-runtime test uses its dedicated fixture runner rather than the main app preview.

**Validation:** On Node 26.8.1, 38 component tests, 140 app browser tests, and both dedicated manifest-runtime browser tests passed across Chromium and WebKit. The complete `pnpm test:unit:ci` pipeline passed. Repository lint and whitespace checks passed. `pnpm check` still reports the pre-existing `KeyboardEvent` listener type error in `e2e/pagination-selection.test.ts` and five DnD warnings. The old `Modal.svelte` props error is gone. These browser results do not qualify packaged Tauri runtimes or replace manual screen-reader checks. Remote CI was not run.

**Packaged macOS launch:** The unsigned debug `.app` built with locked, offline Cargo dependencies on arm64 macOS 27.0.1. Launch Services started the bundled executable. The window server reported an on-screen 1200 × 800 window owned by that process. This confirms a packaged launch and native window creation, not frontend rendering or menu behavior. Accessibility automation and screen capture were unavailable without additional desktop permissions. The owner reported that the toolbar menu behaved as expected in that package. The position button now also shows a localized tooltip through the app's shared tooltip manager. The Chromium and WebKit app smoke test verifies hover, the trigger's accessible description, tooltip dismissal on opening, and keyboard focus restoration. The 38 Storybook tests also passed after the tooltip change. The owner checked the package before the tooltip was added. Testing the minimum supported macOS version and other native runtimes remains open.

**VoiceOver follow-up:** Manual Storybook testing reported missing option announcements and a VoiceOver outline that sometimes remained after dismissal. The second option was disabled in the fixture. It is now enabled by default, with disabled behavior tested separately. Both pickers retain one hidden listbox shell, use stable option DOM IDs, and publish an active-descendant reference only after the row mounts and while the trigger has focus. Tests cover keyboard and pointer selection of the second option, focus moving to chips, filtering, closing, and fallback positioning without Popover API support. All 46 Storybook tests passed across Chromium and WebKit, along with repository lint and whitespace checks. The owner retested through the direct `iframe.html` links and reported that the announcement, selection, and cursor issues were resolved. This is manual Storybook evidence, not packaged WKWebView or cross-screen-reader qualification.

The unsigned macOS debug bundle at `3a90d366` built and launched after the tooltip and picker changes. The tooltip still needs a visual check in that bundle. GitHub showed no Actions run for that revision when checked. The PR was still a draft.

The owner reported that the position tooltip could remain visible after opening the menu in the macOS bundle. The open menu now clears its own tooltip and blocks new hover or focus requests from its trigger until dismissal. This does not suppress other controls' tooltips. Four real-app mouse and keyboard tests and eight focused Storybook tests passed across Chromium and WebKit. The native tooltip fix still needs a visual retest.

## Merged PRs

None recorded.
