//! Fixture-only Windows process supervisor, not an application IPC endpoint.
//!
//! CLI: --timeout-ms N --budget-bytes N -- absolute-executable.exe literal-args...
//! Both limits are positive u64 integers. Child stdin is NUL; launcher stdin is
//! unused. The runner cancels by killing the launcher, not by closing stdin.
//! Child stdout and stderr share one pipe and are relayed as raw bytes on stdout.
//! Their combined observed bytes share one budget. Launcher stderr is reserved
//! for `WRITERS_IDE_PROCESS_LAUNCHER: <reason>\n` on failure (best effort if blocked).
//! Only child statuses 0, 1 and 2 are preserved. Every other outcome returns 125,
//! including unavailable platforms, bad arguments and incomplete tree cleanup.
//! The deadline includes output relay. Tree cleanup has a separate five-second
//! grace period. Failure diagnostics get at most 200 ms before process exit.
//! Descendants are terminated when the main child exits; successful return also
//! requires an observed job active-process count of zero. No desktop probe or
//! application-data access is implemented.
use std::{ffi::OsString, time::Duration};

const FAILURE: i32 = 125;
const MARKER: &str = "WRITERS_IDE_PROCESS_LAUNCHER:";

#[derive(Debug, PartialEq)]
struct Options {
    timeout: Duration,
    budget: u64,
    command: Vec<OsString>,
}

fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Options, &'static str> {
    let mut args = args.into_iter();
    let mut timeout = None;
    let mut budget = None;
    loop {
        match args.next().as_deref().and_then(|s| s.to_str()) {
            Some("--timeout-ms") if timeout.is_none() => {
                timeout = Some(positive(args.next())?);
            }
            Some("--budget-bytes") if budget.is_none() => {
                budget = Some(positive(args.next())?);
            }
            Some("--") => break,
            _ => return Err("usage: --timeout-ms N --budget-bytes N -- executable args..."),
        }
    }
    let command: Vec<_> = args.collect();
    if command.is_empty() || command[0].is_empty() {
        return Err("missing executable");
    }
    let timeout = Duration::from_millis(timeout.ok_or("missing --timeout-ms")?);
    if std::time::Instant::now().checked_add(timeout).is_none() {
        return Err("timeout out of range");
    }
    Ok(Options {
        timeout,
        budget: budget.ok_or("missing --budget-bytes")?,
        command,
    })
}

fn positive(value: Option<OsString>) -> Result<u64, &'static str> {
    let value = value.ok_or("missing positive integer")?;
    let text = value.to_str().ok_or("invalid positive integer")?;
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err("invalid positive integer");
    }
    text.parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or("invalid positive integer")
}

// Microsoft CRT / CommandLineToArgvW escaping, applied to UTF-16 code units.
// No lossy string conversion, shell, environment expansion or raw argument mode.
#[cfg(any(windows, test))]
fn quote(argument: &[u16]) -> Result<Vec<u16>, &'static str> {
    if argument.contains(&0) {
        return Err("NUL in argument");
    }
    let mut result = vec![34];
    let mut slashes = 0;
    for &unit in argument {
        if unit == 92 {
            slashes += 1;
        } else {
            let count = if unit == 34 { slashes * 2 + 1 } else { slashes };
            result.extend(std::iter::repeat_n(92, count));
            result.push(unit);
            slashes = 0;
        }
    }
    result.extend(std::iter::repeat_n(92, slashes * 2));
    result.push(34);
    Ok(result)
}

#[cfg(windows)]
#[path = "../process_launcher_windows.rs"]
mod windows;

fn main() {
    let result = parse(std::env::args_os().skip(1)).and_then(|options| {
        #[cfg(windows)]
        {
            windows::run(options)
        }
        #[cfg(not(windows))]
        {
            let _ = options;
            Err("unavailable: Windows only")
        }
    });
    match result {
        Ok(code) => std::process::exit(code),
        Err(reason) => {
            // Even a full, unpolled stderr pipe must not hold this supervisor alive.
            let (sent, received) = std::sync::mpsc::channel();
            let _ = std::thread::Builder::new().spawn(move || {
                use std::io::Write;
                let _ = writeln!(std::io::stderr(), "{MARKER} {reason}");
                let _ = sent.send(());
            });
            let _ = received.recv_timeout(Duration::from_millis(200));
            std::process::exit(FAILURE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_literal_command_and_both_option_orders() {
        for flags in [
            ["--timeout-ms", "100", "--budget-bytes", "99"],
            ["--budget-bytes", "99", "--timeout-ms", "100"],
        ] {
            let mut args = arguments(&flags);
            args.extend(arguments(&["--", "a program.exe", "", "--", "$HOME", "&"]));
            let options = parse(args).unwrap();
            assert_eq!(options.timeout, Duration::from_millis(100));
            assert_eq!(options.budget, 99);
            assert_eq!(
                options.command,
                arguments(&["a program.exe", "", "--", "$HOME", "&"])
            );
        }
    }

    #[test]
    fn rejects_invalid_limits_and_missing_or_duplicate_options() {
        for value in ["0", "-1", "+1", "1.0", "", "18446744073709551616"] {
            assert!(parse(arguments(&[
                "--timeout-ms",
                value,
                "--budget-bytes",
                "1",
                "--",
                "x"
            ]))
            .is_err());
            assert!(parse(arguments(&[
                "--timeout-ms",
                "1",
                "--budget-bytes",
                value,
                "--",
                "x"
            ]))
            .is_err());
        }
        for args in [
            vec![],
            vec!["--timeout-ms", "1", "--", "x"],
            vec![
                "--timeout-ms",
                "1",
                "--timeout-ms",
                "2",
                "--budget-bytes",
                "1",
                "--",
                "x",
            ],
            vec!["--timeout-ms", "1", "--budget-bytes", "1", "--"],
            vec!["--timeout-ms", "1", "--budget-bytes", "1", "--", ""],
        ] {
            assert!(parse(arguments(&args)).is_err());
        }
    }

    #[test]
    fn quotes_empty_spaces_quotes_and_trailing_backslashes() {
        for (input, expected) in [
            ("", "\"\""),
            ("a b", "\"a b\""),
            ("a\"b", "\"a\\\"b\""),
            ("a\\", "\"a\\\\\""),
            ("a\\\"b", "\"a\\\\\\\"b\""),
            ("%PATH% & !", "\"%PATH% & !\""),
        ] {
            assert_eq!(
                quote(&input.encode_utf16().collect::<Vec<_>>()).unwrap(),
                expected.encode_utf16().collect::<Vec<_>>()
            );
        }
        assert_eq!(quote(&[0xd800]).unwrap(), vec![34, 0xd800, 34]);
        assert!(quote(&[0]).is_err());
    }
}
