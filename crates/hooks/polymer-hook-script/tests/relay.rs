#![cfg(any(windows, target_os = "linux", target_os = "macos"))]

use polymer_hook_script::Scripts;
use polymer_ipc::{BlobKind, ChannelFrame, LocalSocketListener, Message, input::InputPublisher};
use serde_json::Value;
use std::{path::Path, time::Duration};

#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "requires the per-user gg.polymer.ipc broker"
)]
fn channel_handler_awaits_host_prompt() {
    let session = format!("script-{}", std::process::id());
    let listener = LocalSocketListener::bind(&format!("{session}-input")).unwrap();
    let mut input = InputPublisher::new().unwrap();
    polymer_hook::config::set_session(&session);
    Scripts::run(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/relay"));
    let mut socket = listener.accept().unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let Message::Hello(hello) = socket.receive().unwrap() else {
        panic!("expected input hello");
    };
    let (offer, _wake) = input.map_offer(&hello).unwrap();
    socket.send(Message::MapOffer(offer)).unwrap();
    assert_eq!(socket.receive().unwrap(), Message::MapAccepted);
    for value in 1..=16 {
        let mut frame = ChannelFrame {
            channel: 7,
            id: u64::from(value),
            data: vec![value],
        };
        socket
            .send(Message::Blob {
                kind: BlobKind::ChannelRequest,
                data: frame.encode(),
            })
            .unwrap();
        let Message::Blob {
            kind: BlobKind::TextInputRequest,
            data,
        } = socket.receive().unwrap()
        else {
            panic!("expected a prompt");
        };
        let mut request: Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(request["value"], value);
        request["value"] = Value::from(value + 1);
        request["cancelled"] = Value::from(value == 3);
        socket
            .send(Message::Blob {
                kind: BlobKind::TextInputReply,
                data: serde_json::to_vec(&request).unwrap(),
            })
            .unwrap();
        if value == 3 {
            frame.data.clear();
        } else {
            frame.data[0] += 1;
        }
        assert_eq!(
            socket.receive().unwrap(),
            Message::Blob {
                kind: BlobKind::ChannelReply,
                data: frame.encode()
            }
        );
    }
}
