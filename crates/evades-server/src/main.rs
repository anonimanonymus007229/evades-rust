fn main() {
    if let Err(error) = evades_server::run() {
        eprintln!("evades-server: {error}");
        std::process::exit(1);
    }
}
