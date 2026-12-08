//! Sends text and choice prompts from a guest hook to the Polymer theme and waits for the answer.

use dashmap::DashMap;
use polymer_hook::config;
use polymer_ipc::{BlobKind, LocalSocket, Message, input::InputSubscriber};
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
    outgoing: mpsc::Sender<Vec<u8>>,
    replies: Arc<DashMap<u64, Value>>,
    next: AtomicU64,
}

impl Relay {
    pub fn start() -> Self {
        let (outgoing, incoming) = mpsc::channel();
        let replies = Arc::new(DashMap::new());
        if let Ok(session) = config::session() {
            let name = format!("{session}-input");
            let shared = replies.clone();
            let _ = thread::Builder::new()
                .name("polymer-hook-prompt".to_owned())
                .spawn(move || Self::serve(&name, &incoming, &shared));
        }
        Self {
            outgoing,
            replies,
            next: AtomicU64::new(
                SystemTime::UNIX_EPOCH
                    .elapsed()
                    .map_or(1, |elapsed| u64::from(elapsed.subsec_nanos() % (1 << 19)) << 10),
            ),
        }
    }

    pub fn send(&self, mut request: Value) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        request["id"] = json!(id);
        tracing::debug!("requesting dialog input: {request}");
        let _ = self.outgoing.send(request.to_string().into_bytes());
        id
    }

    pub fn take(&self, id: u64) -> Option<Value> {
        self.replies.remove(&id).map(|(_, reply)| reply)
    }

    fn serve(name: &str, incoming: &mpsc::Receiver<Vec<u8>>, replies: &DashMap<u64, Value>) {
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
            while Self::exchange(&mut control, incoming, &mut unsent, replies).is_ok() {}
        }
    }

    fn exchange(
        control: &mut LocalSocket,
        incoming: &mpsc::Receiver<Vec<u8>>,
        unsent: &mut VecDeque<Vec<u8>>,
        replies: &DashMap<u64, Value>,
    ) -> io::Result<()> {
        unsent.extend(incoming.try_iter());
        while let Some(data) = unsent.front() {
            control.send(Message::Blob {
                kind: BlobKind::TextInputRequest,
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
                    replies.insert(id, reply);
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
