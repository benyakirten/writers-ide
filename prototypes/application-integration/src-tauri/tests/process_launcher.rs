//! Real Windows subprocess tests. All files live in owned disposable test directories.
#![cfg(windows)]
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
};

const LAUNCHER: &str = env!("CARGO_BIN_EXE_process_launcher");
const MARKER: &str = "WRITERS_IDE_PROCESS_LAUNCHER:";

fn command(root: &Path, mode: &str, timeout: u64, budget: u64) -> Command {
    let mut command = Command::new(LAUNCHER);
    command
        .args([
            "--timeout-ms",
            &timeout.to_string(),
            "--budget-bytes",
            &budget.to_string(),
            "--",
        ])
        .arg(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "fixture_child", "--nocapture"])
        .env("LAUNCHER_TEST_ROOT", root)
        .env("LAUNCHER_TEST_MODE", mode)
        .env("LAUNCHER_TEST_DEPTH", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn wait(child: &mut Child, limit: Duration) -> std::process::ExitStatus {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("subprocess exceeded test deadline");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn marker(child: &mut Child) -> String {
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    stderr
}

struct Process(windows_sys::Win32::Foundation::HANDLE);
impl Drop for Process {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn tree(root: &Path) -> Vec<Process> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut result = Vec::new();
    for depth in 0..3 {
        let path = root.join(format!("pid-{depth}"));
        loop {
            if let Ok(text) = fs::read_to_string(&path) {
                if let Ok(pid) = text.parse::<u32>() {
                    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
                    assert!(
                        !handle.is_null(),
                        "test process exited before handle acquisition"
                    );
                    result.push(Process(handle));
                    break;
                }
            }
            assert!(Instant::now() < deadline, "missing test descendant");
            thread::sleep(Duration::from_millis(10));
        }
    }
    result
}

fn assert_dead(processes: &[Process]) {
    for process in processes {
        assert_eq!(
            unsafe { WaitForSingleObject(process.0, 5000) },
            WAIT_OBJECT_0
        );
    }
}

#[test]
fn preserves_zero_one_two_and_raw_combined_output() {
    let root = tempfile::tempdir().unwrap();
    for exit in 0..=2 {
        let mut child = command(root.path(), "exit", 10000, 65536)
            .env("LAUNCHER_TEST_EXIT", exit.to_string())
            .spawn()
            .unwrap();
        assert_eq!(wait(&mut child, Duration::from_secs(15)).code(), Some(exit));
        assert!(!marker(&mut child).contains(MARKER));
        let mut bytes = Vec::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert!(bytes.windows(4).any(|b| b == [0, 255, 128, 10]));
        assert!(bytes.windows(6).any(|b| b == b"stderr"));
    }
}

#[test]
fn kills_child_and_grandchild_on_main_exit_and_timeout() {
    for mode in ["tree-exit", "tree-wait"] {
        let root = tempfile::tempdir().unwrap();
        let mut child = command(root.path(), mode, 15000, 65536).spawn().unwrap();
        let processes = tree(root.path());
        if mode == "tree-exit" {
            fs::write(root.path().join("exit"), b"go").unwrap();
        }
        let status = wait(&mut child, Duration::from_secs(22));
        assert_dead(&processes);
        assert_eq!(
            status.code(),
            Some(if mode == "tree-exit" { 0 } else { 125 })
        );
        let stderr = marker(&mut child);
        assert_eq!(stderr.contains(MARKER), mode == "tree-wait");
    }
}

#[test]
fn runner_killing_launcher_closes_job_and_kills_tree() {
    let root = tempfile::tempdir().unwrap();
    let mut child = command(root.path(), "tree-wait", 30000, 65536)
        .spawn()
        .unwrap();
    let processes = tree(root.path());
    child.kill().unwrap();
    wait(&mut child, Duration::from_secs(10));
    assert_dead(&processes);
}

#[test]
fn node_killing_launcher_closes_job_and_kills_tree() {
    let root = tempfile::tempdir().unwrap();
    // No shell. Node owns and kills its direct launcher child, as the runner does.
    let script = r#"
const {spawn} = require('node:child_process');
const child = spawn(process.argv[1], ['--timeout-ms','30000','--budget-bytes','65536','--',process.argv[2],'--ignored','--exact','fixture_child','--nocapture'], {stdio:['ignore','ignore','ignore']});
child.on('error', () => process.exit(3));
process.stdin.once('data', () => child.kill());
child.on('exit', () => process.exit(0));
"#;
    let mut node = Command::new("node")
        .args(["-e", script, LAUNCHER])
        .arg(std::env::current_exe().unwrap())
        .env("LAUNCHER_TEST_ROOT", root.path())
        .env("LAUNCHER_TEST_MODE", "tree-wait")
        .env("LAUNCHER_TEST_DEPTH", "0")
        .stdin(Stdio::piped())
        .spawn()
        .expect("Node is required for the runner lifetime regression");
    let processes = tree(root.path());
    node.stdin.take().unwrap().write_all(b"kill").unwrap();
    assert!(wait(&mut node, Duration::from_secs(10)).success());
    assert_dead(&processes);
}

#[test]
fn unpolled_inherited_pipes_cannot_block_deadline() {
    let root = tempfile::tempdir().unwrap();
    let mut child = command(root.path(), "flood", 1500, u64::MAX)
        .spawn()
        .unwrap();
    // Deliberately read neither launcher output pipe until it has exited.
    assert_eq!(wait(&mut child, Duration::from_secs(9)).code(), Some(125));
    assert!(marker(&mut child).contains("deadline exceeded"));
}

#[test]
fn output_overflow_and_launch_errors_are_reserved_failures() {
    let root = tempfile::tempdir().unwrap();
    let mut child = command(root.path(), "flood", 10000, 64).spawn().unwrap();
    assert_eq!(wait(&mut child, Duration::from_secs(16)).code(), Some(125));
    assert!(marker(&mut child).contains("output budget exceeded"));
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    assert!(bytes.len() <= 64);
    let output = Command::new(LAUNCHER)
        .args(["--timeout-ms", "1000", "--budget-bytes", "1", "--"])
        .arg(root.path().join("not-present.exe"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(125));
    assert!(String::from_utf8_lossy(&output.stderr).contains(MARKER));
}

#[test]
#[ignore = "subprocess helper; launched only inside disposable test roots"]
fn fixture_child() {
    let root = std::path::PathBuf::from(std::env::var_os("LAUNCHER_TEST_ROOT").unwrap());
    let mode = std::env::var("LAUNCHER_TEST_MODE").unwrap();
    let depth: u32 = std::env::var("LAUNCHER_TEST_DEPTH")
        .unwrap()
        .parse()
        .unwrap();
    fs::write(
        root.join(format!("pid-{depth}")),
        std::process::id().to_string(),
    )
    .unwrap();
    match mode.as_str() {
        "exit" => {
            assert_eq!(std::io::stdin().read(&mut [0_u8; 1]).unwrap(), 0);
            std::io::stdout().write_all(&[0, 255, 128, 10]).unwrap();
            std::io::stderr().write_all(b"stderr").unwrap();
            let code = std::env::var("LAUNCHER_TEST_EXIT")
                .unwrap()
                .parse()
                .unwrap();
            std::process::exit(code);
        }
        "flood" => loop {
            std::io::stdout().write_all(&[b'x'; 8192]).unwrap();
        },
        "tree-exit" | "tree-wait" => {
            if depth < 2 {
                // The launcher must terminate this tree after the main process exits.
                #[allow(clippy::zombie_processes)]
                let _descendant = Command::new(std::env::current_exe().unwrap())
                    .args(["--ignored", "--exact", "fixture_child", "--nocapture"])
                    .env("LAUNCHER_TEST_DEPTH", (depth + 1).to_string())
                    .spawn()
                    .unwrap();
            }
            loop {
                if depth == 0 && mode == "tree-exit" && root.join("exit").exists() {
                    std::process::exit(0);
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        _ => panic!("unknown test mode"),
    }
}
