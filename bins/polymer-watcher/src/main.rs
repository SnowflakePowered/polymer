#[cfg(target_os = "linux")]
mod bluez;
#[cfg(windows)]
mod game_bar;
#[cfg(any(windows, target_os = "linux"))]
mod lifecycle;
#[cfg(windows)]
mod steam;
#[cfg(any(windows, target_os = "linux"))]
mod watcher;

#[cfg(any(windows, target_os = "linux"))]
fn main() {
    if let Err(error) = watcher::run() {
        eprintln!("polymer-watcher: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {
    eprintln!("polymer-watcher only runs on Windows and Linux");
    std::process::exit(1);
}
