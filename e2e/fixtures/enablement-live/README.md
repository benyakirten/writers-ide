# Live enablement browser fixture

This fixture exercises the approved [L1–L7 in-process coordinator](../../../docs/plugins/enablement-live-review.md). It does not change normal application startup. Choices save to memory only.

## Run

Run from the repository root with Node 26 on `PATH`:

```sh
PATH=/opt/homebrew/opt/node@26/bin:/opt/homebrew/bin:/usr/bin:/bin pnpm exec playwright test --config playwright.enablement-live.config.ts
```

Playwright builds the fixture in production mode. It owns the preview server at `http://127.0.0.1:4184`. The server uses a strict port and is not reused. The suite has a four-minute global limit. Build output goes to `node_modules/.cache/enablement-live-fixture`. Failure artifacts go to `test-results/enablement-live`.

The build command is:

```sh
pnpm exec vite build --config e2e/fixtures/enablement-live/vite.config.ts
```

The focused typecheck is:

```sh
pnpm exec svelte-check --tsconfig e2e/fixtures/enablement-live/tsconfig.json
```

## Construction and ownership

`input.ts` supplies a complete bounded synthetic catalog. It includes an application provider, required and optional project consumers, and an independent project component with toolbar and view capabilities. There are three registered projects. Project `unopened` has saved choices but no live opening. Window `w1` opens `a` and `b`; window `w2` opens `a`.

These are two logical owners in **one JavaScript process**, not two OS windows or WebViews. Each owner receives its own real `BarItemRegistry` and `TabStateRegistry`. The coordinator constructs `createApplicationComponentHost` with these registries and its setup recorder. Management actions use only coordinator methods. They do not activate raw host slots.

The fixture uses synthetic declarations because the eligible Rust fixture components do not declare toolbar or view capabilities. It does not alter their declarations. Real Rust catalog integration is covered separately by `src/lib/plugins/enablement/live/enablement-live.test.ts` and the manifest-runtime suite. This browser suite does not invoke Rust, import catalog entry strings, load native components or grant native authority.

The application-owned panel subscribes once to the coordinator. It displays application defaults, project overrides, full dependency/cascade review, exact Retry targets, policy, pending status and separate write/runtime results. It retains the original issued preview for confirmation. Retry projects only the five target fields from the observed instance. It never substitutes the selected project.

The panel visibly labels planning as current or stale using `snapshot.planningCurrent`. Current means the complete planning capture was validated. It does not guarantee execution is available. If capture fails, the displayed policy and instances come from the last validated snapshot and are explicitly stale. Review, confirmation, Retry and policy controls are disabled when planning is stale, execution is unavailable, the owner is closed or an action is pending. Project selection is disabled when planning is stale, execution is unavailable or the owner is closed. Source barrier release controls remain available so admitted work can finish.

`runtime.svelte.ts` retains placement records independently of activation. Presentations render from the real application adapter registries through `PluginPresentation`. This fixture does not mount the singleton-based full workbench or test docking geometry. Disabled records retain their IDs and toolbar costs. Project selection changes visibility without stopping nonselected instances.

`document.ts` owns ProseMirror state and history outside activation. Its class instance avoids deep Svelte proxy copies through presentation registries. `Document.svelte` creates a view on mount and destroys only the view on unmount. Edits update the same document owner. Keyboard shortcuts use ProseMirror keymaps. Selection attributes expose read-only model observations so tests wait for native selection delivery before formatting.

The panel disposes its subscription on teardown. Its owner releases any held source barriers and requests coordinator shutdown. Browser document destruction is not evidence of awaited native cleanup.

## Browser coverage and limits

Four cases run in Chromium and WebKit:

- Required-provider review and explicit cascade consent across both logical owners, including nonselected openings. Optional consumers keep their activation IDs while their provider is absent, enabled, disabled and re-enabled. Unopened registrations support enabled, disabled and inherited overrides.
- A successful memory write followed by provider setup failure. Consumers report blockage rather than their own failed setup. Exact-instance Retry repairs only the selected window's required closure and writes no choices.
- Real registry placement IDs, retained toolbar costs, content and undo across disable/re-enable and project visibility changes. Forward keyboard selection, formatting and undo remain usable. Unrelated healthy activation IDs survive other components' changes.
- Independently held source execution and delivery. The source can contain saved intent while runtime application remains pending. Prerequisite loss still stops unsafe instances under Manual policy during the held write. Automatic policy restores eligible instances after delivery.

The source/setup driver controls are trusted fixture controls, not plugin APIs. They can hold the next write, release each barrier, fail provider setup, omit publication or change the supplied permission prerequisite. A held write has no automatic timeout or cancellation; release both barriers to complete it.

Passing browser tests does not establish durable persistence, native permissions, actual multi-window coordination, minimum supported WebView versions or production readiness.
