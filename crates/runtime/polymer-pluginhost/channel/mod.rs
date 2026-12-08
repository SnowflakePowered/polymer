//! Byte channels between guest code and the plugin, and prompts from the plugin to the theme.

mod prompt;
mod requests;
pub use prompt::Prompts;
pub use requests::ChannelRequests;

use deno_core::{JsBuffer, OpState, ToJsBuffer, op2};
use deno_error::JsErrorBox;
use polymer_vfs::ChannelVolume;
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
};
use tokio::sync::{Mutex, mpsc};

static NEXT: AtomicU32 = AtomicU32::new(1);

type Messages = Rc<Mutex<mpsc::UnboundedReceiver<(u64, Vec<u8>)>>>;

#[derive(Default)]
pub(crate) struct Channels(HashMap<u32, (ChannelVolume, Messages)>);

impl Channels {
    pub(crate) fn volume(&self, id: u32) -> Option<ChannelVolume> {
        self.0.get(&id).map(|(volume, _)| volume.clone())
    }
}

#[derive(serde::Serialize)]
struct JsMessage {
    id: f64,
    data: ToJsBuffer,
}

#[op2(fast)]
fn op_channel_create(state: &mut OpState) -> u32 {
    let (sender, receiver) = mpsc::unbounded_channel();
    let volume = ChannelVolume::new(move |id, bytes| {
        let _ = sender.send((id, bytes));
    });
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    state
        .borrow_mut::<Channels>()
        .0
        .insert(id, (volume, Rc::new(Mutex::new(receiver))));
    id
}

#[op2]
#[serde]
async fn op_channel_receive(
    state: Rc<RefCell<OpState>>,
    id: u32,
) -> Result<Option<JsMessage>, JsErrorBox> {
    let messages = state
        .borrow()
        .borrow::<Channels>()
        .0
        .get(&id)
        .map(|(_, messages)| messages.clone())
        .ok_or_else(|| JsErrorBox::type_error("unknown channel"))?;
    let message = messages.lock().await.recv().await;
    Ok(message.map(|(id, bytes)| JsMessage {
        id: id as f64,
        data: bytes.into(),
    }))
}

#[op2]
fn op_channel_reply(
    state: &mut OpState,
    id: u32,
    request: f64,
    #[buffer] bytes: JsBuffer,
) -> Result<(), JsErrorBox> {
    let volume = state
        .borrow::<Channels>()
        .volume(id)
        .ok_or_else(|| JsErrorBox::type_error("unknown channel"))?;
    volume.reply(request as u64, bytes.to_vec());
    Ok(())
}

deno_core::extension!(
    polymer_channel,
    ops = [
        op_channel_create, op_channel_receive, op_channel_reply,
        requests::op_channel_request, prompt::op_channel_prompt,
    ],
    esm_entry_point = "ext:polymer_channel/00_channel.js",
    esm = [dir "channel/js", "00_channel.js"],
    state = |state| state.put(Channels::default()),
);

pub(crate) fn extension() -> deno_core::Extension {
    polymer_channel::init()
}
