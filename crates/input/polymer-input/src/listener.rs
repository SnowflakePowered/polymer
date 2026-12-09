use crate::{
    Calibration, CalibrationCapture, CalibrationKind, DeviceDescriptor, DeviceId, DeviceState,
    Feedback, HdRumbleFormat, HdRumbleSink, HostInputEvent, HostInputListener, HubError, InputHub,
    InputListener, InputSource, InputSubscription, PlayerIndex, RawControls, RawHidFilter,
};
use std::{io, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ListenerId(pub(crate) u64);

pub struct ListenerHandle {
    pub(crate) hub: InputHub,
    pub(crate) id: ListenerId,
    pub(crate) attached: bool,
}

impl ListenerHandle {
    pub fn id(&self) -> ListenerId {
        self.id
    }

    pub fn devices(&self) -> Vec<(Option<PlayerIndex>, DeviceDescriptor)> {
        self.hub.devices()
    }

    pub fn hub(&self) -> &InputHub {
        &self.hub
    }

    pub fn state(&self, index: PlayerIndex) -> Option<DeviceState> {
        self.hub.state(index)
    }

    pub fn raw_controls(&self, index: PlayerIndex) -> Option<RawControls> {
        self.state(index).map(Into::into)
    }

    pub fn feedback(&self, index: PlayerIndex, feedback: Feedback) -> Result<(), HubError> {
        self.hub.feedback(self.id, index, feedback)
    }

    pub fn open_hd_rumble(
        &self,
        index: PlayerIndex,
        format: HdRumbleFormat,
    ) -> Result<Box<dyn HdRumbleSink>, HubError> {
        self.hub.open_hd_rumble(self.id, index, format)
    }

    pub fn send_raw_hid(&self, index: PlayerIndex, report: &[u8]) -> Result<(), HubError> {
        self.hub.send_raw_hid(index, report)
    }

    pub fn set_raw_hid_capture(&self, index: PlayerIndex, enabled: bool) -> Result<(), HubError> {
        self.hub.set_raw_hid_capture(index, enabled)
    }

    pub fn calibration(&self, device: &DeviceId) -> Calibration {
        self.hub.calibration(device)
    }

    pub fn calibrate(&self, device: &DeviceId, calibration: &Calibration) -> Result<(), HubError> {
        self.hub.calibrate(device, calibration)
    }

    pub fn reset_calibration(&self, device: &DeviceId) -> Result<(), HubError> {
        self.hub.reset_calibration(device)
    }

    pub fn begin_calibration(
        &self,
        device: &DeviceId,
        kind: CalibrationKind,
    ) -> Result<CalibrationCapture, HubError> {
        self.hub.begin_calibration(device, kind)
    }

    pub fn detach(mut self) {
        self.hub.remove_listener(self.id);
        self.attached = false;
    }
}

impl InputSubscription for ListenerHandle {
    fn prioritize_feedback(&self) {
        self.hub.set_feedback_priority(Some(self.id));
    }

    fn devices(&self) -> Vec<(Option<PlayerIndex>, DeviceDescriptor)> {
        self.hub.devices()
    }

    fn state(&self, index: PlayerIndex) -> Option<DeviceState> {
        self.hub.state(index)
    }

    fn publish_host(&self, event: HostInputEvent) {
        self.hub.publish_host(event);
    }

    fn feedback(&self, index: PlayerIndex, feedback: Feedback) -> io::Result<()> {
        self.hub
            .feedback(self.id, index, feedback)
            .map_err(io::Error::other)
    }

    fn send_raw_hid(&self, index: PlayerIndex, report: &[u8]) -> io::Result<()> {
        self.hub
            .send_raw_hid(index, report)
            .map_err(io::Error::other)
    }

    fn set_raw_hid_capture(&self, index: PlayerIndex, enabled: bool) -> io::Result<()> {
        self.hub
            .set_raw_hid_capture(index, enabled)
            .map_err(io::Error::other)
    }

    fn raw_hid_filter(&self, index: PlayerIndex) -> Option<Arc<dyn RawHidFilter>> {
        self.hub.raw_hid_filter(index)
    }
}

impl InputSource for InputHub {
    fn subscribe(&self, listener: Arc<dyn InputListener>) -> Arc<dyn InputSubscription> {
        Arc::new(self.add_listener(listener))
    }

    fn subscribe_host(&self, listener: Arc<dyn HostInputListener>) -> Box<dyn Send + Sync> {
        Box::new(self.add_host_listener(listener))
    }

    fn device_snapshots(&self) -> Vec<(Option<PlayerIndex>, DeviceDescriptor, DeviceState, bool)> {
        Self::device_snapshots(self)
    }
}

impl Drop for ListenerHandle {
    fn drop(&mut self) {
        if self.attached {
            self.hub.remove_listener(self.id);
        }
    }
}

pub struct HostListenerHandle {
    pub(crate) hub: InputHub,
    pub(crate) id: ListenerId,
    pub(crate) attached: bool,
}

impl HostListenerHandle {
    pub fn detach(mut self) {
        self.hub.remove_host_listener(self.id);
        self.attached = false;
    }
}

impl Drop for HostListenerHandle {
    fn drop(&mut self) {
        if self.attached {
            self.hub.remove_host_listener(self.id);
        }
    }
}

pub(crate) type Listener = Arc<dyn InputListener>;
pub(crate) type HostListener = Arc<dyn HostInputListener>;
