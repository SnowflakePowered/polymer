#![cfg(target_os = "linux")]
use polymer_ipc::{
    BlobKind, LocalSocketListener, Message, WireFeedback,
    input::{InputMessage, InputPublisher, InputSubscriber, WireDeviceConnected},
};
use std::{
    process::Command,
    time::{Duration, Instant},
};

const PEER_ENDPOINT: &str = "POLYMER_TEST_ENDPOINT";

fn large_blob() -> Message {
    Message::Blob {
        kind: BlobKind::Topology,
        data: (0..65536).map(|i| i as u8).collect(),
    }
}

#[test]
fn input_ring_and_feedback_cross_processes() {
    if let Ok(name) = std::env::var(PEER_ENDPOINT) {
        return input_peer(&name);
    }
    let name = format!("polymer-input-test-{}", std::process::id());
    let listener = LocalSocketListener::bind(&name).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "input_ring_and_feedback_cross_processes",
            "--nocapture",
        ])
        .env(PEER_ENDPOINT, &name)
        .spawn()
        .unwrap();
    let mut socket = listener.accept().unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let Message::Hello(hello) = socket.receive().unwrap() else {
        panic!("expected input hello");
    };
    assert_eq!(hello.process_id, child.id());
    let mut input = InputPublisher::new().unwrap();
    socket
        .send(Message::MapOffer(input.map_offer(&hello).unwrap()))
        .unwrap();
    assert_eq!(socket.receive().unwrap(), Message::MapAccepted);
    input
        .publish(InputMessage::DeviceConnected(WireDeviceConnected {
            index: 2,
            capabilities: 0x1234,
        }))
        .unwrap();
    socket.send(large_blob()).unwrap();
    assert_eq!(socket.receive().unwrap(), large_blob());
    assert_eq!(
        socket.receive().unwrap(),
        Message::GamepadFeedback(WireFeedback {
            player: 2,
            low_frequency: 123,
            high_frequency: 456,
            duration_ms: 70,
        })
    );
    socket.shutdown().unwrap();
    assert!(child.wait().unwrap().success());
    listener.close();
}

fn input_peer(name: &str) {
    let mut input = InputSubscriber::connect(name).unwrap();
    input
        .control
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    assert_eq!(input.control.receive().unwrap(), large_blob());
    input.control.send(large_blob()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut connected = None;
    while connected.is_none() && Instant::now() < deadline {
        input
            .drain(|message| {
                if let InputMessage::DeviceConnected(value) = message {
                    connected = Some(value);
                }
            })
            .unwrap();
        std::thread::yield_now();
    }
    assert_eq!(
        connected,
        Some(WireDeviceConnected {
            index: 2,
            capabilities: 0x1234
        }),
        "shared input mapping did not deliver input"
    );
    input
        .control
        .send(Message::GamepadFeedback(WireFeedback {
            player: 2,
            low_frequency: 123,
            high_frequency: 456,
            duration_ms: 70,
        }))
        .unwrap();
    assert!(
        input.control.receive().is_err(),
        "host disconnect must wake the receiver"
    );
}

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
