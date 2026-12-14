# Document navigation probe

This standalone Tauri probe asks one question: does a native veto of `location.reload()` leave the original JavaScript document alive? It uses one hidden WebView and two embedded static files. It does not start Writer’s IDE, load plugins, open manuscripts or use application data. It uses no server or external URLs. Its only IPC permission allows the named probe WebView to report evidence to Rust. The case does not run without its exact command-line selector.

## Build and test without opening a WebView

From the repository root, use the [repository toolchain](../../CONTRIBUTING.md#toolchain), native Tauri build prerequisites for your platform and cached dependencies for this crate’s lockfile. No frontend build or Tauri CLI is needed. Cargo embeds the assets directly.

```sh
node --test prototypes/document-navigation/frontend.test.mjs
cargo test --offline --locked --manifest-path prototypes/document-navigation/src-tauri/Cargo.toml
cargo build --offline --locked --manifest-path prototypes/document-navigation/src-tauri/Cargo.toml
```

The JavaScript tests run the actual probe script in simulated documents. They check that a replacement document generates its own marker even when the old marker is available in simulated storage. The Rust tests check which callback and report sequences count as evidence. Neither test suite opens a WebView or demonstrates a native veto.

## Intended desktop run (separate approval)

After the build, run this only when a desktop run is authorized. Use a real desktop session. From the repository root on macOS or Linux:

```sh
./prototypes/document-navigation/src-tauri/target/debug/document-navigation-probe --case=same-url-reload
```

On Windows the executable has an `.exe` suffix. If you set a custom Cargo target directory, use that directory instead. Do not interact with the app during the run. Use an external process timeout as a backstop when collecting evidence. The probe has a ten-second native watchdog that can terminate the process without the WebView or event loop responding. The probe exits directly; it does not test graceful teardown.

Exit `0` requires exactly this order: one allowed navigation to the fixed entry, one load start, one load finish, one arm report, one veto of the same URL and one matching survival report. The original document generates its marker with `crypto.getRandomValues()` and keeps it in a JavaScript closure. Rust records the marker at arm time but never returns it. After the arm reply, the script calls `location.reload()` and schedules a survival report from that same closure. The code never writes the marker to storage or recovers it on load. A new document must arm again with a fresh marker. A `pagehide` also disables the original closure’s survival report.

A candidate pass remains under observation for one more second. A second load, duplicate or out-of-order event, wrong URL, wrong marker, or unexpected exit cannot produce a pass. The native result line records the veto flag, the accepted memory-survival flag, load-start and load-finish counts, the accepted event order and the verdict. It does not print the marker. Exit `1` means failed or incomplete evidence; exit `2` means the exact selector was missing or wrong. Keep the output and exit code together.

## Limits

The portable navigation callback supplies a URL, not a frame, document or navigation ID. This probe associates the veto with the reload only in this controlled case. Initial callback order and delivery can vary by engine. A missing or reordered callback fails rather than being treated as platform support. The observation period is finite and does not cover redirects, popup or frame navigation, or other ways to replace a document. Nothing here changes production permissions, lifecycle behavior or platform qualification.

The crate pins the Tauri versions used in the [locked source review](../../docs/plugins/enablement-bundled-durable-review.md#locked-native-navigation-and-caller-review). Source tests and the build were run on macOS arm64. One authorized macOS desktop run of `same-url-reload` exited `0`. It recorded the native veto, the original marker report, and exactly one load start and finish. The recorded order was `Navigation`, `LoadStarted`, `LoadFinished`, `Armed`, `SameUrlVeto`, `Survived`. This result covers only the stated case on the tested macOS installation. Windows and Linux have no runtime result.
