//! BLE GATT transports: the operating-system-owned radio, or Polymer's own LE
//! host on a controller it holds.

mod gatt;
mod hci;

use std::time::Duration;

use async_trait::async_trait;

pub use gatt::{
    BleDevice, BleGatt, GattNotification, GattNotificationReceiver, GattProfile,
    default_adapter_address, scan, stop_scan,
};
pub use hci::{HciGatt, HciLe};

use crate::{DeviceAddr, Result, Transport};

#[async_trait]
pub trait BleCentral: Send + Sync {
    async fn scan(&self, duration: Duration) -> Result<Vec<BleDevice>>;
    async fn stop_scan(&self) -> Result<()>;
    async fn local_address(&self) -> Result<DeviceAddr>;
    fn gatt(&self, profile: GattProfile) -> Box<dyn Transport>;
}

pub struct OsBle(pub usize);

#[async_trait]
impl BleCentral for OsBle {
    async fn scan(&self, duration: Duration) -> Result<Vec<BleDevice>> {
        scan(self.0, duration).await
    }

    async fn stop_scan(&self) -> Result<()> {
        stop_scan(self.0).await
    }

    async fn local_address(&self) -> Result<DeviceAddr> {
        default_adapter_address().await
    }

    fn gatt(&self, profile: GattProfile) -> Box<dyn Transport> {
        Box::new(BleGatt::new(self.0, profile))
    }
}
