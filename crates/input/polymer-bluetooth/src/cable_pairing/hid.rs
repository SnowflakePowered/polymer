use hidapi::{BusType, HidApi, HidDevice};
use std::sync::{OnceLock, mpsc};

use super::CableDeviceIdentity;
use crate::{Error, Result, devices::ProfileId};

/// Only feature transfers used by cable provisioning; never reads USB input.
pub(super) trait UsbFeatureReports {
    fn get_feature(&mut self, report: &mut [u8]) -> Result<usize>;
    fn set_feature(&mut self, report: &[u8]) -> Result<()>;
}

pub(super) struct CableHid(HidDevice);

type HidJob = Box<dyn FnOnce() + Send>;

static HID_THREAD: OnceLock<mpsc::Sender<HidJob>> = OnceLock::new();

impl CableHid {
    async fn run<T: Send + 'static>(job: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        HID_THREAD
            .get_or_init(|| {
                let (jobs, queue) = mpsc::channel::<HidJob>();
                std::thread::Builder::new()
                    .name("polymer-cable-hid".into())
                    .spawn(move || queue.into_iter().for_each(|job| job()))
                    .expect("spawn cable HID thread");
                jobs
            })
            .send(Box::new(move || {
                let _ = sender.send(job());
            }))
            .map_err(|_| Error::Platform("USB HID thread stopped".into()))?;
        receiver
            .await
            .map_err(|_| Error::Platform("USB HID task failed".into()))?
    }

    pub async fn enumerate() -> Result<Vec<CableDeviceIdentity>> {
        Self::run(|| {
            let api = HidApi::new().map_err(Self::error)?;
            let mut devices = Vec::new();
            for device in api.device_list().filter(|device| Self::supported(device)) {
                #[cfg(windows)]
                if device.product_id() == 0x0268
                    && polymer_dshidmini::Device::manages_hid(device.path()).map_err(|error| {
                        Error::Platform(format!("resolve DsHidMini HID parent: {error}"))
                    })?
                {
                    continue;
                }
                let (profile, name) = match device.product_id() {
                    0x0268 => ("sony.dualshock3", "DualShock 3 / SIXAXIS"),
                    0x05c4 | 0x09cc => ("sony.dualshock4", "DualShock 4"),
                    0x0ce6 | 0x0df2 => ("sony.dualsense", "DualSense"),
                    _ => ("nintendo.switch.pro", "Nintendo Switch Pro Controller"),
                };
                devices.push(CableDeviceIdentity {
                    profile_id: ProfileId::new(profile),
                    vendor_id: device.vendor_id(),
                    product_id: device.product_id(),
                    name: device.product_string().unwrap_or(name).into(),
                    serial: device.serial_number().map(str::to_owned),
                    path: device.path().to_owned(),
                    usb: None,
                    #[cfg(windows)]
                    dshidmini: None,
                });
            }
            Ok(devices)
        })
        .await
    }

    fn supported(device: &hidapi::DeviceInfo) -> bool {
        let supported = match device.vendor_id() {
            0x054c => matches!(
                device.product_id(),
                0x0268 | 0x05c4 | 0x09cc | 0x0ce6 | 0x0df2
            ),
            0x057e => device.product_id() == 0x2009,
            _ => false,
        };
        matches!(device.bus_type(), BusType::Usb)
            && supported
            && (device.product_id() == 0x0268
                || (device.usage_page() == 1 && matches!(device.usage(), 4 | 5)))
    }

    pub async fn open(identity: CableDeviceIdentity) -> Result<Self> {
        Self::run(move || {
            let api = HidApi::new().map_err(Self::error)?;
            let info = api
                .device_list()
                .find(|device| device.path() == identity.path())
                .ok_or_else(|| {
                    Error::Platform(
                        "USB controller disconnected; refresh the cable device list".into(),
                    )
                })?;
            if !Self::supported(info)
                || info.vendor_id() != identity.vendor_id
                || info.product_id() != identity.product_id
            {
                return Err(Error::Unsupported(
                    "USB interface no longer matches the selected cable controller",
                ));
            }
            info.open_device(&api).map(Self).map_err(Self::error)
        })
        .await
    }

    fn error(error: hidapi::HidError) -> Error {
        Error::Platform(format!("USB pairing HID access failed: {error}"))
    }
}

impl UsbFeatureReports for CableHid {
    fn get_feature(&mut self, report: &mut [u8]) -> Result<usize> {
        let id = report[0];
        let size = report.len();
        self.0.get_feature_report(report).map_err(|error| {
            Error::Platform(format!(
                "USB pairing GET_FEATURE 0x{id:02X} ({size} bytes) failed: {error}. {}",
                if cfg!(windows) && matches!(id, 0xf2 | 0xf5) {
                    "The standard Windows HidUsb driver blocks the DS3's undeclared F2/F5 pairing reports. Use DsHidMini with IPC enabled, or WinUSB, then refresh USB controllers."
                } else { "Check that the controller supports this USB pairing feature report." },
            ))
        })
    }

    fn set_feature(&mut self, report: &[u8]) -> Result<()> {
        self.0.send_feature_report(report).map_err(|error| {
            Error::Platform(format!(
                "USB pairing SET_FEATURE 0x{:02X} ({} bytes) failed: {error}",
                report[0],
                report.len(),
            ))
        })
    }
}

impl super::switch::usb::InterruptReports for CableHid {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        // Windows HID transfers use the full output report size, including
        // Nintendo's two-byte USB handshake commands.
        let mut packet = [0; 64];
        packet
            .get_mut(..report.len())
            .ok_or(Error::InvalidPacket("oversized Switch USB write"))?
            .copy_from_slice(report);
        let written = self.0.write(&packet).map_err(Self::error)?;
        if written != packet.len() {
            return Err(Error::InvalidPacket("short Switch USB write"));
        }
        Ok(())
    }
    fn read(&mut self, report: &mut [u8], timeout_ms: i32) -> Result<usize> {
        self.0.read_timeout(report, timeout_ms).map_err(Self::error)
    }
}
