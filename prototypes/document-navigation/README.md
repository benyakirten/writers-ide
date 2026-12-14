# Document navigation probe

This standalone Tauri probe checks whether a native veto of same-URL navigation leaves the original JavaScript document alive. It uses one hidden WebView and embedded static assets. It does not start Writer’s IDE, load plugins, open manuscripts or use application data. It uses no server or external URLs. Its only IPC permission allows the named probe WebView to report evidence to Rust.

Rust accepts exactly one selector. It opens a fixed embedded page for that case. The shared script uses the page’s path to pick the trigger. Evidence reports cannot select the native case.

| Selector                  | Embedded page        | Trigger after Rust acknowledges the arm report |
| ------------------------- | -------------------- | ---------------------------------------------- |
| `--case=same-url-reload`  | `probe.html`         | `location.reload()`                            |
| `--case=same-url-replace` | `probe-replace.html` | `location.replace(location.href)`              |

These are distinct JavaScript entry points. A browser engine may handle them through the same internal navigation path.

## Build and test without opening a WebView

From the repository root, use the [repository toolchain](../../CONTRIBUTING.md#toolchain), native Tauri build prerequisites for your platform and cached dependencies for this crate’s lockfile. No frontend build or Tauri CLI is needed. Cargo embeds the assets directly.

```sh
node --test prototypes/document-navigation/*.test.mjs
cargo test --offline --locked --manifest-path prototypes/document-navigation/src-tauri/Cargo.toml
cargo build --offline --locked --manifest-path prototypes/document-navigation/src-tauri/Cargo.toml
```

The JavaScript tests check both triggers in simulated documents and exercise the CI runner for both cases without launching a desktop probe. They check that a replacement document generates its own marker even when the old marker is available in simulated storage. The Rust tests check selector binding and which callback and report sequences count as evidence. Neither test suite opens a WebView or demonstrates a native veto.

## Intended desktop run (separate approval)

After the build, run this only when a desktop run is authorized. Use a real desktop session. From the repository root on macOS or Linux, choose one command per authorized run:

```sh
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=same-url-reload
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=same-url-replace
```

On Windows the executable has an `.exe` suffix. If you set a custom Cargo target directory, use that directory instead. Do not interact with the app during the run. Use an external process timeout as a backstop when collecting evidence. The probe has a ten-second native watchdog that can terminate the process without the WebView or event loop responding. The probe exits directly; it does not test graceful teardown.

Exit `0` requires these events in order: one allowed navigation to the fixed entry, one load start, one load finish, one arm report, one veto of the same URL and one matching survival report. The original document generates its marker with `crypto.getRandomValues()` and keeps it in a JavaScript closure. Rust records the marker at arm time but never returns it. After the arm reply, the script calls the selected trigger and schedules a survival report from that same closure. The code never writes the marker to storage or recovers it on load. A new document must arm again with a fresh marker. A `pagehide` also disables the original closure’s survival report.

A candidate pass remains under observation for one more second. Windows may report one extra finish for the exact URL after the veto, before or after the survival report. The probe records it as `PostVetoLoadFinished`. This notification does not prove either replacement or survival. The original marker is still required. A second load start, another finish, any other duplicate or out-of-order event, `pagehide`, wrong URL, wrong marker, or unexpected exit cannot produce a pass. The native result line records the selected case, the veto flag, the accepted memory-survival flag, load-start and load-finish counts, the accepted event order and the verdict. It does not print the marker. Exit `1` means failed or incomplete evidence; exit `2` means the selector was missing, unknown or accompanied by extra arguments. Keep the output and exit code together.

## Manual Ubuntu and Windows workflow

The **Document Navigation Probe** workflow is manual. It has no push or pull-request trigger. Each dispatch builds the embedded-assets probe on Ubuntu 24.04 and Windows and runs one selected case per job. It does not start Writer’s IDE or the application-integration campaign.

The workflow file must already exist on the default branch. To test a branch with the updated workflow while the default branch still has the reload-only version, push the updated workflow to the branch first. Then dispatch the existing workflow by filename with the branch ref and explicit input. With the GitHub CLI, run this from the repository and replace `YOUR_BRANCH` with the remote branch name:

```sh
gh workflow run document_navigation.yml --ref YOUR_BRANCH -f case=same-url-replace
```

Once the choice is available in the repository’s Actions tab, open **Document Navigation Probe**, select **Run workflow**, choose the branch with the updated workflow, and select `same-url-reload` (the default) or `same-url-replace`.

Ubuntu runs the probe inside Xvfb and a D-Bus session. Windows checks for an input desktop and a WebView2 runtime before launch. A confirmed unavailable environment fails the job with `environment-unavailable` and runner exit `3`. A broken preflight or runner is a separate error. Even if the executable exits `0`, the runner requires exactly one native result for the selected case. It checks the verdict, veto and survival flags, counts, and event order. Only Windows may include the optional post-veto finish described above.

The workflow calls the runner as `node prototypes/document-navigation/run.mjs <reports> <executable> [case]`. The optional third argument is a bare case name, not a `--case` flag. Omitting it selects `same-url-reload`. The runner rejects unknown names before preflight or probe launch.

Download the `document-navigation-<case>-<os>-<run-id>-<attempt>` artifact for each job. It includes the build and invocation logs and, if the runner reached its reporting step, `result.json` with the selected case, verdict and available exit codes. A missing result is not a pass. For the first run and the Windows follow-up, see the results below.

## Limits

The portable navigation callback supplies a URL, not a frame, document or navigation ID. This probe associates the veto with the trigger only in these controlled cases. Initial callback order and delivery can vary by engine. A missing or reordered callback fails rather than being treated as platform support. The observation period is finite and does not cover redirects, popup or frame navigation, or other ways to replace a document. Nothing here changes production permissions, lifecycle behavior or platform qualification.

The crate pins the Tauri versions used in the [locked source review](../../docs/plugins/enablement-bundled-durable-review.md#locked-native-navigation-and-caller-review). Source tests and the build were run on macOS arm64. One authorized macOS desktop run of `same-url-reload` exited `0`. It recorded the native veto, the original marker report, and exactly one load start and finish. The recorded order was `Navigation`, `LoadStarted`, `LoadFinished`, `Armed`, `SameUrlVeto`, `Survived`. This result covers only the stated case on the tested macOS installation. In [run 49187439301](https://github.com/benyakirten/writers-ide/actions/runs/49187439301), the owner reported Ubuntu passed. The Windows artifact showed one start, two finishes and a veto, followed by `unexpected load finish` without an accepted survival report. The locked Windows Wry backend forwards `NavigationCompleted` without checking its success status, so the extra finish alone cannot identify a replacement. The owner reported that a later workflow run passed on both Ubuntu and Windows with the updated rule. That report has not been independently checked against the artifacts. One authorized macOS run of `same-url-replace` exited `0`. It recorded a native veto, the original marker report, and exactly one load start and finish. The order matched the macOS reload result. The replacement case has no Ubuntu or Windows runtime result.
