use dashmap::DashMap;
use deno_core::{JsBuffer, ToJsBuffer, op2};
use deno_error::JsErrorBox;
use parking_lot::Mutex;
use polymer_ipc::ChannelFrame;
use std::{
    sync::{
        LazyLock, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

static OUTBOX: LazyLock<Outbox> = LazyLock::new(|| Outbox {
    frames: Mutex::new(Vec::new()),
    waiting: DashMap::new(),
    next: AtomicU64::new(1),
    wake: Mutex::new(None),
});

/// When a frame was first and last sent.
type Sent = (Instant, Instant);

struct Outbox {
    frames: Mutex<Vec<(ChannelFrame, Option<Sent>)>>,
    waiting: DashMap<u64, oneshot::Sender<Vec<u8>>>,
    next: AtomicU64,
    wake: Mutex<Option<Weak<dyn Fn() + Send + Sync>>>,
}

/// Requests that plugins send to the hook scripts attached to their channels. A request is sent
/// again until it is answered, for as long as a starting script may still be connecting, because
/// one that has not connected misses it; scripts ignore a request id they have already received.
pub struct ChannelRequests;

impl ChannelRequests {
    const RESEND: Duration = Duration::from_millis(500);
    const CONNECTING: Duration = Duration::from_secs(30);

    pub fn on_request(wake: Weak<dyn Fn() + Send + Sync>) {
        *OUTBOX.wake.lock() = Some(wake);
    }

    pub(super) fn queued() {
        let wake = OUTBOX.wake.lock().as_ref().and_then(Weak::upgrade);
        if let Some(wake) = wake {
            wake();
        }
    }

    pub fn next_resend() -> Option<Instant> {
        let now = Instant::now();
        OUTBOX
            .frames
            .lock()
            .iter()
            .filter_map(|(_, sent)| {
                let (first, last) = (*sent)?;
                let next = last + Self::RESEND;
                (next.max(now) < first + Self::CONNECTING).then_some(next)
            })
            .min()
    }

    pub fn take() -> Vec<Vec<u8>> {
        let now = Instant::now();
        let mut frames = OUTBOX.frames.lock();
        frames.retain(|(frame, _)| {
            OUTBOX
                .waiting
                .get(&frame.id)
                .is_some_and(|sender| !sender.is_closed())
        });
        frames
            .iter_mut()
            .filter(|(_, sent)| {
                sent.is_none_or(|(first, last)| {
                    now - last >= Self::RESEND && now - first < Self::CONNECTING
                })
            })
            .map(|(frame, sent)| {
                *sent = Some((sent.map_or(now, |(first, _)| first), now));
                frame.encode()
            })
            .collect()
    }

    pub fn reply(bytes: &[u8]) {
        let Some(frame) = ChannelFrame::decode(bytes) else {
            return;
        };
        if let Some((_, sender)) = OUTBOX.waiting.remove(&frame.id) {
            let _ = sender.send(frame.data);
        }
        OUTBOX
            .frames
            .lock()
            .retain(|(pending, _)| pending.id != frame.id);
    }
}

#[op2]
#[serde]
pub(super) async fn op_channel_request(
    channel: u32,
    #[buffer] bytes: JsBuffer,
) -> Result<ToJsBuffer, JsErrorBox> {
    let id = OUTBOX.next.fetch_add(1, Ordering::Relaxed);
    let (sender, receiver) = oneshot::channel();
    OUTBOX.waiting.insert(id, sender);
    OUTBOX.frames.lock().push((
        ChannelFrame {
            channel,
            id,
            data: bytes.to_vec(),
        },
        None,
    ));
    ChannelRequests::queued();
    receiver
        .await
        .map(ToJsBuffer::from)
        .map_err(|_| JsErrorBox::generic("the channel request was abandoned"))
}
