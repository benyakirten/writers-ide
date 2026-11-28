//! Exercise the real CLI without starting the fixture application or a WebView.
use std::{
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const PROBE: &str = env!("CARGO_BIN_EXE_environment_probe");
const MARKER: &str = "WRITERS_IDE_ENVIRONMENT_PROBE:";

fn execute(command: &mut Command) -> Output {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("environment probe exceeded test deadline");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn unknown_arguments_fail_without_an_unavailable_report() {
    for argument in ["--??", "--help", "--", ""] {
        let output = execute(Command::new(PROBE).arg(argument));
        assert_eq!(output.status.code(), Some(125));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).starts_with(MARKER));
    }
}

#[cfg(not(target_os = "linux"))]
#[test]
fn non_linux_stub_fails_instead_of_classifying_the_environment() {
    let output = execute(&mut Command::new(PROBE));
    assert_eq!(output.status.code(), Some(125));
    assert!(output.stdout.is_empty());
    assert_eq!(
        output.stderr,
        b"WRITERS_IDE_ENVIRONMENT_PROBE: unavailable: Linux-only probe\n"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn nonempty_but_invalid_display_is_not_accepted() {
    let output = execute(
        Command::new(PROBE)
            .env("GDK_BACKEND", "x11")
            // Invalid X11 syntax cannot resolve to a real local/remote display.
            .env("DISPLAY", "writers-ide-invalid-display")
            .env_remove("WAYLAND_DISPLAY"),
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["available"], false);
    assert!(report["details"].is_object());
    match report["reason"].as_str().unwrap() {
        "desktop-unavailable" => assert_eq!(report["details"]["gtkInitCheck"], false),
        "webkit-unavailable" => assert_eq!(report["details"]["stage"], "dlopen"),
        other => panic!("unexpected reason: {other}"),
    }
}
