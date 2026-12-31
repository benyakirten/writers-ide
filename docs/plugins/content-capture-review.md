# Editor-to-Rust content capture review

**B1–B5 are approved. The editor and storage tests run separately.** The [content design](project-content-review.md) defines what a plugin may read. The [first two verification stages](#verification-order) exercise the paged editor with a mock bridge and native storage with generated Git projects. The [Stage 3 fixture](content-transport-review.md) uses generated data instead of connecting those two systems. A content request must not record an Undo step.

## What the desktop app does today

- The [paged editor](../../src/lib/editor/local-project/PagedChapterTrial.svelte) verifies an authored projection before publishing changes. `publishChanges()` can call the workspace several times for one edit. A merge can replace one body and retire several IDs. `onHistoryEdit` supplies caret information before those callbacks finish. Neither that callback nor an individual chapter update is a complete edit.
- The [workspace](../../src/lib/editor/local-project/LocalProjectWorkspace.svelte) owns the outline and drafts. `captureHistory()` advances its captured baseline before `writeHistory()` gets a reply. `inProjectOrder()` orders writes, chapter reads and revision moves. It does not stop typing. Composition delays recording, but draft updates can still occur during composition.
- The [desktop adapter](../../src/lib/editor/local-project/project.ts) serializes edited bodies for recording. [Native history](../../src-tauri/src/local_project/storage/history.rs) checks the current parent and selects the active revision. An unchanged recording can return the same revision. [Project storage](../../src-tauri/src/local_project/storage.rs) already maps chapter IDs to Git objects. `Project::chapter()` looks up the **current** mapping on each call. That is not a pinned snapshot read.
- [Desktop command admission](../../src-tauri/src/local_project/mod.rs) checks the main window label and tries to acquire an exclusive session lock. A competing operation can fail immediately. Starting plugin reads through this path could interfere with recording. The [desktop history rules](../persistence/context.md#git-undo-in-the-desktop-workspace) require no ordinary file update for recording, navigation or Close.

## B1. Separate authority from draft data

Reuse Tauri IPC. Keep plugin requests on the [three private plugin routes](native-ipc-review.md). Use a separate, narrowly scoped application exchange for the editor's reply to a Rust request. Start in an isolated fixture with application code only in the editor WebView. Do not add a fourth plugin command or give the workspace a general application credential.

Rust checks the plugin grant before contacting the editor. Rust chooses the opening, document session and capture attempt. Send a targeted request, not a broadcast. Accept a reply only from the bound editor document for that outstanding attempt. Validate the schema, membership, sizes and ordering. Return no manuscript data to the reply sender. A reply cannot select a Git object, read another chapter, change history, write files or change permissions. Keep the [management WebView](native-services-plan.md#trusted-management-window) out of the text path.

**Trust limit:** a window check and a one-use request ID reject other documents and stale replies. They cannot distinguish two scripts in the [same JavaScript environment](context.md#accepted-direction-frontend-trust-and-native-restrictions). A shared editor can supply a structurally valid but false draft. Rust validation cannot prove what the writer typed. A plugin-free relay that merely forwards the same draft would not fix this.

The fixture can verify document separation, not production script isolation. Keep external loading blocked. Before using this with external frontend code, decide whether live analysis may reflect input from that shared editor or whether the editor itself must run apart from external scripts. The latter gives stronger integrity but affects direct ProseMirror access and plugin UI. Neither option exempts [existing desktop commands](native-permission-review.md#d-protect-existing-workspace-commands) from their own protection review. Do not use a live analysis result as authority for a privileged action.

## B2. Capture accepted edits as a unit

Keep an opening-local record of accepted changes in the workspace. Reuse immutable authored document references. Advance a private edit sequence once after the complete verified update, including all retirements. Route outline-only actions through the same completion point. Loading a neighbor, reflow, caret changes and revision preview do not count. Do not reconstruct content from rendered pages.

Keep the last accepted state available during input-method composition. Stage provisional changes separately. Publish the final verified change once composition settles. Discard a cancelled composition. Test editor teardown separately from successful settlement. Do not treat every `onComposition(false)` as acceptance.

Tag each recording with the accepted sequence it covers. Keep the latest accepted body per changed ID and the current ordered outline. A recording acknowledgement clears only changes covered by that recording. Never clear a later replacement or retirement. This is a temporary index of pending edits, not another Undo stack. It does not change the recording timer, caret metadata or Git format.

## B3. Bind one capture to one active revision

Insert a short capture operation in the existing project order. Do not flush typing. Wait for earlier submitted recordings and history moves to settle. A capture ordered before a move sees the old state. One ordered after it sees the applied visit, not a mixture of two outlines. Neither a plugin nor the editor selects a historical baseline.

1. Rust admits the authorized request against the opening and starts its deadline. Release native locks before requesting editor work. Do not occupy a recording worker while waiting for JavaScript.
2. At the ordered turn, the workspace freezes the accepted sequence, outline and pending references together. Recording submissions queued **behind** this turn may already have changed `capturedOutline`. Use B2's accepted state, not dirty flags. For `recorded`, the workspace supplies only the ordering check, never chapter data.
3. Rust compares the expected opening and confirmed history position with its own active state. Use a private transition generation as well as revision identity: Undo followed by Redo can return to the same revision. Pin the native outline, chapter object mapping and opening-bound read access. Release the ordered turn after the pin, before transferring bodies. If pinning would contend with a writer, refuse the capture rather than fail a writer operation. If a write or Close arrives while the pin reply is outstanding, let the workspace abandon that wait and proceed. Rust must expire an unused pin even if cancellation never arrives.
4. Assemble `live` from the pinned baseline and the frozen changes. Use the baseline alone for `recorded`. Check that all required parts arrived and recheck authority before returning the handle. Later edits do not change it. Serve lazy reads from this mapping, not `Project::chapter()` on a later active revision. Never reopen by a caller-supplied path.

**Recording example:** the active text is `A`. Recording `AB` starts. The writer types `C`. A request behind that recording waits for its reply. Confirmation leaves `AB` as the recorded baseline and `ABC` as the accepted live body. If `ABC` was already queued for a later recording, it must still be present. If the first reply is lost, refuse both new modes with `unavailable`. Follow the desktop's existing recovery rule: reopen rather than guessing or retrying a write. A failed ordinary file update alone is not a history fault.

Ordering both modes costs a short editor round trip. It avoids reporting a native result as confirmed while the workspace is still applying a move or has lost its reply. A future native-only recorded path would need equivalent evidence of transition completion.

## B4. Transfer only what the capture needs

Send small change notifications and pull pending bodies on demand **at capture time**. Do not mirror every keystroke into Rust. That would duplicate recording traffic even with no readers. Waiting until a plugin requests a pending body would tie an issued snapshot to the editor's continued availability.

- With no readers or subscribers, send no analysis traffic. For subscribers, combine changes using the [bounded notice rules](project-content-review.md#c4-notify-without-streaming-the-manuscript). A notice schedules a refresh. It does not establish that Rust has received every edit.
- Reuse the pinned outline when unchanged. Otherwise transfer the ordered outline once. Transfer only pending bodies still present in that outline. Send one body at a time in bounded, acknowledged pieces. Unchanged recorded chapters stay in Git until read. A large pending chapter may still cost a full chapter transfer. Measure this before considering fine-grained edit patches.
- Apply the [experimental limits](project-content-review.md#c5-bound-lifetime-and-work) to setup, retained data and reads. Bound temporary buffers and account for escaping and decoded copies. A storage-valid chapter may exceed the encoded plugin response limit. Never truncate it. The existing 64 KiB plugin request budget is not permission to send multi-megabyte messages. The [approved fixture protocol](content-transport-review.md#t3-bound-the-editor-upload) defines frame sizes and acknowledgements.
- Keep plugin-visible versions opaque. Associate an accepted body with its confirmed equivalent so recording it does not invalidate a live count. Use native object identity internally for unchanged recorded bodies. Verify equivalence before carrying a version forward. A title or position change alone keeps the body version.

## B5. Fail without disturbing the writer

Abandon only the analysis on timeout, malformed transfer, cancellation or capacity refusal. A failed content request must not set the editor's history fault, delay Close for a consumer acknowledgement or retry a recording. Reject incomplete, duplicate, late and foreign parts. Discard the entire unfinished capture. Stop new work on revocation, document replacement or Close. Keep reservations until workers release their data. Reopening creates a new identity even at the same path.

The [test counter](project-content-review.md#project-wide-word-count) checks freshness inside a serialized owner. A real worker cannot inspect the editor's current state directly. Return a result tagged with its snapshot version. Keep a private association between the version and the captured edit sequence for `live` or confirmed transition generation for `recorded`. At display time, the workspace checks that association against the same opening and mode. Treat a missing association as stale. Suppress a superseded result and schedule one refresh. A missed notice must not leave an old count labelled current. A generic plugin receives a snapshot result, not a guarantee that no edit occurred during delivery. There is no public freshness-check API.

## Verification order

1. **Editor and ordering tests (implemented).** The [browser fixture](../../e2e/fixtures/content-capture.ts) supplies the pin reply to the [workspace capture helper](../../src/lib/editor/local-project/content-capture.ts). The helper is enabled only for the opt-in browser project mock, not the native desktop. It retains immutable drafts until confirmation. It freezes the complete accepted state at the ordered turn. It serializes pending bodies only after the simulated pin. The [Git Undo tests](../../e2e/local-project-git-undo.test.ts) delay recording replies, queue a second edit, replace a range across chapters, change the outline, simulate composition and navigate history. They also hold a pin across recording and Close. The test collects serialized edits in memory. It does not exercise a bounded IPC stream or authenticate a sender.
2. **Native storage tests (implemented).** The [test-only storage owner](../../src-tauri/src/local_project/storage/capture.rs) freezes chapter object IDs from the active revision in generated Git projects. A weak reference to the opening allows lazy reads without keeping the writer lease alive. Tests read after Undo, Redo and Visit. They cover a missing Git object, changed ordinary files, a failed file update, unconfirmed writes, a no-op recording, writer priority and expiry. They compare active state, retained references, `main`, index and ordinary files around analysis. These tests control acknowledgement and expiry. They do not use desktop command admission.
3. **Isolated Tauri transport (approved and implemented).** The [T1–T5 fixture](content-transport-review.md) separates the editor, consumer and probe. The `--capture` mode pins a generated baseline. Only live requests upload pending bodies. The [non-launch checks](../../prototypes/native-services/README.md#check-without-launching) passed locally. The packaged capture checks passed locally on macOS.
4. **[End-to-end reference count](word-count-review.md) (approved design).** [Stage 4A](word-count-review.md#stage-4a-evidence) tests counting and Git identity separately. The integration will use 100 generated chapters with only chapter 42 mounted. Compare both modes with full recounts. Measure body reads, IPC bytes, peak retained and temporary memory, editor responsiveness and recording latency. Delay delivery across an edit and verify that the older total is not shown as current.

Run the first two stages from the repository root after [setting up the toolchain](../../CONTRIBUTING.md#toolchain):

```sh
pnpm exec playwright test e2e/local-project-git-undo.test.ts --grep 'Editor content capture|synthetic composition|adding, renaming' --workers=2
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib local_project::storage::tests::capture
```

Production integration, external script trust, permission migration, SDK exports and executable backend plugins remain separate decisions.
