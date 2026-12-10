//! Nintendo Switch BR/EDR connection-time protocol.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use bytes::Bytes;
use tokio::sync::broadcast;

use crate::devices::{
    ConnectOptions, ConnectionPolicy, ControllerDevice, ControllerSession, DeviceIdentity,
    HostIdentity, MatchConfidence, PairingPolicy, ProfileId, ReconnectPolicy, VendorProductId,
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
            let report = Self::subcommand_report(self.packet_counter, subcommand, data);
            self.packet_counter = (self.packet_counter + 1) & 0x0f;
            transport.send(&report).await?;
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

    fn subcommand_report(packet_counter: u8, subcommand: u8, data: &[u8]) -> [u8; 49] {
        debug_assert!(data.len() <= 38);
        let mut report = [0u8; 49];
        report[0] = OUTPUT_RUMBLE_AND_SUBCOMMAND;
        report[1] = packet_counter & 0x0f;
        report[2..6].copy_from_slice(&NEUTRAL_RUMBLE);
        report[6..10].copy_from_slice(&NEUTRAL_RUMBLE);
        report[10] = subcommand;
        report[11..11 + data.len()].copy_from_slice(data);
        report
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
        let mut request = [0; 5];
        request[..4].copy_from_slice(&SERIAL_ADDRESS.to_le_bytes());
        request[4] = SERIAL_LENGTH as u8;
        let response = self
            .send_subcommand(transport, SUBCOMMAND_SPI_FLASH_READ, &request)
            .await?;
        if response.len() < 5 + SERIAL_LENGTH
            || response[..4] != request[..4]
            || usize::from(response[4]) != SERIAL_LENGTH
        {
            return Err(Error::InvalidPacket(
                "Switch serial-number SPI response is malformed",
            ));
        }
        let bytes = &response[5..5 + SERIAL_LENGTH];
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
        let report =
            Self::subcommand_report(self.packet_counter, SUBCOMMAND_SET_HCI_STATE, &[0x00]);
        self.packet_counter = (self.packet_counter + 1) & 0x0f;
        transport.send(&report).await?;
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
            wait_for_encryption_before_inbound_hid: true,
            host_opens_hid_on_reconnect: false,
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
