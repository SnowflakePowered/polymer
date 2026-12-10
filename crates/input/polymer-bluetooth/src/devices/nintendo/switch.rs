//! Nintendo Switch BR/EDR connection-time protocol.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use bytes::Bytes;
use tokio::sync::broadcast;
use zerocopy::{Immutable, IntoBytes, byteorder::little_endian::U32};

use crate::devices::{
    ConnectOptions, ConnectionPolicy, ControllerDevice, ControllerSession, DeviceIdentity,
    HostIdentity, InboundHidMode, MatchConfidence, PairingPolicy, ProfileId, ReconnectPolicy,
    VendorProductId,
};
use crate::{Error, ReportReceiver, Result, Transport};

const OUTPUT_RUMBLE_AND_SUBCOMMAND: u8 = 0x01;
const INPUT_SUBCOMMAND_REPLY: u8 = 0x21;
const SUBCOMMAND_SET_REPORT_MODE: u8 = 0x03;
const SUBCOMMAND_SET_HCI_STATE: u8 = 0x06;
const SUBCOMMAND_SPI_FLASH_READ: u8 = 0x10;
const SUBCOMMAND_SET_PLAYER_LIGHTS: u8 = 0x30;
const SUBCOMMAND_ENABLE_IMU: u8 = 0x40;
const SUBCOMMAND_SET_IMU_SENSITIVITY: u8 = 0x41;
const SUBCOMMAND_ENABLE_VIBRATION: u8 = 0x48;
const FULL_REPORT_MODE: u8 = 0x30;
const NEUTRAL_RUMBLE: [u8; 4] = [0x00, 0x01, 0x40, 0x40];
const SERIAL_ADDRESS: u32 = 0x6000;
const SERIAL_LENGTH: usize = 16;

#[derive(IntoBytes, Immutable)]
#[repr(C)]
pub(crate) struct SubcommandPacket {
    report_id: u8,
    packet_counter: u8,
    rumble: [[u8; 4]; 2],
    subcommand: u8,
    data: [u8; 38],
}

const _: () = assert!(std::mem::size_of::<SubcommandPacket>() == 49);

impl SubcommandPacket {
    pub(crate) fn new(packet_counter: u8, subcommand: u8, data: &[u8]) -> Self {
        let mut packet = Self {
            report_id: OUTPUT_RUMBLE_AND_SUBCOMMAND,
            packet_counter: packet_counter & 0x0f,
            rumble: [NEUTRAL_RUMBLE; 2],
            subcommand,
            data: [0; 38],
        };
        packet.data[..data.len()].copy_from_slice(data);
        packet
    }
}

#[derive(IntoBytes, Immutable)]
#[repr(C)]
pub(crate) struct SpiRead {
    address: U32,
    length: u8,
}

impl SpiRead {
    pub(crate) fn new(address: u32, length: u8) -> Self {
        Self {
            address: U32::new(address),
            length,
        }
    }

    pub(crate) fn payload<'a>(&self, response: &'a [u8]) -> Option<&'a [u8]> {
        if response.get(..5) != Some(self.as_bytes()) {
            return None;
        }
        response.get(5..5 + usize::from(self.length))
    }
}

struct SwitchSpec {
    profile_id: &'static str,
    display_name: &'static str,
    names: &'static [&'static str],
    product_id: u16,
    named_product_ids: &'static [(&'static str, u16)],
    has_imu: bool,
}

struct SwitchSession {
    spec: &'static SwitchSpec,
    packet_counter: u8,
    player_index: u8,
    serial: Option<Arc<str>>,
}

impl SwitchSession {
    async fn send_subcommand(
        &mut self,
        transport: &mut dyn Transport,
        subcommand: u8,
        data: &[u8],
    ) -> Result<Bytes> {
        let mut reports = transport.reports();
        for attempt in 0..3 {
            let report = SubcommandPacket::new(self.packet_counter, subcommand, data);
            self.packet_counter = (self.packet_counter + 1) & 0x0f;
            transport.send(report.as_bytes()).await?;
            match Self::wait_for_subcommand_reply(&mut reports, subcommand).await {
                Ok(response) => return Ok(response),
                Err(error) if attempt != 2 => {
                    tracing::debug!(subcommand, attempt, %error, "retrying Switch subcommand")
                }
                Err(error) => return Err(error),
            }
        }
        unreachable!()
    }

    async fn wait_for_subcommand_reply(
        reports: &mut ReportReceiver,
        subcommand: u8,
    ) -> Result<Bytes> {
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                match reports.recv().await {
                    Ok(report)
                        if report.first() == Some(&INPUT_SUBCOMMAND_REPLY)
                            && report.len() >= 15
                            && report[14] == subcommand =>
                    {
                        return if report[13] & 0x80 != 0 {
                            Ok(report.slice(15..))
                        } else {
                            Err(Error::L2cap(format!(
                                "Switch subcommand 0x{subcommand:02x} was rejected"
                            )))
                        };
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return Err(Error::ChannelClosed),
                }
            }
        })
        .await
        .map_err(|_| Error::Timeout("Switch subcommand reply"))?
    }

    async fn read_serial(&mut self, transport: &mut dyn Transport) -> Result<Option<Arc<str>>> {
        let request = SpiRead::new(SERIAL_ADDRESS, SERIAL_LENGTH as u8);
        let response = self
            .send_subcommand(transport, SUBCOMMAND_SPI_FLASH_READ, request.as_bytes())
            .await?;
        let bytes = request.payload(&response).ok_or(Error::InvalidPacket(
            "Switch serial-number SPI response is malformed",
        ))?;
        if bytes[0] >= 0x80 {
            return Ok(None);
        }
        let bytes = &bytes[..SERIAL_LENGTH - 1];
        if bytes.iter().any(|byte| *byte >= 0x80) {
            return Err(Error::InvalidPacket("Switch serial number is not ASCII"));
        }
        let serial = bytes
            .iter()
            .filter(|byte| **byte != 0)
            .map(|byte| char::from(*byte))
            .collect::<String>();
        Ok((!serial.is_empty()).then(|| Arc::from(serial)))
    }
}

#[async_trait]
impl ControllerSession for SwitchSession {
    async fn synchronize(&mut self, transport: &mut dyn Transport) -> Result<()> {
        self.packet_counter = 0;
        if self.spec.has_imu {
            self.send_subcommand(transport, SUBCOMMAND_ENABLE_IMU, &[1])
                .await?;
            // Match the decoder's ±2000 dps / ±8 g scales. Configure after
            // enabling, since powering up the IMU resets its sensitivity.
            self.send_subcommand(transport, SUBCOMMAND_SET_IMU_SENSITIVITY, &[3, 0, 1, 1])
                .await?;
        }
        self.send_subcommand(transport, SUBCOMMAND_SET_REPORT_MODE, &[FULL_REPORT_MODE])
            .await?;
        let serial = match self.read_serial(transport).await {
            Ok(serial) => serial,
            Err(error) => {
                tracing::warn!(
                    controller = self.spec.display_name,
                    %error,
                    "failed to read Switch controller serial"
                );
                None
            }
        };
        self.send_subcommand(transport, SUBCOMMAND_ENABLE_VIBRATION, &[0x01])
            .await?;
        self.set_player_led(transport, self.player_index).await?;
        tracing::debug!(
            controller = self.spec.display_name,
            "synchronized Switch controller"
        );
        self.serial = serial;
        Ok(())
    }

    fn serial(&self) -> Option<Arc<str>> {
        self.serial.clone()
    }

    async fn set_player_led(&mut self, transport: &mut dyn Transport, slot: u8) -> Result<()> {
        self.send_subcommand(
            transport,
            SUBCOMMAND_SET_PLAYER_LIGHTS,
            &[slot.saturating_add(1).min(0x0f)],
        )
        .await
        .map(|_| ())
    }

    async fn sleep(&mut self, transport: &mut dyn Transport) -> Result<()> {
        tokio::time::sleep(Duration::from_millis(1_200)).await;
        let report = SubcommandPacket::new(self.packet_counter, SUBCOMMAND_SET_HCI_STATE, &[0x00]);
        self.packet_counter = (self.packet_counter + 1) & 0x0f;
        transport.send(report.as_bytes()).await?;
        tokio::time::sleep(Duration::from_millis(100)).await;
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct SwitchDevice(&'static SwitchSpec);

impl SwitchDevice {
    pub const ALL: [Self; 7] = [
        Self(&SwitchSpec {
            profile_id: "nintendo.switch.pro",
            display_name: "Nintendo Switch Pro Controller",
            names: &["Pro Controller"],
            product_id: 0x2009,
            named_product_ids: &[],
            has_imu: true,
        }),
        Self(&SwitchSpec {
            profile_id: "nintendo.switch.joycon-left",
            display_name: "Joy-Con (L)",
            names: &["Joy-Con (L)"],
            product_id: 0x2006,
            named_product_ids: &[],
            has_imu: true,
        }),
        Self(&SwitchSpec {
            profile_id: "nintendo.switch.joycon-right",
            display_name: "Joy-Con (R)",
            names: &["Joy-Con (R)"],
            product_id: 0x2007,
            named_product_ids: &[],
            has_imu: true,
        }),
        Self(&SwitchSpec {
            profile_id: "nintendo.switch.nso-nes",
            display_name: "Nintendo Switch Online NES Controller",
            names: &["NES Controller", "HVC Controller (L)", "HVC Controller (R)"],
            product_id: 0x2007,
            named_product_ids: &[("HVC Controller (L)", 0x2006)],
            has_imu: false,
        }),
        Self(&SwitchSpec {
            profile_id: "nintendo.switch.nso-snes",
            display_name: "Nintendo Switch Online SNES Controller",
            names: &["SNES Controller"],
            product_id: 0x2017,
            named_product_ids: &[],
            has_imu: false,
        }),
        Self(&SwitchSpec {
            profile_id: "nintendo.switch.nso-n64",
            display_name: "Nintendo Switch Online N64 Controller",
            names: &["Nintendo N64 Controller", "N64 Controller"],
            product_id: 0x2019,
            named_product_ids: &[],
            has_imu: false,
        }),
        Self(&SwitchSpec {
            profile_id: "nintendo.switch.nso-genesis",
            display_name: "Nintendo Switch Online Genesis / Mega Drive Controller",
            names: &["MD/Gen Control Pad"],
            product_id: 0x201e,
            named_product_ids: &[],
            has_imu: false,
        }),
    ];
}

#[async_trait]
impl ControllerDevice for SwitchDevice {
    fn id(&self) -> ProfileId {
        ProfileId::new(self.0.profile_id)
    }

    fn display_name(&self) -> &'static str {
        self.0.display_name
    }

    fn matches(&self, identity: &DeviceIdentity) -> Option<MatchConfidence> {
        self.0
            .names
            .iter()
            .any(|name| identity.name_is(name))
            .then_some(MatchConfidence::Model)
    }

    fn vendor_product(&self, identity: &DeviceIdentity) -> Option<VendorProductId> {
        identity.vendor_product().or_else(|| {
            let product = self
                .0
                .named_product_ids
                .iter()
                .find(|(name, _)| identity.name_is(name))
                .map_or(self.0.product_id, |(_, product)| *product);
            Some(VendorProductId::new(super::NINTENDO_VENDOR_ID, product))
        })
    }

    fn connection_policy(
        &self,
        _identity: &DeviceIdentity,
        _options: &ConnectOptions,
    ) -> ConnectionPolicy {
        ConnectionPolicy {
            pairing: PairingPolicy::FixedPin(b"0000"),
            reconnect: ReconnectPolicy::ControllerInitiated,
            controller_opens_hid: false,
            inbound_hid: InboundHidMode::WaitEncryptionThenAccept,
            become_master: false,
            automatic_flush_slots: None,
            host_identity: HostIdentity::NINTENDO,
        }
    }

    fn connect(&self, options: &ConnectOptions) -> Box<dyn ControllerSession> {
        Box::new(SwitchSession {
            spec: self.0,
            packet_counter: 0,
            player_index: options.player_index,
            serial: None,
        })
    }
}
