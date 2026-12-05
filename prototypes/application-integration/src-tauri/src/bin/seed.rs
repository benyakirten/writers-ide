fn main() {
    if let Err(error) = application_integration_fixture::seed_fixture() {
        eprintln!("seed refused: {error}");
        std::process::exit(1);
    }
}
