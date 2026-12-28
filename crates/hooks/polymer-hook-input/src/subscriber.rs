use crate::HookInput;
use parking_lot::Mutex;
use polymer_controllers::topology::InputTopology;
use polymer_ipc::{
    BlobKind, Message, WireFeedback,
    input::{InputSubscriber, InputWake},
};
use polymer_protocol::input::Feedback;
use std::{
    sync::{Arc, Weak, mpsc},
    thread,
    time::Duration,
};

pub struct ControlSender {
    sender: mpsc::Sender<(u8, Feedback)>,
    wake: Mutex<Weak<InputWake>>,
}

impl ControlSender {
    pub fn new() -> (Self, mpsc::Receiver<(u8, Feedback)>) {
        let (sender, receiver) = mpsc::channel();
        (
            Self {
                sender,
                wake: Mutex::default(),
            },
            receiver,
        )
    }

    pub fn feedback(&self, player: u8, feedback: Feedback) -> bool {
        if self.sender.send((player, feedback)).is_err() {
            return false;
        }
        self.wake
            .lock()
            .upgrade()
            .is_none_or(|wake| wake.notify().is_ok())
    }
}

pub struct Subscriber;

impl Subscriber {
    pub fn spawn(name: String, input: Arc<HookInput>, feedback: mpsc::Receiver<(u8, Feedback)>) {
        let _ = thread::Builder::new()
            .name("polymer-hook-input".to_owned())
            .spawn(move || {
                loop {
                    match InputSubscriber::connect(&name) {
                        Ok(mut subscriber) => {
                            *input.control.wake.lock() = Arc::downgrade(subscriber.waker());
                            input.set_connected(true);
                            Self::run(&mut subscriber, &input, &feedback);
                            input.set_connected(false);
                        }
                        Err(_) => thread::sleep(Duration::from_millis(100)),
                    }
                }
            });
    }

    fn run(
        subscriber: &mut InputSubscriber,
        input: &HookInput,
        feedback: &mpsc::Receiver<(u8, Feedback)>,
    ) {
        loop {
            if subscriber.drain(|event| input.receive(event)).is_err() {
                return;
            }
            while let Ok((player, value)) = feedback.try_recv() {
                let Feedback::Rumble {
                    low_frequency,
                    high_frequency,
                    duration_ms,
                } = value
                else {
                    continue;
                };
                if subscriber
                    .control
                    .send(Message::GamepadFeedback(WireFeedback {
                        player,
                        low_frequency,
                        high_frequency,
                        duration_ms,
                    }))
                    .is_err()
                {
                    return;
                }
            }
            match subscriber.wait() {
                Ok(Some(Message::Blob {
                    kind: BlobKind::Topology,
                    data: bytes,
                })) => {
                    if let Ok((value, _)) = bincode::serde::decode_from_slice::<InputTopology, _>(
                        &bytes,
                        bincode::config::standard(),
                    ) {
                        input.set_topology(value);
                    }
                }
                Err(_) => return,
                Ok(_) => {}
            }
        }
    }
}
