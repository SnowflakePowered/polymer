use std::{
    fs::{self, File},
    io::{self, Read, Write},
    sync::Arc,
};

use bytes::Bytes;
use polymer_os_linux::HciController;
use tokio::io::{Interest, unix::AsyncFd};

use crate::{DeviceAddr, Error, Result};

use bt_hci::PacketKind;

use super::trace::{self, Direction as TraceDirection, Recorder};

const MAX_PACKET_SIZE: usize = 5 + u16::MAX as usize;
const SYSFS: &str = "/sys/class/bluetooth";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AdapterSelector {
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    pub address: Option<DeviceAddr>,
}

impl AdapterSelector {
    pub const fn from_vid_pid(vendor_id: u16, product_id: u16) -> Self {
        Self {
            vendor_id: Some(vendor_id),
            product_id: Some(product_id),
            address: None,
        }
    }

    pub const fn from_address(address: DeviceAddr) -> Self {
        Self {
            vendor_id: None,
            product_id: None,
            address: Some(address),
        }
    }

    fn matches(&self, info: &AdapterInfo) -> bool {
        self.vendor_id.is_none_or(|id| info.vendor_id == id)
            && self.product_id.is_none_or(|id| info.product_id == id)
            && self.address.is_none_or(|address| info.address == address)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdapterInfo {
    pub index: u16,
    pub vendor_id: u16,
    pub product_id: u16,
    pub product: Option<String>,
    pub address: DeviceAddr,
    pub powered: bool,
}

impl AdapterInfo {
    fn read(index: u16) -> io::Result<Self> {
        let info = HciController(index).info()?;
        let device = format!("{SYSFS}/hci{index}/device");
        let modalias = fs::read_to_string(format!("{device}/modalias")).unwrap_or_default();
        let (vendor_id, product_id) = Self::parse_modalias(modalias.trim()).unwrap_or_default();
        Ok(Self {
            index,
            vendor_id,
            product_id,
            product: fs::read_to_string(format!("{device}/../product"))
                .ok()
                .map(|product| product.trim().to_owned()),
            address: DeviceAddr::from_hci_bytes(info.address),
            powered: info.up,
        })
    }

    fn parse_modalias(modalias: &str) -> Option<(u16, u16)> {
        let (bus, ids) = modalias.split_once(':')?;
        let width = if bus == "pci" { 8 } else { 4 };
        let vendor = ids.strip_prefix('v')?.get(..width)?;
        let product = ids.get(width + 2..2 * width + 2)?;
        let parse = |value: &str| {
            u32::from_str_radix(value, 16)
                .ok()
                .map(|value| value as u16)
        };
        Some((parse(vendor)?, parse(product)?))
    }
}

pub struct UserChannelHci {
    info: AdapterInfo,
    socket: Arc<AsyncFd<File>>,
}

impl UserChannelHci {
    pub async fn adapters() -> Result<Vec<AdapterInfo>> {
        let Ok(entries) = fs::read_dir(SYSFS) else {
            return Ok(Vec::new());
        };
        let mut adapters: Vec<AdapterInfo> = entries
            .filter_map(|entry| {
                entry
                    .ok()?
                    .file_name()
                    .to_str()?
                    .strip_prefix("hci")?
                    .parse()
                    .ok()
            })
            .filter_map(|index| AdapterInfo::read(index).ok())
            .collect();
        adapters.sort_by_key(|adapter| adapter.index);
        Ok(adapters)
    }

    pub async fn open(selector: &AdapterSelector) -> Result<Self> {
        let mut error = Error::AdapterNotFound;
        for info in Self::adapters().await? {
            if !selector.matches(&info) {
                continue;
            }
            match HciController(info.index).open_user_channel() {
                Ok(socket) => {
                    return Ok(Self {
                        info,
                        socket: Arc::new(AsyncFd::new(File::from(socket))?),
                    });
                }
                Err(bind) => error = Self::bind_error(&info, bind),
            }
        }
        Err(error)
    }

    fn bind_error(info: &AdapterInfo, error: io::Error) -> Error {
        match error.kind() {
            io::ErrorKind::ResourceBusy => Error::Platform(format!(
                "hci{} is in use by the system Bluetooth service; power it off to give it to Polymer",
                info.index
            )),
            io::ErrorKind::PermissionDenied => Error::Platform(
                "opening an HCI user channel requires the CAP_NET_ADMIN capability".into(),
            ),
            _ => Error::Io(error),
        }
    }

    pub fn info(&self) -> &AdapterInfo {
        &self.info
    }

    pub fn split(self) -> Result<(CommandSender, HciReceiver, AclSender)> {
        Ok((
            CommandSender {
                socket: self.socket.clone(),
            },
            HciReceiver {
                socket: self.socket.clone(),
                buffer: vec![0; MAX_PACKET_SIZE],
            },
            AclSender {
                socket: self.socket,
            },
        ))
    }

    async fn write(socket: &AsyncFd<File>, kind: u8, packet: &[u8]) -> Result<()> {
        let mut frame = Vec::with_capacity(packet.len() + 1);
        frame.push(kind);
        frame.extend_from_slice(packet);
        socket
            .async_io(Interest::WRITABLE, |mut file| file.write(&frame))
            .await?;
        Ok(())
    }
}

#[derive(Clone)]
pub struct CommandSender {
    socket: Arc<AsyncFd<File>>,
}

impl CommandSender {
    pub async fn send(&self, packet: &[u8]) -> Result<()> {
        if let Some(recorder) = Recorder::global() {
            recorder.record(TraceDirection::HostToController, trace::COMMAND, packet);
        }
        UserChannelHci::write(&self.socket, trace::COMMAND, packet).await
    }
}

pub struct HciReceiver {
    socket: Arc<AsyncFd<File>>,
    buffer: Vec<u8>,
}

impl HciReceiver {
    pub async fn receive(&mut self) -> Result<(PacketKind, Bytes)> {
        loop {
            let buffer = &mut self.buffer;
            let length = self
                .socket
                .async_io(Interest::READABLE, |mut file| file.read(buffer))
                .await?;
            let Some((&kind, packet)) = self.buffer[..length].split_first() else {
                return Err(Error::ChannelClosed);
            };
            if kind != trace::EVENT && kind != trace::ACL {
                continue;
            }
            let bytes = Bytes::copy_from_slice(packet);
            if let Some(recorder) = Recorder::global() {
                recorder.record(TraceDirection::ControllerToHost, kind, &bytes);
            }
            let kind = if kind == trace::EVENT {
                PacketKind::Event
            } else {
                PacketKind::AclData
            };
            return Ok((kind, bytes));
        }
    }
}

pub struct AclSender {
    socket: Arc<AsyncFd<File>>,
}

impl AclSender {
    pub async fn send(&mut self, packet: &[u8]) -> Result<()> {
        if let Some(recorder) = Recorder::global() {
            recorder.record(TraceDirection::HostToController, trace::ACL, packet);
        }
        UserChannelHci::write(&self.socket, trace::ACL, packet).await
    }
}
