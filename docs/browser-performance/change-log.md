# Browser performance PR change log

See [current context](context.md) for the working contracts, fixture/API guide and limitations. Start one consolidated PR entry under `In progress` when work begins and update it with every commit, keeping cumulative changes, rationale, outcomes, verified validation, and follow-ups complete before merge. Mark it **In progress / unmerged** and link the PR or use its branch name; never invent merge metadata or append a commit/session diary.

After confirmed merge, move the completed entry into `Merged PRs` in chronological merge order and finalize status/date/link metadata. Dates are UTC dates from GitHub PR metadata (`merged_at`), not local commit dates. Existing historical entries retain their authoritative API evidence.

## In progress

### `bh/continue-persistance-work` — Default manuscript workspace benchmark

**In progress / unmerged.** The built app now has a separate opt-in Chromium benchmark for a generated 64-chapter project. It checks first-chapter reads, typing with a small and large loaded span, retained jumps, a drag across unread chapters, and the Save capture. It reports elapsed time, frame gaps, JavaScript and embedder heap, and DOM growth. See [run instructions and limits](context.md#manuscript-workspace-benchmark). The desktop bridge is mocked, no production instrumentation is added, and Storybook CI is unchanged.

Three consecutive runs passed on an Apple M2 Max with 64 GB RAM, Chromium 158.0.8127.18, and Node 26.8.1. Open took 88–90 ms with one body read. The largest retained jump loaded 32 new chapters in 147–149 ms. The drag loaded four bodies and completed in 132–149 ms. The longest sampled frame gap during the drag was about 33 ms. The median typing proxy ranged from 14–17 ms with one chapter loaded and 19–22 ms at 48 chapters. Used JavaScript heap after collection grew from about 7.1 MB to 13.0 MB. Renderer DOM nodes grew from 4,612 to 12,937 with all 64 chapters loaded. These samples do not include native disk access or total process memory. A packaged baseline on the target hardware remains open.

All 104 app smoke cases and 13 Storybook performance cases passed. Performance type checking, scoped formatting and lint, and whitespace checks passed.

## Merged PRs

### 2026-12-19 — [PR #90](https://github.com/benyakirten/writers-ide/pull/90) — prepare Storybook on clean checkouts

**Status: Merged 2026-12-19.** The [GitHub PR record](https://api.github.com/repos/benyakirten/writers-ide/pulls/90) reports `merged_at: 2026-12-19T19:52:44Z` and merge commit `45e890e48329eb527b8119b131eeb16688609361`.

Both Storybook commands generate locales and run SvelteKit sync before compiling stories. The static performance configuration still includes only the benchmark stories. All 13 browser performance tests passed after the preparation change. See the [component entry](../components/change-log.md) for the clean-checkout failure and component suite validation.

### 2026-11-29 — [#81: Declaration conventions and clean-checkout validation](https://github.com/benyakirten/writers-ide/pull/81)

**Status: Merged 2026-11-29.** Branch: `bh/phase-2-plugin-transition`.

Merge evidence: [GitHub PR metadata](https://api.github.com/repos/benyakirten/writers-ide/pulls/81) reports `merged: true`, `merged_at: 2026-11-29T15:45:49Z`, and merge commit `40a058a54dbdf12e47e92494262260b10e06c1ac`.

The repository-wide [declaration convention](../../CONTRIBUTING.md#use-types-for-data-and-interfaces-for-behavior) uses types for data and interfaces for behavior. Benchmark options, lifecycle callback configuration, results and story arguments now use data types. `StorybookPage` uses an interface extending Playwright's `Page` because it defines additional operations. The benchmark service remains an interface. The global `Window` interface remains an interface because it extends an existing declaration through declaration merging.

The refactor preserves members and runtime behavior. `pnpm check:performance` passed with no errors or warnings. All 1,191 unit tests passed. Emitted JavaScript was identical for the changed TypeScript and Svelte script blocks. The [plugin entry](../plugins/change-log.md#typescript-declaration-convention) records cross-repository validation and existing diagnostics. Browser performance measurements were not rerun because no runtime implementation changed.

The repository-wide [readability rules](../../CONTRIBUTING.md#keep-processing-steps-separate) also separate benchmark variant-set construction from validation and separate sample filtering, duration projection and sorting. Story URL validation now uses a named argument formatter. Fixture argument checks name their intermediate collections. Lifecycle ordering, timed work, result semantics and accepted URL arguments are unchanged. See the [cross-repository audit](../plugins/change-log.md#processing-steps-and-named-inline-implementations) for validation.

The performance typecheck now generates real Paraglide modules before SvelteKit sync. A clean-source reproduction at starting HEAD `4d30235d` produced eight missing `messages`/`runtime` module errors in eight application files. Sync loads configuration but does not run the Vite locale-generation lifecycle. `build:locales` uses the installed compiler with the same project, output path, locale strategy and message-module structure as the Vite plugin. The general check and watch scripts share this prerequisite. No application behavior, public contract, tsconfig coverage, dependency, stub or diagnostic suppression changed.

`tooling/locales.test.mjs`, run through `pnpm test:locales`, copies source into an owned temporary directory and reuses installed third-party dependencies. Workspace links point to the copy. Generated locales, `.svelte-kit`, and generated `node_modules/$app` aliases are absent at startup. Reusing the owner's `$app` aliases would incorrectly resolve imports back into the original checkout and mask this failure. The test invokes the actual performance check, requires zero errors and warnings, and verifies real message/runtime output. It cleans only its owned directory. Browser Performance CI runs this regression before its normal check and browser suite. Contributor and current performance guidance explain the prerequisite and clean-source test.

Validation for the clean-checkout fix: the regression reproduced the exact eight missing-module errors before the script change and passed afterward on macOS with Node.js 26.8.1 and pnpm 12.4.1. The actual `pnpm check:performance` passed with zero errors and warnings, and all **13 browser-performance tests** passed. Repository formatting/lint and `git diff --check` passed. Existing SvelteKit alias-deprecation messages remain. Node.js 24 performance checks and remote Ubuntu CI execution have not been verified locally.

### 2026-11-12 — [#75: Use binary search to detect where pages overflow](https://github.com/benyakirten/writers-ide/pull/75)

- Added the real-Chromium performance suite against isolated static Storybook fixtures, a typed explicit story catalog and safe primitive argument serializer, and the story-only `installBenchmark({ prepare, reset, run, verify })` bridge. Preparation/reset/verification stay outside the timer; warmups and rotating variant order reduce measurement bias. Reports retain raw samples, summaries and environment metadata for interpretation rather than enforcing noisy elapsed-time thresholds.
- Added the paragraph search fixture comparing sequential and production hybrid split search using real DOM `Range` geometry. An independent old-loop baseline and known edge answers guard against shared-implementation bugs; verification also checks that text and text nodes remain unchanged. Nine cases cover empty/short text, early/middle/late splits, spans, Unicode, none-fit and all-fit. Correct answers and bounded predicate probes gate changes, not timing or claimed speedup.
- Production search keeps the first ten probes linear, narrows a larger remaining window with binary search, then finishes linearly. The shared DOM mapper preserves UTF-16 offsets, text-node boundaries and the unmeasured exclusive end sentinel. This reduces probes for long searches while retaining short-input behavior; it still assumes a monotonic fit predicate. See [pagination history](../pagination/change-log.md) for the editor integration side of this change.
- Added a separate Ubuntu 22.04 CI workflow using Node.js 22 and pnpm 9 at merge, frozen dependencies, matching Playwright Chromium and failure-retained artifacts. Dedicated Storybook and static-only preview configurations avoid dependence on an earlier application build or unrelated documentation stories.
- Limits: no end-to-end editor performance fixture, typing/startup/memory target verification, Tauri WebView measurement, pinned font or hardware guarantee. Fewer probes do not bound mapper construction, DOM layout cost or synchronous frame time; existing browser pagination geometry tests remain necessary.

Merge evidence: [GitHub PR metadata](https://api.github.com/repos/benyakirten/writers-ide/pulls/75) reports `merged: true`, `merged_at: 2026-11-12T05:23:49Z`, and merge commit `e842b17c3aa302bd6def6599ee6d9ff8c746f9f9` (matching local `main` history).

### 2026-11-12 — [#76: Update dependencies](https://github.com/benyakirten/writers-ide/pull/76)

- Updated the performance CI toolchain to Node.js 24 and pnpm 12.4.1 alongside the dependency/lockfile upgrade. This supersedes #75's Node.js 22/pnpm 9 environment, not its correctness/probe gates or diagnostic-only timing policy. General maintenance guidance lives in [dependencies.md](../dependencies.md).
- Adapted the isolated Storybook configuration to the upgraded Svelte tooling: disabled HMR through `compilerOptions` and placed Svelte compilation before Storybook's docgen plugins so docgen receives compiled JavaScript rather than Svelte markup. Updated story types to use Svelte components directly without the previous compatibility cast.
- Retained the isolated static fixture/preview architecture and the distinction between focused search measurements and full editor geometry/integration checks. See [pagination history](../pagination/change-log.md) for selection-preserving reflow and related browser coverage shipped in the same PR.
- Comparison limit: updated dependencies and the lockfile-selected browser can change measured results independently of search-algorithm changes. Compare controlled runs with matching browser/font/toolchain environments; the upgrade itself is not evidence of a performance improvement or a verified latency budget.

Merge evidence: [GitHub PR metadata](https://api.github.com/repos/benyakirten/writers-ide/pulls/76) reports `merged: true`, `merged_at: 2026-11-12T13:44:11Z`, and merge commit `16b722ad11836557810e3b295a2e9cbbf5644d49` (matching local `main` history).
