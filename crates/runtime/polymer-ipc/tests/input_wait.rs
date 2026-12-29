#![cfg(any(windows, target_os = "linux", target_os = "macos"))]
use polymer_ipc::{
    BlobKind, LocalSocketListener, Message, WireFeedback,
    input::{InputMessage, InputPublisher, InputSubscriber, WireDeviceConnected},
};
use std::{process::Command, time::Duration};

const PEER_ENDPOINT: &str = "POLYMER_TEST_ENDPOINT";

fn large_blob() -> Message {
    Message::Blob {
        kind: BlobKind::Topology,
        data: (0..65536).map(|i| i as u8).collect(),
    }
}

#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "requires the per-user gg.polymer.ipc broker"
)]
fn input_ring_and_feedback_cross_processes() {
    if let Ok(name) = std::env::var(PEER_ENDPOINT) {
        return input_peer(&name);
    }
    let name = format!("polymer-input-test-{}", std::process::id());
    let listener = LocalSocketListener::bind(&name).unwrap();
    let mut input = InputPublisher::new().unwrap();
    let mut clients = Vec::new();
    for _ in 0..2 {
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "input_ring_and_feedback_cross_processes",
                "--include-ignored",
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
        let (offer, wake) = input.map_offer(&hello).unwrap();
        socket.send(Message::MapOffer(offer)).unwrap();
        assert_eq!(socket.receive().unwrap(), Message::MapAccepted);
        assert_eq!(socket.receive().unwrap(), Message::StreamAccepted);
        clients.push((child, socket, wake));
    }
    for capabilities in 0..64 {
        input
            .publish(InputMessage::DeviceConnected(WireDeviceConnected {
                index: 2,
                capabilities,
            }))
            .unwrap();
    }
    for (mut child, mut socket, _wake) in clients {
        assert_eq!(
            socket.receive().unwrap(),
            Message::GamepadFeedback(WireFeedback {
                player: 2,
                low_frequency: 123,
                high_frequency: 456,
                duration_ms: 70,
            })
        );
        socket.send(large_blob()).unwrap();
        assert_eq!(socket.receive().unwrap(), large_blob());
        socket.send(Message::StreamAccepted).unwrap();
        socket.send(Message::StreamAccepted).unwrap();
        socket.shutdown().unwrap();
        assert!(child.wait().unwrap().success());
    }
    listener.close();
}

fn input_peer(name: &str) {
    let mut input = InputSubscriber::connect(name).unwrap();
    input.waker().notify().unwrap();
    assert!(input.wait().unwrap().is_none());
    input.control.send(Message::StreamAccepted).unwrap();
    let mut count = 0;
    while count < 64 {
        assert!(input.wait().unwrap().is_none());
        input
            .drain(|message| {
                let InputMessage::DeviceConnected(value) = message else {
                    panic!("unexpected input")
                };
                assert_eq!(
                    value,
                    WireDeviceConnected {
                        index: 2,
                        capabilities: count
                    }
                );
                count += 1;
            })
            .unwrap();
    }
    input
        .control
        .send(Message::GamepadFeedback(WireFeedback {
            player: 2,
            low_frequency: 123,
            high_frequency: 456,
            duration_ms: 70,
        }))
        .unwrap();
    loop {
        if let Some(message) = input.wait().unwrap() {
            assert_eq!(message, large_blob());
            break;
        }
    }
    input.control.send(large_blob()).unwrap();
    let mut received = 0;
    while let Ok(next) = input.wait() {
        if let Some(message) = next {
            assert_eq!(message, Message::StreamAccepted);
            received += 1;
        }
    }
    assert_eq!(received, 2);
}

#[cfg(feature = "input-host")]
#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "requires the per-user gg.polymer.ipc broker"
)]
fn reconnect_and_shutdown_wake_the_current_reader() {
    use polymer_ipc::input::{WireHostWheel, host::InputIpcListener};
    use polymer_protocol::input::HostInputEvent;
    let session = format!("wake-{}", std::process::id());
    let host = InputIpcListener::bind(&session).unwrap();
    let endpoint = format!("{session}-input");
    drop(InputSubscriber::connect(&endpoint).unwrap());
    let mut reader = InputSubscriber::connect(&endpoint).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        while reader.wait().is_ok() {
            reader.drain(|input| tx.send(input).unwrap()).unwrap();
        }
    });
    for vertical in [1, -1] {
        host.publish_host_action(HostInputEvent::Wheel {
            horizontal: 0,
            vertical,
        });
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            InputMessage::HostWheel(WireHostWheel {
                horizontal: 0,
                vertical
            })
        );
    }
    host.shutdown();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(5)),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
    );
    worker.join().unwrap();
}
