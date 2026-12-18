#[cfg(windows)]
mod injector;

#[cfg(windows)]
fn main() {
    use clap::Parser;
    tracing_subscriber::fmt::init();
    if let Err(error) = injector::run(injector::Options::parse()) {
        tracing::error!("polymer-injector: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("polymer-injector only runs on Windows");
    std::process::exit(1);
}
