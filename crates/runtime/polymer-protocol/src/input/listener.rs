use super::{DeviceDescriptor, DeviceId, DeviceState, Feedback, HostInputEvent, PlayerIndex};
use std::{borrow::Cow, io, sync::Arc};

pub enum InputEvent<'a> {
    Connected {
        index: Option<PlayerIndex>,
        device: &'a DeviceDescriptor,
    },
    Disconnected {
        index: Option<PlayerIndex>,
        device: &'a DeviceId,
    },
    Assigned {
        device: &'a DeviceId,
        from: Option<PlayerIndex>,
        to: Option<PlayerIndex>,
    },
    State {
        index: PlayerIndex,
        sequence: u32,
        device: &'a DeviceId,
        state: &'a DeviceState,
    },
    RawHid {
        index: PlayerIndex,
        device: &'a DeviceId,
        report: &'a [u8],
    },
}

pub trait InputListener: Send + Sync + 'static {
    fn on_input(&self, event: InputEvent<'_>);

    fn wants_raw_hid(&self, _device: &DeviceDescriptor) -> bool {
        false
    }
}

pub trait HostInputListener: Send + Sync + 'static {
    fn on_host_input(&self, event: &HostInputEvent);
}

pub trait RawHidFilter: Send + Sync {
    fn filter_input(&self, report: &mut [u8], capture: bool);
    fn filter_output<'a>(&self, report: &'a [u8], capture: bool) -> Cow<'a, [u8]>;
}

pub trait InputSubscription: Send + Sync {
    fn prioritize_feedback(&self);
    fn devices(&self) -> Vec<(Option<PlayerIndex>, DeviceDescriptor)>;
    fn state(&self, index: PlayerIndex) -> Option<DeviceState>;
    fn publish_host(&self, event: HostInputEvent);
    fn feedback(&self, index: PlayerIndex, feedback: Feedback) -> io::Result<()>;
    fn send_raw_hid(&self, index: PlayerIndex, report: &[u8]) -> io::Result<()>;
    fn set_raw_hid_capture(&self, index: PlayerIndex, enabled: bool) -> io::Result<()>;
    fn raw_hid_filter(&self, index: PlayerIndex) -> Option<Arc<dyn RawHidFilter>>;
}

pub trait InputSource {
    fn subscribe(&self, listener: Arc<dyn InputListener>) -> Arc<dyn InputSubscription>;
    fn subscribe_host(&self, listener: Arc<dyn HostInputListener>) -> Box<dyn Send + Sync>;
    fn device_snapshots(&self) -> Vec<(Option<PlayerIndex>, DeviceDescriptor, DeviceState, bool)>;
}
