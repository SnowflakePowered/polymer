//! Nintendo Switch 2 BLE protocols.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use btleplug::api::WriteType;
use uuid::Uuid;

use crate::devices::{
    ConnectOptions, ConnectionPolicy, ControllerDevice, ControllerSession, DeviceIdentity,
    HostIdentity, MatchConfidence, PairingPolicy, ProfileId, ReconnectPolicy, VendorProductId,
};
use crate::transport::ble::{BleDevice, GattProfile};
use crate::{DeviceAddr, Error, Result, Transport, TransportKind};

pub(crate) mod packet;
pub(crate) mod protocol;
use protocol::Switch2Commands;

pub const SERVICE_UUID: Uuid = Uuid::from_u128(0xab7de9be_89fe_49ad_828f_118f09df7fd0);
pub const COMMON_INPUT_UUID: Uuid = Uuid::from_u128(0xab7de9be_89fe_49ad_828f_118f09df7fd2);
const JOYCON_LEFT_INPUT_UUID: Uuid = Uuid::from_u128(0xcc1bbbb5_7354_4d32_a716_a81cb241a32a);
const JOYCON_RIGHT_INPUT_UUID: Uuid = Uuid::from_u128(0xd5a9e01e_2ffc_4cca_b20c_8b67142bf442);
const PRO_INPUT_UUID: Uuid = Uuid::from_u128(0x7492866c_ec3e_4619_8258_32755ffcc0f8);
const GAMECUBE_INPUT_UUID: Uuid = Uuid::from_u128(0x8261cba1_9435_420c_84d6_f0c75a2c8e4d);
const COMMAND_UUID: Uuid = Uuid::from_u128(0x649d4ac9_8eb7_4e6c_af44_1ea54fe5f005);
const RESPONSE_UUID: Uuid = Uuid::from_u128(0xc765a961_d9d8_4d36_a20a_5315b111836a);
const NINTENDO_MANUFACTURER_ID: u16 = 0x0553;
const ADVERTISEMENT_PREFIX: [u8; 4] = [0x01, 0x00, 0x03, 0x7e];
const SPI_INIT: [u8; 16] = [
    0x21, 0x01, 0x00, 0x10, 0x00, 0x18, 0x00, 0x00, 0xd0, 0x3d, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00,
];
const SERIAL_ADDRESS: u32 = 0x13002;
const SERIAL_LENGTH: usize = 16;

struct Switch2Spec {
    profile_id: &'static str,
    display_name: &'static str,
    advertisement_names: &'static [&'static str],
    product_ids: &'static [u16],
    input_uuid: Uuid,
    input_candidates: &'static [Uuid],
    native_report_id: u8,
    feature_mask: u8,
    confidence: MatchConfidence,
}

impl Switch2Spec {
    fn matches_model(&self, identity: &DeviceIdentity) -> bool {
        let product_match = identity
            .manufacturer_data(NINTENDO_MANUFACTURER_ID)
            .filter(|data| data.starts_with(&ADVERTISEMENT_PREFIX))
            .is_some_and(|data| {
                data[ADVERTISEMENT_PREFIX.len()..]
                    .windows(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .any(|product| self.product_ids.contains(&product))
            });
        product_match
            || self
                .advertisement_names
                .iter()
                .any(|name| identity.name_is(name))
    }

    fn matches_family(identity: &DeviceIdentity) -> bool {
        let manufacturer = identity
            .manufacturer_data(NINTENDO_MANUFACTURER_ID)
            .is_some_and(|data| data.starts_with(&ADVERTISEMENT_PREFIX));
        let name = identity.name.as_ref().is_some_and(|name| {
            let name = name.to_ascii_lowercase();
            name.contains("joy-con") || name.contains("pro controller") || name.contains("gamecube")
        });
        manufacturer || identity.has_service(SERVICE_UUID) || name
    }
}

struct Switch2Session {
    spec: &'static Switch2Spec,
    player_index: u8,
    serial: Option<Arc<str>>,
}

impl Switch2Session {
    async fn read_serial(transport: &mut dyn Transport) -> Result<Option<Arc<str>>> {
        let mut request = [0; 8];
        request[0] = SERIAL_LENGTH as u8;
        request[1] = 0x7e;
        request[4..].copy_from_slice(&SERIAL_ADDRESS.to_le_bytes());
        let response = protocol::BleCommands(transport)
            .command(0x02, 0x04, &request)
            .await?;
        if response.len() < 8 + SERIAL_LENGTH
            || usize::from(response[0]) != SERIAL_LENGTH
            || response[4..8] != request[4..8]
        {
            return Err(Error::InvalidPacket(
                "Switch 2 serial-number memory response is malformed",
            ));
        }
        let bytes = &response[8..8 + SERIAL_LENGTH];
        let end = bytes
            .iter()
            .position(|byte| matches!(byte, 0 | 0xff))
            .unwrap_or(bytes.len());
        if bytes[..end].iter().any(|byte| !byte.is_ascii()) {
            return Err(Error::InvalidPacket("Switch 2 serial number is not ASCII"));
        }
        let serial = std::str::from_utf8(&bytes[..end])
            .map_err(|_| Error::InvalidPacket("Switch 2 serial number is not UTF-8"))?;
        Ok((!serial.is_empty()).then(|| Arc::from(serial)))
    }
}

#[async_trait]
impl ControllerSession for Switch2Session {
    async fn synchronize(&mut self, transport: &mut dyn Transport) -> Result<()> {
        transport.send(&SPI_INIT).await?;
        let serial = match Self::read_serial(transport).await {
            Ok(serial) => serial,
            Err(error) => {
                tracing::warn!(
                    controller = self.spec.display_name,
                    %error,
                    "failed to read Switch 2 controller serial"
                );
                None
            }
        };
        let feature_mask = self.spec.feature_mask;
        protocol::BleCommands(transport)
            .command(0x0c, 0x02, &[feature_mask, 0, 0, 0])
            .await?;
        tokio::time::sleep(Duration::from_millis(500)).await;
        protocol::BleCommands(transport)
            .command(0x0c, 0x04, &[feature_mask, 0, 0, 0])
            .await?;
        self.set_player_led(transport, self.player_index).await?;
        self.serial = serial;
        Ok(())
    }

    fn serial(&self) -> Option<Arc<str>> {
        self.serial.clone()
    }

    async fn set_player_led(&mut self, transport: &mut dyn Transport, slot: u8) -> Result<()> {
        let mut data = [0; 8];
        data[0] = slot.saturating_add(1).min(0x0f);
        protocol::BleCommands(transport)
            .command(0x09, 0x07, &data)
            .await?;
        Ok(())
    }

    async fn set_pairing_indicator(
        &mut self,
        transport: &mut dyn Transport,
        enabled: bool,
    ) -> Result<()> {
        protocol::BleCommands(transport)
            .command(0x09, 0x08, &[u8::from(enabled), 0, 0, 0])
            .await?;
        Ok(())
    }

    async fn sleep(&mut self, transport: &mut dyn Transport) -> Result<()> {
        transport
            .send(&[
                0x06, 0x91, 0x01, 0x02, 0x00, 0x0c, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            ])
            .await
    }
}

#[derive(Clone, Copy)]
pub struct Switch2Device(&'static Switch2Spec);

impl Switch2Device {
    pub const UNKNOWN: Self = Self(&Switch2Spec {
        profile_id: "nintendo.switch2.unknown",
        display_name: "Unknown Nintendo Switch 2 controller",
        advertisement_names: &[],
        product_ids: &[],
        input_uuid: COMMON_INPUT_UUID,
        input_candidates: &[
            JOYCON_LEFT_INPUT_UUID,
            JOYCON_RIGHT_INPUT_UUID,
            PRO_INPUT_UUID,
            GAMECUBE_INPUT_UUID,
            COMMON_INPUT_UUID,
        ],
        native_report_id: 0x05,
        feature_mask: 0x27,
        confidence: MatchConfidence::Family,
    });

    pub const ALL: [Self; 5] = [
        Self(&Switch2Spec {
            profile_id: "nintendo.switch2.joycon-left",
            display_name: "Joy-Con 2 (L)",
            advertisement_names: &["Joy-Con 2 (L)"],
            product_ids: &[0x2067],
            input_uuid: JOYCON_LEFT_INPUT_UUID,
            input_candidates: &[JOYCON_LEFT_INPUT_UUID, COMMON_INPUT_UUID],
            native_report_id: 0x07,
            feature_mask: 0x37,
            confidence: MatchConfidence::Model,
        }),
        Self(&Switch2Spec {
            profile_id: "nintendo.switch2.joycon-right",
            display_name: "Joy-Con 2 (R)",
            advertisement_names: &["Joy-Con 2 (R)"],
            product_ids: &[0x2066, 0x2068],
            input_uuid: JOYCON_RIGHT_INPUT_UUID,
            input_candidates: &[JOYCON_RIGHT_INPUT_UUID, COMMON_INPUT_UUID],
            native_report_id: 0x08,
            feature_mask: 0x37,
            confidence: MatchConfidence::Model,
        }),
        Self(&Switch2Spec {
            profile_id: "nintendo.switch2.pro",
            display_name: "Nintendo Switch 2 Pro Controller",
            advertisement_names: &["Nintendo Switch 2 Pro Controller"],
            product_ids: &[0x2069],
            input_uuid: PRO_INPUT_UUID,
            input_candidates: &[PRO_INPUT_UUID, COMMON_INPUT_UUID],
            native_report_id: 0x09,
            feature_mask: 0x2f,
            confidence: MatchConfidence::Model,
        }),
        Self(&Switch2Spec {
            profile_id: "nintendo.switch2.nso-gamecube",
            display_name: "Nintendo GameCube Controller",
            advertisement_names: &["Nintendo GameCube Controller"],
            product_ids: &[0x2073],
            input_uuid: GAMECUBE_INPUT_UUID,
            input_candidates: &[GAMECUBE_INPUT_UUID, COMMON_INPUT_UUID],
            native_report_id: 0x0a,
            feature_mask: 0x27,
            confidence: MatchConfidence::Model,
        }),
        Self::UNKNOWN,
    ];

    fn is_pairing_data(data: &[u8]) -> bool {
        data.len() >= 16 && data[10..16].iter().all(|byte| *byte == 0)
    }

    fn bonded_host(data: &[u8]) -> Option<DeviceAddr> {
        if data.len() < 16 || Self::is_pairing_data(data) {
            return None;
        }
        let mut bytes: [u8; 6] = data[10..16].try_into().ok()?;
        bytes.reverse();
        Some(DeviceAddr::public(bytes))
    }

    pub fn is_pairing_mode(device: &BleDevice) -> bool {
        device
            .manufacturer_data
            .get(&NINTENDO_MANUFACTURER_ID)
            .is_some_and(|data| Self::is_pairing_data(data))
    }

    pub fn bonded_host_for(device: &BleDevice) -> Option<DeviceAddr> {
        Self::bonded_host(device.manufacturer_data.get(&NINTENDO_MANUFACTURER_ID)?)
    }
}

#[async_trait]
impl ControllerDevice for Switch2Device {
    fn id(&self) -> ProfileId {
        ProfileId::new(self.0.profile_id)
    }

    fn display_name(&self) -> &'static str {
        self.0.display_name
    }

    fn matches(&self, identity: &DeviceIdentity) -> Option<MatchConfidence> {
        match self.0.confidence {
            MatchConfidence::Family => Switch2Spec::matches_family(identity),
            _ => self.0.matches_model(identity),
        }
        .then_some(self.0.confidence)
    }

    fn vendor_product(&self, identity: &DeviceIdentity) -> Option<VendorProductId> {
        identity.vendor_product().or_else(|| {
            let product = identity
                .manufacturer_data(NINTENDO_MANUFACTURER_ID)
                .filter(|data| data.starts_with(&ADVERTISEMENT_PREFIX))
                .and_then(|data| data.get(5..7))
                .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
                .or_else(|| self.0.product_ids.first().copied())?;
            Some(VendorProductId::new(super::NINTENDO_VENDOR_ID, product))
        })
    }

    fn supports_transport(&self, _transport: TransportKind) -> bool {
        true
    }

    fn connection_policy(
        &self,
        _identity: &DeviceIdentity,
        _options: &ConnectOptions,
    ) -> ConnectionPolicy {
        ConnectionPolicy {
            pairing: PairingPolicy::PseudoOob,
            reconnect: ReconnectPolicy::WakeAdvertisement {
                backoff: Duration::from_secs(2),
            },
            controller_opens_hid: false,
            wait_for_encryption_before_inbound_hid: false,
            host_opens_hid_on_reconnect: false,
            become_master: true,
            automatic_flush_slots: None,
            host_identity: HostIdentity::POLYMER,
        }
    }

    fn gatt_profile(&self, _identity: &DeviceIdentity) -> Result<Option<GattProfile>> {
        let (&input, fallbacks) = self
            .0
            .input_candidates
            .split_first()
            .expect("Switch 2 models declare at least one input characteristic");
        Ok(Some(GattProfile {
            service: SERVICE_UUID,
            input,
            input_fallbacks: fallbacks.to_vec(),
            additional_inputs: (self.0.native_report_id == 0x0a)
                .then_some(COMMON_INPUT_UUID)
                .into_iter()
                .collect(),
            output: COMMAND_UUID,
            response: Some(RESPONSE_UUID),
            output_write_type: WriteType::WithoutResponse,
            idle_disconnect_timeout: Some(Duration::from_secs(3)),
        }))
    }

    fn accepts_reconnect_advertisement(
        &self,
        identity: &DeviceIdentity,
        local_address: Option<DeviceAddr>,
    ) -> bool {
        let Some(data) = identity.manufacturer_data(NINTENDO_MANUFACTURER_ID) else {
            return false;
        };
        local_address.map_or_else(
            || Self::bonded_host(data).is_some(),
            |address| Self::bonded_host(data) == Some(address),
        )
    }

    fn preferred_input_report_id(&self) -> Option<u8> {
        Some(self.0.native_report_id)
    }

    fn input_characteristic_uuid(&self) -> Option<Uuid> {
        Some(self.0.input_uuid)
    }

    fn connect(&self, options: &ConnectOptions) -> Box<dyn ControllerSession> {
        Box::new(Switch2Session {
            spec: self.0,
            player_index: options.player_index,
            serial: None,
        })
    }

    async fn bond(
        &self,
        transport: &mut dyn Transport,
        identity: &DeviceIdentity,
        local_address: DeviceAddr,
    ) -> Result<()> {
        let data =
            identity
                .manufacturer_data(NINTENDO_MANUFACTURER_ID)
                .ok_or(Error::InvalidPacket(
                    "Switch 2 advertisement lacks Nintendo manufacturer data",
                ))?;
        if Self::is_pairing_data(data) {
            protocol::BleCommands(transport).pair(local_address).await?;
        }
        Ok(())
    }
}
