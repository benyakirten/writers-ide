# Private native IPC contract

**Sections 1–4, W1–W3, F1–F3 and S1–S3 are approved.** Tauri interprocess communication (IPC) carries messages between the frontend host and Rust. This design follows the [permission rules](native-permission-review.md) and the [trusted management window](native-services-plan.md#trusted-management-window) boundary. It does not add public SDK methods or authorize external loading. The [private message codec](#implementation-and-verification), [isolated activation state](#isolated-activation-state), [isolated permission checks](native-permission-review.md#isolated-rust-permission-checks), [request accounting](#isolated-request-accounting), SDK error vocabulary and [private TypeScript adapter](#private-typescript-adapter) are implemented. Only the [native services fixture](../../prototypes/native-services/README.md) registers the three plugin commands. The table below describes the full contract, not the operations available in the fixture.

The approved [Stage 4B word-count protocol](word-count-ipc-review.md) keeps the three plugin routes unchanged. [Stage 4C.1](word-count-ipc-review.md#stage-4c1-evidence) tests the writer, refresh and display controls in Rust. [Stage 4C.2](word-count-ipc-review.md#stage-4c2-evidence) connects the writer and snapshot reader to temporary Git storage in tests. [Stage 4C.3](word-count-ipc-review.md#stage-4c3-evidence) tests the Svelte workspace with simulated writer replies and capture acknowledgements. [Stage 4C.4](word-count-ipc-review.md#stage-4c4-evidence) checks refresh, disposal and result delivery through injected frontend transports. Only the [incremental word-count fixture](word-count-ipc-review.md#stage-4c8-evidence) registers `fixture_writer` and `fixture_display` for the editor and `fixture_counter` for the consumer. It reuses the Stage 3 capture routes. The earlier packaged macOS run covered two overlapping edits. Separate browser and native tests cover Rename Chapter, Move Down, Add Chapter and Undo and Redo of the addition. The extended scenario has not been packaged or launched.

The [Stage 3 content transport](content-transport-review.md) runs in the fixture's `--capture` and `--word-count` modes. The consumer uses the existing plugin routes to request, claim, read and dispose of generated snapshots. The separate `editor_capture` command accepts editor replies, not plugin requests. The [binary reply limits](content-transport-review.md#t4-return-one-consistent-snapshot) apply only to snapshot descriptions and chapter reads. The packaged capture checks passed locally on macOS.

## 1. Route by responsibility

Use three private Tauri commands for plugin services. Each accepts only a fixed set of typed messages. Keep management and app-only commands outside these routes. Rust checks the actual caller and live authority even when JavaScript calls Tauri directly.

| Private command     | Messages                                                                                  | Responsibility                                                                                                      |
| ------------------- | ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `plugin_activation` | Attach, confirm setup, abandon attachment, end activation                                 | Manage the lifetime of a single Rust-authorized activation. Never accept a caller-selected grant set.               |
| `plugin_request`    | Read saved bytes, query the index, subscribe, take a status or open an HTTP or HTTPS link | Decode one operation and its specific arguments. Rust selects the required permission and calls the domain service. |
| `plugin_control`    | Cancel a request, acknowledge delivery or dispose a subscription                          | Validate ownership and release work. Keep control capacity available when service slots are full.                   |

This groups operations that share admission and cleanup. Never accept an arbitrary command name. Add history operations only after their SDK and storage contracts are reviewed.

## 2. Confirm setup before publishing a native activation

The [current component host](../../packages-js/plugins/host/command-component-host.ts) calls `activate(context)` synchronously. It checks the returned disposer and required publications, then marks the component active. Both native service groups are currently `null`.

For components needing native access, the host awaits attachment before calling the plugin. The plugin's `activate(context)` callback still returns a disposer or `undefined` synchronously. The host then awaits Rust confirmation. The callback must not wait for a native result because Rust holds those requests until setup succeeds. Stage contributions, APIs and dependent starts until confirmation succeeds. This delays visibility by one round trip but avoids exposing a provider that Rust might refuse. Keep the existing no-native path synchronous.

1. Rust prepares an authorized pending activation for one WebView and document lifetime. The host receives an opaque attempt ID and a one-use ticket through the approved activation path. No plugin may request a ticket by supplying an identity.
2. The host redeems the ticket. Rust revalidates the actual caller and authorization. It returns a private credential and the available service groups. If the reply is lost, establish cancellation of that attempt before requesting a fresh authorization. Do not redeem the same ticket twice.
3. The host calls `activate(context)` once. Calls made during setup may wait in Rust but cannot execute. If setup or publication validation fails, invalidate the attempt and clean up staged resources.
4. The host confirms the same attempt with its credential. Rust rechecks authorization and releases waiting work. After acknowledgement, the host checks that the activation is still current before publishing it. Retry lost confirmation only for that same attempt, never by running setup again. Rust may already have released work before a reply was lost. Cleanup cannot undo a completed effect.
5. On stop, close or revocation, reject further use of the credential and discard late replies. Bound setup and recovery attempts. Stop on exhaustion. Follow the [approved recovery rules](implementation-plan.md#native-request-attribution-and-authorization).

## 3. Bound and correlate messages

Use a private protocol version independent of the plugin SDK version. A service request carries a version, an activation-local request ID, a private credential, an operation tag and only that operation's arguments. Use opaque strings for IDs. The Rust handler derives the caller, project opening and required grant. Reject unknown versions, duplicate or extra fields, malformed values and duplicate live request IDs before invoking a service. Do not log credentials, full paths or payloads.

For example, when a plugin calls `context.native.projectFiles.read(path)`, the host supplies the credential and request ID. The only operation argument is the project-relative path. Rust checks `project.files.read` against the bound opening before inspecting the path. Return bytes through a binary Tauri response tied to the original invocation. The adapter returns a `Uint8Array`. Do not embed file contents in JSON. Measure actual copies and peak memory in packaged builds.

Use strict bounded JSON for structured requests, replies and failures. Preserve raw JSON for validation where duplicate fields would otherwise be lost. Use the [management codec](../../src-tauri/src/plugin_management/wire/codec.rs) as a reference, not as a source of service limits. Translate failures to [SDK errors](package-api-proposal.md#native-failures-and-proposed-resource-rules). A lost reply is not evidence that a write failed. Never automatically retry an ordinary operation.

## 4. Cancellation and subscriptions

The frontend adapter listens to the caller's `AbortSignal`. Do not dispatch an already cancelled call. After dispatch, send cancellation for that credential and request ID. Settle the local promise once and ignore late success. Cancellation is best effort. A control message can arrive before a request or after an irreversible effect. Keep native capacity reserved until cleanup. Reject attempts to cancel another activation's work.

For [index subscriptions](file-index-plan.md#approved-asynchronous-subscription), use a per-registration Tauri channel rather than a workspace broadcast. Bind the subscription to the activation and opening. Establish it before capturing the initial status. Deliver the initial status before resolving the SDK promise with a disposer. Coalesce changes during attachment without losing the newest status. Stop delivery immediately on disposal, cancellation or revocation. Release a late registration even if setup was cancelled. Disposal is idempotent.

## Wire format and fixture limits

**Approved for isolated tests.** Use these limits to test the design before connecting real services. They are not release defaults or a public plugin protocol.

### W1. Message shapes

Send a bounded JSON string in the Tauri argument `raw`. This preserves duplicate fields for Rust to reject. Only subscription setup also accepts a dedicated Tauri channel argument. Cap the string before domain decoding. This does not prevent earlier allocation by Tauri. Use the integer `v: 1` and a string `op` in every request. The table lists all additional fields. Reject extra fields and mismatched variants.

| Route               | `op`                  | Additional fields                                        | Success                                                             |
| ------------------- | --------------------- | -------------------------------------------------------- | ------------------------------------------------------------------- |
| `plugin_activation` | `attach`              | `attemptId`, `ticket`                                    | `credential`, `projectFiles` and `externalLinks` availability flags |
| `plugin_activation` | `confirm`             | `attemptId`, `credential`                                | Confirmed, including a valid repeat                                 |
| `plugin_activation` | `abandon`             | `attemptId`                                              | Pending attempt invalidated                                         |
| `plugin_activation` | `end`                 | `credential`                                             | Activation ended                                                    |
| `plugin_request`    | `read`                | `credential`, `requestId`, `path`                        | Binary bytes                                                        |
| `plugin_request`    | `queryIndex`          | `credential`, `requestId`, `directory`, optional `after` | SDK `FileIndexPage`                                                 |
| `plugin_request`    | `subscribeIndex`      | `credential`, `requestId`                                | Established after initial receipt                                   |
| `plugin_request`    | `takeIndex`           | `credential`, `requestId`, `deliveryId`                  | `requestId`, `deliveryId`, `status`                                 |
| `plugin_control`    | `ackIndex`            | `credential`, `requestId`, `deliveryId`                  | Receipt processed                                                   |
| `plugin_request`    | `open`                | `credential`, `requestId`, `url`                         | OS accepted the link                                                |
| `plugin_control`    | `cancel` or `dispose` | `credential`, `requestId`                                | Control processed, not proof of rollback                            |

For structured successes use `{ v: 1, result }`. Use `null` for acknowledgements. Reject through Tauri with `{ v: 1, code }` using the approved error vocabulary. Bind each reply to its invocation. The host supplies localized error text. A malformed or lost transport reply becomes `unavailable`, not proof that an effect failed. Never expose raw exception text.

### W2. Attachment and ordering

Deliver `{ v: 1, attemptId, ticket }` only to the intended host through its document-bound activation channel. Rust creates this offer from an authorized start, never from a plugin-selected target. Bind abandonment to the original document and attempt. It cannot end a confirmed activation. On uncertain confirmation, use `end` with the credential to invalidate pending or confirmed authority. Do not publish staged contributions after local cancellation.

Use increasing positive decimal strings for request IDs within a credential lifetime. Never reuse an ID. Correlate by credential and ID, not arrival order. Reject duplicate live IDs. Use the setup request ID for the subscription until disposal. Unknown or finished control targets are harmless no-ops after caller validation. An early cancel may miss admission. The adapter must ignore late results and dispose late subscriptions. This does not guarantee exactly-once execution.

Send only `{ v: 1, requestId, deliveryId }` on a subscription channel. The fixture limits subscription request IDs to 128 decimal digits so they also fit the smaller control route. The adapter retrieves the status through `takeIndex` and confirms receipt with `ackIndex`. See [bounded index delivery](#bounded-index-delivery) for ordering and failure handling.

### W3. Starting budgets

| Boundary                                          | Approved fixture limit                                                                                                                                                       |
| ------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Activation or control request                     | 4 KiB of UTF-8 JSON                                                                                                                                                          |
| Service request                                   | 64 KiB of UTF-8 JSON, including escaping. URL at most 8 KiB before escaping.                                                                                                 |
| Structured success, status or failure             | 1 MiB per page, 16 KiB per status, 4 KiB per other reply                                                                                                                     |
| Saved read                                        | 16 MiB per result. Reserve up to 32 MiB per activation, 32 MiB per window and 64 MiB per process.                                                                            |
| Concurrent reads                                  | 2 per activation, 4 per window, 8 per process                                                                                                                                |
| Concurrent link opens                             | 2 per activation, 8 per window, 16 per process                                                                                                                               |
| All admitted service calls, including setup waits | 8 per activation, 32 per window, 64 per process. Reject excess work rather than retaining a waiting queue.                                                                   |
| Active subscriptions including setup              | 4 per activation, 16 per window, 32 per process                                                                                                                              |
| Native deadlines from admission                   | 30 seconds for reads, 10 seconds for queries, subscription setup and link opening. No deadline on an established subscription.                                               |
| Activation recovery                               | 10 seconds to redeem a ticket, 30 seconds from redemption to confirm. Allow one fresh attachment after confirmed abandonment and one repeat confirmation after a lost reply. |

Apply the tightest applicable limit. Do not reset deadlines on confirmation retry. Keep the approved 256-entry page maximum and return fewer entries if needed. Never skip an oversized entry silently. Keep revocation independent of ordinary service capacity. Measure encoded and decoded allocations, transport copies and channel backlog before setting production limits.

### Implementation and verification

The [private Rust codec](../../src-tauri/src/plugin_native/wire/mod.rs) handles version 1 messages without calling Tauri. The [decoder](../../src-tauri/src/plugin_native/wire/request.rs) checks the raw byte limit before parsing. It rejects duplicate and unexpected fields, incorrect routes, mismatched channel presence and malformed request IDs. It checks the decoded URL size, not the URL policy. The [reply encoder](../../src-tauri/src/plugin_native/wire/reply.rs) counts escaped JSON bytes, limits page entries and checks binary read size without copying the buffer.

The [Rust tests](../../src-tauri/src/plugin_native/wire/tests.rs) and [SDK tests](../../packages-js/plugins/sdk.test.ts) share [eleven error records](../../packages-js/plugins/native-errors.test.json). A rejection record is not an SDK error object. The private adapter translates it into an SDK error using a host-supplied message. Run these checks from the repository root:

```sh
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib plugin_native
pnpm --filter @writers-ide/plugins check
pnpm --filter @writers-ide/plugins test
```

### Isolated activation state

The [Rust activation module](../../src-tauri/src/plugin_native/activation/mod.rs) models one start at a time per instance. Its [tests](../../src-tauri/src/plugin_native/activation/tests.rs) run with the same Cargo command above. The test owner supplies a document identity, registry records, a permission mode, a project opening when applicable and a monotonic clock. Rust derives the service flags from covered declarations. They stand in for decisions the real host must make. A wire message cannot supply them.

The module generates random attempt IDs, tickets and credentials. An offer expires after 10 seconds. Redemption consumes the ticket and starts a 30-second confirmation window. The gate reports `WaitForSetup` until confirmation and `Confirmed` afterwards. It accepts one repeat confirmation without starting setup again. Confirmed credentials have no periodic expiry. An `end` message or explicit revocation ends the activation. Dropping the document or authorization also invalidates it. A replacement cannot restore the old credential.

Only an unconfirmed attempt can be abandoned. After acknowledgement the owner can request one fresh offer while the original binding remains valid. This replaces the attempt ID and invalidates any late reply. The module checks expiry on access and when its owner calls `expire`. It does not run a timer or detect lost messages. The future host must serialize these events, recheck real authorization, schedule cleanup, discard late replies and end uncertain activations after recovery fails.

Setup confirmation alone grants no operation. The [isolated permission checks](native-permission-review.md#isolated-rust-permission-checks) also check the requested service and opening. A request holds weak references to the original activation and its authority. This lets it observe confirmation without keeping an abandoned or revoked activation alive.

### Isolated request accounting

The [Rust request owner](../../src-tauri/src/plugin_native/requests/mod.rs) models one process. Its caller supplies a monotonic clock and serializes admission, controls, lifecycle events and completion. The [tests](../../src-tauri/src/plugin_native/requests/tests.rs) share the [activation fixture](../../src-tauri/src/plugin_native/fixture/mod.rs). Run the Cargo command above. No worker, timer, channel or Tauri command runs in these tests.

- **Admission.** Rust checks the caller, credential, opening and operation. It rejects duplicate live IDs in the same activation. The private adapter generates increasing IDs and never reuses them within a credential lifetime. Rust retains no history of completed IDs. Different credentials may use the same ID.
- **Capacity.** The [budget checks](../../src-tauri/src/plugin_native/requests/budget.rs) count live calls at all three scopes before accepting work. Documents in one window share its limits. Setup waits count immediately. Each read reserves the full 16 MiB reply before any file lookup. The byte limits therefore allow at most two such reads per window and four per process. They apply even when the read-count limits would allow more.
- **Dispatch.** `start` returns no operation while setup is pending. Confirmation permits one start. It does not reset the deadline. The owner must call `poll` on timer and revocation events even when no requests arrive. Checks before dispatch, effects and completion also refresh the state.
- **Cancellation.** Controls check the document and credential without taking a service slot. A stopped call that has not started is removed. Running work retains its capacity until the owner reports cleanup through `finish`. A worker can check the shared stop reason between steps. The first observed reason sticks. The owner must suppress success if the final check fails.
- **Subscriptions.** Setup uses both a call slot and a subscription slot. After initial delivery, `established` releases the call slot and ends the setup deadline. The subscription keeps its ID and subscription slot until cleanup. Cancellation, disposal or revocation prevents further delivery at the next check.

### In-memory read fixture

The [test-only Rust driver](../../src-tauri/src/plugin_native/fixture/read/mod.rs) exercises the existing `read` message without registering a command. The [integration tests](../../src-tauri/src/plugin_native/fixture/read/tests.rs) supply a document, an opening, permission decisions and a clock. Run them from the repository root:

```sh
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib plugin_native::fixture::read
```

The driver decodes the raw request and asks the request owner to admit it. The command also runs the [generated filesystem tests](native-permission-review.md#generated-saved-reads) on macOS and Linux. Those tests select a separate disk worker. The default worker runs after confirmation and copies fixed binary data in two chunks. The only matching name is `fixture.bin`. Other names return `not-found`. The worker never resolves a filesystem path. Each invocation gets a separate Rust response channel. Success carries bytes. A failure carries the versioned error record.

Tests can pause the worker between chunks. Cancellation, timeout or revocation can settle the response while the worker is paused. The driver retains capacity until the worker stops and the driver joins it. It checks authority again before delivery. Dropping the receiver cannot skip cleanup. Tests advance the clock and poll explicitly. They do not measure real timer scheduling or Tauri transport.

### Private TypeScript adapter

The [adapter](../../src/lib/plugins/native/adapter.ts) accepts a private transport. The [adapter tests](../../src/lib/plugins/native/adapter.test.ts) inject replies and failures. The [packaged read fixture](#packaged-read-fixture) supplies a Tauri transport. Neither the adapter nor its transport is an SDK export. The bundled component host still supplies two null service groups.

1. The host gives `attachNative` an offer from Rust and a [private transport](../../src/lib/plugins/native/transport.ts). The adapter redeems the ticket. An uncertain reply requires acknowledged abandonment before the host can supply one fresh offer. A valid refusal is final.
2. The host keeps the returned activation handle private. Only its frozen `services` value belongs in a plugin context. The host must call `confirm()` after synchronous setup succeeds or `end()` if setup fails. Confirmation can repeat once after an uncertain reply. The adapter does not run plugin setup, stage contributions or start dependents.
3. The [service methods](../../src/lib/plugins/native/services.ts) construct operation-specific JSON. Each call uses a new decimal ID. Only subscription setup also supplies a channel. A pre-aborted signal prevents dispatch. Later cancellation rejects locally without waiting for a control reply. Ending the activation rejects pending work and disables retained methods. Ordinary calls are never replayed.
4. The [reply decoders](../../src/lib/plugins/native/replies.ts) check parsed version 1 objects, field types, entry counts and byte limits. They copy binary `ArrayBuffer` replies into `Uint8Array` results. The adapter converts known rejection records to SDK errors. Malformed replies and unrecognized transport failures become `unavailable`. It never forwards transport exception text. See the [decoder tests](../../src/lib/plugins/native/replies.test.ts).
5. Each [subscription](../../src/lib/plugins/native/subscription.ts) waits for both acknowledgement and initial status. It preserves the initial status and the newest pending update. It reports listener failures separately. Disposal closes the local channel. If cancellation wins a race with setup, the adapter disposes a late registration.

The transport reports observed failures. The subscription adapter also sets local timers for setup and outstanding exchanges. A timeout does not prove that the document was lost. Tests inject these events and supply error messages and a listener diagnostic sink. Run the tests from the repository root:

```sh
pnpm exec vitest --run src/lib/plugins/native
```

The app still needs WebView enrollment, registry synchronization, component host integration, timer scheduling, worker supervision and Tauri subscription channels. Path and URL validation are separate service responsibilities.

## Packaged read fixture

**F1–F3 are approved and implemented in [prototypes/native-services](../../prototypes/native-services/README.md).** The default mode of this opt-in Tauri application connects the private adapter to the shared Rust modules. It loads no plugins, opens no project or registry and registers no link opener. The [in-memory worker](../../src-tauri/src/plugin_native/fixture/memory.rs) supplies fixed bytes. The [synthetic index](../../prototypes/native-services/src-tauri/src/index.rs) supplies status changes. The fixture does not run component setup or publish contributions.

### F1. Document enrollment

The [Rust handlers](../../prototypes/native-services/src-tauri/src/plugin_native.rs) create two WebViews with fixed local entries. Rust checks the invoking window, URL and current document session. The [role permissions](../../prototypes/native-services/src-tauri/permissions/roles.toml) let both windows start a session and report results. The [probe](../../prototypes/native-services/frontend/probe.ts) expects Tauri to deny enrollment, recovery, status, `fixture_advance` and all three plugin commands.

The [workspace](../../prototypes/native-services/frontend/workspace.ts) enrolls an offer channel for its session. The [Rust host](../../prototypes/native-services/src-tauri/src/host.rs) chooses a synthetic project opening. The first and third rounds have only `project.files.read`. The second has only `project.files.list`. The caller supplies neither identity nor grants. The session is part of fixture setup, not a new W1 field. The first round checks exact binary bytes for `fixture.bin` and `not-found` for a missing file. Direct requests bypass the adapter to check malformed input and denial of an undeclared link open.

### F2. Control capacity

Activation and control handlers take no service slots. Rust releases the state lock before waiting for a worker or sending an offer. In the third round, the workspace attaches without confirming setup. Two waiting reads reserve the entire window byte budget. The script expects a third read to fail with `limit-exceeded`. It cancels one, waits for Rust to report cancellation, refills capacity and ends the activation. It expects both remaining calls to reject with `revoked` and the native pending count to reach zero. This checks setup waits, not worker saturation or protection against floods of incoming IPC.

### F3. Lost documents and replies

Navigation, a new page load or window destruction clears the old session and revokes its reader. A failed offer send resets only the matching session. Started work stays counted until cleanup. The workspace reloads with a confirmed credential and enrolls again for the second round.

Losing one reply does not revoke the document. In the first round the workspace deliberately discards the first successful attachment and confirmation replies. The adapter waits for abandonment before requesting one fresh offer. It retries confirmation once on the same activation. It never replays a read. These are injected failures, not observed platform disconnects.

### Desktop verification

The [fixture runner](../../prototypes/native-services/frontend/fixture.ts) reports each window’s result. Rust requires both reports, all three workspace rounds and the expected native counters. A 30-second watchdog fails a stalled run. Verify the packaged executable on each target platform. Source and unit checks do not establish a desktop pass. Silent renderer hangs and late worker completion across reload still need separate verification.

## Bounded index delivery

**S1–S3 are approved and implemented in the isolated fixture.** Only the private protocol changes. The [author API](file-index-plan.md#approved-asynchronous-subscription), permission catalog and normal application are unchanged.

The [adapter](../../src/lib/plugins/native/subscription.ts) can combine updates only after JavaScript receives them. In Tauri 2.12.5, `JavaScriptChannelId::channel_on` in `tauri/src/ipc/channel.rs` sends JSON below 8,192 bytes directly. For larger messages it can store the payload until the WebView fetches it. A successful `Channel::send` does not confirm receipt. A status can reach 16 KiB. Sending on every change can therefore build a queue before the adapter has a chance to combine updates. A timer alone only slows that growth.

### S1. Notify once and fetch the status

Keep a dedicated Tauri channel per registration. Send only a small notice on it. The private adapter then asks Rust for the status. This adds a round trip compared with sending the status directly. It keeps project data out of channel messages and lets Rust check authority again before returning it. Avoid polling when nothing changes.

- Keep `subscribeIndex` and its channel argument. Send `{ v: 1, requestId, deliveryId }` on the channel. Use the original subscription request ID throughout. Rust generates a fresh opaque 128-bit random delivery ID encoded as 32 lowercase hexadecimal characters for each notice. It is not a credential or an index revision.
- Use `takeIndex` on `plugin_request` and `ackIndex` on `plugin_control`. Each accepts exactly `{ v: 1, op, credential, requestId, deliveryId }` in `raw`, without a channel. These are steps of the original registration, not new independent requests. Return `{ v: 1, result: { requestId, deliveryId, status } }` for a take. Apply the 16 KiB limit to the whole encoded reply. Acknowledgement returns the usual null success. Keep the existing route input limits.
- Rust checks the actual document, activation, opening, `project.files.list` grant and current delivery phase. Only one take may consume a notice. Reject a stale or repeated take with `invalid-input` after authorization. Ignore stale, duplicate or premature acknowledgements after caller validation. They must never release a newer delivery. Keep cancel and dispose independent of data delivery. Never hold the state lock during transport.

### S2. Keep the initial status and the newest update

Register before capturing the initial query-visible status. Serialize capture and change observation so no commit falls between them. Keep one current delivery and at most one replacement status per subscription. Only one notice may await a take or acknowledgement. While it waits, overwrite the replacement with the newest committed status. Include readiness changes even when the opaque revision is unchanged. Do not sort revisions or promise intermediate states.

1. Rust sends the initial notice. The adapter takes and validates the initial status, buffers it and acknowledges receipt **before** waiting for the setup reply. Rust marks the subscription established on that acknowledgement and completes `subscribeIndex`. Waiting for the listener first would deadlock setup.
2. The adapter waits for successful setup and the initial acknowledgement reply. It calls the listener with the initial status before resolving the SDK promise with its disposer. If another notice arrives early, retain it without taking it until initial delivery finishes.
3. For later notices, take one status at a time. Acknowledge after the synchronous listener call returns or throws. Report listener errors separately. Do not wait for promises returned by a `void` listener. Buffer at most one next notice while an acknowledgement reply is pending. Rust promotes the replacement on acknowledgement, or waits for the next change if none exists.

Use the existing 4/16/32 subscription limits. Charge one take at a time to its reserved subscription slot, not a second ordinary call slot. A take returns only an already prepared status. It cannot query storage or start a scan. Setup retains its ordinary call slot until initial receipt. Two 16 KiB encoded buffers per registration allow at most 1 MiB of retained status payloads across 32 registrations. This excludes transient copies, transport queues and JavaScript allocations. Measure them separately. This does not bound plugin-created async work or protect against hostile IPC traffic.

### S3. Stop and verify independently

Keep the 10-second native setup deadline from admission through initial receipt. A missing setup reply must also time out locally. After establishment, do not expire an idle subscription or resend a notice. A stalled receiver holds its bounded slot and newest update until it resumes or the owner closes it. Other registrations can progress independently. This trades automatic recovery from silent loss for bounded memory without periodic traffic. A blocked JavaScript thread can still delay every listener in that WebView.

On a failed send, close that registration, not the document. On malformed delivery or a lost take or acknowledgement reply, stop locally and request cleanup without replay. Use a 10-second fixture timeout for each outstanding frontend exchange. Reject pending setup and report later failures through host diagnostics, not a new SDK callback. Discard late results. If cleanup is lost, native ownership still ends on revocation, opening closure or document replacement. Do not rely on a revoked caller to release resources. Retain capacity until started work stops.

The [second workspace round](../../prototypes/native-services/frontend/index-round.ts) checks that list access cannot read saved bytes. The first round checks the reverse. The workspace calls `fixture_advance` to publish a first update, then 10,000 more and a readiness change at the same revision. It holds one acknowledgement while a second listener keeps receiving updates. After release, the first listener must see only the newest pending status. Rust checks the two-status peak, four active registrations and cleanup across reload. The [native race tests](../../prototypes/native-services/src-tauri/src/index_tests.rs) also exercise stale IDs, changes during setup, expiry, failed sends and revocation. This does not test a live index, filesystem watcher or production memory limits.
