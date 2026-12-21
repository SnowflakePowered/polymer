use bt_hci::{
    AsHciBytes,
    event::Event as RawEvent,
    param::{BdAddr, ConnHandle, Status},
};
use bytes::Bytes;

use crate::DeviceAddr;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectionLinkType {
    Acl,
    Sco,
    Esco,
    Unknown(u8),
}

impl From<u8> for ConnectionLinkType {
    fn from(value: u8) -> Self {
        match value {
            0x01 => Self::Acl,
            0x00 => Self::Sco,
            0x02 => Self::Esco,
            other => Self::Unknown(other),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InquiryResult {
    pub addr: DeviceAddr,
    pub class_of_device: [u8; 3],
    pub clock_offset: u16,
    pub rssi: Option<i8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Event {
    InquiryComplete {
        status: u8,
    },
    InquiryResults(Vec<InquiryResult>),
    ConnectionComplete {
        status: u8,
        handle: u16,
        addr: DeviceAddr,
        link_type: ConnectionLinkType,
        encryption: bool,
    },
    ConnectionRequest {
        addr: DeviceAddr,
        class_of_device: [u8; 3],
        link_type: ConnectionLinkType,
    },
    DisconnectionComplete {
        status: u8,
        handle: u16,
        reason: u8,
    },
    AuthenticationComplete {
        status: u8,
        handle: u16,
    },
    RemoteSupportedFeaturesComplete {
        status: u8,
        handle: u16,
        features: [u8; 8],
    },
    RemoteExtendedFeaturesComplete {
        status: u8,
        handle: u16,
        page: u8,
        max_page: u8,
        features: [u8; 8],
    },
    EncryptionChange {
        status: u8,
        handle: u16,
        enabled: bool,
    },
    EncryptionKeyRefreshComplete {
        status: u8,
        handle: u16,
    },
    RoleChange {
        status: u8,
        addr: DeviceAddr,
        role: u8,
    },
    RemoteNameComplete {
        status: u8,
        addr: DeviceAddr,
        name: String,
    },
    NumberOfCompletedPackets(Vec<(u16, u16)>),
    PinCodeRequest {
        addr: DeviceAddr,
    },
    LinkKeyRequest {
        addr: DeviceAddr,
    },
    LinkKeyNotification {
        addr: DeviceAddr,
        key: [u8; 16],
        key_type: u8,
    },
    IoCapabilityRequest {
        addr: DeviceAddr,
    },
    UserConfirmationRequest {
        addr: DeviceAddr,
        numeric_value: u32,
    },
    SimplePairingComplete {
        status: u8,
        addr: DeviceAddr,
    },
    Unknown {
        code: u8,
        parameters: Bytes,
    },
}

impl Event {
    pub(super) fn from_raw(event: RawEvent<'_>) -> Option<Self> {
        let status = Status::into_inner;
        let handle = |handle: ConnHandle| handle.raw() & 0x0fff;
        let addr = |addr: BdAddr| DeviceAddr::from(addr);
        Some(match event {
            RawEvent::InquiryComplete(event) => Self::InquiryComplete {
                status: status(event.status),
            },
            RawEvent::InquiryResult(event) => {
                Self::inquiry_results(event.num_responses, &event.bytes, false)?
            }
            RawEvent::InquiryResultWithRssi(event) => {
                Self::inquiry_results(event.num_responses, &event.bytes, true)?
            }
            RawEvent::ExtendedInquiryResult(event) => Self::InquiryResults(
                (event.num_responses != 0)
                    .then(|| InquiryResult {
                        addr: addr(event.bd_addr),
                        class_of_device: event.class_of_device,
                        clock_offset: u16::from_le_bytes(event.clock_offset.into_inner()),
                        rssi: Some(event.rssi),
                    })
                    .into_iter()
                    .collect(),
            ),
            RawEvent::ConnectionComplete(event) => Self::ConnectionComplete {
                status: status(event.status),
                handle: handle(event.handle),
                addr: addr(event.bd_addr),
                link_type: (event.link_type as u8).into(),
                encryption: event.encryption_enabled,
            },
            RawEvent::ConnectionRequest(event) => Self::ConnectionRequest {
                addr: addr(event.bd_addr),
                class_of_device: event.class_of_device,
                link_type: (event.link_type as u8).into(),
            },
            RawEvent::DisconnectionComplete(event) => Self::DisconnectionComplete {
                status: status(event.status),
                handle: handle(event.handle),
                reason: status(event.reason),
            },
            RawEvent::AuthenticationComplete(event) => Self::AuthenticationComplete {
                status: status(event.status),
                handle: handle(event.handle),
            },
            RawEvent::RemoteNameRequestComplete(event) => {
                let name = event
                    .remote_name
                    .split(|byte| *byte == 0)
                    .next()
                    .unwrap_or(&[]);
                Self::RemoteNameComplete {
                    status: status(event.status),
                    addr: addr(event.bd_addr),
                    name: String::from_utf8_lossy(name).into_owned(),
                }
            }
            RawEvent::EncryptionChangeV1(event) => Self::EncryptionChange {
                status: status(event.status),
                handle: handle(event.handle),
                enabled: event.enabled as u8 != 0,
            },
            RawEvent::ReadRemoteSupportedFeaturesComplete(event) => {
                Self::RemoteSupportedFeaturesComplete {
                    status: status(event.status),
                    handle: handle(event.handle),
                    features: event.lmp_features.into_inner(),
                }
            }
            RawEvent::ReadRemoteExtendedFeaturesComplete(event) => {
                let features = event.extended_lmp_features;
                Self::RemoteExtendedFeaturesComplete {
                    status: status(event.status),
                    handle: handle(event.handle),
                    page: features.page_number(),
                    max_page: features.max_page_number(),
                    features: features.as_hci_bytes()[2..].try_into().ok()?,
                }
            }
            RawEvent::RoleChange(event) => Self::RoleChange {
                status: status(event.status),
                addr: addr(event.bd_addr),
                role: event.new_role as u8,
            },
            RawEvent::PinCodeRequest(event) => Self::PinCodeRequest {
                addr: addr(event.bd_addr),
            },
            RawEvent::LinkKeyRequest(event) => Self::LinkKeyRequest {
                addr: addr(event.bd_addr),
            },
            RawEvent::LinkKeyNotification(event) => Self::LinkKeyNotification {
                addr: addr(event.bd_addr),
                key: event.link_key,
                key_type: event.key_type as u8,
            },
            RawEvent::EncryptionKeyRefreshComplete(event) => Self::EncryptionKeyRefreshComplete {
                status: status(event.status),
                handle: handle(event.handle),
            },
            RawEvent::IoCapabilityRequest(event) => Self::IoCapabilityRequest {
                addr: addr(event.bd_addr),
            },
            RawEvent::UserConfirmationRequest(event) => Self::UserConfirmationRequest {
                addr: addr(event.bd_addr),
                numeric_value: event.numeric_value,
            },
            RawEvent::SimplePairingComplete(event) => Self::SimplePairingComplete {
                status: status(event.status),
                addr: addr(event.bd_addr),
            },
            RawEvent::Unknown { code, params } => Self::Unknown {
                code,
                parameters: Bytes::copy_from_slice(params),
            },
            _ => return None,
        })
    }

    fn inquiry_results(count: u8, p: &[u8], with_rssi: bool) -> Option<Self> {
        let count = usize::from(count);
        let reserved = if with_rssi { 1 } else { 2 };
        if p.len() < count * (12 + reserved + usize::from(with_rssi)) {
            return None;
        }
        let class_at = count * (7 + reserved);
        let clock_at = class_at + count * 3;
        let rssi_at = clock_at + count * 2;
        let results = (0..count)
            .map(|index| InquiryResult {
                addr: DeviceAddr::from_hci_bytes(p[index * 6..][..6].try_into().unwrap()),
                class_of_device: p[class_at + index * 3..][..3].try_into().unwrap(),
                clock_offset: u16::from_le_bytes(
                    p[clock_at + index * 2..][..2].try_into().unwrap(),
                ),
                rssi: with_rssi.then(|| p[rssi_at + index] as i8),
            })
            .collect();
        Some(Self::InquiryResults(results))
    }
}
