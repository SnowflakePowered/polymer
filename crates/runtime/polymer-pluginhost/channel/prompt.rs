use dashmap::DashMap;
use deno_core::op2;
use deno_error::JsErrorBox;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::sync::{
    LazyLock,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::oneshot;

/// Hook prompts use ids below this bit, so plugin prompts can share the theme's reply path.
const FIRST: u64 = 1 << 29;

static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts {
    requests: Mutex::new(Vec::new()),
    waiting: DashMap::new(),
    next: AtomicU64::new(FIRST),
});

/// Text and choice prompts that plugins send to the theme while their game runs.
pub struct Prompts {
    requests: Mutex<Vec<(u64, Value)>>,
    waiting: DashMap<u64, oneshot::Sender<Value>>,
    next: AtomicU64,
}

impl Prompts {
    pub fn take_requests() -> Vec<Vec<u8>> {
        std::mem::take(&mut *PROMPTS.requests.lock())
            .into_iter()
            .filter(|(id, _)| {
                PROMPTS
                    .waiting
                    .get(id)
                    .is_some_and(|sender| !sender.is_closed())
            })
            .map(|(_, request)| request.to_string().into_bytes())
            .collect()
    }

    pub fn reply(reply: &Value) {
        if let Some((_, sender)) = reply["id"]
            .as_u64()
            .and_then(|id| PROMPTS.waiting.remove(&id))
        {
            let _ = sender.send(reply.clone());
        }
    }
}

#[op2]
#[serde]
pub(super) async fn op_channel_prompt(
    #[serde] mut request: serde_json::Value,
) -> Result<serde_json::Value, JsErrorBox> {
    let id = FIRST | (PROMPTS.next.fetch_add(1, Ordering::Relaxed) % FIRST);
    request["id"] = json!(id);
    let (sender, receiver) = oneshot::channel();
    PROMPTS.waiting.insert(id, sender);
    PROMPTS.requests.lock().push((id, request));
    super::ChannelRequests::queued();
    receiver
        .await
        .map_err(|_| JsErrorBox::generic("the prompt was abandoned"))
}
