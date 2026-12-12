fn main() {
    let lifecycle = std::env::args().any(|argument| argument == "--lifecycle-variant");
    if lifecycle {
        if let Err(error) = application_integration_fixture::lifecycle_fixture::run() {
            eprintln!("Lifecycle fixture: {error}");
            std::process::exit(1);
        }
        return;
    }
    application_integration_fixture::campaign::run();
}
