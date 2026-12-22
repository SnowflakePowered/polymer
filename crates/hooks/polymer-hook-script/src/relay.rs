//! Carries a guest hook's traffic with the host over the session's input socket: text and choice
//! prompts for the theme, and requests on plugin channels.

use dashmap::{DashMap, DashSet};
use polymer_hook::config;
use polymer_ipc::{BlobKind, ChannelFrame, LocalSocket, Message, input::InputSubscriber};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, SystemTime},
};

const POLL: Duration = Duration::from_millis(10);

pub struct Relay {
    outgoing: mpsc::Sender<(BlobKind, Vec<u8>)>,
    inbox: Arc<Inbox>,
    next: AtomicU64,
}

#[derive(Default)]
struct Inbox {
    replies: DashMap<u64, Value>,
    channels: DashMap<u32, VecDeque<ChannelFrame>>,
    received: DashSet<u64>,
}

impl Relay {
    pub fn start() -> Self {
        let (outgoing, incoming) = mpsc::channel();
        let inbox = Arc::new(Inbox::default());
        if let Ok(session) = config::session() {
            let name = format!("{session}-input");
            let shared = inbox.clone();
            let _ = thread::Builder::new()
                .name("polymer-hook-relay".to_owned())
                .spawn(move || Self::serve(&name, &incoming, &shared));
        }
        Self {
            outgoing,
            inbox,
            next: AtomicU64::new(SystemTime::UNIX_EPOCH.elapsed().map_or(1, |elapsed| {
                u64::from(elapsed.subsec_nanos() % (1 << 19)) << 10
            })),
        }
    }

    pub fn send(&self, mut request: Value) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        request["id"] = json!(id);
        tracing::debug!("requesting dialog input: {request}");
        let _ = self
            .outgoing
            .send((BlobKind::TextInputRequest, request.to_string().into_bytes()));
        id
    }

    pub fn take(&self, id: u64) -> Option<Value> {
        self.inbox.replies.remove(&id).map(|(_, reply)| reply)
    }

    pub fn take_channel_request(&self, channel: u32) -> Option<ChannelFrame> {
        self.inbox.channels.get_mut(&channel)?.pop_front()
    }

    pub fn reply_channel(&self, frame: &ChannelFrame) {
        let _ = self.outgoing.send((BlobKind::ChannelReply, frame.encode()));
    }

    fn serve(name: &str, incoming: &mpsc::Receiver<(BlobKind, Vec<u8>)>, inbox: &Inbox) {
        let mut unsent = VecDeque::new();
        loop {
            let Ok(subscriber) = InputSubscriber::connect(name) else {
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            let mut control = subscriber.control;
            if control.set_read_timeout(Some(POLL)).is_err() {
                continue;
            }
            while Self::exchange(&mut control, incoming, &mut unsent, inbox).is_ok() {}
        }
    }

    fn exchange(
        control: &mut LocalSocket,
        incoming: &mpsc::Receiver<(BlobKind, Vec<u8>)>,
        unsent: &mut VecDeque<(BlobKind, Vec<u8>)>,
        inbox: &Inbox,
    ) -> io::Result<()> {
        unsent.extend(incoming.try_iter());
        while let Some((kind, data)) = unsent.front() {
            control.send(Message::Blob {
                kind: *kind,
                data: data.clone(),
            })?;
            unsent.pop_front();
        }
        match control.receive() {
            Ok(Message::Blob {
                kind: BlobKind::TextInputReply,
                data,
            }) => {
                if let Ok(reply) = serde_json::from_slice::<Value>(&data)
                    && let Some(id) = reply["id"].as_u64()
                {
                    inbox.replies.insert(id, reply);
                }
                Ok(())
            }
            Ok(Message::Blob {
                kind: BlobKind::ChannelRequest,
                data,
            }) => {
                if let Some(frame) = ChannelFrame::decode(&data)
                    && inbox.received.insert(frame.id)
                {
                    inbox
                        .channels
                        .entry(frame.channel)
                        .or_default()
                        .push_back(frame);
                }
                Ok(())
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                Ok(())
            }
            Err(error) => Err(error),
            Ok(_) => Ok(()),
        }
    }
}
