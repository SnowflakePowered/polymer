#[cfg(target_os = "macos")]
mod launcher;

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    launcher::Launcher::new()?.run(std::env::args_os().skip(1))
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("polymer-macos only runs on macOS");
    std::process::exit(1);
}
