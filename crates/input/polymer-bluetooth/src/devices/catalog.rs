use std::sync::Arc;

use super::{
    ControllerDevice,
    generic::GenericHidController,
    nintendo::{switch::SwitchDevice, switch2::Switch2Device, wiimote::WiimoteDevice},
    sony::{DualSense, DualShock3, DualShock4, UnknownSonyController},
};

pub(super) fn controllers() -> Vec<Arc<dyn ControllerDevice>> {
    let nintendo = SwitchDevice::ALL
        .into_iter()
        .map(|device| Arc::new(device) as Arc<dyn ControllerDevice>)
        .chain(
            WiimoteDevice::ALL
                .into_iter()
                .map(|device| Arc::new(device) as Arc<dyn ControllerDevice>),
        )
        .chain(
            Switch2Device::ALL
                .into_iter()
                .map(|device| Arc::new(device) as Arc<dyn ControllerDevice>),
        );
    let others: [Arc<dyn ControllerDevice>; 5] = [
        Arc::new(DualShock3),
        Arc::new(DualShock4),
        Arc::new(DualSense),
        Arc::new(UnknownSonyController),
        Arc::new(GenericHidController),
    ];
    nintendo.chain(others).collect()
}
