# Lifecycle smoke frontend contract

This contract connects two plugin-free fixture pages to the native smoke driver. It does not apply to the normal application. All ten implemented smoke variants have passing local macOS evidence across separate invocations. This is not a single clean smoke aggregate, full 47-variant matrix PASS or qualification. L05 results verify expected-incomplete termination, not graceful cleanup. Earlier failures remain retained, and source hashes vary across fixes; the latest six automated runs share one native/frontend hash pair. Three additional exact-ID variants now implement accepted-close recovery and sustained hidden progress. The automatic lost-reply and hidden-progress cases passed local macOS desktop validation. The separately approved manual other-application case also passed a coordinated local desktop run. All 13 implemented variants now have passing evidence across invocations, not one full-matrix or common-source qualification run. The remaining 34 variants are unimplemented. Further expansion and execution need separate approval. Manual runs require coordination. Full desktop campaigns, VM execution and new privileges remain gated.

## Documents and calls

The native driver creates `lifecycle-workspace.html` and, when the shared model requests status, `lifecycle-status.html`. Before each creation it reserves a fresh document ID and unique label. It supplies a non-writable global `__LIFECYCLE_FIXTURE__`. Its frozen value contains `{document, variant, role, automatic}`. `document` is lowercase 32-hex. `role` is `workspace` or `status`. `automatic` is false for `l01-window-control`, `l04-other-application` and `l05-stall`. The decision handler may automate acceptance only when `config.automatic && !staleTest`. For manual cases, receiving a decision must not fence edits, accept or start cleanup before the operator calls the model's `accept()` through the visible Discard control.

Each page uses its own command, `lifecycle_workspace` or `lifecycle_status`. Both accept `{raw, events}`. `raw` is a JSON string. `events` is a Tauri `Channel<string>`. The native signature is `(webview: tauri::WebviewWindow, raw: String, events: tauri::ipc::Channel<String>) -> Result<String, String>`. The actual calling WebView supplies identity. A JSON role is never accepted. Every call uses the same helper and includes a channel; only Attach installs the sink. Attach is allowed once for the registered initial document.

The complete request is `{document, generation, attempt, operation}`. All four fields are required, including nullable `attempt`. Generation is a canonical unsigned decimal string in `0..=9223372036854775807` (`i64::MAX`). The native parser validates it through the shared `Counter` type. Larger values are rejected, even when they fit in JavaScript `BigInt` or Rust `u64`. Attempt is null before a decision, then the native-issued lowercase 32-hex ID. The entire UTF-8 request is limited to 4096 bytes. Unknown and duplicate fields are errors. Never send textarea contents, paths or native facts.

Start each document with `{document: __LIFECYCLE_FIXTURE__.document, generation:"0", attempt:null, operation:{kind:"attach"}}`. Await the `attached` reply before sending another operation. For the workspace, this reply has generation `"0"` and a null attempt. Report the initial generated text at generation `"1"`, then send Ready with that generation. For status, adopt the current generation and accepted attempt from the attachment reply before sending Ready. Do not guess the status attempt or copy authority from the workspace.

Native replies and channel messages are JSON strings with `{kind, document, attempt, generation}`. Only the `close-status` reply adds the closed `state` object described below. Kinds are `attached`, `ready`, `decision`, `cancelled`, `cleanup`, `consumer-complete`, `provider-complete`, `keep-waiting`, `keep-waiting-observed`, `stall-started`, `stall-finished`, `changed`, `close-requested`, `accepted`, `cleanup-failed`, `close-status`, `close-recovery-observed`, `hidden-ipc-started`, `hidden-ipc-complete`, `hidden-probe-observed`, `operator-switched-application`, `hidden-probes-ready`, or `hidden-check-released`. Preserve the exact attempt and generation from `decision`. Do not treat a sent request or reply as native hiding, drain or destruction evidence.

## Workspace operations

`operation` is one of the following closed objects:

- `{kind:"attach"}` installs the channel.
- `{kind:"changed", hash, sentinel:"generated-lifecycle-text"}` reports the SHA-256 of generated textarea text. `hash` is lowercase 64-hex. Increment generation for each edit. Text is limited locally to 4 KiB.
- `{kind:"ready"}` arms the case after generated text and its hash are ready.
- `{kind:"close"}` asks the native driver to call the actual window `close()` API. Do not use it in `l01-window-control`; wait for a physical close control.
- `{kind:"accept", fenced:true}` reports that the app-owned textarea mutation gate is closed and its generation matches the decision. Disable all fixture edit paths synchronously before sending this report. Never automatically unlock after a timeout.
- `{kind:"cancel"}` cancels the current unaccepted decision.
- `{kind:"consumer-complete"}`, then `{kind:"provider-complete"}`, report awaited asynchronous sentinel callbacks. Start them only on the native `cleanup` event. Await consumer before starting provider. They are synthetic application callbacks, not real plugin-host cleanup.
- `{kind:"cleanup-failed"}` reports the deliberately failed awaited consumer callback in `l05-failure`.
- Initiate `{kind:"stall-started"}` and enter the single real CPU loop in `l05-stall` in the same JavaScript turn. Do not await the reply before blocking. This avoids a responsive gap between the report and the loop. Block workspace JavaScript for at most 15 seconds using a monotonic clock. After the loop, await the start reply before sending `{kind:"stall-finished"}`. These are application reports of a stall, not native observations.

In `l01-cancel`, cancel the first decision and report the unchanged generated hash at a newer generation. Then request another close and accept it. In `l01-stale`, save the old decision, edit and report a new generation, submit the old acceptance and require rejection, then accept the fresh decision. In `l01-window-control`, wait for the person to use the physical close control before allowing Cancel or Discard. The native driver must observe the veto first.

In `l03-fast` and L06 cases, accept and execute both sentinel callbacks. Native L06 gates hold completion delivery; the page must not synthesize gate release or native completion. In `l05-pending`, leave the consumer promise unresolved. In `l05-stall`, wait at the visible loss decision for manual Discard acceptance. Do not start the fence, acceptance or stall on decision delivery. After manual acceptance, leave cleanup pending and perform the bounded CPU stall. Do not poll, evaluate scripts or unhide the workspace to help progress.

## Accepted-close recovery and hidden progress

The native driver implements `l02-lost-reply`, `l04-hidden` and `l04-other-application` under the [approved exact contract](../../../../../docs/plugins/bundled-lifecycle-fixture-plan.md#exact-private-contract-proposed-for-approval). These additions are private to the fixture. Portable checks are authorized. The automatic L02 and L04 desktop cases were separately approved and passed locally. The manual switch-away case was separately approved and passed a coordinated local run.

In `l02-lost-reply`, the first accepted invocation rejects with exactly `fixture-accept-reply-withheld`. This is a one-shot injected reply failure after real model acceptance and hiding. It does not trigger the IPC-timeout fatal path. Keep the local mutation fence closed. Send `{kind:"close-status"}`, duplicate `{kind:"accept", fenced:true}`, then `{kind:"cancel"}` and require its rejection. Read close status again. Both reads must show the same accepted state. Then send `{kind:"close-recovery-observed", fenced:true}`. Native code retains the original `CleanupHost` effect until it verifies that entire sequence. It then delivers the existing `cleanup` event once.

Only `close-status` replies add a `state` field to the ordinary four-field envelope. Its exact shape is `{outcome, acceptedGeneration, host, drain, destroyed}`. `outcome` is `awaiting`, `cancelled` or `accepted`. `acceptedGeneration` is required and nullable. The two barriers are `not-requested`, `pending`, `complete` or `failed`. `destroyed` is Boolean. Recovery requires `accepted`, the bound accepted generation, `host:"pending"`, `drain:"not-requested"` and `destroyed:false`. No reply grants editing authority. Native trace `close-status-read` stores this state as compact JSON in that field order. Duplicate Accept returns `accepted` with no effects. Late Cancel rejects with `accepted close cannot be cancelled`.

Both L04 cases begin their single browser timer when the `cleanup` event arrives. Send `{kind:"hidden-ipc-start"}` once. Its immediate reply is `hidden-ipc-started`. Await a separate `hidden-ipc-complete` channel event before reporting `{kind:"hidden-probe-observed", probe:"ipc"}`. Report `{kind:"hidden-probe-observed", probe:"timer"}` only after the passive timer actually runs. Both reports receive `hidden-probe-observed`. Native code sends the completion event no earlier than 60 seconds after confirmed native hiding. It checks actual visibility and the retained cleanup binding before sending. Probe reports can arrive in either order. Early reports, duplicate starts and duplicate reports fail.

The workspace must await `hidden-check-released` before completing its consumer callback. The automated variant receives it after both reports. The manual variant also requires `{kind:"operator-switched-application"}` from the ready status page, after both reports. Its reply is `operator-switched-application`. This is a self-report, not proof of foreground application identity. Explain the switch-away step before the operator accepts Discard in the visible workspace. Do not automate that acceptance or confirmation. The ready watchdog remains 120 seconds.

No hidden probe polls, evaluates scripts, shows the workspace or changes throttling. The native delay yields outside the serialized driver. Native focus callbacks are recorded separately as `focus-changed` with fixed `focused` or `unfocused` details. These observations do not identify another application.

### Exact evidence handoff

The trace schema and bounds are unchanged. All records keep the accepted generation and attempt. Workspace records use the workspace document. The operator report, status readiness and hidden-probe readiness notification use the distinct status document. These are the fixed new details used by native proof builders and validators:

| Kind | Origin | Exact detail |
| --- | --- | --- |
| `accept-reply-withheld` | `fixture-failpoint` | `fixture-only acceptance reply withheld after native acceptance` |
| `cleanup-delivery-held` | `fixture-failpoint` | `original CleanupHost effect retained for accepted-close recovery` |
| `cleanup-delivery-released` | `fixture-failpoint` | `original CleanupHost effect released after fenced recovery acknowledgement` |
| `duplicate-accept-no-effects` | `native-observation` | `shared model accepted duplicate with no effects` |
| `late-cancel-refused` | `native-observation` | `shared model refused Cancel after acceptance` |
| `close-recovery-observed` | `application-report` | `frontend reports both retained-state reads checked and local mutation fence closed` |
| `hidden-ipc-scheduled` | `native-observation` | `one delayed channel completion scheduled from confirmed native hiding` |
| `hidden-ipc-completion-sent` | `native-observation` | `one delayed channel completion sent after sixty seconds; native workspace still hidden` |
| `hidden-timer-observed` | `application-report` | `frontend reports passive timer continuation; native receipt after sixty hidden seconds` |
| `hidden-ipc-observed` | `application-report` | `frontend reports awaited channel continuation; native receipt after sixty hidden seconds` |
| `hidden-probes-ready-sent` | `native-observation` | `both hidden probe reports validated; registered status notified once` |
| `operator-switched-application` | `application-report` | `operator self-report of switching application; not native foreground identity evidence` |
| `hidden-check-released` | `native-observation` | `both hidden continuations and required operator report received; native workspace still hidden` |

L02 assertion names are `retained-acceptance-status`, `one-cleanup-attempt`, `duplicate-accept-idempotent-and-late-cancel-refused` and `mutation-fence-retained`. L04 uses `sixty-second-hidden-interval`, `passive-timer-progress`, `awaited-ipc-progress`, `native-five-second-status` and `no-workspace-wake-probes`. The manual case also requires `operator-switched-application`. Existing native hide, status creation/readiness, graceful barriers and exact destruction remain independently required even when they do not have separate catalog assertion flags.

## Status operations

The status page attaches, sends Ready, and provides a default Keep waiting button. `{kind:"keep-waiting"}` must reach native code and return the same accepted attempt. Await that reply and check its attempt and generation. Then send `{kind:"keep-waiting-observed"}` with that tuple. This acknowledgement proves that the status page received the reply before native test termination. It is an application report, not native cleanup evidence. In `l05-stall`, a person must use this button while the workspace is actually stalled. Do not automate that action or label an application timing report as proof of a synchronous renderer stall. Other L05 cases may send Keep waiting automatically after Ready. L04 Keep waiting acknowledges the same attempt without invoking the L05 expected-incomplete termination path.

Force confirmation is outside this smoke subset. Do not expose a functioning Force control. There is no JSON operation for native cleanup, destruction, termination or test-gate release.

## Manual status readiness

The approved [readiness contract](../../../../../docs/plugins/bundled-lifecycle-fixture-plan.md#manual-status-readiness) is implemented. Native code sends one `hidden-probes-ready` channel event after validating both workspace probe reports and receiving status Ready. If the reports arrive first, native code retains that condition until status becomes ready. The event uses the status document, current accepted attempt and generation. It adds no command or workspace wake-up message.

The status page validates that tuple and enables **I switched to another application** only when both its own Ready exchange and the notification are observed. A notification may arrive during the Ready invocation; it does not enable confirmation until that invocation succeeds. Early, duplicate, foreign or stale notifications fail. The button disables after confirmation. Native code still independently validates both probes and the exact status caller. Native evidence requires `hidden-probes-ready-sent` after both probes and status readiness, before the operator report and cleanup release. A local timer never substitutes for readiness. The two automatic extension cases passed desktop validation; the manual readiness path also passed coordinated local desktop validation. The operator confirmation remains a self-report, not proof of foreground application identity.

## Evidence and integration limits

Frontend reports have origin `application-report`. Native callback and failpoint origins are chosen only by Rust. Missing evidence fails or remains not-run. Reports disclose `registryUsed:false`, `realHostCleanup:false`, and `qualification:false`.

The parent integration owns assets, import-graph checks, capabilities, command permission declarations, the variant catalog and runner validation. Neither page may import the editor, component host, feature plugins, settings workspace or enablement workspace. The native module owns no database and performs no seeding. Catalogued unimplemented variants produce not-run without creating windows. Unknown IDs are rejected.

## Native integration handoff

Declare `pub mod lifecycle_fixture` in the fixture library. The binary must select `lifecycle_fixture::run()` before its ordinary campaign when it sees `--lifecycle-variant`. The native module parses only `--lifecycle-variant <id> --parent <path> --run-id <id>`. It calls `OwnedParent::validate` directly. It never calls seeding or registry startup.

The module expects `crate::plugin_management::lifecycle` and the shared primitives reexported from `crate::plugin_management`. A facade that includes only the existing `primitives.rs` and `lifecycle/mod.rs` is sufficient. It does not need the shared management owner or its `Rc` wiring. The module builds its own opt-in Tauri builder and registers the two commands there. Do not register them in normal application startup.

The native selector embeds the shared `lifecycle-cases.json` catalog with `include_str!("../../../lifecycle-cases.json")`. It accepts only its 47 exact IDs. Unknown suffixes are rejected before window creation, even when they resemble an L01–L12 selector. Portable tests compare the catalog's implemented entries with `IMPLEMENTED`, `required_assertions(variant)`, native manual flags and native termination dispositions.

The three implemented `l05-*` variants use `expected-incomplete` termination and exit code 2. The other ten implemented variants require `graceful` termination and exit code 0. `l01-window-control`, `l04-other-application` and `l05-stall` are manual. Smoke selection remains frozen at its original ten variants. The three additional implementations are exact-ID cases and have no desktop execution authorization. A known unimplemented variant writes a closed `not-run` report and returns `Err` from `run()`. The parent's exclusive branch then exits nonzero. Its report retains `termination:"not-run"`, `gracefulCleanupComplete:false`, an empty trace and no fabricated assertions. This path never calls the native window runner.

The native result prefix is `BUNDLED_LIFECYCLE_RESULT `. The same JSON is written with exclusive creation to `report.json` in the validated owned parent. The schema is `writers-ide.bundled-lifecycle/1`. Build-time `FIXTURE_NATIVE_SHA256` and `FIXTURE_FRONTEND_SHA256` provide source hashes. Missing values remain explicit nulls and must not satisfy stale-source validation. The report includes all defined assertions, even when a failure leaves some unproved. Evidence references are canonical decimal trace sequence strings.

Native assertion validation checks each evidence entry's origin, kind and lifecycle binding. Graceful evidence contains seven records: `hidden`, `consumer-complete`, `provider-complete`, `native-sentinel-complete`, `destroy-requested`, `destroy-request-returned`, and `destroyed`. Native sentinel completion must precede the request. The request must precede both its return and the actual destruction callback. The return detail must be exactly `success is request result only`. The callback may occur inside `destroy()` before the API returns. Its ordering relative to the return is not constrained. A successful request result still does not prove destruction.

Each L06 assertion contains five ordered records: a precursor, `gate-held`, `held-barrier-owner-retained`, `gate-released`, and a successor. For `l06-front`, the precursor is `provider-complete` and the successor is `native-sentinel-started`. For `l06-native`, they are `native-sentinel-joined` and `native-sentinel-complete`. For `l06-destroy`, they are the actual `destroyed` hook and `destroyed-delivered`. The joined record certifies only that the owned native sentinel task was awaited. The delivered record marks delivery of the already observed native destruction to the shared model. Neither record can be supplied through JSON. The hold detail must match the selected variant. All five records must bind the same document, attempt and generation. The native driver verifies the held state before recording release. It proves the assertion only after the successor exists.

The parent validator must retain these ordering rules. Process exit and process-tree cleanup are runner observations, not native report claims.

Run only the focused library test command after the parent has built the frontend and declared the modules:

```sh
cargo test --offline --locked --manifest-path prototypes/application-integration/src-tauri/Cargo.toml --lib lifecycle_fixture
```

This command runs portable tests. It does not launch the app. All ten implemented smoke variants have passing local evidence across separate invocations. Earlier failures remain retained, and source hashes vary across fixes. L05 results verify expected-incomplete termination, not graceful cleanup. This is not a single clean smoke aggregate, full 47-variant matrix PASS or qualification. See the [cumulative validation record](../../../../../docs/plugins/change-log.md#durable-bundled-plugin-planning) for the retained evidence and limits.
