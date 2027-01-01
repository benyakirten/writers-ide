# Browser performance tests

The Storybook performance suite measures focused operations in real Chromium using static fixtures. It is separate from the application geometry tests and from unit tests. The [manuscript workspace benchmark](#manuscript-workspace-benchmark) measures the earlier incremental editor on the built app route with a mocked bridge instead. Both use correctness checks. Elapsed timings are diagnostic, **not pass/fail thresholds**.

See the [merged PR history](change-log.md) for shipped decisions and the [project context](../project-context.md) for the broader performance target. This suite does not verify that target.

## Running the suite

Use the toolchain specified in [CONTRIBUTING.md](../../CONTRIBUTING.md) and [package.json](../../package.json): pnpm 12.4.1 and Node.js `^22.22.2 || ^24.15.0 || >=26.0.0`. CI uses Node.js 24. General dependency maintenance remains in [dependencies.md](../dependencies.md).

Run from the repository root:

```sh
pnpm install --frozen-lockfile
pnpm exec playwright install chromium --with-deps
pnpm check:performance
pnpm test:performance
```

`pnpm check:performance` first runs `pnpm build:locales`, then SvelteKit sync and the performance typecheck. The locale command compiles `messages/` and `project.inlang/settings.json` into `src/lib/paraglide/`. It uses the same locale strategy and message-module output as the application's Vite plugin. SvelteKit sync alone does not generate these modules. The performance harness reaches application locale imports through its source dependencies, so a clean checkout needs this generation even though the benchmark does not measure localization. The Storybook build also generates locales and runs SvelteKit sync before compiling stories. No earlier application or Storybook build is required.

Run `pnpm test:locales` to check this setup from an owned temporary source copy. The test omits generated locales, `.svelte-kit`, and cached `node_modules/$app` aliases. It reuses installed third-party dependencies and links workspace packages to copied source. It runs the real `check:performance` command and checks both zero diagnostics and generated message/runtime modules. Cleanup removes only its temporary copy.

[playwright.performance.config.ts](../../playwright.performance.config.ts) builds static Storybook using the isolated [performance configuration](../../.storybook/performance/main.ts), then serves `storybook-static` with Vite preview at `http://127.0.0.1:6006`. Preview uses a [separate static-only Vite configuration](../../.storybook/performance/vite.preview.config.ts), not the application's `vite.config.ts`, so it does not load SvelteKit plugins or require `.svelte-kit/output/server` from an earlier application build. The same command starts the mounted-page fixture on port 4187. Its tests open that fixture, not Storybook. Leave both ports free. The suite runs Chromium with one worker, no retries, a 1280 × 900 viewport and device scale factor 1. The application benchmarks, including the paged Git Undo edit and retention sweeps, use the separate commands below.

Results go to `performance-results/`, with the HTML report in `performance-report/` and traces retained on failure. Open the report with:

```sh
pnpm exec playwright show-report performance-report
```

Each successful `page.benchmark()` call attaches JSON containing raw samples, per-variant median/minimum/maximum milliseconds, numeric operation results, the story URL and arguments, user agent, viewport, DPR, browser version, platform and Node version. An operation that throws before returning a report cannot produce that benchmark attachment.

## Current coverage and gates

[performance/pagination-search.test.ts](../../performance/pagination-search.test.ts) visits `Performance/Pagination search/Paragraph` and compares `sequential` and `hybrid` searches across nine cases: empty, short, long early/middle/late splits, formatting spans, Unicode, none-fit and all-fit. A separate test checks that unknown story arguments are rejected. [storybook-fixture.test.ts](../../performance/storybook-fixture.test.ts) verifies primitive URL-argument round trips in a real story, including booleans, null, empty strings, spaces and omitted undefined overrides.

The [paragraph fixture](../../src/stories/performance/PaginationSearch.svelte) uses real DOM `Range` geometry. Preparation computes an **independent old-loop baseline**, without the shared range mapper or search strategies, and checks known edge answers. Both timed variants use the shared production DOM range mapper. Verification checks the split offset against the independent baseline and ensures fixture text and text nodes have not changed.

Tests require equal variant results and bound hybrid predicate probes by `20 + ceil(log2(max(1, textLength)))`. Inputs of at most ten UTF-16 units must use the same probe count as sequential search; cases needing more than 100 sequential probes must use fewer hybrid probes. These deterministic gates are not timing or speedup assertions.

The production text splitter probes the first ten offsets linearly, narrows the remaining range with binary search until its window is at most ten, then finishes linearly. This assumes a monotonic fit predicate. The shared mapper preserves UTF-16 offsets, text-node boundary behavior and the unmeasured exclusive end sentinel. See [pagination context](../pagination/context.md) for integration and remaining limitations.

The Storybook suite measures paragraph split search, not a full pagination transaction, typing latency, scrolling, scheduler responsiveness, memory use or startup. Existing [pagination geometry tests](../../e2e/pagination.test.ts) remain separate and necessary. Search correctness does not replace editor integration coverage.

## Controlled word-count benchmark

Run the [two opt-in measurements](../../prototypes/native-services/README.md#measure-word-count-without-launching-the-desktop-app) separately. They are not Storybook tests. Neither launches the desktop app. Both alternate the order of four analysis-off/on pairs. Timings are diagnostic. Only correctness and existing fixture deadlines gate the runs.

The [browser runner](../../prototypes/native-services/measure-word-count.mjs) creates fresh Chromium pages for the editor and consumer in each trial. The [browser-only entry](../../prototypes/native-services/frontend/word-count/measurements.ts) mounts the paged editor and runs the TypeScript counter through the snapshot adapter. Playwright relays pins and results. The test supplies writer replies, chapter data and refresh hints. It does not measure native Git or Tauri. Both variants load the same code. Only the enabled variant binds the display and consumer.

The editor opens chapter 42 with two words. The other chapters have either two or 2,000 words each. After the initial live count, the first edit occurs during the first recorded scan. The harness starts recording on the next microtask. The recorded result must be stale. Both modes then refresh. The second edit stays pending through a live count before the harness records it. The runner checks both recording requests against the disabled variant, the final selection, one editor load, the original editor element, expected totals and read counts.

`performance-results/word-count.json` contains raw trials, first-edit medians and environment details. Each invocation replaces this report. The runner requests an animation frame before each Playwright text insertion. `acceptedMs` runs from `beforeinput` to the recording scheduler callback. `secondFrameMs` runs from the same event to the second animation frame. Neither measures physical input-to-display latency. `flushToRequestMs` ends at the mock writer entry, not at a Git confirmation. Refresh timing includes the simulated transport and cooperative yields. The runner measures content requests and replies plus editor upload frames, not all control traffic. See [payload boundaries and native timings](../plugins/word-count-ipc-review.md#stage-4c11-evidence).

The runner requests garbage collection before the first count and after the last refresh, before teardown. It samples each page’s used JavaScript heap and backing storage separately. Deltas include the test harness and browser activity. They are not cache sizes, peak allocations or process memory. Sampling does not establish behavior on an 8 GB machine.

### Local Chromium results

Four pairs per size on an Apple M2 Max with 64 GiB RAM, macOS 27.0.1, Chromium 158.0.8127.18 and Node 26.8.1 gave these medians in milliseconds. Paired columns show analysis off / on. The last two columns are live counts with analysis on.

| Chapters | Initial words | First edit accepted | Second frame  | Flush to request | Cold count | Pending edit count |
| -------- | ------------- | ------------------- | ------------- | ---------------- | ---------- | ------------------ |
| 50       | 100           | 2.75 / 4.15         | 32.85 / 21.15 | 0.20 / 0.30      | 206.55     | 4.80               |
| 100      | 200           | 2.45 / 4.85         | 32.45 / 32.85 | 0.25 / 0.35      | 444.35     | 4.55               |
| 100      | 198,002       | 2.55 / 4.45         | 32.50 / 30.05 | 0.25 / 0.35      | 499.00     | 4.65               |

For 198,002 words, median used heap grew by 283,392 bytes in the editor with analysis off and 1,110,704 bytes with it on. The consumer page grew by 0 and 742,108 bytes respectively. The cold count reads all chapters. The pending edit count reads one small chapter. This does not predict the cost of editing a large chapter. Frame scheduling and the small sample make the differences unsuitable for a speedup claim. The [native contention diagnostic](../plugins/word-count-ipc-review.md#stage-4c12-evidence) measures competing filesystem work separately. A [native comparison](../plugins/word-count-ipc-review.md#stage-4c13-evidence) times recording and a 100-chapter scan with writer priority and private repository reuse. The [integrated native test](../plugins/word-count-ipc-review.md#integrated-native-comparison) compares a claimed idle snapshot with a full scan through the fixture request handlers. These native tests do not run Chromium or the TypeScript counter.

The [packaged macOS regression](../plugins/word-count-ipc-review.md#stage-4c15a-evidence) checks correctness, not responsiveness. The [approved M1–M5 comparison](../plugins/word-count-packaged-measurement.md#approved-contracts) is implemented in the isolated fixture. The [first packaged campaign](../plugins/word-count-packaged-measurement.md#first-packaged-campaign) stopped when the first active process failed. No pair completed in that campaign. The [approved D1–D4 diagnostics](../plugins/word-count-packaged-measurement.md#stage-4c15c-failure-diagnostics) are implemented in a separate active mode. Extra messages can affect scheduling. The [diagnostic supervisor](../../prototypes/native-services/diagnose-packaged-word-count.mjs) checks workload correctness without requiring overlap. It writes only `word-count-diagnostic.json` under `performance-results/`. The [single diagnostic run](../plugins/word-count-packaged-measurement.md#stage-4c15d-packaged-diagnostic) passed. It did not complete a pair or replace `word-count-packaged.json`. The [campaign supervisor](../plugins/word-count-packaged-measurement.md#stage-4c15e-failure-evidence-for-timing-trials) writes `campaign.json` and optional `failure.json` in a fresh directory per run. Failure evidence does not change the verdict. Packaging and launches are not authorized.

The [second campaign](../plugins/word-count-packaged-measurement.md#stage-4c15f-packaged-comparison) passed all five pairs and cancellation. The median paired difference in input acceptance was zero for each edit. The second edit reached its second animation frame 8–24 ms later with counting active. Only the first edit starts on an animation frame. Different start times within a frame could affect this interval. The [controlled WebKit comparison](../plugins/word-count-packaged-measurement.md#stage-4c16-second-edit-frame-alignment) varied when the simulated host released the reply before edit two. A requested 8 ms delay shortened the measured interval by a median of 9 ms in each mode. Most of the change was in the wait for the first callback. Neither test establishes a rendering delay. Native memory samples exclude WebKit. Larger manuscripts and 8 GB hardware remain untested in this campaign. A [separate native check](../plugins/word-count-packaged-measurement.md#stage-4c17-manuscript-comparison) passed on a generated 200,000-word project. It does not measure browser latency or IPC. The packaged results above cover only the small workload.

The [campaign](../../prototypes/native-services/packaged-word-count-campaign.mjs) alternates five idle and active pairs. It reports active minus idle for each gesture. It separates all complete pairs from those with passing trials and native proof that a read paused during recording. A separate cancellation trial does not enter either summary. Missing samples stay unavailable. Application payload bytes exclude transport framing. Native process samples exclude WebKit and do not establish peak app memory. See the [report format](../plugins/word-count-packaged-measurement.md#m5-keep-native-evidence-and-supervisor-output-separate) and [non-launch checks](../../prototypes/native-services/README.md#check-without-launching).

### Manuscript word-count comparison

The approved [M6–M9 profile](../plugins/word-count-ipc-review.md#manuscript-measurement-profile) is implemented in the isolated fixture. It uses 100 generated chapters of 2,000 words each. The [paged editor](../../prototypes/native-services/frontend/word-count/trial-workspace.ts) loads only chapter 42. Unlike the small trial, it waits for the next animation frame after each prerequisite before dispatching either edit. It does not delay a recording already in progress.

For each gesture, `firstFrameUs` measures from `beforeinput` to the first animation callback. `frameGapUs` measures from that callback to the next. Their sum must match `secondFrameUs` within one microsecond of rounding. These intervals separate callback scheduling from the gap between callbacks. They do not measure when pixels appear. Both new intervals enter the paired differences and both summaries.

The [supervisor](../../prototypes/native-services/measure-packaged-word-count.mjs) keeps version 2 manuscript results in a fresh `performance-results/word-count-manuscript-` directory with a random suffix. It writes `campaign.json` and, when available, separate native evidence in `failure.json`. It never combines these results with version 1 trials. A wrong-profile timing report stops the campaign without a retry.

With `WIDE_TEST_MANUSCRIPT=1`, the [WebKit tests](../../prototypes/native-services/frontend/word-count/trial-browser.mjs) exercise the editor with simulated host replies. [Separate frontend tests](../../prototypes/native-services/frontend/word-count/trial.test.ts) exercise the counter through its adapter. Neither measures Tauri traffic or establishes native overlap. The separate [packaged campaign](../plugins/word-count-packaged-measurement.md#packaged-manuscript-results) verified overlap in all five pairs. Median paired input acceptance differences were zero. The second edit reached its second callback between 4 ms earlier and 10 ms later with counting active. Both chapter size and scheduling differed from the small campaign. Further launches require approval.

## Manuscript workspace benchmark

Run from the repository root with the same Node and pnpm versions as the Storybook suite. Use Playwright's Chromium. Leave port 4185 free. Do not run another task that builds the application at the same time.

```sh
pnpm test:performance:manuscript
pnpm exec playwright show-report manuscript-performance-report
```

[This benchmark](../../performance/manuscript-workspace.test.ts) opens the built app in one Chromium worker at 1280 × 900. It uses **File → Open Project…** with a mock desktop bridge that selects the earlier incremental editor. The bridge serves a generated outline of 64 chapters. Each has 24 paragraphs, a heading, formatted text, and an explicit page break. The project has about 92,000 prose words. The benchmark does not open a picker, read or write project files, or measure the native bridge or Tauri WebView. No instrumentation ships in the app.

- **Open, jump, and move:** The wall clock includes the Playwright gesture and waiting for the expected editor state. The frame probe reports the longest gap between animation frames during the operation. The first jump with edits loads through Chapter 16, then another loads through Chapter 48. A drag moves Chapter 48 after unread Chapter 52. A final jump loads the rest of the book. Read counts, final order and the changed bodies in the Save request are checked.
- **Typing:** A real browser keyboard gesture inserts one short phrase with a one-chapter editor and again with 48 chapters loaded. The reported time starts at `beforeinput` and ends at the second animation frame. It is a proxy for how soon the browser can present the edit, not an input-to-display measurement.
- **Memory:** Chromium reports used JavaScript heap, embedder heap when available, and renderer DOM node counts after requested garbage collection. The benchmark also counts top-level editor blocks. These figures are not process resident memory or whole-app memory. They do not qualify operation on an 8 GB machine.

### Measure retained pages and chapter bodies in the Git Undo trial

Run the [Chromium retention benchmark](../../performance/paged-git-retention.test.ts) from the repository root:

```sh
pnpm exec playwright test --config playwright.paged-git-retention.config.ts --repeat-each 2
```

The benchmark opens the development workspace with Git Undo enabled. A mocked native bridge serves 96 generated chapters. The test jumps directly to Chapter 96, then returns to Chapter 1 and opens adjacent chapters one at a time. It jumps back to Chapter 96 so the same one-chapter view can be compared before and after traversal. It verifies that the jump makes no additional reads and that old chapters can be reopened from the in-session cache. After Close, reopening must request the first chapter again. No production instrumentation or storage behavior changes.

Each sample waits four animation frames, then asks Chromium to collect garbage and report JavaScript heap, embedder heap, and renderer DOM node counts. It counts mounted chapter markers and editor elements separately. This is not a measurement of whole-app memory, peak memory, or completed book layout. Embedder heap varied across repeats. The [report](../../playwright.paged-git-retention.config.ts) stores both samples under `test-results/paged-git-retention`.

On the M2 Max with 64 GiB RAM, two repeats per workload gave these ranges for JavaScript heap:

| Stage                       | 64 chapters × 48 paragraphs | 32 chapters × 192 paragraphs |
| --------------------------- | --------------------------: | ---------------------------: |
| Chapter 96 before traversal |                    15.0 MiB |                15.4–15.5 MiB |
| Full adjacent window        |               26.0–26.2 MiB |                35.0–35.5 MiB |
| Chapter 96 after traversal  |                    18.1 MiB |                     20.2 MiB |
| After Close                 |               15.5–15.6 MiB |                     15.5 MiB |

The larger window had about 12,500 editor DOM elements before the jump and 386 after it. The same destination used about 5 MiB more JavaScript heap after traversal, with no new chapter reads. This is consistent with retaining authored content for reuse, but the heap difference also includes other browser state. Closing removes the editor. The benchmark does not explain all memory retained by the application shell or qualify the 8 GB target.

The memory benchmark checks that each adjacent chapter mounts and becomes current. Only the distant jump checks viewport visibility here. The [separate Chromium and WebKit regression](../../e2e/local-project-git-undo.test.ts) checks that an adjacent chapter opening stays visible as earlier pages reflow and that wheel input releases the scroll anchor.

#### Separate navigation from catch-up layout

The benchmark times scrolling the outline button into view separately from clicking it. It records cumulative Chromium renderer counters for both intervals. These counters include any background work that runs during the measurement. Click-to-mount and click-to-second-frame start only when the browser delivers the click.

The Git Undo trial shows an inline layout status instead of the [pagination catch-up modal](../pagination/context.md#pagination-jobs). The benchmark fails if the modal appears during an action. It records whether the status is visible when the browser delivers the click.

Both workloads passed on the 64 GiB Mac. In each run, the cached jump succeeded while the status was visible. The second frame arrived 18–32 ms after click delivery. The automated click interval took 1.1 seconds with 64 shorter chapters mounted and 2.8 seconds with 32 denser chapters mounted. These figures exclude the separately timed scroll to the button. The longest frame gaps during activation were about 100 and 233 ms, respectively. Chromium spent more time on browser layout than on JavaScript in both activation intervals.

#### Trace the remaining layout work

Run these from the repository root. The second run moves focus to the current outline button without scrolling before it starts tracing. Both still use a real pointer click to open the cached destination. The focus change is a diagnostic, not an editor behavior.

```sh
PAGED_GIT_RETENTION_TRACE=1 pnpm exec playwright test \
  --config playwright.paged-git-retention.config.ts -g '32 adjacent' --repeat-each=2
PAGED_GIT_RETENTION_TRACE=outline-focus pnpm exec playwright test \
  --config playwright.paged-git-retention.config.ts -g '32 adjacent' --repeat-each=2 \
  --output=test-results/paged-git-retention-outline-focus
```

Each run attaches `cached-jump-trace.json`. Use the `retention:before-outline-reveal` and `retention:click-delivered` marks to inspect work before click delivery. The trace includes Chromium layout events and their JavaScript stacks when available. Trace timing is diagnostic and can include tracing overhead.

| Focus before the cached jump | Full layouts before the click | Total in those layouts | Longest layout |
| ---------------------------- | ----------------------------- | ---------------------- | -------------- |
| Editor                       | 47                            | 6.34–6.37 s            | 151–157 ms     |
| Outline button               | 46                            | 6.13–6.18 s            | about 146 ms   |

With editor focus, the full layouts ran inside ProseMirror's browser selection update after pagination dispatched a page change. Chromium reported about 25,000 dirty layout objects per pass. With outline focus, the selection-update stacks disappeared, but about the same amount of layout remained. Most passes then had no JavaScript stack. The focus change did not remove the cost of laying out the page changes. It also did not change which chapters were read. The next comparison tests whether the browser can lay out a smaller part of the mounted editor after each change without unloading chapters.

#### Compare page containment without unloading chapters

Run from the repository root. The three modes use the same dense, 32-chapter workload. `control` uses the app styles. `layout` adds CSS `contain: layout` to each page. `offscreen` adds CSS `content-visibility: auto`, which lets the browser skip rendering offscreen page contents. The benchmark adds the styles to the test page only. All chapters and pages remain mounted.

```sh
for mode in control layout offscreen; do
  PAGED_GIT_RETENTION_TRACE=1 PAGED_GIT_RETENTION_CONTAINMENT="$mode" pnpm exec playwright test \
    --config playwright.paged-git-retention.config.ts -g '32 adjacent' --repeat-each=2 \
    --output="test-results/paged-git-containment-$mode" || break
done
```

Use `cached-jump-trace.json` to measure layout from `retention:before-outline-reveal` to `retention:click-delivered`. The browser report also measures the click action separately from the outline reveal. Both repeats passed in each mode on the 64 GiB Mac.

| Mode                | Layout passes before click | Total layout before click | Longest layout pass | Automated click interval | Longest frame gap during click interval |
| ------------------- | -------------------------: | ------------------------: | ------------------: | -----------------------: | --------------------------------------: |
| Control             |                         46 |               6.18–6.29 s |          153–158 ms |              2.79–2.89 s |                                  233 ms |
| Layout containment  |                         46 |               6.16–6.42 s |          154–167 ms |              2.72–2.87 s |                              233–250 ms |
| Offscreen rendering |                    432–434 |               2.66–2.71 s |         about 24 ms |              1.14–1.16 s |                                  200 ms |

Layout containment alone did not help in this workload. Offscreen rendering ran many more layout passes, but each pass had less work. Chromium's median dirty object count per pass fell from about 25,100 to 972. The cached chapter remained in view after the jump. After returning to Chapters 1 and 2, all modes reported the same page dimensions and opening text offsets on Chapter 2. All copied the same 72,709 characters with italic formatting and no internal page wrappers. The copy uses a synthetic clipboard event. It does not qualify native clipboard behavior.

Offscreen rendering reduced layout cost, but the 200 ms frame gap shows that a short individual layout pass does not guarantee a responsive frame. The app still uses its normal rendering. No chapter eviction policy is selected.

#### Check offscreen rendering in WebKit

Run the dense retention comparison and the Git Undo browser suite from the repository root. The second command applies the offscreen CSS only to test pages opened by the suite.

```sh
for mode in control offscreen; do
  PAGED_GIT_RETENTION_BROWSER=webkit PAGED_GIT_RETENTION_CONTAINMENT="$mode" pnpm exec playwright test \
    --config playwright.paged-git-retention.config.ts -g '32 adjacent' --repeat-each=2 \
    --output="test-results/paged-git-containment-webkit-$mode" || break
done
PAGED_GIT_RETENTION_CONTAINMENT=offscreen pnpm exec playwright test \
  --config playwright.manuscript-pagination-trial.config.ts --project=webkit e2e/local-project-git-undo.test.ts
```

WebKit reports DOM element counts and timings. The Chromium-only heap and trace counters are absent. The two repeats per mode showed this tradeoff:

| Mode                | Automated outline reveal | Automated click interval | Longest frame gap during click interval |
| ------------------- | -----------------------: | -----------------------: | --------------------------------------: |
| Control             |              1.12–1.24 s |              3.06–3.47 s |                              233–245 ms |
| Offscreen rendering |              0.68–0.73 s |              2.20–2.34 s |                              326–328 ms |

Both modes kept the cached opening in view, reported the same measured page geometry, and copied the same 72,709 characters with italic marks. All 18 Git Undo WebKit cases passed with offscreen rendering. These cover wide edit and Undo operations, caret movement within a continuation, and Enter followed by typing at an automatic page split. The test reveals the page before placing the caret. A direct Playwright scroll to an offscreen paragraph did not reliably reveal it under the experimental CSS. A separate Backspace probe did not record a revision even without the CSS. Neither the Backspace behavior nor native editing parity is established by this comparison.

Offscreen rendering sped up the measured outline action but made the longest WebKit frame gaps worse. Keep it benchmark-only. These tests use Playwright WebKit, not the packaged macOS WebView or a native clipboard.

#### Measure pagination steps during WebKit frame gaps

Run from the repository root. This probe wraps pagination generator steps and the page pass's transaction dispatch in the benchmark page. It does not change when the scheduler runs or yields. Both commands use 192 paragraphs per chapter.

```sh
PAGED_GIT_RETENTION_BROWSER=webkit PAGED_GIT_RETENTION_CONTAINMENT=control \
  PAGED_GIT_RETENTION_STEPS=1 pnpm exec playwright test \
  --config playwright.paged-git-retention.config.ts -g '(8|16|32) adjacent' --repeat-each=2
PAGED_GIT_RETENTION_BROWSER=webkit PAGED_GIT_RETENTION_CONTAINMENT=offscreen \
  PAGED_GIT_RETENTION_STEPS=1 pnpm exec playwright test \
  --config playwright.paged-git-retention.config.ts -g '32 adjacent' --repeat-each=2 \
  --output=test-results/paged-git-steps-webkit-offscreen
```

The benchmark report records the longest pagination step and the slowest gaps between sampled animation callbacks before click delivery. Steps are grouped by their start and end times within each gap. The part of a gap outside those timed steps is not attributed to a particular browser operation. These are not input-to-display measurements.

| Mounted chapters and rendering | Longest pagination step | Longest callback gap | Page dispatch inside that gap |
| ------------------------------ | ----------------------: | -------------------: | ----------------------------: |
| 8, normal                      |                   33 ms |             50–69 ms |                      29–30 ms |
| 16, normal                     |               86–102 ms |           107–118 ms |                     85–100 ms |
| 32, normal                     |              221–232 ms |           245–247 ms |                    217–230 ms |
| 32, offscreen                  |               88–125 ms |           330–360 ms |                     84–124 ms |

In all eight runs, the longest gap contained one pagination step. Most of that step was spent applying a page change to the live editor. With normal rendering, the dispatch got more expensive as the mounted window grew, even though chapter size stayed fixed. The queue checks its time budget between steps. Reducing that budget cannot interrupt an expensive dispatch. Offscreen rendering shortened dispatch but left more time outside it, so it did not improve the worst gap. These runs do not establish a chapter limit or change chapter loading or retention.

#### Keep a smaller range of page contents rendered

Run from the repository root. This WebKit prototype skips rendering older pages that the paginator has already checked. It keeps the page boxes and all ProseMirror nodes mounted. The benchmark reads the existing viewport and pagination state. It leaves nearby pages, pages near or beyond the pagination boundary, and the pages in the current selection rendered. The benchmark updates its stylesheet in groups of eight pages. It does not change the editor, scheduler, or chapter store.

```sh
PAGED_GIT_RETENTION_BROWSER=webkit PAGED_GIT_RETENTION_PAGE_WINDOW=1 \
  PAGED_GIT_RETENTION_STEPS=1 pnpm exec playwright test \
  --config playwright.paged-git-retention.config.ts -g '32 adjacent' --repeat-each=2 \
  --output=test-results/paged-git-rendered-window-webkit
```

The benchmark reports the number of mounted pages and the number whose contents it told the browser to skip just before the cached jump. It also checks that scrolling back reveals a hidden page, the outline can jump to an already loaded chapter, and a backward selection across four chapters copies the exact 218,085 characters with formatting. The copy uses a synthetic event. This does not verify editing or native clipboard behavior with a reduced rendered range.

| Rendering              | Longest pre-click callback gap | Page dispatch inside that gap |
| ---------------------- | -----------------------------: | ----------------------------: |
| Normal styles          |                     245–247 ms |                    217–230 ms |
| Reduced rendered range |                     267–285 ms |                    177–211 ms |

The reduced range skipped the contents of 120–136 out of 244–245 mounted pages before the jump. All three runs passed the scroll and selection checks. The final two also passed the loaded-outline check. Page dispatch got cheaper, but the longest callback gap got worse, and the measured automated click took longer. Keeping boxes and managed DOM mounted is different from reducing the number of mounted page nodes. Do not adopt this CSS prototype as a responsiveness fix. A smaller mounted projection would be a separate experiment with its own selection and editing checks.

#### Mount a smaller slice of the page document

Run the [standalone fixture](../../e2e/fixtures/word-processing/MountedPageWindowFixture.svelte) from the repository root:

```sh
pnpm exec playwright test --config playwright.mounted-page-window.config.ts --repeat-each=2
```

All modes keep the generated 32-chapter document in memory. It starts with 256 fixed-height pages. The control mounts the full document in ProseMirror. The windowed modes mount seven nearby pages at the test location. Blank spacers outside the editor represent pages that are not mounted, so the viewport can still scroll through the document. The fixture does not change the app or use the native Git bridge.

Both modes call the existing paginator to split the same overflowing page into two. The measured step starts before pagination and ends after the view and in-memory backing document are updated. It excludes scrolling to the page and verifying the authored result. The paginator preserves the caret in the paragraph that moves onto the new page. The authored reader verifies that all chapter bodies remain unchanged.

| Browser  | Full, 256 pages mounted | Window, 7 pages mounted |
| -------- | ----------------------: | ----------------------: |
| Chromium |             about 26 ms |              about 4 ms |
| WebKit   |                50–53 ms |                  6–7 ms |

The narrow selection test clicks a paragraph, scrolls far enough to unmount its page, and Shift-clicks the destination. Mounting the entire selection increased the mounted count from seven to 39. The test copied the same 28,086 characters with italic marks. A normal click collapsed the selection and returned the view to seven pages.

##### Compare wide selection and snapshot restoration

The same command also compares two ways to extend a selection beyond the mounted window. Both keep endpoints in coordinates of the complete in-memory paged document. The expanding window mounts each selected page. The bounded selection mounts only the viewport range. It clips the browser selection to that range for highlighting. Copy and verified edits use the complete selection, not the clipped browser range.

| Selection in WebKit | Pages mounted, expanding | Synchronous update, expanding | Pages mounted, bounded | Synchronous update, bounded |
| ------------------- | -----------------------: | ----------------------------: | ---------------------: | --------------------------: |
| Page 3 to page 97   |                       99 |                         34 ms |                      7 |                  below 1 ms |
| Page 3 to page 225  |                      227 |                      78–80 ms |                      7 |                      0–1 ms |

For the larger span, Chromium took 49–52 ms to mount and highlight the expanded range. It took about 0.4 ms in the bounded mode. The synchronous timer covers updating and focusing the view. It excludes the click setup, paint, scrolling, and clipboard serialization. All modes copied the same 188,358 characters for that span. Copy was still expensive in WebKit. The synthetic copy round trip in bounded mode took 145–157 ms, including Playwright evaluation overhead.

All 56 runs passed across Chromium and WebKit. The tests verified Cut, one-key replacement, and formatted paragraph Paste across five chapters. They checked the exact surviving chapter and that unrelated chapter bodies did not change. Each edit began from the same in-memory snapshot. The tests revisited the original and each alternate and checked the restored selection or text. The drag check scrolls the viewport while the mouse button stays down, then moves the pointer to extend the range. It does not test edge-triggered autoscroll. The bounded mode also verified that scrolling through a selection highlights the visible part and that Copy still includes the whole range.

Bounded selection is the stronger candidate for an editable window because wide selections do not undo the mount savings. The fixture handles only the tested edits in generated documents. It does not load or save a Git revision or test system clipboard shortcuts, IME, or native WebView behavior.

##### Restore selection after page boundaries change

The same suite captures each selection endpoint as a chapter ID, block number, and offset in the authored text. At a split it also records which side of the boundary owns the endpoint. The fixture rebuilds a page window from the same authored content and verifies the chapter bodies before restoring the selection. It does not carry a transaction map across the rebuild.

The test alternates between 340 px and 500 px pages. The split inside the selected paragraph moves by 600 characters. In both engines, the backward selection still copies the exact same 106,979 characters and HTML, with seven pages mounted. Cut removes the same range. Returning to the original in-memory snapshot restores the selection. Endpoint capture and lookup took 0–1 ms in the four runs. That timing excludes layout, verification, remounting, and clipboard work. The full suite passed 60 runs.

This verifies one continued paragraph at a changing boundary and a selection over unchanged authored content. Block numbers are not durable identifiers across edits. The fixture does not test arbitrary reflow. The next check visits in-memory revisions with different text. The app editor and Git history remain unchanged.

##### Carry a selection into a different revision

The fixture's **Carry selection to** button applies a conservative rule. In an unchanged chapter, it keeps the block number and text offset. In a changed chapter, it accepts a block only if its full content and formatting match exactly once in both revisions. It keeps the range only if both endpoints resolve in the same order. The text between those endpoints comes from the destination revision.

If either endpoint is missing or ambiguous, the fixture collapses to a caret. It uses the opening of the chapter that held the moving end of the selection if that chapter survives. Otherwise it uses the destination snapshot's chapter. If that chapter has no text destination, it uses the snapshot's caret position.

Chromium and WebKit preserved a selection in untouched chapters after earlier chapters were removed. They also preserved a selection in uniquely matching text blocks within a changed chapter. The missing-chapter case revealed the fallback caret. The matcher rejects changed blocks and duplicate candidates in changed chapters. All 34 fixture cases passed. This tests a selection rule between verified in-memory snapshots, not an app or Git integration. Rules for keeping the mounted window in sync during cooperative layout still need app design review.

##### Stress wide edits in the bounded view

Run the fixture with `-g 'logical wide edits' --repeat-each=2` to measure three selections. The largest runs from page 3 to page 225. The view does not mount the selected pages just to apply the edit. Each case checks Cut, one-key replacement, and a two-paragraph formatted Paste. It verifies the surviving chapter and restores the original and alternate in-memory snapshots. The timed part begins before authored verification and ends after updating the view and snapshot. It excludes selection setup, clipboard input parsing, paint, and scheduled pagination. Paste inserts the same small payload at all sizes.

| Selected characters | Chromium Cut | WebKit Cut | WebKit synthetic clipboard writes |
| ------------------: | -----------: | ---------: | --------------------------------: |
|              28,086 |     17–19 ms |   32–36 ms |                          19–22 ms |
|              77,946 |  about 20 ms |   72–73 ms |                             54 ms |
|             188,358 |     24–25 ms |     152 ms |                            125 ms |

For the largest range, replacement and the small Paste took 6–9 ms across the two browsers. In WebKit Cut, serializing the selected text and HTML took 18 ms. Writing both strings to the synthetic clipboard took another 125 ms. Bounded rendering and model verification do not account for the dominant cost in that Cut. These timings do not measure the operating system clipboard.

The comparison batch also reran the current app's wide edit sweep and both retention workloads in Chromium and WebKit. The app's dense 16-chapter Paste reached the second frame in 47 ms in Chromium and 65 ms in WebKit. It took about 907 ms to find a quiet window in Chromium and reached the one-second observation cap in WebKit. In the dense 32-chapter retention case, the longest gap during the automated cached click was 265–267 ms. These are separate workloads. Do not compare their timings directly with the isolated fixture.

The benchmark results favor bounded mounting with a selection stored in the backing model. They do not support a fixed chapter limit, a smaller queue budget, or shipping the CSS rendering experiments. The [bounded desktop editor](../persistence/manuscript-editor-plan.md#try-the-bounded-page-window) uses this approach. The owner confirmed the macOS clipboard round trip separately. System input methods and packaged memory still need qualification.

##### Measure the bounded window in the workspace

For a browser comparison, run the dense retention case with unbounded rendering and then repeat with `WIDE_PROJECT_BOUNDED_PAGE_TRIAL=1`. Set `PAGED_GIT_RETENTION_BROWSER=webkit` for WebKit. The [retention config](../../playwright.paged-git-retention.config.ts) uses mocked native storage. This flag only controls the comparison; the desktop editor always uses bounded rendering. The report counts empty page placeholders separately from the editor's total DOM elements.

```sh
WIDE_PROJECT_BOUNDED_PAGE_TRIAL=1 PAGED_GIT_RETENTION_BROWSER=webkit pnpm exec playwright test \
  --config playwright.paged-git-retention.config.ts -g '32 adjacent' --repeat-each=2
```

In the dense 32-chapter runs, WebKit's editor DOM had about 2,090 elements with the bounded option, down from about 12,500 with normal rendering. The longest frame gap during the automated cached click was 81–85 ms, compared with 265 ms in the preceding control run. The click interval was about 1.1 seconds. It includes automation and is not input-to-display latency. The cached jump did not read more chapter bodies. These results measure the development app in Playwright. They do not qualify a packaged WebView or an 8 GB machine.

A later run repeated the 32-chapter workload once per rendering mode in each browser on an Apple M2 Max with 64 GiB RAM. Total body reads stayed at 33 in all four cases. A cached jump did not reread a body. Close removed the editor DOM.

| Browser  | Editor elements, regular → bounded | Largest frame gap during cached jump, regular → bounded | JavaScript heap with 32 chapters, regular → bounded |
| -------- | ---------------------------------: | ------------------------------------------------------: | --------------------------------------------------: |
| Chromium |                     12,524 → 2,122 |                                             250 → 67 ms |                                     36.0 → 25.1 MiB |
| WebKit   |                     12,495 → 2,105 |                                             241 → 67 ms |                                         Not sampled |

These are individual browser samples with mocked storage. The frame gap is not physical input latency. JavaScript heap is not total renderer or desktop process memory.

### Measure bulk edits and writes in the paged Git Undo trial

Run the browser and native benchmarks separately. Each creates generated projects. Neither opens an existing manuscript or changes the default editor.

```sh
pnpm exec playwright test --config playwright.paged-git-edit-performance.config.ts
```

The [browser benchmark](../../performance/paged-git-edit.test.ts) opens the development app route with Git Undo enabled and native storage mocked. It selects almost all the text in the loaded chapters. Cut captures the selected text. Replace types one character. Paste inserts twice the per-chapter paragraph count as bold HTML. All three cases verify the merged chapter, the exact authored content sent for recording, and one revision request with all expected chapter retirements.

Chromium and WebKit run one at a time. Each case records up to two samples per size. The timer starts at keydown for Replace and at clipboard event dispatch for Cut and Paste. The second animation frame is a proxy for an update the browser can show. It does not measure display latency. The quiet-window timer looks for three consecutive animation frames without an editor DOM content change. It does not certify that every offscreen page has been laid out. The report also includes synchronous clipboard dispatch time, the longest animation-frame gap, and the time to send the mocked record request. It excludes chapter loading, selection setup, the system clipboard, real Git writes, and the Tauri WebView. Stop escalating after an observed checkpoint reaches 900 ms, or at the last configured workload. The observation of quiet frames is capped at one second. The timer cannot interrupt a running edit. See `test-results/paged-git-edit/report.json` for the attached raw samples.

An earlier two-chapter run on an Apple M2 Max with 64 GiB RAM and macOS 27.0.1 reported these worst results from three samples per case:

| Operation and scale                     | Chromium: second frame / quiet | WebKit: second frame / quiet |
| --------------------------------------- | -----------------------------: | ---------------------------: |
| Cut, 3,072 paragraphs selected          |                 24.7 / 56.3 ms |                 162 / 205 ms |
| One-key Replace, 3,072 selected         |                 13.5 / 45.3 ms |                   43 / 78 ms |
| Formatted Paste, 48 paragraphs inserted |                 33.2 / 82.7 ms |                   38 / 98 ms |
| Formatted Paste, 768 inserted           |                78.2 / 254.1 ms |                 125 / 324 ms |
| Formatted Paste, 3,072 inserted         |               292.6 / 827.2 ms |                 315 / 888 ms |

At the largest size, synchronous Cut reached 18.2 ms in Chromium and 134 ms in WebKit. Synchronous Paste reached 139 ms and 162 ms. The largest animation-frame gaps during Paste were 158.1 ms and 169 ms, respectively. The largest paste sent 1.26 MB of authored chapter JSON. These timings are the earlier two-chapter baseline, not a limit on manuscript size.

The wider sweep first holds the chapter size at 24 paragraphs and selects across 4, 8, and 16 chapters. It then selects across 16 chapters of 192 paragraphs each. In that last case the selection contains portions of 3,072 paragraphs. Paste inserts 384 formatted paragraphs. Recent upper observations on the same Mac, in separate Chromium and WebKit runs, were:

| Dense 16-chapter selection | Chromium input / second frame | WebKit input / second frame |
| -------------------------- | ----------------------------: | --------------------------: |
| Cut                        |                14.1 / 21.3 ms |                129 / 149 ms |
| One-key Replace            |                 7.9 / 14.0 ms |                  19 / 32 ms |
| Formatted Paste            |                23.1 / 46.3 ms |                  37 / 80 ms |

Input time is synchronous dispatch for Cut and Paste, and keydown to keyup for Replace. The last Paste reached the quiet-window checkpoint at 934 ms in Chromium and reached the one-second observation cap in WebKit. Those dense Paste rows have one sample per engine because the sweep stopped at its configured ceiling. A second-frame result under 100 ms does not mean all later layout is finished. The WebKit Cut probe spent up to 106 ms of a 129 ms dispatch in the two synthetic `DataTransfer.setData()` calls that receive plain text and HTML. This measures the test clipboard, not the native system clipboard. The [desktop clipboard fixture](../persistence/manuscript-editor-plan.md#check-the-system-clipboard-and-input-method) generates projects for manual checks in the current Git Undo workspace. The owner confirmed the small **Clipboard Check** and the large **Clipboard Stress** cut and paste on macOS. The desktop walkthrough did not measure timing. Use these synthetic timings only to evaluate the browser workload, not to change edit verification.

For the [native storage benchmark](../../src-tauri/src/local_project/storage/tests.rs), run:

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --release --lib \
  local_project::storage::tests::history_benchmark::benchmark_record_and_save_history \
  -- --exact --ignored --nocapture --test-threads=1
```

Each sample starts with a fresh project on local storage. Chapters contain 24 paragraphs of 64 generated words. The edit sweep replaces one paragraph per changed chapter and passes the whole changed bodies to the writer. The merge combines two chapter bodies and retires one chapter. **Record** writes and retains a revision. **Save** publishes that exact revision with the normal visible-file and index checks. The benchmark verifies the saved revision and bodies after reopening. It measures both native storage calls separately in an optimized Rust build. It excludes project setup, the editor, the Tauri bridge, and post-timing verification. It does not simulate a cold disk.

| Native workload        | Samples | Record p50 / max | Save p50 / max | Record + Save p50 / max |
| ---------------------- | ------: | ---------------: | -------------: | ----------------------: |
| Merge 2 chapters       |       5 |       58 / 63 ms |   141 / 146 ms |            200 / 209 ms |
| Edit 1 of 32 chapters  |       5 |       59 / 74 ms |   339 / 360 ms |            396 / 434 ms |
| Edit 2 of 32 chapters  |       5 |       65 / 69 ms |   352 / 358 ms |            418 / 426 ms |
| Edit 4 of 32 chapters  |       5 |       80 / 92 ms |   398 / 414 ms |            482 / 506 ms |
| Edit 8 of 32 chapters  |       5 |     112 / 116 ms |   458 / 476 ms |            571 / 593 ms |
| Edit 16 of 32 chapters |       5 |     182 / 203 ms |   630 / 658 ms |            808 / 853 ms |
| Edit 32 of 32 chapters |       1 |           319 ms |         932 ms |                1,251 ms |

The first 32-chapter sample exceeded the 900 ms stopping point, so the sweep did not run another sample at that size. **Save** was above 100 ms in every workload. **Record** first crossed 100 ms at eight changed chapters. Do not add these numbers to the browser results. The workloads differ, layout can overlap recording, and the browser measures no native work. The [one-chapter scaling profile](#separate-chapter-count-from-content-size-in-native-save) isolates the native Save phases.

### Separate chapter count from content size in native Save

Run the [one-chapter scaling benchmark](../../src-tauri/src/local_project/storage/tests.rs) in an optimized Rust test build:

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --release --lib \
  local_project::storage::tests::history_benchmark::benchmark_one_chapter_write_scaling \
  -- --exact --ignored --nocapture --test-threads=1
```

Every sample replaces one paragraph in the first chapter and saves the recorded revision. The chapter-count sweep redistributes the same 768 unchanged paragraphs among the remaining files. The edited chapter and the text are identical across those cases. The per-file JSON wrappers add a small amount of extra data. The size sweep fixes the project at 32 chapters and grows only the unchanged bodies. A third sweep grows only the edited chapter at that same chapter count. Each case runs five times in fresh temporary projects. The order rotates between rounds. Every sample checks the saved revision and chapter files after reopening. These timings exclude setup, the editor, and the desktop bridge. They do not simulate a cold disk. Timing probes compile only in tests and do not change how Save works.

On the same Apple M2 Max with 64 GiB RAM and macOS 27.0.1, the chapter-count sweep gave these medians:

| Chapters | Compact input JSON | Record |   Save | Prior Git snapshot verification | Syncing private copies within verification |
| -------: | -----------------: | -----: | -----: | ------------------------------: | -----------------------------------------: |
|        2 |             374 kB |  56 ms | 151 ms |                           40 ms |                                      25 ms |
|        8 |             374 kB |  58 ms | 197 ms |                           79 ms |                                      50 ms |
|       32 |             375 kB |  58 ms | 356 ms |                          230 ms |                                     159 ms |
|      128 |             377 kB |  50 ms | 897 ms |                          750 ms |                                     539 ms |

At a fixed 32 chapters, increasing compact input JSON from 57 kB to 1.46 MB by growing the unchanged bodies increased median Save from 323 to 392 ms. The scratch sync phase was 147 and 155 ms at those endpoints. In the third sweep, growing the edited JSON from 11 to 363 kB moved median Record from 58 to 59 ms and median Save from 356 to 374 ms. Intermediate values varied. These are measurements of generated prose on one system, not scaling guarantees or maximum project sizes.

Prior Git snapshot verification is the largest cost that grows with chapter count. The reader copies each loose Git object into an app-owned temporary repository before libgit2 reads it. This keeps libgit2 away from a project's Git configuration and paths. The timed `sync_all()` calls on those temporary copies took 539 ms at 128 chapters. The four visible-file scans together took 46 ms, index work took 9 ms, and moving `main` took about 0.5 ms. The prior Git totals already include the scratch sync timings. The test prints the separate phases and maxima.

This scaling benchmark uses a test-only switch to reproduce the original flushed-reader baseline. The [private-copy A/B benchmark](#compare-save-with-and-without-flushing-private-git-copies) compares that baseline with the reader now used for Save.

### Compare Save with and without flushing private Git copies

Run the [native A/B benchmark](../../src-tauri/src/local_project/storage/tests.rs) from the repository root:

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --release --lib \
  local_project::storage::tests::history_benchmark::benchmark_prior_scratch_sync_ab \
  -- --exact --ignored --nocapture --test-threads=1
```

Both variants run the full native Save on fresh generated projects after recording the same one-chapter edit. Both read, copy, and validate the same saved Git objects in a private scratch repository. The current reader skips `sync_all()` on the disposable copies used to verify the previous revision. The comparison variant restores the earlier flush in tests only. Both variants still flush the real project writes and run the same validation and outside-change checks. The benchmark alternates which variant runs first in each pair. It verifies the reopened revision, outline, and every chapter body. Separate regressions check that Save refuses an outside edit to an unchanged chapter or a changed saved Git object before publishing anything.

On the same M2 Max, five pairs at each size gave these medians after integrating the reader into the shared Save path:

| Chapters | Save, earlier flush | Save, current reader | Prior verification, earlier flush | Prior verification, current reader |
| -------: | ------------------: | -------------------: | --------------------------------: | ---------------------------------: |
|        2 |              141 ms |               118 ms |                             37 ms |                              12 ms |
|        8 |              174 ms |               122 ms |                             69 ms |                              20 ms |
|       32 |              322 ms |               131 ms |                            207 ms |                              35 ms |
|      128 |              860 ms |               188 ms |                            719 ms |                              75 ms |

Save still grew with chapter count and did not reach 100 ms at any tested size. At 128 chapters, prior verification still took 75 ms. It still reads source objects, makes private copies, and reopens the scratch repository. The results support reducing temporary Git read work before changing the project layout. The benchmark times native Git-history Save only. The regular writer uses the same previous-revision verification, but the benchmark does not time the regular Save command, Record, the WebView, or the bridge.

### Compare two distant-jump paths

The same command runs a matched Chapter 1 → 32 comparison. Each case starts in a fresh page. It begins with either no edit history, an unsaved edit in Chapter 1, or an edit that was undone and can still be redone. The app reads only the destination in the first case. In the other two cases, it loads the span so Undo and Redo still work. A return trip verifies the edit or history before the project closes.

Each case runs without an added delay and again with an artificial 5 ms delay per body response. The delay is a test input, not a measured disk or Tauri cost. The report counts new body reads, serialized body bytes excluding bridge overhead, and chapters mounted after the jump. It also records heap and DOM counts before the jump, after the jump, immediately after Close, and after a short idle wait. The post-Close samples do not establish whether retained browser memory will be reclaimed later.

```sh
pnpm test:performance:manuscript --grep 'jump comparison' --repeat-each=3
```

This comparison measures the two paths that the app already uses. It does not implement noncontiguous chapter ranges, unload offscreen chapters, or establish how either approach would preserve a cross-chapter selection or history.

The JSON report includes raw samples and the browser, Node, and host environment. Each test writes `manuscript-benchmark.json` under `manuscript-performance-results/` and attaches it to the HTML report. For several runs in one report, use `pnpm test:performance:manuscript --repeat-each=3`. Compare runs on the same machine and avoid treating one timing as a regression. This benchmark is opt-in and does not run in the Storybook performance CI job.

### Prototype: load two chapter windows

```sh
pnpm test:performance:manuscript-window --repeat-each=3
pnpm exec playwright show-report manuscript-window-report
```

Leave port 4186 free. Run this separately from the word-processing suite because both build the same fixture. The runner writes `manuscript-benchmark.json` files under `manuscript-window-results/` and attaches them to the HTML report.

This comparison uses the same generated 64-chapter manuscript as the app benchmark. It runs both variants in a separate fixture with a real ProseMirror editor and the app's chapter markers and Undo/Redo. It does not mount the main editor shell or run pagination. Compare the two variants within this fixture, not their absolute timings with the app-route timings.

Both variants open Chapter 1 and edit its text. A jump then lands in Chapter 32. The contiguous variant reads Chapters 2–32. The windowed variant keeps Chapter 1 and reads Chapters 2 and 31–33. The other chapters in between appear as an unread marker, not as authored text. After an edit in Chapter 32, the test visits Chapter 16, verifies Undo and Redo for both edits, and Shift-clicks to select from the start of Chapter 1 through the end of Chapter 32. The windowed variant reads any missing chapters before applying that selection. A failed batch leaves the old selection and mounted chapters intact.

Each variant runs with no added read delay and with an artificial 5 ms delay per response. The report shows wall-clock time including the Playwright gesture, the longest sampled frame gap, the body reads and serialized bytes, and heap and DOM counts after collection. It samples memory before the jump, after the jump, and after the wide selection.

This is not a proposed editor contract. The fixture does not unload chapters. It only delays loading them. It supports outline Shift-click across a gap, but mouse and arrow selection do not fetch text. It limits editing to one chapter at a time and does not test saving, merging, or memory reclamation after eviction.

### Run the same comparison in packaged macOS WebKit

From the repository root and a logged-in macOS desktop session, build and run the separate release bundle:

```sh
pnpm tauri build --config src-tauri/tauri.manuscript-benchmark.conf.json --bundles app
node tooling/manuscript-native-benchmark.mjs --rounds 3
```

The runner launches a fresh **WIDE Manuscript Benchmark** app for each sample and alternates the strategy order. Each launch creates and saves a generated project in an owned temporary directory, then reopens the pinned revision before the window starts. No existing project path can be supplied. The fixture reads real saved chapter bodies through the project reader on Tauri's blocking-work route. It removes the temporary project when the run completes or the window closes normally. The bundle exits when it finishes. Use `--debug` with the runner only if you built the bundle with `--debug`. Do not compare debug and release timings as measurements of the loading strategies.

The benchmark runs the two-window fixture, not the regular desktop app. It uses scripted outline clicks and fixture commands for edits and history. Wall time starts at the click and ends when the fixture reports the new chapter or selection. The report also includes each chapter's invoke round trip and the Rust time inside the project reader. Native read time includes reading and validating the saved body. It is part of invoke time, not an additional cost. Seeding, project reopen, window startup, and any time to paint the result are outside the measured navigation. There is no artificial delay. This run can reuse the operating system's file cache, so it is not a cold-disk test.

The runner prints an elapsed-time table and a path under `test-results/manuscript-native-*`. That directory contains logs and a `report.json` with all samples. It verifies the read counts and the fixture verifies Undo, Redo, and the selected text. The native comparison does not measure heap, process memory, or performance on 8 GB hardware. The normal app does not register these benchmark commands.

### Measure a wide selection and bulk delete in the packaged editor

With the same release bundle, run:

```sh
node tooling/manuscript-native-benchmark.mjs --bulk-edit --rounds 3
```

This workload uses the app's incremental editor component and nearby page layout, without the main editor shell. It starts with Chapter 1 and extends the selection through Chapter 32 or 64 using the same action as Shift-click in Project Outline. It then deletes the selection, undoes the deletion, and redoes it. The benchmark uses synthetic key events for those edits. It verifies the entire selection before Delete and compares restored chapter bodies, formatting, explicit breaks, order, and selection after Undo. It also verifies that Delete, Undo, and Redo make no chapter reads.

Elapsed time ends when the editor publishes the expected selection or draft. A separate sample ends at the second animation-frame callback after that update. It helps show the cost of rebuilding the view but does not measure when pixels appear. The initial selection includes native chapter reads; the edit phases do not. This does not measure Command-A on unread chapters, Pages import, moving selected text, or native Save. The generated manuscript is discarded at the end.

### Measure ProseMirror updates and chapter additions

Use the same packaged release bundle:

```sh
node tooling/manuscript-native-benchmark.mjs --chapter-add --rounds 3
node tooling/manuscript-native-benchmark.mjs --bulk-edit --rounds 3
```

The chapter-add workload measures two different operations. **Add blank** calls the same editor action as **Add Chapter** in Project Outline and verifies the empty body and its position. It runs with one chapter loaded and again with 64. **Load saved** invokes the next-chapter wheel handler without physically scrolling the browser. It reads and mounts one saved body, first next to Chapter 1 and later after 63 chapters. The setup phase that loads through Chapter 63 is reported separately.

The two workloads time `EditorState.applyTransaction` and the view's `updateState` and `update` methods during each measured action. The report separates view calls that change the document from selection-only and view-prop calls. The raw JSON records each call as well as the totals. These totals exclude transaction construction before application, draft capture outside those methods, and later browser layout or paint. Very short calls can round to zero on the WebView clock. The measurements add no wrappers or timing code to the regular editor and do not change how it schedules work.

### Compare bulk Undo with and without nearby page measurement

```sh
node tooling/manuscript-native-benchmark.mjs --compare-layout --rounds 5
```

This packaged workload runs the same 64-chapter edit twice per round. One run uses nearby page measurement. The other turns it off only in the fixture. Both retain explicit breaks, use the same text and viewport dimensions, and verify the same Delete, Undo, and Redo results. The runner reverses the launch order between rounds.

The report separates synchronous ProseMirror work, draft readiness, and the time to the first two animation-frame callbacks after readiness. It also counts time inside synchronous ProseMirror view updates between readiness and the second callback. That count does not include browser layout, paint, or other JavaScript. Differences between the variants show the effect of turning off nearby page measurement in this fixture. They do not isolate every cause of a late frame. No scheduling or pagination behavior in the regular app changes.

### Measure branching Undo with the original paginator

Build the [separate macOS release bundle](#run-the-same-comparison-in-packaged-macos-webkit), then run from the repository root in a logged-in desktop session:

```sh
node tooling/manuscript-native-benchmark.mjs --branching-undo --rounds 10
```

Each launch creates an owned temporary bare Git repository with 64 generated chapters. The [WebView fixture](../../e2e/fixtures/word-processing/NativeBranchingUndoFixture.svelte) mounts only the first chapter with the original registered ProseMirror editor and its normal cooperative pagination queue. It uses fixed 680 × 500 CSS-pixel pages and a 620-pixel-high viewport. The [native workload](../../src-tauri/src/local_project/manuscript_benchmark/branching.rs) scripts two different heading edits in that chapter. It writes B from A, undoes to A, writes C from A, returns to B, and marks B saved. It then destroys the editor view and reopens the repository in the same process. The fixture checks that it opens at B, that it can revisit C, A, and B, and that the first explicit break, chapter text, first italic span, and model and browser selections survive every remount. The test restores a known text range; it does not implement a general selection bookmark or capture edits from the paginated view.

The report records native Git time inside the Tauri command and the full invoke round trip, which includes that native time. Decode includes JSON parsing, validation, and building the initial page document. Mount measures replacing the editor view. Selection measures restoring the text range and focusing the view. The fixture samples readiness on animation frames. **Ready** is the first observed settled frame after the viewport observer has had a chance to run, with two more settled callbacks required to confirm it. The reported largest frame gap covers the measured action through that confirmation. The time after mount includes cooperative scheduling and waiting for frame callbacks. It is not the paginator's CPU time. None of the timings measures actual paint or input-event latency.

Ten release launches on an Apple M2 Max with 64 GiB RAM and macOS 27.0.1 gave these ranges in milliseconds:

| Action             | Native Git | Invoke | Mounted with selection | Viewport target observed ready | Largest frame gap |
| ------------------ | ---------: | -----: | ---------------------: | -----------------------------: | ----------------: |
| Undo B → A         |  0.17–0.37 |    1–2 |                    4–6 |                          49–51 |             17–18 |
| Close and reopen B |  0.79–0.96 |    2–3 |                    4–6 |                          49–51 |             17–19 |
| Switch B → C       |  0.50–0.65 |    1–2 |                    4–5 |                          49–51 |                17 |

Marking B saved took 2–3 ms including the bridge and returned no chapter. The viewport became ready later than the view mounted, but the frame callbacks continued during that wait. These are warm-cache results for one chapter. The [standalone native comparison](../persistence/git-backend-comparison.md#measure-branching-undo-with-git-objects) instead tests selective reads across many loaded chapters. Neither trial measures a cold restart, editing across chapters, real input latency, visible-file refresh, or performance on the 8 GB target. This workload runs only in the separate benchmark bundle. It does not change the app's editor or choose its history engine.

### Compare Git and SQLite for multi-chapter Undo

Build the [separate macOS release bundle](#run-the-same-comparison-in-packaged-macos-webkit). Run from the repository root with the desktop unlocked and the benchmark window visible:

```sh
node tooling/manuscript-native-benchmark.mjs --compare-history --rounds 10
```

This workload runs the same [original editor fixture](#measure-branching-undo-with-the-original-paginator) against each store. It loads eight of 64 generated chapters. Revision B changes the first two; C changes the next two. Undo from B returns two changed bodies. Switching from B to C returns four. Reopen at B reloads all eight bodies. The frontend reuses the other decoded bodies during a switch, but remounts the editor in both cases. The paginator only needs to settle its current viewport target. The fixture checks all loaded headings and text, the first explicit break and italic span, and the restored selection. The runner starts a fresh foreground app through macOS Launch Services for each sample and alternates the store order. A directly launched background window may not receive animation frames even on an unlocked desktop.

The report adds the time until a timer can deliver a synthetic key to the remounted editor. This checks that the editor handles an event. It does not measure physical input or paint. The report also includes the largest frame gap and the size of the retained stores. A browser test with mocked native replies verifies the fixture in Chromium and WebKit.

Ten release pairs on an Apple M2 Max with 64 GiB RAM and macOS 27.0.1 passed. These are ranges in milliseconds from the start of each action. Frame gap is the largest interval observed between callbacks within each sample.

| Action and store           | Synthetic key handled | Viewport target observed ready | Largest frame gap |
| -------------------------- | --------------------: | -----------------------------: | ----------------: |
| Undo B → A, Git            |                  7–11 |                          50–51 |             17–18 |
| Undo B → A, SQLite         |                  9–11 |                             50 |             17–18 |
| Switch B → C, Git          |                  9–10 |                             50 |                17 |
| Switch B → C, SQLite       |                  8–10 |                          48–50 |             17–18 |
| Close and reopen B, Git    |                 11–12 |                          50–51 |             17–18 |
| Close and reopen B, SQLite |                 15–23 |                             50 |             17–18 |

The stores had similar Undo and switch timings through the editor. Git handled the synthetic key sooner after this warm reopen, but both reached viewport readiness at about the same time. The [storage-only results](../persistence/history-storage-comparison.md#matched-git-and-sqlite-branching-undo) separate native storage costs from the editor. Neither run measures physical input, cold startup, crash recovery, or the 8 GB hardware target.

For a correctness check rather than a timing benchmark, use the same bundle with [`--restart-history`](../persistence/authored-project-history.md#verify-a-full-app-restart). It verifies that a new app process can restore both chapters and revisit alternate revisions. Use [`--restart-workspace-history`](../persistence/authored-project-history.md#repeat-the-restart-through-the-continuous-workspace) to run the same branching sequence in the continuous workspace and select revisions through Commit History. Neither check measures timing.

### Scale the continuous Git-history workspace

Build the dedicated macOS bundle and run from the repository root with the desktop unlocked and the window visible:

```sh
pnpm tauri build --debug --config src-tauri/tauri.manuscript-benchmark.conf.json --bundles app
node tooling/manuscript-native-benchmark.mjs --scale-workspace --debug --rounds 3
```

Omit `--debug` from both commands for a release run. Each launch creates and removes its own temporary Git repository. It does not open a user project or change the default editor. The generated manuscripts contain 2, 8, or 16 chapters, each with a heading, three paragraphs, and one explicit page break. The benchmark mounts every chapter in one ProseMirror view with fixed 250 × 230 CSS-pixel pages. It retains the synchronous layout passes and 40-step limit so its samples remain comparable. The [interactive continuous trial](../persistence/authored-project-history.md#try-the-continuous-paginated-draft) does not run those passes during Record or Save. Its revision switches also verify the target before making it current. This benchmark retains its original switch path. The [staged switch benchmark](#measure-staged-branch-switching) measures the interactive switch separately.

The runner writes `workspace-scaling-report.json` and per-launch logs in the printed `test-results/` directory. It measures opening a seeded snapshot after the workspace and fonts are ready, a synthetic `beforeinput` insertion just after the first explicit page break, a programmatic half-viewport scroll, and a click on the last chapter in the outline. It then measures **Record revision** and the switch from revision C to B through **Commit History**. B and C are alternate edits from the same base. The fixture checks the first explicit break in the laid-out editor, the expected chapter bodies, and the retained branch links. The click must select the target in the same view. The report checks separately whether that caret is visible. A capped open reports its partial counts and skips later actions.

**Wall time** includes the action and its Svelte update, but does not wait for paint. **Frame gap** is the longest interval between animation-frame callbacks during the action and up to two more callbacks. It helps identify pauses, but does not measure physical input, scroll smoothness, or paint latency. The **invoke** timing includes native work and the desktop bridge. **Native** measures Git and snapshot processing, including validation, inside the blocking task. It excludes the bridge, earlier repository seeding, and later response serialization. **Apply** measures applying the returned snapshot to the fixture, including mount and reflow when the action replaces the view. **Reflow** measures synchronous paginator passes. Record runs its reflow before invoking the desktop command, not while applying the response. These metrics overlap and should not be added together.

Three packaged **debug** launches per size on an Apple M2 Max with 64 GiB RAM, macOS 27.0.1, and Node 24.6.0 gave these ranges in milliseconds. Each cell is wall time / largest sampled frame gap.

| Action                       |    2 chapters |    8 chapters |            16 chapters |
| ---------------------------- | ------------: | ------------: | ---------------------: |
| Open                         | 17–19 / 18–21 | 38–39 / 40–41 | 67–70 / 69–72 (capped) |
| Type just after a page break |     2 / 17–18 |     3 / 15–17 |                Not run |
| Scroll                       |       <1 / 17 |      0–1 / 17 |                Not run |
| Jump to last chapter         |   4–5 / 27–31 |   4–6 / 28–33 |                Not run |
| Record revision              |    15–19 / 17 | 28–29 / 26–31 |                Not run |
| Switch C → B                 |      7–9 / 17 |    26 / 27–28 |                Not run |

WebKit's coarse clock rounded some short timings to zero. All six outline jumps brought the caret into view in the original editor. The verified insertion did not trigger a pagination pass. Record later checked and reflowed the edited draft. This typing result does not cover an edit that moves a page boundary.

| Action          | Chapters |    Native | Invoke | Apply | Reflow |
| --------------- | -------: | --------: | -----: | ----: | -----: |
| Open            |        2 | 0.94–1.02 |      3 | 12–13 |    7–8 |
| Open            |        8 | 1.17–1.19 |    3–4 | 32–33 |  25–26 |
| Open, capped    |       16 | 1.60–1.87 |    3–4 | 60–64 |  53–56 |
| Record revision |        2 | 4.40–5.67 |    6–8 |    <1 |    5–8 |
| Record revision |        8 | 5.85–6.44 |    8–9 |   0–1 |  15–17 |
| Switch C → B    |        2 | 0.99–1.31 |      3 |     4 |      3 |
| Switch C → B    |        8 | 1.25–1.54 |    3–6 | 18–21 |  17–19 |

| Chapters | Authored body JSON bytes | Pages / editor DOM elements after open |        Peak native app RSS (MiB) |
| -------- | -----------------------: | -------------------------------------: | -------------------------------: |
| 2        |                    1,864 |                                 8 / 23 |                      122.2–123.3 |
| 8        |                    7,456 |                                32 / 95 |                      122.1–122.4 |
| 16       |                   14,926 |     41 / 156 (partial, after 40 steps) | 113.3–113.8 (stopped after open) |

Peak resident memory is for the native app process across its lifetime. It excludes the separate WebKit content process. The DOM counts include editor descendants only and are not a memory measurement. The 16-chapter process performed less work, so its lower peak does not show that a larger manuscript uses less memory. This run does not qualify the 8 GB target or measure cold startup. It is not the [64-chapter incremental Chromium benchmark](#manuscript-workspace-benchmark).

Prioritize the synchronous pagination work before changing Git storage or making the trial the default. The 16-chapter runs stopped during open, so they give no evidence about editing or branch switching at that size. Repeat the measurement after an approved fix. Use larger, more varied manuscripts and measure WebKit process memory on the 8 GB target before drawing capacity conclusions.

### Compare synchronous and cooperative Open

Use the same dedicated macOS bundle. With the desktop unlocked and the window visible, run from the repository root:

```sh
node tooling/manuscript-native-benchmark.mjs --compare-workspace-open --debug --rounds 3
```

Omit `--debug` for a release bundle. The comparison runs the same 2-, 8-, and 16-chapter generated manuscripts in both modes. It alternates which mode starts first and writes `workspace-open-comparison.json` in the printed output directory. The synchronous samples still run the existing downstream checks if Open succeeds. The cooperative samples measure Open only. The runner checks that both modes used the same input size and geometry. When both finish, it also checks page and editor element counts.

The cooperative mode runs the same paginator on the shared work queue. The queue checks an 8 ms soft budget between generator steps. It cannot interrupt a long step. The draft remains read-only until the fixture verifies all authored bodies and the page advance at each explicit break. The original synchronous run still stops at 40 steps. The cooperative mode has a separate 128-step safety limit for this generated workload. This distinction matters: completing a longer manuscript depends on the higher total limit, while yielding between steps gives the browser time to respond. Neither limit changes the default editor. Record and branch switching do not use this prototype.

The Open wall time includes waiting for the queue and verification. For cooperative Open, the reflow timing adds time spent inside the paginator calls. The longest step is the largest measured single call. Neither includes frame waits. Animation-frame gaps are diagnostic, not paint or input latency measurements.

A headless Chromium and WebKit regression compares both modes with a separate 16-chapter manuscript and a mocked desktop bridge. Three paired samples per browser produced the following ranges in milliseconds on an Apple M2 Max. The synchronous path stopped at 40 steps. The cooperative path verified and unlocked all 49 pages in every run.

| Browser  | Synchronous wall time (capped) | Synchronous largest frame gap | Cooperative wall time (complete) | Cooperative largest frame gap | Longest cooperative step |
| -------- | -----------------------------: | ----------------------------: | -------------------------------: | ----------------------------: | -----------------------: |
| Chromium |                          36–38 |                         33–83 |                            54–59 |                            17 |                  1.5–1.8 |
| WebKit   |                          54–56 |                         85–87 |                           95–105 |                         21–27 |                        2 |

These browser samples use mocked storage. They are separate from the packaged measurements below.

Three packaged **debug** pairs per size on macOS 27.0.1 with an Apple M2 Max and 64 GiB RAM gave these ranges in milliseconds. Wall time for capped Open ends when the trial stops, not when an editable draft is ready.

| Chapters | Synchronous wall time | Synchronous largest frame gap | Cooperative wall time | Cooperative largest frame gap | Verified pages, cooperative |
| -------- | --------------------: | ----------------------------: | --------------------: | ----------------------------: | --------------------------: |
| 2        |                 16–18 |                         18–19 |                 25–26 |                         17–18 |                           8 |
| 8        |                 36–38 |                         37–39 |                 65–70 |                         18–19 |                          32 |
| 16       |        65–68 (capped) |                         67–70 |               127–140 |                            19 |                          64 |

At eight chapters both modes completed the same 32 steps. Measured reflow took 24–26 ms synchronously and 24–25 ms cooperatively. The cooperative mode took longer to unlock, but animation callbacks did not have to wait through the full pass. At 16 chapters, the longest individual cooperative step was 2–3 ms. Native Git and snapshot work took 1.52–1.81 ms on that path. The cooperative 16-chapter runs peaked at 113.4–113.6 MiB of native app RSS. This excludes the separate WebKit content process and does not qualify the 8 GB target. The 16-chapter rows are not an equal-work speed comparison.

A later qualification run on the same class of Mac again completed all three cooperative 16-chapter opens and reached the 40-step cap in all three synchronous cases. The cooperative runs took 153–158 ms with a 22–23 ms largest frame gap. The native app process peaked at 113.3–113.8 MiB in those runs. That peak excludes the separate WebKit content process. This is the continuous benchmark fixture, not a memory measurement for the Git Undo trial workspace or the 8 GB target.

### Compare synchronous and cooperative Record revision

Use the same dedicated macOS bundle. With the desktop unlocked, run from the repository root:

```sh
node tooling/manuscript-native-benchmark.mjs --compare-workspace-record --debug --rounds 3
```

Omit `--debug` for a release bundle. The runner writes `workspace-record-comparison.json` and per-launch logs. Both paths open with cooperative pagination, then insert the same short text just after the first explicit break. The insertion is not part of the Record timing. Both paths lock the editor, run the same paginator with the same 128-step safety limit, and verify the authored draft and page breaks before invoking Git. The synchronous control drains the iterator in one pass. The cooperative mode uses the shared queue. The runner checks that completed pairs took the same number of paginator steps. Neither path saves the revision or switches branches.

Wall time covers Record through unlocking the same editor and updating the controls. The fixture checks the exact recorded chapter bodies, the parent of the new revision, and the unchanged saved pointer. If reflow or verification fails before the write, the fixture restores the pre-Record draft and does not send a record request. Chromium and WebKit verify that split headings record intact and that an injected measurement failure leaves the draft untouched.

Three packaged **debug** pairs per size on macOS 27.0.1 with an Apple M2 Max and 64 GiB RAM completed. Timings are ranges in milliseconds. Frame gaps measure animation callbacks, not physical input latency.

| Chapters | Steps in each mode | Synchronous wall time | Cooperative wall time | Synchronous largest frame gap | Cooperative largest frame gap |
| -------- | -----------------: | --------------------: | --------------------: | ----------------------------: | ----------------------------: |
| 2        |                  8 |                 13–14 |                 23–29 |                         16–17 |                            17 |
| 8        |                 32 |                 23–25 |                 49–51 |                         18–20 |                         19–20 |
| 16       |                 64 |                    40 |                 81–84 |                         31–32 |                         17–20 |

At 16 chapters, native Git and snapshot processing took 7.2–8.9 ms across both modes. Cooperative Record shortened the longest sampled frame gap at that size, but more than doubled the time before editing resumed. At 2 and 8 chapters, it did not show a frame-gap benefit. These results compare two ways of scheduling the same layout pass. They do not measure the [interactive Record path](../persistence/authored-project-history.md#try-the-continuous-paginated-draft), which avoids reflow during recording. They also do not test recording on the 8 GB target or measure branch switching.

### Measure staged branch switching

Build the same dedicated macOS bundle. Run with the desktop unlocked and the benchmark window visible:

```sh
node tooling/manuscript-native-benchmark.mjs --benchmark-staged-switch --debug --rounds 3
```

Omit `--debug` for a release bundle. The runner writes `workspace-staged-switch-comparison.json` and per-launch logs. Each launch seeds a private repository with sibling revisions B and C from a shared base. B starts current and saved. The benchmark opens B cooperatively so that loading does not use up the synchronous trial limit before the test begins. The measured action selects C in **Commit History**. Both modes use the same staged switch and the same 40-step limit. The synchronous control drains the target paginator in one pass. The cooperative mode advances it on the app's existing shared queue. The runner alternates which mode goes first. C differs from B in the outline title and a short prefix just after the first explicit break. The fixture checks the visible chapter bodies, graph labels, and native state. A capped attempt must leave B editable in the same view. A pair must agree on the outcome, the number of steps, and the number of target pages if the switch completes.

Three packaged **debug** pairs per size on an Apple M2 Max with macOS 27.0.1 and 64 GiB RAM gave these ranges in milliseconds. Wall time ends when the editor can accept edits again and its controls have updated. In capped runs it is the time until B is editable again, not the time to open C. Frame gaps are intervals between animation callbacks, not physical input latency.

| Chapters | Outcome in both modes | Steps | Wall time, sync / cooperative | Largest frame gap, sync / cooperative | Paginator work, sync / cooperative |
| -------- | --------------------- | ----: | ----------------------------: | ------------------------------------: | ---------------------------------: |
| 2        | C opened              |     8 |                 12–13 / 20–30 |                         17–19 / 17–23 |                          2–3 / 2–3 |
| 8        | C opened              |    32 |                 30–33 / 58–60 |                         26–28 / 17–18 |                      17–20 / 18–20 |
| 16       | C refused; B kept     |    40 |               62–63 / 119–121 |                            64–66 / 17 |                      52–53 / 49–51 |

The report separates staging time from the time spent inside individual paginator calls. Staging includes building the target, mounting its hidden editor, any wait for the shared queue, the paginator calls, and verification if the pass finishes. At eight chapters the native inspect and confirm commands each took less than 2 ms. Their bridge round trips took 3–5 ms and 2–3 ms, respectively. Neither mode sent confirmation at 16 chapters.

Cooperative staging lowered the largest frame gap at eight chapters but delayed when the editor unlocked. At 16 chapters it made the pause shorter but took longer to refuse the switch. Neither result demonstrates that the trial can switch to a 16-chapter revision. The interactive switch remains synchronous. Peak native app RSS was 113–115 MiB. It excludes the WebKit content process and does not qualify the 8 GB target.

### Measure viewport-first switching

Build the same dedicated macOS bundle. Run with the desktop unlocked and the benchmark window visible:

```sh
node tooling/manuscript-native-benchmark.mjs --benchmark-viewport-switch --debug --rounds 3
```

Omit `--debug` for a release bundle. The runner writes `workspace-viewport-switch-comparison.json` and per-launch logs. It uses the same generated sibling revisions as the [staged switch benchmark](#measure-staged-branch-switching). It verifies the entire target's authored content before confirmation. It paginates enough pages to cover the first viewport in the hidden editor. Only then does it make C current and enable editing. A failure at this stage leaves B in place.

The rest of the layout runs on the shared queue after activation. It has a separate 128-step guard. The fixture checks that each step preserves the verified authored content. If a step fails, it restores the last verified state and stops. The first edit cancels the remaining pass. Starting text composition also cancels it. This mode still loads the whole authored snapshot. It does not restart a cancelled pass or guarantee layout beyond the verified pages while it is incomplete. The [separate restart benchmark](#resume-viewport-layout-after-editing) tests scheduling a new pass after an edit.

Each launch first waits for C's remaining pages to finish and verifies the result. It then returns to B and inserts text into the first displayed block immediately after unlock. This edit must cancel the second background pass and remain intact. The timed runs do not simulate physical key latency or interrupt a paginator step already on the stack.

Three packaged **debug** launches per size on an Apple M2 Max with macOS 27.0.1 and 64 GiB RAM gave these ranges in milliseconds. The first three pages were ready at activation in every run.

| Chapters | Time until editing resumed | Largest frame gap around the switch | Remaining layout after unlock | Longest background step | Total pages when idle |
| -------- | -------------------------: | ----------------------------------: | ----------------------------: | ----------------------: | --------------------: |
| 2        |                      10–15 |                                  17 |                          6–10 |                       1 |                     8 |
| 8        |                         15 |                                  17 |                         53–57 |                     1–2 |                    32 |
| 16       |                      23–24 |                               18–19 |                       179–183 |                       4 |                    64 |

All nine idle runs completed. All nine immediate edits cancelled the second pass and survived. Native confirmation still uses the staged switch protocol, and the saved pointer stays at B. The frame gap column measures the switch and its first frame callbacks, not the whole background pass. These results do not qualify the 8 GB target. The interactive trial still verifies the full target layout before switching.

### Resume viewport layout after editing

Use the same dedicated macOS bundle. Run with the desktop unlocked and the benchmark window visible:

```sh
node tooling/manuscript-native-benchmark.mjs --benchmark-viewport-restart --debug --rounds 3
```

Omit `--debug` for a release bundle. The runner writes `workspace-viewport-restart-comparison.json`. It first completes an idle viewport-first switch. It then switches back and inserts a long passage followed by a second edit in the same paragraph. The long insertion wraps across pages. Each document edit cancels the pending pass. Once the new draft passes the authored-content check, the fixture starts a fresh pass from the earliest invalid page. It invalidates one page before the affected page so content can move backward. Edits in the same turn share a restart request. Text composition defers layout until the trial settles the composition.

Three packaged **debug** runs per size on an Apple M2 Max with macOS 27.0.1 and 64 GiB RAM cancelled both obsolete passes and finished the replacement. In each run the replacement started at page 3 (zero-based index 2). The benchmark checks the full authored bodies, explicit breaks, and the model caret after the second edit.

| Chapters | Time until initial switch was editable (ms) | Replacement layout after the second edit (ms) | Pages after reflow |
| -------- | ------------------------------------------: | --------------------------------------------: | -----------------: |
| 2        |                                          11 |                                          9–10 |                 12 |
| 8        |                                       17–18 |                                         53–54 |                 36 |
| 16       |                                       22–25 |                                       161–172 |                 68 |

The replacement timing starts when the new job is queued. It does not measure when a keystroke reaches the screen. The packaged workload uses two scripted edits. The fixture verifies each changed layout step and stops if it cannot verify the draft.

A separate Chromium and WebKit regression sends twelve text inserts into a generated 16-chapter draft. It waits for the first insertion to split across pages, then lets the browser deliver an animation frame between later inputs. Layout finishes both at the end of the manuscript and before an explicit page break. In both cases, Record captures the exact chapter bodies, and every edit and the caret remain intact. The trial [reunites exact split pairs across untouched layout filler](../persistence/pagination-provenance-design.md#markers-with-the-original-paginator). It still rejects a pair it cannot verify. These browser tests use a mocked desktop bridge. They are not physical typing or latency measurements. Neither test changes the interactive trial or qualifies the 8 GB target.

#### Cut across an automatic page boundary

In viewport-restart mode, Cut verifies the deletion before changing the live draft. A hidden editor keeps the valid leading pages that end at a complete authored block. It lays out only as far as the new caret before Cut writes the clipboard and applies the edit. If this preparation fails, the selection, draft, and clipboard stay unchanged. The existing cooperative job lays out the remaining pages after Cut. If a background step fails, the job rolls back that step and reports the failure in the benchmark. Record can still capture the verified deletion.

Chromium and WebKit tests select text backward across an automatic page boundary inside one bold paragraph. They check two chapters and cuts near both ends of a 16-chapter manuscript. Cut transfers only the selected text and its bold formatting. It leaves the caret at the start of the removed text. Record captures the exact edited bodies, chapter IDs, and explicit breaks without moving Saved. The tests also inject failures before and after Cut applies the edit.

The hidden editor still renders the manuscript and measures the caret's page during the clipboard event. This part retains the 40-step limit. The tests do not measure that time, verify the system clipboard, or cover ordinary Backspace and Delete. They use synthetic clipboard events and a mocked desktop bridge. The interactive trial and default editor do not use this Cut path.

#### Check the macOS clipboard across an automatic page boundary

Build the dedicated release bundle and open the manual clipboard fixture from the repository root:

```sh
pnpm tauri build --config src-tauri/tauri.manuscript-benchmark.conf.json --bundles app
open -n --env WIDE_MANUSCRIPT_BENCHMARK_STRATEGY=git-workspace-manual-clipboard-2 \
  -a "$PWD/src-tauri/target/release/bundle/macos/WIDE Manuscript Benchmark.app"
```

The fixture opens a disposable project with two generated chapters. The first chapter contains a bold paragraph that spans automatic pages and a separate explicit page break. **Select across automatic page boundary** selects five characters on each side of the automatic boundary. It focuses the editor and shows the exact selected text in quotes for comparison.

1. **Copy.** Select the sample and press `Cmd+C`. Paste into a blank **rich-text** TextEdit document. Compare the text with the quoted sample. It should still be bold and there should be no paragraph break at the automatic boundary. Copy should not change the manuscript.
2. **Cut.** Return to the benchmark, click the selection button again, and press `Cmd+X`. The fragments should now show the remaining text at the caret. Paste the clipboard into a fresh rich-text TextEdit document and compare it with the original sample. Return to the benchmark and choose **Record revision**. **Current** should advance and **Saved** should stay in place. Use **Undo revision** to restore the text before the next check.
3. **Paste.** In rich-text TextEdit, type `HARBOR CHECK`, select only those words, apply italic, and copy. In the benchmark, select the sample across pages and press `Cmd+V`. The italic text should replace the selected characters once, without adding a paragraph break. Choose **Record revision** and **Undo revision** again. Verify the second chapter and the explicit break in the first chapter are unchanged.

Use ordinary Paste, not **Paste and Match Style**, for the formatting check. If formatting is missing, report whether the text itself was correct and whether the trial showed an error. The browser tests verify the sample, exact recorded content, and Undo with synthetic clipboard data. The project owner confirmed native Copy, Cut, and Paste across the automatic boundary in the packaged two-chapter release fixture. The [manuscript-scale Paste check](#formatted-paste-at-manuscript-scale) covers the same operation on a larger generated manuscript with synthetic clipboard data. The [system clipboard walkthrough](../persistence/manuscript-editor-plan.md#check-the-system-clipboard-and-input-method) checks the current desktop editor separately from the benchmark.

#### Check the macOS clipboard across a chapter divider

Use the same [manual clipboard fixture](#check-the-macos-clipboard-across-an-automatic-page-boundary). Click **Select across chapter divider**. The fixture selects text from a paragraph in Chapter 1 to a paragraph in Chapter 2, including the heading at the start of Chapter 2.

1. Press `Cmd+C` and paste into a blank rich-text TextEdit document. Check that the heading is visibly separate and the paragraphs match the sample shown in the trial. There should be no chapter-divider line. Copy leaves both chapters in place.
2. Return to the trial, click **Select across chapter divider** again, and press `Cmd+X`. Only Chapter 1 should remain in the outline. Choose **Record revision** and verify that **Saved** does not move. Choose **Undo revision** to restore both chapters.
3. Select across the divider and cut again. Immediately press `Cmd+V` at the cut caret without moving it. The heading and text should return inside the merged chapter. Paste should not recreate the chapter divider or the second chapter. Choose **Record revision**, then **Undo revision** to restore both chapters.

Chromium and WebKit verify this round trip with synthetic clipboard data. They check that the heading level, bold and italic marks, surrounding text, and explicit break survive in the recorded manuscript. The project owner confirmed native Copy, Cut, and Paste across the chapter divider. The generated fixture now accepts an explicitly declared merge when recording. A Rust test verifies that Record creates a revision, Saved stays unchanged, and Undo's revision visit restores both chapters. The project owner confirmed that Record and Undo worked on the rebuilt macOS release bundle with this two-chapter fixture. Native clipboard behavior at 16 chapters remains unverified.

#### Formatted Paste at manuscript scale

Paste in the viewport-restart trial uses the same staged layout as Cut. The fixture verifies the replacement and lays out the caret's page in a hidden editor before it changes the live draft. The existing cooperative job handles the remaining pages. A failure during preparation leaves the draft and selection unchanged. A failure in a later layout step still leaves the verified paste recordable. The step limits, other trial modes, and default editor are unchanged.

Chromium and WebKit tests paste italic text over a backward selection inside a bold paragraph across an automatic boundary. The tests cover two chapters and pastes near both ends of a 16-chapter manuscript. They verify the exact replacement, caret, recorded formatting, chapter IDs, explicit breaks, and unchanged Saved pointer. They also inject errors during preparation and background layout. A separate check pastes a formatted heading across a chapter divider and verifies that the recorded merge still retires just the following chapter. The tests use synthetic clipboard data. They do not establish native clipboard behavior at 16 chapters or measure input latency.

##### Profile the synchronous Paste handler

The browser check can report the time spent in each part of the Paste handler. The report starts after ProseMirror parses the clipboard. It separates selection mapping and edit preparation, draft verification and chapter serialization, hidden-editor setup, paginator steps, caret mapping and verification, hidden-editor cleanup, and the live update. Background layout time is reported separately. The paginator measurement includes DOM reads and the transactions inside each step. It does not isolate browser layout from JavaScript work.

These are medians of three runs per case and browser, using one worker on an Apple M2 Max with 64 GiB RAM and macOS 27.0.1. The page count is the live page count before Paste. Each pair shows Chromium first and WebKit second. WebKit's timer reports whole milliseconds in these runs.

| Workload                                                 | Pages | Synchronous steps | Paste handler (ms) | Paginator steps (ms) |
| -------------------------------------------------------- | ----: | ----------------: | -----------------: | -------------------: |
| 2 chapters, opening                                      |    16 |                 2 |            4.1 / 6 |              1.3 / 2 |
| 8 chapters, opening                                      |    52 |                 2 |            7.2 / 9 |              2.8 / 3 |
| 16 chapters, opening                                     |   100 |                 2 |          10.5 / 11 |              3.9 / 5 |
| 16 chapters, near the end                                |   100 |                 8 |          12.9 / 14 |              5.4 / 7 |
| 16 chapters, three extra paragraphs per chapter, opening |   116 |                 2 |          13.5 / 14 |              4.9 / 7 |

Paginator steps took the most time in every case. At the opening, their time rose even though the number of steps stayed at two. In the 116-page case, hidden-editor setup took about 1 ms. The live update took 2.7 ms in Chromium and 4 ms in WebKit. Near the manuscript end, the fixture reused the first 87 pages. The synchronous edit still took longer than at the opening, but final background layout took about 10 ms in Chromium and 17 ms in WebKit, compared with 223 ms and 289 ms after the opening edit in the same manuscript.

A trial with six extra paragraphs per chapter hit the cooperative **Open** limit of 128 steps before reaching Paste. The measured profile uses three extra paragraphs and leaves both step limits unchanged. These observations do not measure native clipboard latency, paint time, or performance on the 8 GB target. They point to examining staged paginator work before extracting a production coordinator.

```sh
PLAYWRIGHT_JSON_OUTPUT_FILE=test-results/viewport-paste-profile.json \
  pnpm exec playwright test --config playwright.word-processing.config.ts \
  word-processing-git-history.test.ts -g 'formatted paste across an automatic page boundary' \
  --grep-invert 'with a (stage|tail) failure' --workers=1 --repeat-each=3 --reporter=json
```

The JSON report includes a `paste-profile` attachment for each successful edit. The test checks the recorded content and the report fields, not the timing values.

##### Identify the work inside a paginator step

Set `VIEWPORT_PASTE_BREAKDOWN=1` on the same command for a separate diagnostic run. The probe records the time and count of geometry calls and transaction dispatches inside each synchronous step. It covers element and text-range bounds and the `getComputedStyle` call. Reads during dispatch count only toward dispatch time. The probe restores the browser methods after the staged pass. Its extra timing calls add overhead, so compare the breakdown runs with each other rather than treating them as the original handler timings.

The opening edit used 56 geometry calls and two dispatches at every tested size. The first geometry call in each step accounted for most of the geometry read time. These are medians of three runs per case and browser. Each time pair shows Chromium first and WebKit second.

| Opening workload | Geometry reads (ms) | First reads only (ms) | Dispatch (ms) |
| ---------------- | ------------------: | --------------------: | ------------: |
| 16 pages         |             1.0 / 1 |               0.9 / 1 |       0.3 / 2 |
| 52 pages         |             1.9 / 2 |               1.7 / 2 |       0.7 / 1 |
| 100 pages        |             3.2 / 4 |               3.0 / 3 |       0.6 / 1 |
| 116 pages        |             3.8 / 5 |               3.7 / 4 |       1.1 / 2 |

A separate Chromium trace brackets those first reads. All six runs recorded synchronous style and layout work inside both reads. The first layout reported 20 dirty layout objects in the 16-page sample and 200 in the 116-page sample. The second reported 24 and 204, respectively. These are browser layout-tree counts for the frame, not counts of manuscript nodes. The trace explains the growing read time in Chromium. The WebKit timing breakdown shows a similar pattern but does not include an engine trace.

```sh
VIEWPORT_PASTE_TRACE=1 PLAYWRIGHT_JSON_OUTPUT_FILE=test-results/viewport-paste-trace.json \
  pnpm exec playwright test --config playwright.word-processing.config.ts \
  word-processing-git-history.test.ts -g 'formatted paste across an automatic page boundary.*(at 2 chapters|with extra paragraphs)' \
  --project=chromium --workers=1 --repeat-each=3 --reporter=json
```

The Chromium JSON report includes a `paste-trace` attachment. The diagnostic does not change the paginator, browser layout, or scheduler.

##### Limit the hidden Paste stage at an explicit break

The opt-in `pasteStage=through-break` mode tests a smaller hidden editor for Paste when the selection is inside one authored paragraph. It ends the mounted content at the first explicit page break after the new caret. With no such break followed by more content, it uses the full stage. The trial still mounts the previously verified leading pages. It puts the unmounted content back after the explicit break in the model before verifying the whole manuscript and applying the edit. The live editor and background job still receive the full document. No paginator limits or scheduling rules change.

The table shows median synchronous handler times in milliseconds, from three paired runs per browser and case on the same Apple M2 Max Mac. Each pair shows full staging first and limited staging second. The page count is the size of the live document before Paste. The measurements include the diagnostic timing calls.

| Workload                                   | Pages | Authored blocks left out of the hidden editor | Chromium full / limited (ms) | WebKit full / limited (ms) |
| ------------------------------------------ | ----: | --------------------------------------------: | ---------------------------: | -------------------------: |
| 16 chapters, opening                       |   100 |                                            61 |                   10.7 / 8.0 |                     11 / 9 |
| 16 chapters, near the end                  |   100 |                                             1 |                  13.1 / 13.5 |                    14 / 14 |
| 16 chapters with extra paragraphs, opening |   116 |                                           109 |                  14.5 / 10.3 |                    16 / 11 |

In the 116-page Chromium trace, the first browser layout reported 200 dirty layout objects with the full stage and 12 with the limited stage. The number of synchronous paginator steps stayed the same. The experiment did not show a consistent reduction in background layout time. It also did not help near the end, where the stage still mounted the retained leading pages and omitted only one block.

Run the paired browser comparison from the repository root:

```sh
VIEWPORT_PASTE_BREAKDOWN=1 PLAYWRIGHT_JSON_OUTPUT_FILE=test-results/viewport-paste-stage-window.json \
  pnpm exec playwright test --config playwright.word-processing.config.ts \
  word-processing-git-history.test.ts -g 'formatted paste across an automatic page boundary at 16 chapters' \
  --grep-invert 'with a (stage|tail) failure|without a later break' --workers=1 --repeat-each=3 --reporter=json
```

The tests also cover fallback when there is no later break and failures before and after the edit is applied. They check the exact recorded manuscript, selection or caret, and Saved pointer. This experiment uses synthetic clipboard data. It does not establish native latency, geometry reuse at arbitrary automatic boundaries, or responsiveness on the 8 GB target.

#### Keyboard deletion at an automatic page boundary

The viewport-restart trial supports unmodified Backspace and Delete within a single authored paragraph that contains only text. With a caret, Backspace removes the previous user-perceived character and Delete removes the next. A character can contain several Unicode code points, such as a letter with a combining accent or an emoji sequence. With a selection, either key removes the selected text. An automatic page boundary does not affect the deletion. This path does not join distinct paragraphs, remove explicit breaks, or change the existing chapter-divider commands.

Keyboard deletion uses the same verification and layout steps as Cut but does not touch the clipboard. Chromium and WebKit tests press both keys at a caret and on a backward selection across automatic pages in two- and 16-chapter drafts. They check the caret, exact recorded chapter bodies, formatting, chapter IDs, explicit breaks, and Saved pointer. A model test also checks a character split across both a mark and a page boundary. These correctness checks do not cover native input, modified deletion keys, or paragraphs containing inline objects. The caret and selection tests wait for background layout to finish after each key before selecting the next automatic boundary. The separate repeated-key tests exercise input while layout is still running. The interactive trial and default editor do not use this keyboard path.

#### Repeated keyboard deletion

A separate browser check starts the caret five characters from an automatic page boundary. It sends twelve Backspace or Delete keydowns without a keyup between them. There is no added delay between presses. The browser reports the first press as an ordinary keydown and the other eleven as repeats. The test waits for the final layout, then checks the caret and records the exact deletion, with chapter IDs, formatting, explicit breaks, and Saved unchanged.

The timings below come from three runs per key, browser, and chapter count. The runs used one Playwright worker on macOS 27.0.1 with an Apple M2 Max and 64 GiB RAM. Each row shows the range across six bursts. The synchronous key time is the longest interval from capture to bubble for one keydown in each burst. The frame gap is the longest interval between animation callbacks during the burst and its final layout. The final layout time starts when the last background job is queued.

| Browser  | Chapters | Worst synchronous keydown (ms) | Largest frame gap (ms) | Final background layout (ms) |
| -------- | -------: | -----------------------------: | ---------------------: | ---------------------------: |
| Chromium |        2 |                        3.1–3.3 |                   16.7 |                      6.1–9.5 |
| Chromium |       16 |                        7.5–8.1 |              16.7–16.8 |                      204–231 |
| WebKit   |        2 |                            4–5 |                  18–22 |                        18–24 |
| WebKit   |       16 |                           8–10 |                  24–32 |                      270–338 |

At 16 chapters, every run cancelled eleven superseded jobs and the final job completed in 99 steps. At two chapters, some earlier jobs completed between presses. The ranges are observations, not test thresholds. The check uses browser automation and a mocked desktop bridge. It does not measure a physical key hold, time until the screen shows the edit, or performance on the 8 GB target.

```sh
TRIAL_DELETION_TIMINGS=1 pnpm exec playwright test --config playwright.word-processing.config.ts word-processing-git-history.test.ts -g 'repeat burst' --workers=1 --repeat-each=3
```

#### Try a physical key hold in the packaged app

On the target Mac, use the dedicated benchmark app. Run these commands from the repository root to build and open a release bundle:

```sh
pnpm tauri build --config src-tauri/tauri.manuscript-benchmark.conf.json --bundles app
open -n --env WIDE_MANUSCRIPT_BENCHMARK_STRATEGY=git-workspace-manual-repeat-16 \
  -a "$PWD/src-tauri/target/release/bundle/macos/WIDE Manuscript Benchmark.app"
```

For a debug smoke check, build with `--debug` and replace `release` with `debug` in the launch path. The trial opens a disposable generated manuscript with 16 chapters. It does not open a real project or close automatically after setup.

1. Wait for **Choose a key**. Write down **Current** and **Saved**. They should start on the same revision.
2. Click **Prepare Backspace**. The button places the caret five characters into a paragraph continuation. Hold the Mac key labeled Delete (Backspace) for about one second and release. Watch for any pause, jump, or extra deletion after release.
3. Read the result next to the prepare buttons. The applied edit count should match the keydown count, the repeat count should be greater than zero, and the final layout should report `completed`. Copy the result line. If the repeat count is zero, hold the key longer or check the system key-repeat setting.
4. Choose **Record revision**. **Current** should advance and **Saved** should not move. Choose **Undo revision** and verify the deleted text returns. Confirm the chapter list is unchanged and the explicit break in Chapter 1 still starts a new page.
5. Click **Prepare Forward Delete** and repeat steps 2–4 with Forward Delete (`Fn`+Delete on a compact Mac keyboard). This button places the caret five characters before the automatic boundary. Quit when finished. The generated project is discarded on normal exit.

Report the Mac model, RAM, OS, build profile, and result line for each key. The longest key-handler duration measures synchronous JavaScript work. The largest animation callback gap and final background layout time do not measure when a key press becomes visible. The project owner reported that the debug walkthrough looked correct. On the same Apple M2 Max Mac with 64 GiB RAM and macOS 27.0.1, the owner then tested one physical hold of each key in the packaged release build. Both were correct by visual inspection, with no visible pause, caret jump, or extra deletion after release.

| Key                    | Applied / received | Repeats | Longest key handler (ms) | Largest animation callback gap (ms) | Final background layout (ms) |
| ---------------------- | -----------------: | ------: | -----------------------: | ----------------------------------: | ---------------------------: |
| Backspace (Mac Delete) |            11 / 11 |      10 |                     15.0 |                                25.0 |                        155.0 |
| Forward Delete         |            18 / 18 |      17 |                     18.0 |                                29.0 |                        151.0 |

Both final layout jobs completed. These are single local observations, not thresholds or measurements of when the edit reached the screen. A physical release run on the 8 GB target is still open.

##### Leave verified leading pages out of the hidden stage

The opt-in `pasteStage=local` mode also leaves the verified leading pages out of the hidden editor. It keeps the same starting boundary as full staging. That boundary is before the affected pages and does not split an authored block. The paginator starts at page zero of the hidden editor. The trial then reattaches the unchanged leading pages, restores absolute page indexes, and verifies the whole manuscript before applying the edit. If there is no verified leading prefix, there are no leading pages to omit. If there is no later explicit break, the hidden editor still mounts the remaining suffix.

The late edit in the 100-page sample omits 87 leading pages and one trailing block. Across three runs per mode and browser, all modes took eight synchronous paginator steps. The settled pages contained the same blocks and text in the same order. The report also verifies the caret, exact recorded bodies, chapter IDs, explicit breaks, and unchanged Saved pointer. Tests cover missing later breaks and failures before or after the edit is applied.

| Late Paste staging mode              | Chromium handler / geometry reads (ms) | WebKit handler / geometry reads (ms) |
| ------------------------------------ | -------------------------------------: | -----------------------------------: |
| Full                                 |                             13.9 / 3.6 |                               17 / 6 |
| Stop only at the next explicit break |                             14.6 / 3.9 |                               17 / 7 |
| Omit verified leading pages too      |                             10.6 / 1.9 |                               13 / 4 |

These are medians from the same Mac and browser setup as the earlier comparison. The experiment does not show a consistent reduction in background layout time. It changes what the hidden editor mounts, not the live editor, the scheduler, or the paginator. It is not evidence for arbitrary layout boundaries or native input latency.

```sh
VIEWPORT_PASTE_BREAKDOWN=1 PLAYWRIGHT_JSON_OUTPUT_FILE=test-results/viewport-paste-local-stage.json \
  pnpm exec playwright test --config playwright.word-processing.config.ts \
  word-processing-git-history.test.ts -g 'formatted paste across an automatic page boundary.*near the manuscript end' \
  --grep-invert 'with a (stage|tail) failure|without a later break' --workers=1 --repeat-each=3 --reporter=json
```

Compare the `settledPages` in the `paste-profile` attachments within each browser to check the settled page-by-page layout.

A paired browser test checks three additional fixed page sizes. Each pair uses the same 16-chapter manuscript and pastes at the same automatic boundary near the end. The test applies the size and padding to both the live and hidden editors before opening the draft. It compares the settled block order, text, and vertical bounds within each page, plus the caret's page and coordinates. It also checks that every explicit break ends a page and that Record captures the exact authored draft without moving Saved. Position comparisons use half a CSS pixel. The table shows the results in both Chromium and WebKit.

| Page size (CSS px)                 | Padding (CSS px) | Settled pages | Leading pages omitted by local staging |
| ---------------------------------- | ---------------: | ------------: | -------------------------------------: |
| 220 × 250                          |               12 |            85 |                                     74 |
| 300 × 210                          |               18 |            86 |                                     75 |
| 340 × 260, no later explicit break |               24 |            68 |                                     59 |

```sh
pnpm exec playwright test --config playwright.word-processing.config.ts \
  word-processing-git-history.test.ts -g 'local Paste matches full staging'
```

These are separate fixed-size runs. The next check changes geometry in an open draft. Local staging remains opt-in. The [stage planner](../../e2e/fixtures/word-processing/viewport-edit-stage.ts) chooses the model pages to mount and restores the omitted content. It does not measure the browser or decide which old pages are still valid. The fixture owns those decisions and checks the whole authored draft before applying the edit.

##### Change page width before Paste

The browser check compares a fresh 220 × 250 px layout with a draft that opened at a different size. The test changes the page width from 340 to 220 CSS pixels after layout settles and before a late Paste. It uses a fixture stylesheet to change the width in both the live and hidden editors. This is not a production page-size command and does not create an undo entry. A control resizes only the browser viewport and keeps the pages at 220 × 250 px.

The local staging trial watches the first live page and checks its geometry before Paste. If the geometry changes, it marks all pages unverified for layout and cancels any pending layout pass. The existing cooperative job reflows from the first page. Paste waits for that reflow rather than reusing old measurements. This is separate from authored verification, which checks content rather than page geometry.

The viewport-only control and the changed-width run both match the fresh layout in Chromium and WebKit. Both record the exact edit without moving Saved. A separate test changes the width while the first paste's layout is queued. It verifies that the old job cancels, a second paste is refused while the new job is pending, and the first paste stays recordable. A window resize at fixed page geometry still allows reuse. These tests use uniform page geometry and do not cover font changes or the history behavior of a future page-size command.

## Benchmark lifecycle

[src/lib/testing/browser-benchmark.ts](../../src/lib/testing/browser-benchmark.ts) provides the generic story-only bridge:

```ts
installBenchmark({ prepare, reset, run, verify });
```

Install it on component mount and return its disposer for teardown, as the paragraph fixture does with Svelte `onMount`. Only one bridge may be installed per story; concurrent measurements are rejected. No benchmark bridge is installed in the application.

For each measurement request:

1. Await `document.fonts.ready`, then await `prepare()` once. Build deterministic fixture state, compute independent expected results and perform setup here.
2. Run two warmup rounds and seven recorded rounds by default. Each round visits every requested variant, rotating which variant goes first to reduce ordering bias.
3. Before each variant, await `reset()` and one animation frame. Restore equivalent state here; do not leave earlier variants' mutations in place.
4. Time **only `run(variant)`**, including its returned promise if asynchronous. Return numeric operation results such as offsets and probe counts. Synchronous runs avoid an extra measured microtask.
5. Await `verify(result)` outside the timer, including for warmups. Throw on incorrect results or fixture corruption. Warmup measurements are discarded; recorded samples produce the summaries.

`page.benchmark({ variants, warmups?, samples? })` waits for the bridge, invokes this lifecycle and attaches the report. Variants must be nonempty and distinct; warmups must be an integer from 0 to 100 and samples from 1 to 1000. An async function or promise does **not** offload CPU work from the browser main thread. Keep DOM-dependent work and any cooperative scheduling claims explicit.

## Adding a fixture, story and test

1. Add a deterministic fixture component under `src/stories/performance/`. Export its argument type, keep inputs bounded, define comparable variants and install the generic benchmark bridge. Keep setup/reset/verification outside `run`, unless those operations are deliberately what the benchmark measures. Use an independent oracle or known answers rather than only comparing two implementations that could share a bug.
2. Add a Storybook story with an explicit stable metadata `id`, useful defaults and Controls. The existing [PaginationSearch.stories.ts](../../src/stories/performance/PaginationSearch.stories.ts) is the reference. Controls should select named content fixtures rather than send arbitrary manuscript text through a URL. Specify enum argument types explicitly (as the reference story does): Controls options alone can allow Storybook to silently ignore a URL override. Assert the resulting fixture inputs or known answers in the browser test. The dedicated performance configuration includes only these stories, isolating benchmarks from any future documentation stories and their decorators.
3. Register the display name, argument type, actual story ID and allowed argument keys in [e2e/fixtures/stories.ts](../../e2e/fixtures/stories.ts). The catalog is explicit, not generated by guessing a slug from the title. `page.visit()` verifies that the ID exists as a story in the built `/index.json` and rejects unknown argument keys.
4. Add a test under `performance/`, importing `test` and `expect` from [e2e/fixtures/storybook.ts](../../e2e/fixtures/storybook.ts). Visit the registered story, run variants and assert correctness and stable work bounds. Keep timings in the report rather than introducing noisy wall-clock gates.

The typed visit API supports optional navigation/readiness overrides:

```ts
await page.visit(
	'Performance/Pagination search/Paragraph',
	{ repetitions: 100, spanSize: 25, linesToKeep: 30 },
	{ timeout: 30000, readySelector: '[aria-label="Pagination search benchmark"]' },
);
const report = await page.benchmark({ variants: ['sequential', 'hybrid'] });
expect(report.samples).toHaveLength(14);
```

`visit()` navigates directly to the story iframe, waits for a nonempty `#storybook-root`, optionally waits for `readySelector`, then awaits fonts and two animation frames. It checks for Storybook error displays; the fixture also fails on uncaught browser errors. An application-specific asynchronous fixture may need its own ready selector and preparation logic.

[story-url.ts](../../e2e/fixtures/story-url.ts) serializes safe primitive arguments, not JSON: finite numbers with a plain decimal representation, booleans, null and strings restricted to ASCII letters, digits, spaces, underscores and hyphens (including the empty string). Numeric-looking strings are rejected because Storybook would deserialize them as numbers; numbers rendered in exponent notation and complex values are also rejected. Argument names must start with an ASCII letter and contain only letters, digits or underscores. Undefined optional arguments are omitted by `visit()`. Unsupported strings are rejected rather than silently sanitized; use a named fixture for Unicode, punctuation, complex data or rich text. Do not bypass the serializer with hand-built argument URLs.

## CI and interpreting measurements

[.github/workflows/browser_performance.yml](../../.github/workflows/browser_performance.yml) runs separately from lint/unit CI on pushes and manual dispatch. It uses Ubuntu 22.04, Node.js 24, pnpm 12.4.1, a frozen lockfile install and Chromium installed by the locked Playwright package with its system dependencies. It runs the clean-source locale regression before the normal performance typecheck and browser tests. Locale generation belongs to the package scripts, not a CI-only setup step. Both `performance-results/` and `performance-report/` are uploaded with `if: always()`, including on test failure when files exist.

The frozen lockfile pins resolved package versions; the locked Playwright version selects its matching Chromium revision. Do not independently upgrade the browser when making comparisons. The runner OS label and fixed browser configuration improve repeatability but do not pin the physical runner, load, system packages or font files. The current fixture requests monospace and awaits font readiness; it does not bundle a pinned font. Unicode fallback and font metrics can vary by environment.

Compare repeated runs on the same controlled runner/browser/font setup and inspect raw samples as well as medians and ranges. Shared CI machines have scheduling and resource variance; warmups and rotation reduce some bias, not all noise. Arbitrary local-machine timings are not directly comparable to CI or to another operating system. These are browser measurements, **not Tauri webview measurements** or a verified 8 GB hardware performance guarantee. Fewer range probes do not bound text-node collection, mapper construction, each DOM measurement or browser layout cost, and do not prove that a synchronous pagination step meets its frame budget.
