//! Bounded stdin/stdout parity harness, not an application command.
use application_integration_fixture::enablement_planner;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{self, Read, Write};

const INPUT_CAP: usize = 8 * 1024 * 1024;
const OUTPUT_CAP: usize = 1024 * 1024 + 128;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    snapshot: Value,
    request: Value,
}

struct Output {
    bytes: Vec<u8>,
}
impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > OUTPUT_CAP.saturating_sub(self.bytes.len()) {
            return Err(io::Error::other("encoded-limit"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn run() -> Result<Value, &'static str> {
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(INPUT_CAP as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "input-io")?;
    if bytes.len() > INPUT_CAP {
        return Err("encoded-limit");
    }
    let input: Input = serde_json::from_slice(&bytes).map_err(|_| "invalid-envelope")?;
    let preview = enablement_planner::preview(&input.snapshot, &input.request)
        .map_err(|_| "invalid-enablement-input")?;
    Ok(json!({"ok":true,"preview":preview}))
}

fn main() {
    let result = run().unwrap_or_else(|code| json!({"ok":false,"error":{"code":code}}));
    let mut output = Output { bytes: Vec::new() };
    if serde_json::to_writer(&mut output, &result).is_err() {
        output.bytes = b"{\"ok\":false,\"error\":{\"code\":\"encoded-limit\"}}".to_vec();
    }
    output.bytes.push(b'\n');
    if io::stdout().lock().write_all(&output.bytes).is_err() {
        std::process::exit(1);
    }
}
