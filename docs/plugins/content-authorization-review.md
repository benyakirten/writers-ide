# Stage 5B: registry-backed content authorization

**B1–B5 are approved and implemented.** Both shared registry readers accept all four permission pairs. The authorization path runs **only in Rust tests**. It uses verified declarations, saved decisions and generated manuscript content. It does not start Tauri, execute plugin code or open a writer's project.

[Stage 5A](content-permission-compatibility.md) recognizes `project.content.read` with resource `project`. Normal attachment still refuses this service. The [packaged counter](word-count-packaged-measurement.md#packaged-manuscript-results) still uses a synthetic grant. Its timings do not measure registry-backed authorization.

## B1. Prove the full declaration path first

The [manifest parser](../../src-tauri/src/plugin_manifest/parse.rs) allows four permission pairs. A component inherits package requirements. If both declare the same pair, it counts once.

The [enablement reader](../../src-tauri/src/plugin_registry/store/enablement.rs) and [artifact detail reader](../../src-tauri/src/plugin_registry/store/mod.rs) share the same query and bound. They read up to five distinct pairs. They reject a fifth row rather than returning a partial list. The enablement reader still checks its text, byte, row and expanded decision budgets. This requires no migration or new permission.

The [registry regressions](../../src-tauri/src/plugin_registry/store/tests.rs) include a verified, selected artifact with all four pairs. They check overlapping declarations, exact membership, expanded decisions, unknown pairs and overflow. Reading valid registry data does not mean the component can activate.

## B2. Use a private, closed test environment

The [registry fixture](../../prototypes/native-services/src-tauri/src/capture/registry_fixture.rs) creates a temporary SQLite registry. It registers a [validity observer](../../src-tauri/src/plugin_registry/worker/lifecycle/observation.rs) before the first enablement read. It retains the exact service handle until shutdown.

1. The [setup code](../../prototypes/native-services/src-tauri/src/capture/registry_fixture/setup.rs) generates four packages. It verifies their bytes and parses their manifests. Only the scanner requires the provider. The short reader and listener are independent. The registry does not store a dependency graph. The resolver must confirm that the provider belongs to the same project opening.
2. The test supplies publication receipts for verified artifacts. The real registry worker accepts and selects them. It saves enablement choices, scope acknowledgements and decisions through typed operations. The fixture registers two projects. The reader starts enabled but without permission.
3. The [coordinator](../../prototypes/native-services/src-tauri/src/capture/authorization/mod.rs) reads a [single enablement snapshot](enablement-persistence-review.md#s1-add-one-complete-bounded-durable-read). It checks the namespace, registrations, selected artifact IDs, package identities, versions, fingerprints, components, scopes and complete requirements against the verified inputs. It checks enablement and scope review for each requested component and its required provider, if any.
4. Rust supplies the document and [opening](../../src-tauri/src/plugin_native/activation/permissions.rs). The persistent project registration selects the applicable decisions. Each opening has a separate identity, even when the registration is the same. The first project exercises capture. The second tests whether restrictions affect the right activation.

**Why one coordinator?** A validity observer tells us when the service ends. It does not report changes to permission rows. An [enablement stamp](../../src-tauri/src/plugin_registry/enablement_model.rs) identifies a snapshot, not a stream of changes. The coordinator owns all writes in the authorization tests. A desktop integration must account for every writer before relying on cached decisions.

## B3. Authorize operations, not a test flag

The coordinator passes the verified selection, permission mode, document and opening to the test-only [Authorization::for_content](../../src-tauri/src/plugin_native/activation/mod.rs). The ordinary `Authorization::new` still refuses content, including in tests. Neither constructor accepts a service override.

- The [coverage evaluator](../../src-tauri/src/plugin_registry/model.rs) checks every mandatory pair for the exact component. A denial at application or matching project scope wins. Secure requires explicit approval. Trust also accepts a saved automatic approval. Recovered candidates, enablement and Trust mode alone grant nothing.
- Missing coverage returns `PermissionDenied`. The test host supplies only content. A fully covered component requiring another service as well gets `Unavailable`. A content credential cannot read files, use the index or open links. A file credential cannot read content.
- The host follows the [attachment sequence](native-ipc-review.md#2-confirm-setup-before-publishing-a-native-activation). One early capture can wait against the existing request budget. Confirmation releases it once without extending its deadline. Failed, abandoned, expired or revoked setup sends no editor notice.
- The [capture exchange](../../prototypes/native-services/src-tauri/src/capture/authorization/exchange.rs) checks the credential, document and opening. The [capture owner](../../prototypes/native-services/src-tauri/src/capture/owner.rs) checks leases and snapshot ownership. A reservation or generic control lease is not permission. The host checks service validity before notices, outlines, claims, chapter work and delivery. Revoked leases cannot resume.

Both `live` and `recorded` use the same permission. The generated editor sends a pending paragraph for one chapter. A live snapshot returns that paragraph. A recorded snapshot returns the pinned baseline. This is a generated capture exchange, not a desktop editor or Git integration test.

## B4. Order live restrictions and durable decisions

The [decision coordinator](../../prototypes/native-services/src-tauri/src/capture/authorization/decisions.rs) applies the [persistence rules](native-permission-review.md#how-rust-decides). Each synchronous operation runs in one exclusive turn. Registry jobs run outside that turn. The host does not query SQLite per chapter.

Only one mutation can be pending. Rust assigns an operation identity to the write and its subsequent read. A competing write receives a busy result. A competing **restriction** still takes effect immediately. A late result cannot clear a newer restriction.

After a successful write, the host reads through the retained registry handle. It verifies service validity, namespace, selection and the expected decision or settings. The [shared revision](enablement-persistence-review.md#s2-add-a-durable-revision-and-a-separate-service-association) must advance once, even for an accepted no-op. The increment alone does not prove approval. `same_provenance()` compares both service and revision. The host uses it after a rejected stale review, not across a successful write.

| Event                                        | Result in the test host                                                                                                                                                                                                                              |
| -------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Approval, denial removal or wider mode       | Block affected starts until the write and reread succeed. Clearing a denial creates no approval. Check remaining denials. Require fresh credentials.                                                                                                 |
| Restriction                                  | Stop affected access before issuing the write. Recheck automatic approvals when switching to Secure. Stop the reader when its required provider is disabled or its artifact is replaced.                                                             |
| Known failed approval                        | Grant nothing. Return a retryable failure without automatic replay.                                                                                                                                                                                  |
| Known failed denial                          | Keep the restriction for the session, including reload and reopening. The host tracks content restrictions by component and coverage. Only a matching durable retry and verified reread retire that restriction. Other authorized openings continue. |
| Stale review or busy reread                  | Refresh the reviewed facts before retrying a stale decision. After a known commit, retry only the read. Keep restrictions in force.                                                                                                                  |
| Unknown commit outcome or inconsistent state | Invalidate all activations and block protected requests for the rest of the session. Preserve committed data.                                                                                                                                        |
| Registry invalidation or shutdown            | Check `is_service_valid()` without waiting for observer delivery. Stop access, drain work and await observer invalidation. Do not adopt a replacement service.                                                                                       |

The final authorization check and delivery happen in one turn. If revocation wins, the host discards late success. If delivery wins, it cannot recall the copy. Cancellation does not release a running worker's reservation or retained snapshot early.

## B5. Evidence and stopping point

The [selection tests](../../prototypes/native-services/src-tauri/src/capture/registry_fixture/tests.rs) check exact artifact matching, scope, dependencies, approval modes and service replacement. The [activation tests](../../src-tauri/src/plugin_native/activation/tests.rs) cover mixed requirements, sibling and recovered decisions, and the normal service refusal.

The [authorization tests](../../prototypes/native-services/src-tauri/src/capture/authorization/tests.rs) use controlled time and explicit barriers. They count offers, editor notices, worker starts, outlines, bodies, discarded completions and outstanding work. They exercise setup replay and expiry, foreign controls, unknown chapters, pending uploads, paused reads, a running chapter worker and the final delivery boundary. They verify that a stopped reader cannot reuse its credential or snapshot after reopening.

The tests separate write submission, commit and reread. They inject known failures at the coordinator boundary and simulate a lost reply after a real commit. They also replace the registry service and reject late observations. These checks do not qualify storage failures on a deployment filesystem.

Run the [non-launch checks](../../prototypes/native-services/README.md#check-without-launching). No new Tauri route, public SDK, management UI or permission prompt is included. A future UI must warn that an unsaved denial may not survive restart and offer a save retry. Uncertain authority requires plugin-free recovery. Desktop transport ordering and external loading remain separate. [Stage 5C](content-concurrency-review.md) verifies concurrent reads, subscription delivery and result freshness in Rust tests.
