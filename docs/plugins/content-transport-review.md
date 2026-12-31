# Stage 3: content capture over Tauri

**T1–T5 are proposed for an isolated fixture. They are not approved or implemented.** The [approved capture design](content-capture-review.md) has separate browser and Git storage tests. This stage would test the exchange between documents in a packaged app. It would use generated content, not a writer's project. It would not change the public SDK, manifest parser, registry or normal desktop commands.

The central rule is that **the editor supplies pending text, not permission or a choice of revision**. Rust authorizes the reader, pins the recorded baseline and owns the completed snapshot. An analysis failure must not become a recording failure.

## T1. Separate the three callers

Add an opt-in capture run to the [native services fixture](../../prototypes/native-services/README.md). Preserve its existing read and index runs. Use three fixed local WebViews. Give each an explicit Tauri capability and verify the real caller again in Rust. Check the local entry, document session and opening on every exchange. Follow the fixture's [command registration](../../prototypes/native-services/src-tauri/build.rs), [role permissions](../../prototypes/native-services/src-tauri/permissions/roles.toml) and [capability configuration](../../prototypes/native-services/src-tauri/tauri.conf.json).

| Document | Allowed capture operations                                                                                      | Must be denied                                                      |
| -------- | --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| Editor   | Enroll a targeted channel and answer Rust through one app-only command, `editor_capture`                        | Plugin routes, choosing a project or revision, inspecting snapshots |
| Consumer | Request and read snapshots through the [existing plugin routes](native-ipc-review.md#1-route-by-responsibility) | Editor enrollment, pinning or supplying edits                       |
| Probe    | Report fixture results only, with the existing test session bootstrap                                           | All capture and plugin operations                                   |

The Rust harness supplies a synthetic `project.content.read` grant for one confirmed project activation. Exercise a file-only activation too. It must fail before Rust contacts the editor. Do not infer content access from file access. No external plugin runs in any document. The editor never receives the consumer credential. The consumer never receives the editor session or native history position.

This arrangement tests separation between documents. It cannot authenticate scripts sharing one editor document. The [production trust question](content-capture-review.md#b1-separate-authority-from-draft-data) remains open. Do not route text through the management window.

## T2. Pin before moving text

Use the [existing strict JSON conventions](native-ipc-review.md#w1-message-shapes) for control messages. The Tauri argument `raw` contains one JSON string. Require `v: 1`, `op` and exactly the fields below. Limit each editor control and acknowledgement to 4 KiB of UTF-8 JSON. Only `enroll` takes an additional Tauri channel. Reject duplicate keys, unknown fields, mixed body types and wrong phases.

| Editor `op` | Additional fields                                                   | Success result                                                                        |
| ----------- | ------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| `enroll`    | `session`                                                           | `null` after binding one channel to this editor document                              |
| `pin`       | `session`, `attemptId`, `positionId`; also `sequence` for live only | `null` after Rust pins the expected active position                                   |
| `finish`    | `session`, `attemptId`                                              | `null` after validation and handoff to the waiting consumer request                   |
| `abort`     | `session`, `attemptId`                                              | `null` for cleanup of this document's matching attempt or an already finished attempt |

1. Rust admits the consumer request under [T4](#t4-return-one-consistent-snapshot). Reserve setup capacity before sending anything. Allow **one capture exchange per opening** from admission through claim or cleanup in this experiment. Refuse another with `limit-exceeded` instead of queuing it. Completed snapshots and unrelated openings can still serve reads. This conservative limit avoids retaining several copies of a pending chapter.
2. Send only `{ v: 1, attemptId, freshness }` to the enrolled editor channel. `freshness` is `live` or `recorded`. Rust generates a fresh random 128-bit attempt ID, encoded as 32 lowercase hexadecimal characters. Bind it to both document sessions, the opening, activation and original request. Never use it alone as authority. The channel carries no manuscript data. A [successful send is not a receipt](native-ipc-review.md#bounded-index-delivery).
3. The editor starts a local watchdog and enters the [ordered capture turn](content-capture-review.md#b3-bind-one-capture-to-one-active-revision). It freezes immutable accepted references for `live`. `sequence` is the opening-local accepted edit counter, encoded as a canonical unsigned 64-bit decimal string. For `recorded` it freezes no edits. The fixture supplies an opaque `positionId` at Open and after each confirmed recording or applied revision move. Rust binds this random 128-bit ID to the opening, active revision and transition generation. It is an equality check, never a lookup key. Returning to the same commit does not revive an earlier position.
4. Rust checks the position against its current confirmed state. Reject a mismatch, uncertain recording or busy writer with `unavailable`. On success retain the chapter mapping and opening-bound read access. Release the editor's ordered turn on the pin acknowledgement. Do not hold a native session lock while waiting for JavaScript. Recording or Close can interrupt the wait without awaiting an abort reply.
5. For `recorded`, proceed directly to `finish`. Reject any upload. For `live`, send the frozen plan and pending bodies under T3. Later edits and recording confirmations cannot change those inputs. `finish` never records a revision. Its reply is independent of the consumer receiving or claiming the snapshot.

## T3. Bound the editor upload

Use raw `Uint8Array` invokes on `editor_capture` for data. Rust accepts only a raw Tauri request body for these frames. This avoids encoding manuscript bytes as JSON arrays or base64. A single large invoke would be simpler, but would increase temporary allocations and leave no cancellation point between chapters or within a large chapter. Verify raw request behavior in packaged builds before relying on it.

Each frame is at most **65,536 bytes including a 32-byte header**. Integers are unsigned and big-endian. Fields appear in this order:

| Byte offsets | Field   | Required value                                                |
| ------------ | ------- | ------------------------------------------------------------- |
| 0            | Version | `1`                                                           |
| 1            | Kind    | `1` for plan, `2` for chapter                                 |
| 2–17         | Attempt | The 16 bytes represented by `attemptId`                       |
| 18–19        | Stream  | `0` for plan, then `1` through the number of pending chapters |
| 20–23        | Offset  | Next expected byte offset in this stream, starting at zero    |
| 24–27        | Total   | Exact byte length of this stream, constant across its frames  |
| 28–31        | Length  | Bytes following the header, from 1 through 65,504             |

Bind raw frames to the enrolled calling document and its outstanding attempt. Check the header, remaining capacity and checked offset arithmetic before reserving or copying. Require a full payload except for the last frame of a stream. No compression, interleaving, gaps, overlaps or replay. A UTF-8 character may cross a frame boundary. Decode the complete stream strictly, not each frame as a separate string.

- **Plan:** one UTF-8 JSON object `{ edits, outline? }`, at most 2 MiB including escaping. `edits` lists unique chapter IDs in final outline order. If present, `outline` contains the complete ordered array of `{ id, title }` entries. Otherwise reuse the pinned outline. Derive retirements by comparing membership. Require a body for each new chapter. Reject absent, repeated or retired targets. Reuse the [desktop format rules](../../src-tauri/src/local_project/storage/format.rs) for chapter IDs, titles and structure. The project title comes from the pin. A plan that exceeds this experimental cap fails even if its outline alone would fit.
- **Chapters:** stream `n` holds the authored document for `edits[n - 1]`. Accept at most 8 MiB of UTF-8 authored JSON per chapter. Validate the complete document before accepting another chapter. Do not accept arbitrary paths, Git IDs, rendered pages, caret fields or permissions. Convert to the [approved content blocks](project-content-review.md#c2-capture-once-and-read-chapters-on-demand) before exposing a chapter. Enforce the encoded response cap separately.
- **Acknowledgement:** allow only one unacknowledged frame. Return `{ v: 1, result: { attemptId, stream, nextOffset } }` through the same invoke. `nextOffset` must equal `offset + length`. The last acknowledgement for each stream includes successful validation of that stream. Never send the next frame on a missing or mismatched reply. Accept `finish` only after all expected streams. A live capture with no pending edits sends just the plan with an empty list.

Serialize one pending body at a time outside the ordered turn. Do not build an array of serialized chapters as the browser test does. Use bounded work steps and check cancellation between them. At most one incomplete stream may be staged per exchange. Reserve its declared size before accepting it. Charge completed retained data separately. Limit aggregate staging to 8 MiB per editor window and 16 MiB per process. These are byte limits on staged input, not a claim about decoded memory. Measure JavaScript strings, Tauri copies, native decoding and peak memory separately. Tauri can allocate a request before application validation.

## T4. Return one consistent snapshot

Add fixture-only operation tags, not another plugin command. Keep existing `plugin_activation` messages unchanged. The harness selects the synthetic grant. Require `v: 1`, `op`, `credential` and `requestId` on each message. Follow the [existing ID rules](native-ipc-review.md#w2-attachment-and-ordering) with a 128-digit maximum for these requests. No plugin operation takes an editor channel, project ID, path, revision or edit payload.

| Route            | `op`              | Additional fields         | Success                                                                 |
| ---------------- | ----------------- | ------------------------- | ----------------------------------------------------------------------- |
| `plugin_request` | `snapshotContent` | `freshness`               | Snapshot description, no chapter bodies                                 |
| `plugin_control` | `claimContent`    | `snapshotId`              | `null` after matching the original setup request and provisional handle |
| `plugin_request` | `readContent`     | `snapshotId`, `chapterId` | One array of authored blocks                                            |
| `plugin_control` | `disposeContent`  | `snapshotId`              | `null` after stopping this handle, including repeated disposal          |

Use a new request ID for each read. Claim and disposal use the original snapshot request ID. Existing `cancel` targets pending setup or an individual read. A read cancellation does not dispose the snapshot. Rust supplies an unguessable opening- and activation-bound `snapshotId` in the same format as `attemptId`, but in a separate namespace. Check the caller and ownership before revealing membership. Reject reads before claim. Keep snapshot IDs internal to the adapter.

For these two data replies only, use a binary Tauri response containing strict UTF-8 JSON. The snapshot object is `{ v: 1, result: { snapshotId, freshness, version, title, chapters } }`. Each entry is the [approved chapter summary](project-content-review.md#c2-capture-once-and-read-chapters-on-demand). The chapter object is `{ v: 1, result: blocks }`. Cap the **whole encoded response** at 2 MiB and 8 MiB respectively. These are proposed content-specific exceptions to the [ordinary structured reply limits](native-ipc-review.md#w3-starting-budgets). Keep existing request, control and failure limits. Never put these responses on a channel. Check lengths and schema in the adapter before exposing results. An oversized response fails rather than splitting one analysis across snapshots.

The adapter validates the description and claims the handle before delivering it locally. This extra round trip lets Rust release an unclaimed handle when the original reply disappears. Reserve the setup slot through claim. Start the 60-second lifetime when Rust finishes capture, not on claim or first read. Recheck access before each delivery. Later reads use the frozen overlay or pinned object mapping. Preserve [body version equality](project-content-review.md#c6-identify-unchanged-chapter-bodies) across confirmation of identical live content. Never return Git object IDs as public versions.

## T5. Stop safely and test the limits

Apply the [existing content budgets](project-content-review.md#c5-bound-lifetime-and-work) and shared native request accounting. The 10-second setup deadline runs from admission through claim, including editor ordering, upload and validation. No message renews it. Use a 2-second local wait per frame acknowledgement. Give the editor a 10-second watchdog from notice receipt and the consumer a 10-second timer from invocation. Stop on the first applicable timeout. Rust enforces its own deadline even if JavaScript stalls. Reads retain their separate 30-second limit and cannot outlive the snapshot. Keep cancellation and disposal independent of data capacity.

| Failure                                                            | Handling                                                                                                                                                                            |
| ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Editor never answers the notice                                    | Expire setup. Suppress more notices to that document until it answers the expired attempt or the document is replaced. Do not build a channel backlog.                              |
| Invalid, missing or duplicate frame for the current attempt        | Abandon that transfer. Reject stale or foreign input without disturbing a different attempt.                                                                                        |
| Pin or frame reply lost                                            | Stop sending. Request best-effort abort. Do not repeat a pin, frame or recording.                                                                                                   |
| `finish` reply lost                                                | Release the editor's frozen references. Rust may already have completed handoff. Do not revoke a claimed snapshot or infer that recording failed.                                   |
| Description or claim reply lost                                    | Do not publish a handle. Dispose it if known. Unclaimed handles expire at setup timeout. A claim that succeeded before its reply was lost remains bounded by the original lifetime. |
| Revocation, Close, navigation to another document or renderer loss | Stop admission and delivery for the affected binding. Release pins, partial transfers and reservations after work stops. Do not depend on a renderer cleanup message.               |

On any stop before the editor answers, retain at most one outstanding notice ID per editor document. Release the capture resources independently. A matching late reply clears the notice but cannot restart the capture. This can leave analysis unavailable until a hung editor is replaced. It must not prevent writing or Close. After `pin`, check for cancellation at every frame and at `finish`. An `abort` can only stop a matching unfinished upload, never a completed handoff.

Use the [native error vocabulary](../../src-tauri/src/plugin_native/wire/mod.rs). Return `invalid-input` for malformed requests, `limit-exceeded` for capacity, `deadline-exceeded` for expiry, `cancelled` for explicit cancellation and `revoked` for lost authority. Return `unavailable` for uncertain transport or history state. Never log credentials, manuscript text, titles or raw messages.

### Verification and scope of approval

1. Test the codecs and state transitions with a controlled clock. Cover every boundary, escaped text, multibyte splits, wrong caller, stale handle, mismatched position, invalid outline, missing bodies and lost acknowledgements. Prove reservations return after cleanup.
2. Exercise the isolated Tauri fixture with generated chapters. Check actual capability denials for all three roles. Hold a pin across a recording and Close. Delay a chapter upload across an edit. Confirm a recorded capture uploads no manuscript data. Read a previously unloaded chapter after navigation. Test both modes without file updates or extra revisions.
3. Measure setup and read latency, IPC bytes, peak memory, cancellation delay and recording responsiveness. Include a near-limit chapter and many small chapters. Report deadline refusals rather than increasing limits silently.

Approval would cover **Stage 3 fixture implementation only**. Packaged execution needs its own run approval. The live subscription transport, Stage 4 end-to-end word count, production caller isolation, permission migration, public SDK and executable backend remain outside this decision.
