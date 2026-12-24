use std::{env, path::Path, process::ExitCode};

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let [backend, root, commands @ ..] = arguments.as_slice() else {
        eprintln!("usage: git-backend-trial BACKEND SAMPLE COMMAND [ARGS]");
        return ExitCode::FAILURE;
    };
    match git_backend_trial::compare(backend, Path::new(root), commands) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
