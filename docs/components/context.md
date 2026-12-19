# Shared UI components

`@writers-ide/components` is a Svelte source package for reusable controls. It does not depend on app services. Editor-specific components stay in the app. See the [package README](../../packages-js/components/README.md) for current exports and approved picker behavior.

## Stories and browser tests

Every production component in the package must appear in a Storybook story. A composition story can cover components that are not useful on their own, such as a tooltip renderer and its provider. Keep stories with the package. Register each tested story and its allowed arguments in the [story catalog](../../e2e/fixtures/stories.ts). Tests use `page.visit(name, args)` to load `iframe.html` without the Storybook shell. See the [fixture guide](../browser-performance/context.md#adding-a-fixture-story-and-test) for argument restrictions.

Run `pnpm exec playwright install chromium webkit` once, then run `pnpm test:components` from the repository root. The suite builds static Storybook and serves it on port 6007. It writes to `storybook-static`, so do not run it at the same time as the performance suite.

The test targets are Chromium and WebKit. Use axe for automated accessibility checks. Also assert keyboard navigation, focus, selection and dismissal directly. Axe does not verify keyboard behavior or screen reader announcements.

## Approved migration

Replace Bits UI and Tailwind in one PR. Keep the existing drag-and-drop and icon libraries. Shared controls use plain CSS. The bar position menu now uses the shared dropdown. It uses an internal helper that tracks its anchor while open. The helper uses the browser top layer when available and mounts under the document body otherwise. It only handles viewport boundaries, not arbitrary clipping boundaries. The dropdown owns keyboard focus. `Select` and `Combobox` share popup positioning and a private picker implementation. Focus stays on the combobox element, which is a text input for `Combobox`. Its fixed-height window calculation lives in [`virtual-options.ts`](../../packages-js/components/src/virtual-options.ts). The [`Select` story tests](../../packages-js/components/tests/Select.browser.test.ts) check bounded rendering and the active-descendant relationship with 1,000 options. The [searchable story tests](../../packages-js/components/tests/Combobox.browser.test.ts) cover filtering, text input, empty results, and read-only behavior. Both pickers support multiple selection with one Tab stop, removable chips, and typed content snippets. The [multiple-picker story tests](../../packages-js/components/tests/MultiplePicker.browser.test.ts) also cover chip focus, removal, read-only mode, and custom content. Async picker loading is later work.
