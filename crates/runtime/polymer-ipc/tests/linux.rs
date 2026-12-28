#![cfg(target_os = "linux")]
use polymer_ipc::LocalSocketListener;
use std::time::Duration;

#[test]
fn listener_close_releases_name_and_wakes_accept() {
    let name = format!("polymer-listener-test-{}", std::process::id());
    let listener = LocalSocketListener::bind(&name).unwrap();
    assert!(
        matches!(LocalSocketListener::bind(&name), Err(error) if error.kind() == std::io::ErrorKind::AddrInUse)
    );
    let waiting = listener.clone();
    let worker = std::thread::spawn(move || waiting.accept().map(drop));
    std::thread::sleep(Duration::from_millis(100));
    listener.close();
    assert!(worker.join().unwrap().is_err());
    LocalSocketListener::bind(&name).unwrap().close();
}
