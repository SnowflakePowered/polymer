//! Carries a guest hook's traffic with the host over the session's input socket: text and choice
//! prompts for the theme, and requests on plugin channels.

use crate::engine::Wake;
use dashmap::{DashMap, DashSet};
use polymer_hook::config;
use polymer_ipc::{BlobKind, ChannelFrame, LocalSocket, Message, input::InputSubscriber};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, SystemTime},
};

enum Outgoing {
    Connected(LocalSocket),
    Blob(BlobKind, Vec<u8>),
}

struct Mailbox {
    sender: mpsc::Sender<ChannelFrame>,
    receiver: Mutex<mpsc::Receiver<ChannelFrame>>,
}

impl Default for Mailbox {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            sender,
            receiver: Mutex::new(receiver),
        }
    }
}

pub struct Relay {
    outgoing: mpsc::Sender<Outgoing>,
    inbox: Arc<Inbox>,
    next: AtomicU64,
}

#[derive(Default)]
struct Inbox {
    replies: DashMap<u64, (Arc<Wake>, Option<Value>)>,
    channels: DashMap<u32, Arc<Mailbox>>,
    received: DashSet<u64>,
}

impl Relay {
    pub fn start() -> Self {
        let (outgoing, incoming) = mpsc::channel();
        let inbox = Arc::new(Inbox::default());
        if let Ok(session) = config::session() {
            let name = format!("{session}-input");
            let shared = inbox.clone();
            let writer = outgoing.clone();
            let _ = thread::Builder::new()
                .name("polymer-hook-writer".to_owned())
                .spawn(move || Self::write(incoming));
            let _ = thread::Builder::new()
                .name("polymer-hook-relay".to_owned())
                .spawn(move || Self::serve(&name, &writer, &shared));
        }
        Self {
            outgoing,
            inbox,
            next: AtomicU64::new(SystemTime::UNIX_EPOCH.elapsed().map_or(1, |elapsed| {
                u64::from(elapsed.subsec_nanos() % (1 << 19)) << 10
            })),
        }
    }

    pub fn send(&self, mut request: Value, wake: Arc<Wake>) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.inbox.replies.insert(id, (wake, None));
        request["id"] = json!(id);
        tracing::debug!("requesting dialog input: {request}");
        let _ = self.outgoing.send(Outgoing::Blob(
            BlobKind::TextInputRequest,
            request.to_string().into_bytes(),
        ));
        id
    }

    pub fn take(&self, id: u64) -> Option<Value> {
        self.inbox
            .replies
            .remove_if(&id, |_, (_, reply)| reply.is_some())
            .and_then(|(_, (_, reply))| reply)
    }

    pub fn receive_channel(&self, channel: u32) -> Option<ChannelFrame> {
        let mailbox = self.inbox.channels.entry(channel).or_default().clone();
        mailbox.receiver.lock().unwrap().recv().ok()
    }

    pub fn reply_channel(&self, frame: &ChannelFrame) {
        let _ = self
            .outgoing
            .send(Outgoing::Blob(BlobKind::ChannelReply, frame.encode()));
    }

    fn serve(name: &str, writer: &mpsc::Sender<Outgoing>, inbox: &Inbox) {
        loop {
            let Ok(subscriber) = InputSubscriber::connect(name) else {
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            let mut control = subscriber.control;
            let Ok(socket) = control.try_clone() else {
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            if writer.send(Outgoing::Connected(socket)).is_err() {
                return;
            }
            while let Ok(message) = control.receive() {
                inbox.deliver(message);
            }
            let _ = control.shutdown();
        }
    }

    fn write(incoming: mpsc::Receiver<Outgoing>) {
        let mut unsent = VecDeque::new();
        let mut socket = None;
        for event in incoming {
            match event {
                Outgoing::Connected(control) => socket = Some(control),
                Outgoing::Blob(kind, data) => unsent.push_back((kind, data)),
            }
            let Some(control) = socket.as_mut() else {
                continue;
            };
            while let Some((kind, data)) = unsent.front() {
                if control
                    .send(Message::Blob {
                        kind: *kind,
                        data: data.clone(),
                    })
                    .is_err()
                {
                    let _ = control.shutdown();
                    socket = None;
                    break;
                }
                unsent.pop_front();
            }
        }
    }
}

impl Inbox {
    fn deliver(&self, message: Message) {
        let Message::Blob { kind, data } = message else {
            return;
        };
        match kind {
            BlobKind::TextInputReply => {
                if let Ok(reply) = serde_json::from_slice::<Value>(&data)
                    && let Some(id) = reply["id"].as_u64()
                    && let Some(mut pending) = self.replies.get_mut(&id)
                {
                    pending.1 = Some(reply);
                    pending.0.notify();
                }
            }
            BlobKind::ChannelRequest => {
                if let Some(frame) = ChannelFrame::decode(&data)
                    && self.received.insert(frame.id)
                {
                    let _ = self
                        .channels
                        .entry(frame.channel)
                        .or_default()
                        .sender
                        .send(frame);
                }
            }
            _ => {}
        }
    }
}
