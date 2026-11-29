use std::io::Write;

fn main() {
    if std::env::args_os().len() != 1 {
        eprintln!("manifest-runtime-fixture accepts no package paths or arguments");
        std::process::exit(2);
    }
    match manifest_runtime_fixture::generate() {
        Ok(bytes) => {
            if let Err(error) = std::io::stdout().lock().write_all(&bytes) {
                eprintln!("fixture output failed: {error}");
                std::process::exit(1);
            }
        }
        Err(error) => {
            eprintln!("fixture generation failed: {error}");
            std::process::exit(1);
        }
    }
}
