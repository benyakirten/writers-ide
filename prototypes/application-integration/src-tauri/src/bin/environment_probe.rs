//! Fixture-only Linux runtime/display preflight. The runner invokes this with no
//! arguments and must bound subprocess execution and captured output. This probe
//! inherits the app's display/backend environment; it does not set GDK_BACKEND.
//! Success confirms library loading, version access and a GTK display connection,
//! not WebView creation or successful application campaigns. No windows are made.
use serde::Serialize;
use serde_json::{Map, Value};
use std::{ffi::OsString, io::Write};

const FAILURE: i32 = 125;
const MARKER: &str = "WRITERS_IDE_ENVIRONMENT_PROBE:";

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Unavailable {
    DesktopUnavailable,
    WebkitUnavailable,
}

#[derive(Debug, Serialize)]
struct Report {
    available: bool,
    reason: Option<Unavailable>,
    details: Map<String, Value>,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl Report {
    fn confirmed(details: Map<String, Value>) -> Self {
        Self {
            available: true,
            reason: None,
            details,
        }
    }

    fn unavailable(reason: Unavailable, details: Map<String, Value>) -> Self {
        Self {
            available: false,
            reason: Some(reason),
            details,
        }
    }
}

fn parse(args: impl IntoIterator<Item = OsString>) -> Result<(), &'static str> {
    if args.into_iter().next().is_some() {
        return Err("usage: environment_probe (no arguments)");
    }
    Ok(())
}

fn encode(report: &Report) -> Result<Vec<u8>, serde_json::Error> {
    let mut bytes = serde_json::to_vec(report)?;
    bytes.push(b'\n');
    Ok(bytes)
}

// Compile the FFI module on macOS in tests as well. This checks its libc bindings
// without loading any Linux libraries or attempting a display connection there.
#[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[path = "../environment_probe_linux.rs"]
mod linux;

fn run() -> Result<(), String> {
    parse(std::env::args_os().skip(1))?;
    #[cfg(target_os = "linux")]
    let report = linux::probe()?;
    #[cfg(not(target_os = "linux"))]
    let report = unsupported()?;
    let bytes = encode(&report).map_err(|error| format!("JSON encoding failed: {error}"))?;
    std::io::stdout()
        .lock()
        .write_all(&bytes)
        .map_err(|error| format!("stdout write failed: {error}"))
}

#[cfg(not(target_os = "linux"))]
fn unsupported() -> Result<Report, String> {
    Err("unavailable: Linux-only probe".into())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{MARKER} {error}");
        std::process::exit(FAILURE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_only_no_arguments() {
        assert!(parse(Vec::<OsString>::new()).is_ok());
        for argument in ["--help", "--??", "--", "", "probe"] {
            assert!(parse([OsString::from(argument)]).is_err());
        }
    }

    #[test]
    fn reports_exact_available_shape_and_one_json_record() {
        let report = Report::confirmed(Map::new());
        let encoded = encode(&report).unwrap();
        assert_eq!(
            encoded,
            b"{\"available\":true,\"reason\":null,\"details\":{}}\n"
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&encoded).unwrap(),
            json!({"available": true, "reason": null, "details": {}})
        );
    }

    #[test]
    fn unavailable_reasons_and_details_have_the_runner_wire_shape() {
        for (reason, expected) in [
            (Unavailable::DesktopUnavailable, "desktop-unavailable"),
            (Unavailable::WebkitUnavailable, "webkit-unavailable"),
        ] {
            let details = Map::from_iter([("diagnostic".into(), json!("quote \" newline\n"))]);
            let encoded = encode(&Report::unavailable(reason, details)).unwrap();
            let value: Value = serde_json::from_slice(&encoded).unwrap();
            assert_eq!(value["available"], false);
            assert_eq!(value["reason"], expected);
            assert!(value["details"].is_object());
            assert_eq!(value.as_object().unwrap().len(), 3);
            assert_eq!(encoded.iter().filter(|&&byte| byte == b'\n').count(), 1);
        }
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn unsupported_platform_is_an_error_not_an_unavailable_report() {
        assert!(unsupported().is_err());
    }
}
