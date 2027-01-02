# Project content API review

**Status:** WIDE has an [approved direction for current content](native-services-plan.md#content-freshness-and-snapshots). The host supplies the current manuscript without requiring a file update. `live` includes accepted edits and is the default. `recorded` follows the active Git revision. Both support consistent snapshots, lazy reads and change notifications under `project.content.read`.

**The [private Rust model](#first-implementation-and-verification) exercises C1–C6 with generated content.** It includes a [project-wide word counter](#project-wide-word-count). It runs only in tests. The [Stage 3 fixture](content-transport-review.md) implements snapshot transport for generated content only. It does not expose the counter or change subscriptions over Tauri. The [parser and registry](content-permission-compatibility.md) recognize the permission. The [registry-backed tests](content-authorization-review.md) check permission decisions and revocation. The [Stage 5C tests](content-concurrency-review.md) exercise independently authorized readers and subscribers in one opening. They model publication in Rust without a renderer. Neither the SDK nor the normal desktop app supplies this service.

## C1. Bind access to the project opening

Add `projectContent: ProjectContent | null` to the [native service group](../../packages-js/plugins/native.ts). Keep [project references](project-connections.md) as identities, not containers for permissions. The host calls a frontend component's synchronous `activate(context)` function when it starts. It would supply the service through `context.native.projectContent` only to a project component authorized for that opening. A future backend component should get equivalent operations and restrictions, not direct Git or editor access.

Use `project.content.read` with resource `project`. Apply the same component scope and inheritance checks as project file permissions. Application components cannot declare or inherit it. Reject a required but unapproved permission before starting the component. Without a declared grant the group is `null`. Selecting another project must never retarget a service. The [current native gate](native-permission-review.md#implementation-and-verification-gates) blocks activation even with stored coverage because the service is unavailable.

A content reader may see unpublished work, including text later removed. Tell writers this during review. Choosing `recorded` does not narrow the grant. A snapshot can outlive an edit, but the plugin cannot request an old snapshot by ID. Access to arbitrary retained revisions, ordinary files, mutable revision annotations and edits remains separate.

## C2. Capture once and read chapters on demand

Use one snapshot for a related set of reads. Two independent “current chapter” requests could otherwise span an Undo. Start with the desktop project's ordered chapters rather than inventing a permanent hierarchy for books, scenes or notes. Expose copied authored data rather than live ProseMirror objects or serialized Git files.

These planned declarations belong to `@writers-ide/plugins/native`. `NativeRequestOptions` supplies an optional `AbortSignal`. `Dispose` is the SDK's synchronous cleanup function. Versions and chapter IDs are opaque strings. A version supports equality checks within one opening and mode. It is not a Git ID, credential, timestamp or lookup key.

```ts
type ContentMode = 'live' | 'recorded';
type ContentOptions = NativeRequestOptions & { readonly freshness?: ContentMode };
type ChapterSummary = {
	readonly id: string;
	readonly title: string;
	readonly contentVersion: string;
};
type ContentRun = { readonly text: string; readonly bold: boolean; readonly italic: boolean };
type ContentBlock =
	| { readonly kind: 'paragraph'; readonly runs: readonly ContentRun[] }
	| { readonly kind: 'heading'; readonly level: number; readonly runs: readonly ContentRun[] }
	| { readonly kind: 'pageBreak' };

interface ContentSnapshot {
	readonly freshness: ContentMode;
	readonly version: string;
	readonly title: string;
	readonly chapters: readonly ChapterSummary[];
	readChapter(id: string, options?: NativeRequestOptions): Promise<readonly ContentBlock[]>;
	dispose(): void;
}

type ContentChange = {
	readonly version: string;
	readonly outlineChanged: boolean;
	readonly changedChapterIds: readonly string[] | null;
};

interface ProjectContent {
	snapshot(options?: ContentOptions): Promise<ContentSnapshot>;
	subscribe(listener: (change: ContentChange) => void, options?: ContentOptions): Promise<Dispose>;
}
```

**Every chapter in the snapshot is readable on demand, even if the editor has never loaded it.** Reading a chapter must not mount a view, paginate it or change the writer's selection. `chapters` contains the complete ordered outline and [body versions](#c6-identify-unchanged-chapter-bodies), but no chapter bodies. A title or position change preserves the chapter ID. `readChapter` accepts only IDs in this snapshot. A missing ID gives `not-found`. Return blocks in authored order. Keep empty paragraphs, headings at levels 1–6, text formatting and explicit page breaks. Exclude automatic page divisions, filler, caret data and selections. This covers the current [authored schema](../../src/lib/editor/local-project/document.ts) and [native chapter format](../../src-tauri/src/local_project/storage/format.rs). Reject unsupported content with `unsupported-entry` rather than drop it. The tradeoff is an extra capture for a single chapter and an explicit format review when the schema grows.

### Example for a plugin author

This example helper belongs in a project component. Its activation function would register a toolbar action. When the writer invokes the action, the handler passes the service from the activation context to this helper after checking it is not `null`. The helper returns the first chapter from one live capture. It releases the snapshot even if reading fails. Use `snapshot({ freshness: 'recorded' })` instead to exclude pending edits. The helper does not update files or record a revision.

```ts
async function firstChapter(content: ProjectContent) {
	const snapshot = await content.snapshot();
	try {
		const first = snapshot.chapters[0];
		if (!first) {
			return null;
		}
		const blocks = await snapshot.readChapter(first.id);
		return { title: first.title, blocks, version: snapshot.version };
	} finally {
		snapshot.dispose();
	}
}
```

## C3. Keep capture consistent across recording and Undo

The [workspace](../../src/lib/editor/local-project/LocalProjectWorkspace.svelte) advances its captured outline and marks submitted bodies as captured in `captureHistory()`. Only later does `writeHistory()` receive the commit ID. Looking at dirty bodies alone during that interval can omit accepted edits. The [native history owner](../../src-tauri/src/local_project/storage/history.rs) also changes the active revision during history navigation. It must not resolve each lazy read against whatever is active later.

- Serialize capture with the host's project operations. Bind the recorded baseline to the current opening and one confirmed active revision. Rust chooses and retains that baseline. Never accept a historical revision supplied by a plugin as a content request.
- For `live`, capture the accepted outline and immutable authored changes against that baseline, including changes queued or in flight. Preserve newly added chapters, remove retired IDs and use the latest accepted body for each changed chapter. Exclude unconfirmed input-method composition. Never infer authored content from [paginated layout alone](../persistence/authored-content.md#where-the-live-model-is-ambiguous).
- For `recorded`, use the active revision at the capture point in the native operation order. A capture ordered after a recording sees its confirmed result, not edits waiting for a later recording. Do not flush a typing group. A live capture may wait for an in-progress history transition to finish, but must not combine the old outline with the new revision.
- Bind both sides to the same capture before returning a handle. If the host cannot establish a coherent pair, fail with `unavailable`. Do not guess after a lost recording reply. Refuse new captures in both modes while history is unconfirmed. Already coherent snapshots remain readable while their authority and retained data are valid. A file update failure alone is not a recording failure.
- Retrieve unchanged chapters from the retained baseline on demand. No editor mount, extra commit, project file update or change to Undo grouping is allowed. The capture must not serialize the entire project on each keystroke. The real frontend-to-native handoff still needs a separate protocol and trust review.

**Example:** the active chapter says “A”. The editor submits “AB” for recording. The writer types “C” before the reply arrives. A live capture now reads “ABC”. When “AB” is confirmed, a recorded capture reads “AB”. Neither confirmation nor a later Undo changes an existing capture. If a transition cannot be resolved, return an error rather than using “A” as a substitute for live content.

## C4. Notify without streaming the manuscript

Use the same freshness option for `subscribe` as for `snapshot`. Install the subscription before capturing the initial version. Deliver an initial notice with `outlineChanged: true` and `changedChapterIds: null` before resolving with an idempotent disposer. A notice is a reason to refresh, not a guarantee that the next snapshot has that exact version.

- `live` follows accepted authored changes. Recording identical live content, moving the caret, reflowing pages and updating ordinary files do not trigger a live notice. `recorded` follows the active revision, including Undo, Redo and Visit revision. Returning to earlier text must still invalidate intervening results.
- Send no text or titles in notifications. Set `outlineChanged` for project title, membership, ordering or chapter title changes. Include added, removed and edited body IDs. A rename alone can have an empty ID list. Use `null` for an unknown or oversized set. A consumer must then refresh all relevant queries. Removed IDs invalidate cached results but cannot be read from a snapshot that excludes them.
- Follow the [bounded delivery pattern](native-ipc-review.md#bounded-index-delivery). Keep one outstanding notice and one pending summary per registration. Combine pending ID sets by union, preserve any outline change and keep the newest version. Once the set becomes unknown, keep it unknown until delivered. Keeping only the last batch of IDs could leave earlier changed chapters stale.
- Acknowledge after synchronous listener invocation for later updates. Do not wait for promises returned by listeners. Report listener failures separately. Disposal and abort suppress later callbacks. Do not expire an idle subscription. On recovery from an uncertain recording, invalidate affected views fully rather than inferring a partial change list.

## C5. Bound lifetime and work

Use explicit idempotent `dispose()` and automatic host cleanup. Bind each snapshot to the exact activation and opening. A copied ID or a reopened project cannot revive it. The host must recheck authority before dispatch and delivery. End outstanding work on activation end, grant loss or project closure. Already returned copies cannot be recalled. This does not isolate scripts in a shared frontend.

**Approved experimental limits for isolated tests, not production defaults:**

| Resource                               | Fixture limit                                                                |
| -------------------------------------- | ---------------------------------------------------------------------------- |
| Open snapshots, including setup        | 2 per activation, 4 per window, 8 per process                                |
| Retained outline and pending body data | 16 MiB per activation, 32 MiB per window, 64 MiB per process                 |
| Snapshot lifetime                      | 60 seconds from successful capture, without automatic renewal                |
| Outline                                | 10,000 chapters and 2 MiB of encoded outline data, whichever binds first     |
| Chapter                                | One chapter per request, at most 8 MiB of encoded result data                |
| Notification                           | At most 256 affected IDs or 16 KiB per notice, otherwise a full refresh      |
| Deadlines                              | 10 seconds for capture and subscription setup, 30 seconds for a chapter read |

Share the [existing fixture admission, read and subscription budgets](native-ipc-review.md#w3-starting-budgets) with other services. Count retained content separately from transient read reservations. Charge each snapshot for the data it keeps alive, even when bodies share storage. Do not fetch every body to calculate the charge. Measure decoded copies separately before choosing production limits. A large pending edit or long export may hit a limit. Reject rather than silently splitting a consistent analysis across captures.

Apply the existing [native errors](package-api-proposal.md#native-failures-and-proposed-resource-rules). Use `limit-exceeded` for resource refusal, `deadline-exceeded` for expiry, `cancelled` for caller abort or explicit disposal, and `revoked` for lost authority. Aborting a single chapter read leaves its snapshot usable. A signal supplied to `snapshot` or `subscribe` governs the returned handle too. Stop callbacks immediately and release retained resources only after work stops. A plugin can explicitly start a new analysis but must not silently continue a failed one on a new version.

## C6. Identify unchanged chapter bodies

`ContentSnapshot.version` identifies the whole capture. Each `ChapterSummary.contentVersion` identifies only that chapter's authored body. The host supplies both without requiring the plugin to load chapter bodies. A plugin can compare two body versions for the same chapter ID, project opening and freshness mode. Equal versions guarantee the same authored body. Do not order versions, parse them as Git hashes or pass them back to request historical text.

- A body edit must invalidate the previous body version. This includes formatting and explicit page breaks, even if the word count stays the same. Renaming or moving a chapter leaves its body version unchanged. So do automatic pagination, loading a view and recording an unchanged live body.
- After Undo, Redo or a revision visit, compare the new summary with the cached one. Reuse a result only on a match. Do not assume that returning to earlier text will restore an earlier token.
- Keep comparisons within the same opening and mode. Drop the cache on close or loss of access. Cross-session cache validity is not part of this contract. The version is not a grant or a substitute for checking that the chapter still belongs to the snapshot.

## Project-wide word count

The [reference counter](../../src-tauri/src/plugin_native/fixture/content/words.rs) exercises the analysis logic for a planned official word-count plugin. It uses only `project.content.read`, not the file index, raw Git, history permissions or a mounted editor. The default count follows `live` content. The same algorithm can also analyze a `recorded` snapshot.

1. Subscribe before the first count. Use the initial notice to schedule a snapshot. Keep one analysis running and combine further requests into a pending refresh. Never run a full count inside the notification callback.
2. Walk the snapshot's complete outline. For each chapter, reuse a cached count only if its ID and `contentVersion` match and the counting rules have not changed. Otherwise call `readChapter(id)` and count one body at a time. Keep the count and version, not the manuscript. Use bounded background work and release the snapshot in `finally`.
3. Sum only chapters present in this capture. A rename or move requires no body reads. A removal drops a count. A merge drops retired IDs and recounts the surviving body if its version changed. Change notices help schedule work, but the fresh outline and versions determine which counts are valid. A full refresh after missed notices does not require rereading unchanged bodies.
4. Publish a total only for a complete snapshot. If newer edits arrive, do not present the old result as current. After cancellation, expiry or failure, discard the partial total. A new analysis starts from a fresh snapshot and rechecks every reused count. Never add results from different versions of the same chapter.

**Reference test:** the model generates 100 chapters. It simulates an editor working on chapter 42 without mounting any views. Reading the outline loads no bodies. The first count reads all 100 bodies in each mode. Editing chapter 42 requires one live read. The recorded count changes only after confirmation. Renaming and reordering chapters require no body reads. The tests also cover revision navigation, a merge, a missed notification, expiry and reopening. They compare completed totals with a full recount using the same counting rule. They track consumer reads separately from the verification reads.

The reference fixture tests incremental correctness. Production word boundaries, language selection, inclusion of titles and the plugin's UI and runtime placement still need review. In particular, a formatting change can split a word across text runs. A run boundary alone is not a word boundary.

## First implementation and verification

The [Rust test owner](../../src-tauri/src/plugin_native/fixture/content/mod.rs) represents one project opening. It uses confirmed fixture activations and a separate synthetic content grant. It shares request capacity with file reads. A chapter reserves a full file read slot and its 16 MiB allowance, but the result is limited to 8 MiB. Capture and setup are serialized. A test clock simulates delays, cancellation and expiry.

The [history model](../../src-tauri/src/plugin_native/fixture/content/model.rs) pins immutable revisions and generates unchanged bodies on demand. Tests submit accepted edits directly. No browser, composition events, Git repository or ordinary project files are involved. The model measures encoded outline, pending body and chapter sizes, not heap usage or transport copies.

The [notification model](../../src-tauri/src/plugin_native/fixture/content/notices.rs) returns an initial notice and lets tests control later delivery and acknowledgement. It does not invoke JavaScript listeners. The counter yields after each chapter. The test owner checks the version again before publishing a total. A real bridge must address delivery races, listener errors and worker cancellation separately.

Run the [focused tests](../../src-tauri/src/plugin_native/fixture/content/tests.rs) from the repository root:

```sh
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib plugin_native::fixture::content
```

The verification requirements are:

1. A live snapshot includes an in-flight edit and a later edit exactly once. Recorded reads follow confirmed ordering. Neither mode changes history or file-update state.
2. Add, merge, retire, rename and reorder chapters. Read a previously unloaded chapter after Undo. The original snapshot retains its own membership and text. Only requested bodies load.
3. Withhold one acknowledgement. Change different chapters repeatedly. Verify the union, full-refresh fallback, independent progress and no duplicate live update on recording.
4. Exercise limits, expiry, lost recording confirmation, cancellation, disposal, revocation, close and reopen. Reject foreign handles and suppress late results. Verify cleanup restores capacity.
5. Verify that content access cannot select a commit, discover other branches, inspect private metadata or read an arbitrary path. Existing file grants must not authorize manuscript capture.
6. Run the [word-count reference test](#project-wide-word-count) in both modes. Verify that obtaining the outline alone reads no chapter bodies and that closing and reopening a project invalidates the old cache.

The [approved capture design](content-capture-review.md) orders editor changes and native reads. Separate browser and Rust tests exercise these operations without a real capture bridge. The approved [T1–T5 transport](content-transport-review.md) uses a generated baseline instead. The packaged capture checks passed locally on macOS. The approved [Stage 4 design](word-count-review.md) has [separate counting and Git identity tests](word-count-review.md#stage-4a-evidence). The approved [Stage 4B fixture protocol](word-count-ipc-review.md) has [native codecs and lifecycle checks](word-count-ipc-review.md#stage-4c1-evidence). The [Git integration tests](word-count-ipc-review.md#stage-4c2-evidence) read snapshots from a temporary project. The [isolated workspace tests](word-count-ipc-review.md#stage-4c3-evidence) capture accepted edits in Chromium and WebKit with simulated replies. The [frontend coordination tests](word-count-ipc-review.md#stage-4c4-evidence) check incremental counts and stale results with a simulated host. The [incremental word-count fixture](word-count-ipc-review.md#stage-4c8-evidence) connects the editor and TypeScript counter to temporary Git storage over Tauri. The packaged macOS fixture verified live and recorded counts across overlapping edits, Rename Chapter, Move Down and Add Chapter. It also verified Undo and Redo of the addition. SDK rollout, parser and registry migration, backend runtime and project integration each need separate review. This design does not authorize writes.
