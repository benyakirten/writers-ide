# Shared UI component change log

## In progress

### `bh/write-wide-combobox` — replace external UI primitives

**In progress / unmerged.** The owner approved one PR for the package migration, app menu replacement and removal of Bits UI and Tailwind. The PR will keep the existing icon and drag-and-drop libraries. The component suite builds Storybook and uses the existing typed iframe fixture. Stories cover the tooltip composition and the new dropdown menu. The menu uses an internal anchor helper and supports action items, radio items, disabled items, groups, shortcut hints, and an independent visual highlight. The bar position menu uses this control. The unused ShadCN wrappers and Bits UI dependency are removed. See the [docking change log](../dnd/change-log.md) for app integration.

Eight component tests and two app dropdown smoke tests passed across Chromium and WebKit. The component tests cover axe, keyboard navigation, selection, focus restoration, dismissal, viewport placement, and story arguments. Targeted Oxlint checks passed. `pnpm check` remains blocked by errors in the existing `Modal.svelte` props declaration and `pagination-selection.test.ts` listener type. The single-select `Select` now renders fixed-height options in a bounded window. It keeps keyboard focus on the trigger and only references mounted rows with `aria-activedescendant`. Its parameterized story covers local options, empty state, and a list of 1,000 options. The select also supports `readonly`. Users can inspect its options without committing a selection by keyboard or pointer. The expanded component suite passed all 16 tests in Chromium and WebKit, including axe, offscreen navigation, scroll unmounting, pointer selection, and read-only behavior. Targeted formatting, lint, and `git diff --check` passed. A fresh `pnpm check` reported the same two errors noted above and five warnings. Search, multiple selection, picker snippets, the remaining component migration, and Tailwind removal are still pending.

## Merged PRs

None recorded.
