use dashmap::DashMap;
use deno_core::{JsBuffer, ToJsBuffer, op2};
use deno_error::JsErrorBox;
use parking_lot::Mutex;
use polymer_ipc::ChannelFrame;
use std::sync::{
    LazyLock,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::oneshot;

static OUTBOX: LazyLock<Outbox> = LazyLock::new(|| Outbox {
    frames: Mutex::new(Vec::new()),
    waiting: DashMap::new(),
    next: AtomicU64::new(1),
});

struct Outbox {
    frames: Mutex<Vec<ChannelFrame>>,
    waiting: DashMap<u64, oneshot::Sender<Vec<u8>>>,
    next: AtomicU64,
}

/// Requests that plugins send to the hook scripts attached to their channels.
pub struct ChannelRequests;

impl ChannelRequests {
    pub fn take() -> Vec<Vec<u8>> {
        std::mem::take(&mut *OUTBOX.frames.lock())
            .into_iter()
            .filter(|frame| {
                OUTBOX
                    .waiting
                    .get(&frame.id)
                    .is_some_and(|sender| !sender.is_closed())
            })
            .map(|frame| frame.encode())
            .collect()
    }

    pub fn reply(bytes: &[u8]) {
        let Some(frame) = ChannelFrame::decode(bytes) else {
            return;
        };
        if let Some((_, sender)) = OUTBOX.waiting.remove(&frame.id) {
            let _ = sender.send(frame.data);
        }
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
    OUTBOX.frames.lock().push(ChannelFrame {
        channel,
        id,
        data: bytes.to_vec(),
    });
    receiver
        .await
        .map(ToJsBuffer::from)
        .map_err(|_| JsErrorBox::generic("the channel request was abandoned"))
}
