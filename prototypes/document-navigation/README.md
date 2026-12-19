# Document navigation probe

This standalone Tauri probe checks document lifetime in a WebView. The navigation cases test whether a native veto or Content Security Policy (CSP) enforcement leaves the original JavaScript document alive. The continuity cases test whether a one-time challenge reaches only the document that enrolled. The enrollment cases test when the probe admits or refuses an enrollment attempt. Each case uses one WebView and embedded static assets. Only `popup-denial-click` shows a window. It does not start Writer’s IDE, load plugins, open manuscripts or use application data. It uses no server or external URLs. Its only IPC permission allows the named probe WebView to report evidence to Rust. The Linux policy installation case registers no IPC command.

Rust accepts exactly one selector. It opens a fixed embedded page for that case. The scripted cases use the page’s path to pick a role. Evidence reports cannot select the native case.

| Selector                                  | Embedded page                       | Trigger                                                                                                              |
| ----------------------------------------- | ----------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `--case=same-url-reload`                  | `probe.html`                        | `location.reload()`                                                                                                  |
| `--case=same-url-replace`                 | `probe-replace.html`                | `location.replace(location.href)`                                                                                    |
| `--case=initial-redirect`                 | `probe-redirect.html`               | Embedded HTML meta refresh to `/probe-redirect-destination.html`                                                     |
| `--case=child-frame`                      | `probe-child-frame.html`            | Hidden iframe with `src` set to the exact embedded `/probe-child-frame-destination.html` URL                         |
| `--case=child-frame-csp`                  | `probe-child-frame-csp.html`        | Hidden iframe with `src` set to the exact embedded `/probe-child-frame-csp-destination.html` URL                     |
| `--case=popup-denial`                     | `probe-popup-denial.html`           | `window.open()` with the exact embedded `/probe-popup-destination.html` URL                                          |
| `--case=popup-denial-click`               | `probe-popup-denial-click.html`     | A trusted primary click opens the same exact popup destination                                                       |
| `--case=continuity-original`              | `probe-continuity.html`             | Rust attempts one challenge delivery to the original document.                                                       |
| `--case=continuity-replacement`           | `probe-continuity.html`             | Rust opens `probe-continuity-destination.html` in the same WebView before attempting delivery to the old enrollment. |
| `--case=enrollment-startup`               | `probe-enrollment.html`             | Report readiness, enroll once and acknowledge a matching challenge.                                                  |
| `--case=enrollment-early`                 | `probe-enrollment.html`             | Attempt enrollment before readiness, then retry once after a `busy` reply and readiness.                             |
| `--case=enrollment-duplicate`             | `probe-enrollment.html`             | Complete startup, then attempt a second enrollment and confirm its refusal.                                          |
| `--case=enrollment-replacement`           | `probe-enrollment.html`             | Replace the source before enrollment. The fixed replacement page attempts enrollment and confirms its refusal.       |
| `--case=linux-policy-installation`        | `probe-linux-policy-bootstrap.html` | On Linux, Rust installs the direct policy hook after bootstrap and requests `probe-linux-policy-workspace.html`.     |
| `--case=linux-policy-installation-denial` | `probe-linux-policy-bootstrap.html` | On Linux, Rust installs the same direct hook and checks that it denies `probe-linux-policy-unexpected.html`.         |
| `--case=linux-status-readiness`           | `probe-linux-policy-bootstrap.html` | On Linux, Rust signals the fixed status fixture and records the callback and connect arrival order.                  |

Reload and replacement use distinct JavaScript entry points after Rust acknowledges the arm report. A browser engine may handle them through the same internal navigation path. The initial redirect case uses the embedded page instead of a JavaScript navigation call.

## Build and test without opening a WebView

From the repository root, use Node 26, the [repository toolchain](../../CONTRIBUTING.md#toolchain), native Tauri build prerequisites for your platform and cached dependencies for this crate’s lockfile. No frontend build or Tauri CLI is needed. Cargo embeds the assets directly.

```sh
node --test prototypes/document-navigation/*.test.mjs
cargo test --offline --locked --manifest-path prototypes/document-navigation/src-tauri/Cargo.toml
cargo build --offline --locked --manifest-path prototypes/document-navigation/src-tauri/Cargo.toml
cargo clippy --offline --locked --manifest-path prototypes/document-navigation/src-tauri/Cargo.toml --all-targets -- -D warnings
```

The JavaScript tests check the navigation triggers and destination reports in simulated documents. They check that a replacement document generates its own marker even when the old marker is available in simulated storage. The continuity tests check that only the original closure accepts the challenge and that the replacement refuses without evaluating the challenge argument. The enrollment tests check readiness, one-time challenge delivery and explicit refusals. The runner tests check the selectors and exact native results for all fourteen cases. They also exercise the click driver with fake probe and X11 commands on macOS and Linux. None of these tests launches a desktop probe. The Rust tests check selector binding and which callback and report sequences count as evidence. Neither test suite opens a WebView or demonstrates a native veto or browser CSP enforcement.

## Intended desktop run (separate approval)

After the build, run this only when a desktop run is authorized. Use a real desktop session. From the repository root on macOS or Linux, choose one command per authorized run:

```sh
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=same-url-reload
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=same-url-replace
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=initial-redirect
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=child-frame
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=child-frame-csp
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=popup-denial
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=continuity-original
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=continuity-replacement
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=enrollment-startup
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=enrollment-early
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=enrollment-duplicate
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=enrollment-replacement
```

On Windows the executable has an `.exe` suffix. If you set a custom Cargo target directory, use that directory instead. Do not interact with the app during the run. Use an external process timeout as a backstop when collecting evidence. The probe has a ten-second native watchdog that can terminate the process without the WebView or event loop responding. The probe exits directly; it does not test graceful teardown.

For reload and replacement, exit `0` requires these events in order: one allowed navigation to the fixed entry, one load start, one load finish, one arm report, one veto of the same URL and one matching survival report. The original document generates its marker with `crypto.getRandomValues()` and keeps it in a JavaScript closure. Rust records the marker at arm time but never returns it. After the arm reply, the script calls the selected trigger and schedules a survival report from that same closure. The code never writes the marker to storage or recovers it on load. A new document must arm again with a fresh marker. A `pagehide` also disables the original closure’s survival report.

A candidate pass remains under observation for one more second. For reload and replacement, Windows may report one extra finish for the exact URL after the veto, before or after the survival report. The probe records it as `PostVetoLoadFinished`. This notification does not prove either replacement or survival. The original marker is still required. A second load start, another finish, any other duplicate or out-of-order event, `pagehide`, wrong URL, wrong marker, or unexpected exit cannot produce a pass. The native result line records the selected case, the veto flag, the accepted memory-survival flag, load-start and load-finish counts, the accepted event order and the verdict. It does not print the marker. Exit `1` means failed or incomplete evidence; exit `2` means the selector was missing, unknown or accompanied by extra arguments. Keep the output and exit code together.

### Standalone initial redirect evidence

This is a **client-side initial redirect**, not an HTTP 3xx redirect. The locked custom-scheme API can return a status and headers, but it does not establish that each engine follows a synthetic 3xx or delivers its target to the native veto callback. The fixture uses static assets on the existing embedded origin. It adds no scheme, listener or permission.

The source page creates its closure before the browser parses the one-second meta refresh. Rust must allow one exact source navigation and see one source load start and one finish. It must then see and veto exactly one navigation to the fixed destination. The script tries to arm 1.75 seconds after its load event. Rust rejects the report if the veto and source load finish have not both arrived. The same closure must then report its marker again. This is a bounded timing check, not a guarantee about when an engine schedules meta refresh.

The result uses `redirect_veto_observed` and `RedirectVeto` instead of the same-URL flag and event. The ordinary pass requires exactly one source load start and finish. On Windows only, the probe accepts one more finish for the exact original source URL immediately after `RedirectVeto` and before `Armed`. It records that finish as `PostVetoLoadFinished`. The callback lacks a navigation ID and success status, so the extra finish does not identify which attempt completed. The original closure marker and the one-second observation period are still required.

A destination load callback or any other unexpected URL fails. If the destination script runs, its readiness report fails the probe. A second load start, a finish outside the exact sequence above, an extra navigation or report, or `pagehide` also fails. These checks continue through the observation period.

### Standalone child-frame evidence

After Rust accepts the arm report, the original top document inserts one hidden iframe. Its source is the exact destination URL on the embedded origin. To let the attempt reach the native navigation hook, the probe changes `frame-src 'none'` to `frame-src 'self'` only in the exact child-frame entry response and only for this selector. Other responses keep their original policy. The probe does not add an IPC permission or an external URL.

A pass requires `child_frame_veto_observed=true` and this order: `Navigation`, `LoadStarted`, `LoadFinished`, `Armed`, `ChildFrameVeto`, `Survived`. Rust records `ChildFrameVeto` only when the native callback receives the exact destination URL after arming and returns `false`. The original closure must then report its matching marker. A surviving top document without the veto fails. The one-second observation period still applies. There is no extra load-finish allowance, including on Windows.

An exact destination asset response, a destination load callback, or a destination report invalidates the result. If the child fixture script runs, it sends a marker-free readiness message to the parent. The parent forwards it as negative evidence only if it came from the inserted frame. The parent also reports a frame load if it can see the exact destination document. An iframe `load` event alone does not prove the destination loaded. Any new native load start, extra finish, original `pagehide` or other unexpected event also fails.

The locked Windows backend wires WebView2 `NavigationStarting`, not `FrameNavigationStarting`. The child callback may be missing there. A missing callback is a failure, not evidence that CSP or the native hook blocked the navigation. One authorized macOS run exited `0`. It observed `Navigation`, `LoadStarted`, `LoadFinished`, `Armed`, `ChildFrameVeto`, `Survived`. In [run 49210221748](https://github.com/benyakirten/writers-ide/actions/runs/49210221748), Windows requested the exact destination asset without recording `ChildFrameVeto`. That result remains a failure. The owner reported an Ubuntu pass for the original case.

### Standalone child-frame CSP evidence

This separate case keeps the embedded entry’s `frame-src 'none'` policy unchanged. After Rust acknowledges arming, the original top document registers a `securitypolicyviolation` listener and appends one hidden iframe. The iframe uses the fixed CSP destination asset, not the original child-frame destination.

The script requires a browser-generated event (`isTrusted`) with `disposition` equal to `enforce` and `effectiveDirective` equal to `frame-src`. The event must name the exact entry in `documentURI` and the exact candidate in `blockedURI`. A missing, redacted or origin-only URL cannot establish a pass. The script reports the exact candidate through the existing evidence command. Rust checks the caller, selected case, candidate URL and event order. After Rust accepts the enforcement report, the same closure reports its original marker.

A destination navigation callback, asset request, load callback or report fails the case. A native veto is neither required nor credited. The probe rejects extra callbacks and duplicate reports, including during the full one-second observation after survival. There is no extra Windows finish allowance. The native watchdog still applies. Portable tests do not establish that a particular WebView emits the required event or exposes both exact URLs. The owner reported that this case passed on Windows and Ubuntu. The CI artifacts have not been independently reviewed. One authorized macOS run exited `0`. It observed `Navigation`, `LoadStarted`, `LoadFinished`, `Armed`, `FrameSrcEnforced`, `Survived`, with one load start and one finish.

The runner accepts only this record with native exit `0`:

```text
case=child-frame-csp frame_src_enforcement_observed=true original_ephemeral_memory_survived=true load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, FrameSrcEnforced, Survived] verdict=Ok(())
```

### Standalone popup denial evidence

After Rust acknowledges arming, the original hidden WebView calls `window.open()` once with the exact embedded destination URL. Only its native `on_new_window` callback can record `PopupDenied`. The callback always returns `Deny`. Rust credits the event only for the selected popup case, the exact target URL and the position immediately after `Armed`. An early, duplicate or wrong-target callback fails. The original closure must report its matching marker, and observation continues for one second afterward. Exactly one source load start and finish are required on every platform.

A destination asset response, navigation, load callback or readiness report fails the case. The destination script can send marker-free readiness to its opener. If the opener receives it from the returned popup handle, it forwards it as negative evidence. The script also reports readiness directly if the evidence bridge is available. Source `pagehide` or an unexpected event also fails.

The trigger has no user gesture. An engine may block it before the native callback. A null return value, no visible popup or a surviving source does not prove native denial. If the source reports survival without the callback, the probe exits `1`. If required evidence never arrives, the watchdog fails the run. Do not change browser settings or permissions to force delivery. Portable tests cover the missing-callback failure. One authorized macOS run exited `0` with the exact success trace above. The owner reports a Windows pass. The Ubuntu artifact did not record `PopupDenied`. It exited `1` when the source reported survival.

The manual workflow runner requires native exit `0` and exactly one result record. For `popup-denial`, that record must match the line below on both Ubuntu and Windows. An extra load finish fails on either platform.

```text
case=popup-denial popup_denial_observed=true original_ephemeral_memory_survived=true load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, PopupDenied, Survived] verdict=Ok(())
```

### Trusted click popup denial evidence

Use `popup-denial-click` only in a separately authorized run of the manual Ubuntu workflow. The runner uses a fresh Xvfb display, which provides an isolated X11 session. It waits for Rust to acknowledge that the visible button is ready. It then matches exactly one visible window by the launched PID and exact title. The driver moves the pointer to a fixed point inside the button. It uses Ubuntu’s Python 3 and `libX11` to ask the X server which top-level window is under the pointer. The server must report the exact selected window and the expected point relative to that window. This check does not rely on window-manager properties. If the check fails, the driver does not click. Otherwise, it issues one `xdotool` click through X11’s input testing extension. The workflow retains the selected window, pointer check and command logs with the native result.

The fixed button handler accepts a trusted primary pointer click. It calls `window.open()` before any asynchronous work so the browser can use the click’s activation. It then reports the trusted click with the original closure marker. Rust requires `ClickReady` after `Armed`, followed by exactly one `PopupDenied` and one `TrustedClickReported`. Those two observations may arrive in either order because the native callback and frontend report use different delivery paths. The frontend report is not native denial evidence. `Survived` comes last and must carry the original marker. The same destination checks, load counts, observation period and native watchdog apply as in `popup-denial`.

### Standalone document continuity evidence

Both cases start on the same fixed embedded page. The top-level script creates a random marker and keeps it in a document-local closure. After the exact native source load finishes, Rust asks the script to report that marker using the existing `observe_document` command. Rust retains that one enrollment and creates one challenge. Neither value goes into storage, the URL, the IPC reply, or the result line.

For `continuity-original`, Rust schedules one delivery to the same WebView. The document's closure compares the requested marker with its own before the delivery expression passes the challenge. Rust requires a response with both the original marker and the exact challenge.

For `continuity-replacement`, Rust acknowledges the enrollment without navigating. The original page waits for the successful reply to `observe_document`. It then immediately requests navigation to the fixed replacement page. Rust allows only that exact destination, once, after enrollment. It requires the destination navigation, load start and load finish. It also requires a readiness report with a different marker from the replacement closure. That report is not a new enrollment. Rust then attempts delivery once with the **original** enrollment marker. The replacement closure reports the mismatch using its own marker. The challenge argument is not evaluated on a mismatch. A navigation callback, failure to evaluate JavaScript, missing response or timeout cannot count as refusal.

These are the only passing result lines. Each requires native exit `0`. An extra callback or report invalidates the result, including during the one-second observation period. The ten-second watchdog applies to both cases. No platform gets an extra load-finish allowance.

```text
case=continuity-original challenge_accepted=true challenge_refused=false load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, DeliveryAttempted, ChallengeAccepted] verdict=Ok(())
case=continuity-replacement challenge_accepted=false challenge_refused=true load_starts=2 load_finishes=2 order=[Navigation, LoadStarted, LoadFinished, Armed, ReplacementNavigation, ReplacementLoadStarted, ReplacementLoadFinished, ReplacementReady, DeliveryAttempted, ChallengeRefused] verdict=Ok(())
```

This tests continuity across one controlled replacement. The native evaluation still targets the WebView, not a document. The evaluated source contains the challenge, so the marker check is only meaningful with these fixed, trusted assets. It does not protect against hostile JavaScript in the same evaluation context or prove that an IPC message originated in a particular document. The first enrollment still relies on the controlled initial-load boundary. Portable checks do not establish desktop behavior. Select `continuity-original` or `continuity-replacement` in the manual workflow to run one case on Ubuntu only. Run each case in a separate dispatch. The owner reported that both cases passed on Ubuntu. The passing CI artifacts have not been independently reviewed.

### Standalone enrollment evidence

The enrollment cases reuse `observe_document` and keep a separate Rust evidence model. Each fixed top-level page loads `enrollment.js`. The script generates a fresh marker and keeps it in a private closure. After the expected navigation, load start and load finish, Rust calls the script in the probe WebView. The call specifies the case and the expected page role. The script checks that role before it reports evidence.

- **Startup:** The source reports readiness with its marker. It then attempts enrollment. Rust issues one challenge tied to that marker. The closure checks the marker before accepting the challenge. Rust requires an acknowledgement with both exact values and consumes the challenge once.
- **Early:** The source attempts enrollment after the load finishes but before it reports readiness. This makes the early attempt deterministic without depending on IPC timing during page load. Rust replies `enrollment busy` and does not admit the attempt or issue a challenge. The source requires that exact reply before reporting readiness and retrying once. Only the later matching acknowledgement completes the case.
- **Duplicate:** The source completes the same startup sequence and waits for Rust to accept the acknowledgement. It then tries enrolling again with the same marker. Rust refuses the attempt without issuing another challenge. The source must confirm that it received `enrollment already used`.
- **Replacement:** The source asks Rust to allow replacement without reporting readiness or attempting enrollment. Rust permanently disqualifies the source before allowing one navigation to `probe-enrollment-destination.html`. The replacement must produce its own navigation, load start and load finish. It then attempts enrollment with a different marker and confirms that it received `enrollment disqualified`. A blocked replacement, missing report or timeout is not a pass.

Unexpected callbacks, reports or caller observations invalidate the case and cannot restore enrollment. The native watchdog bounds all four cases. Rust keeps observing briefly after a terminal report before emitting the verdict. The runner requires native exit `0` and exactly one `case=` result line on standard output. The line must name the selected case, list its full event sequence in order and end with `verdict=Ok(())`. A missing, extra or reordered event fails the run.

This is evidence for these fixed, trusted assets only. Tauri identifies the WebView, not the document that sent IPC. Reading the current URL and evaluating a marker check do not authenticate a document or establish a universal initial-load boundary. These cases have portable tests, not desktop results. Each is available as a separate choice in the manual Ubuntu workflow.

### Linux policy installation order

This standalone Ubuntu probe tests the [approved installation sequence](../../docs/plugins/enablement-bundled-durable-review.md#linux-policy-installation-order). It has no startup command, enrollment, challenge, editor, or workspace authority. It uses a hidden WebView and static embedded pages. These pages contain no scripts, frames, redirects, or subresources.

After a separate desktop approval, build on Ubuntu 24.04 with the native Tauri prerequisites, including WebKitGTK 4.1 development libraries. From the repository root, use the existing runner in an Xvfb and D-Bus session:

```sh
node prototypes/document-navigation/run.mjs ./policy-probe-reports ./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe linux-policy-installation
```

The executable selector is `--case=linux-policy-installation`. The runner rejects it on non-Linux platforms before preflight or launch. You can also select `linux-policy-installation` in the [manual workflow](#manual-ubuntu-and-windows-workflow). That choice runs only on Ubuntu 24.04.

1. Tauri constructs the WebView at `tauri://localhost/probe-linux-policy-bootstrap.html`. The constructor's Wry handler still owns this first navigation. Rust waits for the exact bootstrap commit and finish.
2. Rust uses `with_webview` to access the underlying WebKitGTK view. On the GTK event loop, it checks that the bootstrap has settled and disables JavaScript before requesting the workspace. It checks for one existing instance handler for `decide-policy` and removes it. Locked Tauri installs the Wry handler even without a user callback. Leaving it in place could consume the signal before the new handler runs. Zero or multiple existing handlers fail the probe.
3. Rust connects the direct policy and load hooks, then calls `load_uri` once for `tauri://localhost/probe-linux-policy-workspace.html`. The direct hook allows one exact, unnamed, non-redirect navigation action of type `Other` with no user gesture. This action does not establish frame identity. The response decision must independently mark the exact request and response as the main frame's main resource. It must report HTTP status `200` and supported `text/html`. Rust explicitly ignores unexpected, ambiguous, and duplicate decisions. These decisions disqualify the run.
4. The direct load hook must see exactly one start, then the exact workspace commit and finish. The start can occur on either side of the policy callbacks, but it must follow the native request and precede the commit. The view must remain at the workspace URL with no pending load for the one-second observation. Failure, another load, or process termination disqualifies the run. A ten-second native watchdog bounds missing evidence.

The runner requires exit `0` and exactly one native result line in standard output. The line must match the record below without any added fields or whitespace. Missing, reordered, or repeated events fail. A load notification or a matching URL alone cannot pass.

```text
case=linux-policy-installation order=[BootstrapCommitted, BootstrapFinished, PolicyInstalled, WorkspaceRequested, DirectNavigation, DirectMainResource, WorkspaceCommitted, WorkspaceFinished, ObservationComplete] verdict=Ok(())
```

#### Negative case: deny the unexpected embedded entry

Use `linux-policy-installation-denial` as the runner's bare case name or as the manual workflow choice. The executable accepts only `--case=linux-policy-installation-denial` for this case. The runner rejects it outside Linux before checking the desktop or launching the probe. The manual choice runs only on Ubuntu 24.04 and requires separate authorization to dispatch.

The negative case uses the same inert bootstrap and installs the same direct hooks before making its request. Rust requests `tauri://localhost/probe-linux-policy-unexpected.html` once instead of requesting the workspace. The hook must see the exact navigation action and call WebKitGTK's `ignore()` on it. Only that observed decision starts a one-second observation window. Any other policy decision, including a response, fails. Any post-bootstrap load event, load failure, unexpected window event, or Web process termination also fails. At the end, the view must still be at the bootstrap URL with no pending load. Missing evidence fails at the ten-second native deadline. Silence is not a denial.

The runner requires exit `0` and exactly this native result line in standard output. It rejects a second native result, including one in standard error.

```text
case=linux-policy-installation-denial order=[BootstrapCommitted, BootstrapFinished, PolicyInstalled, UnexpectedEntryRequested, DirectUnexpectedNavigation, DirectIgnoreApplied, ObservationComplete] verdict=Ok(())
```

The portable tests check the evidence rules and runner. On macOS they do not compile the Linux adapter or exercise WebKitGTK signals. The owner reported an Ubuntu pass for the positive case. Its artifact has not been independently reviewed. The negative case does not yet have Linux build or desktop evidence. Neither case identifies the sender of an IPC message or shows that every possible navigation reaches the hook. Both depend on the locked Tauri/Wry handler layout for this isolated WebView. Neither is a production adapter.

## Ubuntu status readiness handoff

In **Document Navigation Probe**, select the manual workflow input `case: linux-status-readiness`. This case runs only on Ubuntu 24.04. The runner takes the bare name `linux-status-readiness`; the executable takes `--case=linux-status-readiness`.

The probe starts on the inert bootstrap and installs the direct WebKitGTK policy hook. It then loads the fixed status fixture instead of the inert workspace page. The `Workspace*` labels refer to that destination load in this case. Before sending readiness, Rust evaluates a snapshot that must confirm the receiver is installed in the loaded page and reports `waiting:0`. A connect received before the native signal fails the case.

Rust then evaluates the same one-shot readiness expression used by the application status owner. The fixture attempts one connect through the probe’s existing `observe_document` command. Rust records when it receives the request and when WebKitGTK reports successful evaluation. Either arrival order is valid. The command acknowledges observation only and returns no cleanup state. After one second of observation, a second snapshot must confirm one attempt and a received reply. Missing evidence, errors, mismatch and duplicate evidence fail the case. The native deadline is ten seconds.

The runner requires exit `0` and one exact native record. For example:

```text
case=linux-status-readiness order=[BootstrapCommitted, BootstrapFinished, PolicyInstalled, WorkspaceRequested, DirectNavigation, DirectMainResource, WorkspaceCommitted, WorkspaceFinished, WaitingWithZeroAttempts, SignalRequested, ConnectReceived, EvaluationCompleted, ObservationComplete] verdict=Ok(())
```

The only other passing order swaps `ConnectReceived` and `EvaluationCompleted`. The artifact's `result.json` reports `case: linux-status-readiness`, `status: passed` and `exitCode: 0`. The native stdout log records the actual order.

This fixture does not instantiate the application status owner or run its page. It does not test Core admission, authenticate a caller document, enable production status IPC or perform cleanup.

## Manual Ubuntu and Windows workflow

The **Document Navigation Probe** workflow is manual. It has no push or pull-request trigger. Each dispatch builds the embedded-assets probe and runs one selected case per job. The trusted-click, continuity, enrollment, Linux policy and status readiness cases run only on Ubuntu 24.04. All other cases run on Ubuntu 24.04 and Windows. It does not start Writer’s IDE or the application-integration campaign.

The workflow file must already exist on the default branch. To run an authorized test from a branch, the updated workflow must be present on that remote branch. With the GitHub CLI, run this from the repository and replace `YOUR_BRANCH` with the remote branch name:

```sh
gh workflow run document_navigation.yml --ref YOUR_BRANCH -f case=child-frame
```

Once the choice is available in the repository’s Actions tab, open **Document Navigation Probe**, select **Run workflow**, choose the branch with the updated workflow, and select one case. The default is `same-url-reload`. To collect enrollment evidence, select `enrollment-startup`, `enrollment-early`, `enrollment-duplicate` or `enrollment-replacement`. Use a separate authorized dispatch for each case.

Ubuntu runs the probe inside Xvfb and a D-Bus session. Windows checks for an input desktop and a WebView2 runtime before launch. A confirmed unavailable environment fails the job with `environment-unavailable` and runner exit `3`. A broken preflight or runner is a separate error. Even if the executable exits `0`, the runner requires exactly one native result for the selected case. It checks the verdict and event order, along with any flags and load counts required by the selected case. The ordinary `initial-redirect` record has one load start and one finish, with `RedirectVeto` before `Armed`. On Windows only, the runner also accepts the exact two-finish record with `PostVetoLoadFinished` between those events. Reload and replacement keep their separate Windows rules described above. For `child-frame`, the runner accepts only this line on either platform. An extra finish fails, even on Windows.

```text
case=child-frame child_frame_veto_observed=true original_ephemeral_memory_survived=true load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, ChildFrameVeto, Survived] verdict=Ok(())
```

The workflow calls the runner as `node prototypes/document-navigation/run.mjs <reports> <executable> [case]`. The optional third argument is a bare case name, not a `--case` flag. Omitting it selects `same-url-reload`. The runner rejects unknown names before preflight or probe launch.

Download the `document-navigation-<case>-<os>-<run-id>-<attempt>` artifact for each job. It includes the build and invocation logs and, if the runner reached its reporting step, `result.json` with the selected case, verdict and available exit codes. A missing result is not a pass. For the first run and the Windows follow-up, see the results below.

## Limits

The portable navigation callback supplies a URL. It does not identify the frame, caller, document or navigation instance. The evidence command checks the probe WebView and its current URL, not the calling frame or document incarnation. The probe associates each veto with its trigger only in these controlled cases. Callback order and delivery can vary by engine. A missing or reordered required callback fails rather than being treated as platform support. The observation period is finite. It does not cover HTTP redirects, other popup or frame navigation patterns, or other ways to replace a document. Nothing here changes production permissions, lifecycle behavior or platform qualification.

The crate pins the Tauri versions used in the [locked source review](../../docs/plugins/enablement-bundled-durable-review.md#locked-native-navigation-and-caller-review). Source tests and the build were run on macOS arm64. One authorized macOS desktop run of `same-url-reload` exited `0`. It recorded the native veto, the original marker report, and exactly one load start and finish. The recorded order was `Navigation`, `LoadStarted`, `LoadFinished`, `Armed`, `SameUrlVeto`, `Survived`. This result covers only the stated case on the tested macOS installation. In [run 49187439301](https://github.com/benyakirten/writers-ide/actions/runs/49187439301), the owner reported Ubuntu passed. The Windows artifact showed one start, two finishes and a veto, followed by `unexpected load finish` without an accepted survival report. The locked Windows Wry backend forwards `NavigationCompleted` without checking its success status, so the extra finish alone cannot identify a replacement. The owner reported that a later workflow run passed on both Ubuntu and Windows with the updated rule. That report has not been independently checked against the artifacts. One authorized macOS run of `same-url-replace` exited `0`. It recorded a native veto, the original marker report, and exactly one load start and finish. The order matched the macOS reload result. The owner reported that `same-url-replace` also passed on Ubuntu and Windows. Those artifacts have not been independently reviewed. One authorized macOS `initial-redirect` run exited `0`. It observed `Navigation`, `LoadStarted`, `LoadFinished`, `RedirectVeto`, `Armed`, `Survived`. For [run 49207239157](https://github.com/benyakirten/writers-ide/actions/runs/49207239157), the owner reported an Ubuntu pass. The Windows artifact showed exit `1`, an observed redirect veto, one start and two finishes. The accepted trace ended at `RedirectVeto`. The verdict was `unexpected load finish`, with no accepted survival report. That result remains a failure. The owner reported that the updated case passed on Windows and Ubuntu. The passing run artifacts have not been independently reviewed.
