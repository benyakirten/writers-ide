# Private native IPC contract for review

**Proposal, not implemented.** Tauri interprocess communication (IPC) carries messages between the frontend host and Rust. The [permission rules](native-permission-review.md) and [trusted management window](native-services-plan.md#trusted-management-window) are approved. The choices below concern how the host enforces them. They do not add public SDK methods or authorize external loading.

## 1. Route by responsibility

Use three private Tauri commands for plugin services. Each accepts only a fixed set of typed messages. Keep management and app-only commands outside these routes. Rust checks the actual caller and live authority even when JavaScript calls Tauri directly.

| Proposed command    | Messages                                                                           | Responsibility                                                                                                      |
| ------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `plugin_activation` | Attach, confirm setup, abandon attachment, end activation                          | Manage the lifetime of a single Rust-authorized activation. Never accept a caller-selected grant set.               |
| `plugin_request`    | Read saved bytes, query the index, subscribe to status, open an HTTP or HTTPS link | Decode one operation and its specific arguments. Rust selects the required permission and calls the domain service. |
| `plugin_control`    | Cancel a request or dispose a subscription                                         | Validate ownership and release work. Keep control capacity available when service slots are full.                   |

This groups operations that share admission and cleanup. One command per method would make each method visible in Tauri's command list but still require the same checks inside Rust. Never accept an arbitrary command name. Add history operations only after their SDK and storage contracts are reviewed.

## 2. Confirm setup before publishing a native activation

The [current component host](../../packages-js/plugins/host/command-component-host.ts) calls `activate(context)` synchronously. It checks the returned disposer and required publications, then marks the component active. Both native service groups are currently `null`.

Keep the plugin callback synchronous. For components needing native access, let the application coordinate asynchronous attachment and confirmation around that callback. Stage contributions, APIs and dependent starts until confirmation succeeds. This delays visibility by one round trip but avoids exposing a provider that Rust might refuse. Keep the existing no-native path synchronous.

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

## Before implementation

Review the four choices above first. Then specify the exact wire fields, ticket delivery, expiration and retries, request ID reuse and cancellation ordering, message and queue limits, deadlines and delivery failures. Verify the Tauri transport on supported platforms. Start with a harmless internal operation and shared Rust and TypeScript test messages. Test direct calls, malformed input, wrong callers, stale openings, failed setup, lost replies, late cancellation and cleanup under load before accessing manuscript data.
