#[cfg(windows)]
mod game_bar;
#[cfg(windows)]
mod lifecycle;
#[cfg(windows)]
mod steam;
#[cfg(windows)]
mod watcher;

#[cfg(windows)]
fn main() {
    if let Err(error) = watcher::run() {
        eprintln!("polymer-watcher: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("polymer-watcher only runs on Windows");
    std::process::exit(1);
}
