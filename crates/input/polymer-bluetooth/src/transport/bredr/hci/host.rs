use std::{sync::Arc, time::Duration};

use bytes::Bytes;
use dashmap::DashMap;
use tokio::{
    sync::{RwLock, broadcast, mpsc, oneshot},
    task::JoinHandle,
    time,
};
use zerocopy::{FromBytes, Immutable, KnownLayout, Unaligned, byteorder::little_endian::U16};

use crate::{
    DeviceAddr, Error, Result,
    firmware::{FirmwareIdentity, FirmwareRegistry},
    transport::bredr::LinkKey,
};

use bt_hci::{
    FromHciBytes,
    cmd::{
        Cmd,
        controller_baseband::{Reset, SetEventMask, WriteConnectionAceeptTimeout},
        info::{ReadBdAddr, ReadLocalSupportedFeatures, ReadLocalVersionInformation},
        le::LeReadBufferSize,
        link_control::{
            AcceptConnectionRequest, AuthenticationRequested, CreateConnection,
            CreateConnectionCancel, Disconnect, Inquiry, InquiryCancel, ReadRemoteExtendedFeatures,
            ReadRemoteSupportedFeatures, RejectConnectionRequest, RemoteNameRequest,
            SetConnectionEncryption,
        },
    },
    param::{
        AllowRoleSwitch, ClockOffset, ConnHandle, DisconnectReason, Duration as HciDuration,
        PacketType, PageScanRepetitionMode, RejectReason, Role,
    },
};

use super::{
    AclPacket, AclReassembler, AdapterSelector, Event, HciTransport, InquiryResult,
    command::{
        ReadBufferSize, SetEventFilter, WriteAuthenticationEnable, WriteClassOfDevice,
        WriteDefaultLinkPolicySettings, WriteInquiryMode, WriteLocalName, WritePageScanActivity,
        WritePageScanType, WritePageTimeout, WriteScanEnable, WriteSimplePairingMode,
    },
    controller::HciController,
    dispatch::{AclLinks, AclWorker, AclWorkerMessage, HciDispatcher},
};

const CONNECTION_TIMEOUT: Duration = Duration::from_secs(12);
const ABANDONED_CONNECTION_TIMEOUT: Duration = Duration::from_secs(40);
const EVENT_MASK: u64 = 0x3dbf_f807_fffb_ffff;

#[derive(Clone, Debug)]
pub struct ControllerInfo {
    pub usb_vendor_id: u16,
    pub usb_product_id: u16,
    pub address: DeviceAddr,
    pub hci_version: u8,
    pub hci_revision: u16,
    pub lmp_version: u8,
    pub manufacturer: u16,
    pub lmp_subversion: u16,
    pub firmware_loaded_by_host: bool,
    pub firmware_source: Option<String>,
    pub features: [u8; 8],
    pub acl_data_packet_length: u16,
    pub total_acl_packets: u16,
    pub le_acl_data_packet_length: Option<u16>,
    pub total_le_acl_packets: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct L2capFrame {
    pub handle: u16,
    /// A complete L2CAP PDU, including the length and CID header.
    pub pdu: Bytes,
}

pub struct L2capFrames {
    pub(crate) data: broadcast::Receiver<L2capFrame>,
    pub(crate) signals: broadcast::Receiver<L2capFrame>,
}

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct LocalVersionReply {
    hci_version: u8,
    hci_revision: U16,
    lmp_version: u8,
    manufacturer: U16,
    lmp_subversion: U16,
}

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct LocalFeaturesReply {
    features: [u8; 8],
}

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct BufferSizeReply {
    acl_data_packet_length: U16,
    _sco_data_packet_length: u8,
    total_acl_packets: U16,
    _total_sco_packets: U16,
}

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct LeBufferSizeReply {
    acl_data_packet_length: U16,
    total_acl_packets: u8,
}

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct BdAddrReply {
    address: [u8; 6],
}

pub struct HciHost {
    controller: Arc<HciController>,
    acl_worker: mpsc::Sender<AclWorkerMessage>,
    events: broadcast::Sender<Event>,
    l2cap_frames: broadcast::Sender<L2capFrame>,
    l2cap_signals: broadcast::Sender<L2capFrame>,
    links: AclLinks,
    connection_gate: RwLock<()>,
    info: ControllerInfo,
    tasks: Vec<JoinHandle<()>>,
}

impl HciHost {
    pub async fn open(selector: &AdapterSelector) -> Result<Self> {
        Self::open_with_firmware(selector, FirmwareRegistry::embedded()).await
    }

    pub async fn open_with_firmware(
        selector: &AdapterSelector,
        firmware: FirmwareRegistry,
    ) -> Result<Self> {
        let transport = HciTransport::open(selector).await?;
        let usb_vendor_id = transport.info().vendor_id;
        let usb_product_id = transport.info().product_id;
        let (command, receiver, acl) = transport.split()?;
        let (controller, classic_packets, router_task) =
            HciController::start(command, receiver, acl);
        let (event_sender, _) = broadcast::channel(256);
        let (l2cap_sender, _) = broadcast::channel(1024);
        let (signal_sender, _) = broadcast::channel(1024);
        let (acl_worker_sender, acl_worker_rx) = mpsc::channel(256);
        let links = Arc::new(DashMap::new());

        // Temporary credit capacity lets initialization run before the actual
        // Read Buffer Size result is known. No ACL packet is sent during init.
        let acl_task =
            tokio::spawn(AclWorker::new(controller.clone(), 1, links.clone()).run(acl_worker_rx));
        let dispatcher = HciDispatcher {
            events: event_sender.clone(),
            l2cap_frames: l2cap_sender.clone(),
            l2cap_signals: signal_sender.clone(),
            acl_worker: acl_worker_sender.clone(),
            links: links.clone(),
            reassembler: AclReassembler::default(),
            next_link: 0,
        };
        let dispatch_task = tokio::spawn(dispatcher.run(classic_packets));

        let mut host = Self {
            controller,
            acl_worker: acl_worker_sender,
            events: event_sender,
            l2cap_frames: l2cap_sender,
            l2cap_signals: signal_sender,
            links,
            connection_gate: RwLock::new(()),
            info: ControllerInfo {
                usb_vendor_id,
                usb_product_id,
                address: DeviceAddr::public([0; 6]),
                hci_version: 0,
                hci_revision: 0,
                lmp_version: 0,
                manufacturer: 0,
                lmp_subversion: 0,
                firmware_loaded_by_host: false,
                firmware_source: None,
                features: [0; 8],
                acl_data_packet_length: 0,
                total_acl_packets: 0,
                le_acl_data_packet_length: None,
                total_le_acl_packets: None,
            },
            tasks: vec![router_task, acl_task, dispatch_task],
        };
        host.initialize(&firmware).await?;
        host.acl_worker
            .send(AclWorkerMessage::SetCapacity(host.info.total_acl_packets))
            .await
            .map_err(|_| Error::ChannelClosed)?;
        Ok(host)
    }

    async fn initialize(&mut self, firmware: &FirmwareRegistry) -> Result<()> {
        self.execute(&Reset::new(), "Reset").await?;
        self.execute(
            &SetEventMask::new(Self::decode(&EVENT_MASK.to_le_bytes())),
            "Set Event Mask",
        )
        .await?;

        self.read_local_version().await?;
        let firmware_identity = self.firmware_identity();
        if let Some(loader) = firmware.matching(&firmware_identity) {
            let source = loader.load(self, &firmware_identity).await?;
            self.info.firmware_loaded_by_host = true;
            self.info.firmware_source = Some(source);
            self.read_local_version().await?;
            if loader.recognizes(&self.firmware_identity()) {
                return Err(Error::Firmware(
                    "adapter accepted the firmware download but remained in ROM mode".into(),
                ));
            }
        }

        let features: LocalFeaturesReply = self
            .execute_reply(
                &ReadLocalSupportedFeatures::new(),
                "short Read Local Supported Features response",
            )
            .await?;
        self.info.features = features.features;

        let buffers: BufferSizeReply = self
            .execute_reply(&ReadBufferSize::new(), "short Read Buffer Size response")
            .await?;
        self.info.acl_data_packet_length = buffers.acl_data_packet_length.get();
        self.info.total_acl_packets = buffers.total_acl_packets.get();
        if self.info.acl_data_packet_length == 0 || self.info.total_acl_packets == 0 {
            return Err(Error::Unsupported(
                "Bluetooth controller exposes no BR/EDR ACL buffers",
            ));
        }

        if let Ok(le) = self
            .execute_reply::<LeBufferSizeReply, _>(&LeReadBufferSize::new(), "")
            .await
        {
            self.info.le_acl_data_packet_length = Some(le.acl_data_packet_length.get());
            self.info.total_le_acl_packets = Some(le.total_acl_packets);
        }

        let address: BdAddrReply = self
            .execute_reply(&ReadBdAddr::new(), "short Read BD_ADDR response")
            .await?;
        self.info.address = DeviceAddr::from_hci_bytes(address.address);

        self.execute(&SetEventFilter::new(0), "Clear Event Filters")
            .await?;
        self.execute(
            &WriteSimplePairingMode::new(true),
            "Write Simple Pairing Mode",
        )
        .await?;
        // Authentication is selected per controller. In particular, DS3 must
        // accept an inbound HID link without standard authentication.
        self.execute(
            &WriteAuthenticationEnable::new(false),
            "Write Authentication Enable (disabled)",
        )
        .await?;
        self.set_host_identity("Polymer", [0x0c, 0x01, 0x1c])
            .await?;
        self.execute(
            &WriteDefaultLinkPolicySettings::new(0x000f),
            "Write Default Link Policy",
        )
        .await?;
        // Do not inherit an adapter/driver-selected RSSI or extended inquiry
        // format. Standard results are small, universally supported, and carry
        // everything needed to page a discovered controller.
        self.execute(&WriteInquiryMode::new(0), "Write Inquiry Mode (standard)")
            .await?;
        self.execute(
            &WriteConnectionAceeptTimeout::new(HciDuration::from_u16(0x7d00)),
            "Write Connection Accept Timeout",
        )
        .await?;
        self.execute(&WritePageTimeout::new(0x2000), "Write Page Timeout")
            .await?;
        self.execute(
            &WritePageScanActivity::new(0x0050, 0x0012),
            "Write Page Scan Activity",
        )
        .await?;
        self.execute(
            &WritePageScanType::new(1),
            "Write Page Scan Type (interlaced)",
        )
        .await?;
        self.execute(&WriteScanEnable::new(0b10), "Write Scan Enable")
            .await?;
        Ok(())
    }

    async fn read_local_version(&mut self) -> Result<()> {
        let version: LocalVersionReply = self
            .execute_reply(
                &ReadLocalVersionInformation::new(),
                "short Read Local Version Information response",
            )
            .await?;
        self.info.hci_version = version.hci_version;
        self.info.hci_revision = version.hci_revision.get();
        self.info.lmp_version = version.lmp_version;
        self.info.manufacturer = version.manufacturer.get();
        self.info.lmp_subversion = version.lmp_subversion.get();
        Ok(())
    }

    async fn execute_reply<R: FromBytes, C: Cmd>(
        &self,
        command: &C,
        short: &'static str,
    ) -> Result<R> {
        let response = self.execute(command, short).await?;
        R::read_from_prefix(&response)
            .map(|(reply, _)| reply)
            .map_err(|_| Error::InvalidPacket(short))
    }

    fn firmware_identity(&self) -> FirmwareIdentity {
        FirmwareIdentity {
            vendor_id: self.info.usb_vendor_id,
            product_id: self.info.usb_product_id,
            hci_version: self.info.hci_version,
            hci_revision: self.info.hci_revision,
            manufacturer: self.info.manufacturer,
            lmp_subversion: self.info.lmp_subversion,
        }
    }

    pub fn info(&self) -> &ControllerInfo {
        &self.info
    }

    pub fn start_le(&self) -> Result<crate::transport::ble::HciLe> {
        crate::transport::ble::HciLe::start(self.controller.clone(), self.info.address)
    }

    /// Applies the short-lived host persona requested by a device profile.
    /// The manager serializes connection attempts and restores Polymer's
    /// neutral identity after the HID link is established.
    pub async fn set_host_identity(&self, name: &str, class_of_device: [u8; 3]) -> Result<()> {
        let mut local_name = [0; 248];
        let length = name.len().min(local_name.len() - 1);
        local_name[..length].copy_from_slice(&name.as_bytes()[..length]);
        self.execute(&WriteLocalName::new(local_name), "Write Local Name")
            .await?;
        self.execute(
            &WriteClassOfDevice::new(class_of_device),
            "Write Class Of Device",
        )
        .await?;
        Ok(())
    }
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }
    pub fn l2cap_frames(&self) -> L2capFrames {
        L2capFrames {
            data: self.l2cap_frames.subscribe(),
            signals: self.l2cap_signals.subscribe(),
        }
    }

    pub async fn inquiry(
        &self,
        duration_units: u8,
        max_responses: u8,
    ) -> Result<Vec<InquiryResult>> {
        self.inquiry_mode(duration_units, max_responses, false)
            .await
    }

    /// Performs inquiry with the Wii's LIAC rather than the normal GIAC.
    pub async fn limited_inquiry(
        &self,
        duration_units: u8,
        max_responses: u8,
    ) -> Result<Vec<InquiryResult>> {
        self.inquiry_mode(duration_units, max_responses, true).await
    }

    async fn inquiry_mode(
        &self,
        duration_units: u8,
        max_responses: u8,
        limited: bool,
    ) -> Result<Vec<InquiryResult>> {
        let duration_units = duration_units.clamp(1, 0x30);
        let lap = if limited {
            [0x00, 0x8b, 0x9e]
        } else {
            [0x33, 0x8b, 0x9e]
        };
        let mut results = Vec::new();
        self.execute_and_wait(
            &Inquiry::new(lap, duration_units, max_responses),
            "Inquiry",
            Duration::from_secs(u64::from(duration_units) * 2 + 3),
            "Bluetooth inquiry",
            |event| match event {
                Event::InquiryResults(mut batch) => {
                    results.append(&mut batch);
                    None
                }
                Event::InquiryComplete { status: 0 } => Some(Ok(std::mem::take(&mut results))),
                Event::InquiryComplete { status } => Some(Err(Error::HciStatus {
                    operation: "Inquiry",
                    status,
                })),
                _ => None,
            },
        )
        .await
    }

    /// Stops an active BR/EDR inquiry. A controller may report Command
    /// Disallowed if the inquiry completed between the UI toggle and this
    /// command, so callers stopping a background scanner may safely ignore
    /// that status.
    pub async fn cancel_inquiry(&self) -> Result<()> {
        self.execute(&InquiryCancel::new(), "Inquiry Cancel")
            .await?;
        Ok(())
    }

    pub async fn remote_name(&self, result: &InquiryResult) -> Result<String> {
        self.execute_and_wait(
            &RemoteNameRequest::new(
                result.addr.bd_addr(),
                PageScanRepetitionMode::R1,
                0,
                Self::decode::<ClockOffset>(&result.clock_offset.to_le_bytes()),
            ),
            "Remote Name Request",
            Duration::from_secs(8),
            "remote name",
            |event| match event {
                Event::RemoteNameComplete { status, addr, name } if addr == result.addr => {
                    Some(Self::status_result("Remote Name Request", status, name))
                }
                _ => None,
            },
        )
        .await
    }

    pub async fn remote_name_addr(&self, addr: DeviceAddr) -> Result<String> {
        self.remote_name(&InquiryResult {
            addr,
            class_of_device: [0; 3],
            clock_offset: 0,
            rssi: None,
        })
        .await
    }

    pub async fn read_remote_features(&self, handle: u16) -> Result<[u8; 8]> {
        self.execute_and_wait(
            &ReadRemoteSupportedFeatures::new(ConnHandle::new(handle)),
            "Read Remote Supported Features",
            Duration::from_secs(5),
            "remote supported features",
            |event| match event {
                Event::RemoteSupportedFeaturesComplete {
                    status,
                    handle: event_handle,
                    features,
                } if event_handle == handle => Some(Self::status_result(
                    "Read Remote Supported Features",
                    status,
                    features,
                )),
                _ => None,
            },
        )
        .await
    }

    pub async fn read_remote_extended_features(&self, handle: u16, page: u8) -> Result<[u8; 8]> {
        self.execute_and_wait(
            &ReadRemoteExtendedFeatures::new(ConnHandle::new(handle), page),
            "Read Remote Extended Features",
            Duration::from_secs(5),
            "remote extended features",
            |event| match event {
                Event::RemoteExtendedFeaturesComplete {
                    status,
                    handle: event_handle,
                    page: event_page,
                    features,
                    ..
                } if event_handle == handle && event_page == page => Some(Self::status_result(
                    "Read Remote Extended Features",
                    status,
                    features,
                )),
                _ => None,
            },
        )
        .await
    }

    pub async fn connect(&self, result: &InquiryResult) -> Result<u16> {
        self.connect_with_clock(result.addr, result.clock_offset | 0x8000)
            .await
    }

    pub async fn connect_addr(&self, addr: DeviceAddr) -> Result<u16> {
        self.connect_with_clock(addr, 0).await
    }

    pub(crate) async fn connect_with_clock(
        &self,
        addr: DeviceAddr,
        clock_offset: u16,
    ) -> Result<u16> {
        let _gate = self.connection_gate.read().await;
        let mut events = self.events.subscribe();
        match self.cancel_inquiry().await {
            Ok(())
            | Err(Error::HciStatus {
                operation: "Inquiry Cancel",
                status: 0x0c,
            }) => {}
            Err(error) => return Err(error),
        }
        // DM1/DH1/DM3/DH3/DM5/DH5, with the mandatory reserved bits used by HCI.
        for attempt in 1..=3 {
            match self
                .execute(
                    &CreateConnection::new(
                        addr.bd_addr(),
                        Self::decode::<PacketType>(&0xcc18u16.to_le_bytes()),
                        PageScanRepetitionMode::R1,
                        0,
                        Self::decode::<ClockOffset>(&clock_offset.to_le_bytes()),
                        AllowRoleSwitch::Allowed,
                    ),
                    "Create Connection",
                )
                .await
            {
                Ok(_) => break,
                Err(Error::HciStatus { status: 0x0c, .. }) if attempt < 3 => {
                    time::sleep(Duration::from_millis(250 * attempt)).await;
                }
                Err(error) => return Err(error),
            }
        }
        let result = self.wait_connection_complete(&mut events, addr).await;
        if matches!(result, Err(Error::Timeout(_))) {
            let cancel = self
                .execute(
                    &CreateConnectionCancel::new(addr.bd_addr()),
                    "Create Connection Cancel",
                )
                .await;
            match cancel {
                Ok(_) => self.abandon_connection(&mut events, addr).await,
                Err(_) => {
                    if let Some(handle) = self.connected_handle(addr) {
                        let _ = self.disconnect(handle).await;
                    }
                }
            }
        }
        result
    }

    /// Accepts an inbound ACL connection without requesting authentication.
    /// This is required for DualShock 3 and is also the reconnection path for
    /// Wii Remotes previously bonded to this adapter.
    pub async fn accept_connection(&self, addr: DeviceAddr) -> Result<u16> {
        self.accept_connection_with_role(addr, true).await
    }

    pub async fn accept_connection_with_role(
        &self,
        addr: DeviceAddr,
        become_master: bool,
    ) -> Result<u16> {
        let _gate = self.connection_gate.read().await;
        let mut events = self.events.subscribe();
        let role = if become_master {
            Role::Central
        } else {
            Role::Peripheral
        };
        self.execute(
            &AcceptConnectionRequest::new(addr.bd_addr(), role),
            "Accept Connection Request",
        )
        .await?;
        let result = self.wait_connection_complete(&mut events, addr).await;
        if matches!(result, Err(Error::Timeout(_))) {
            self.abandon_connection(&mut events, addr).await;
        }
        result
    }

    fn connected_handle(&self, addr: DeviceAddr) -> Option<u16> {
        self.links
            .iter()
            .find(|link| link.1 == addr)
            .map(|link| *link.key())
    }

    async fn wait_connection_complete(
        &self,
        events: &mut broadcast::Receiver<Event>,
        addr: DeviceAddr,
    ) -> Result<u16> {
        time::timeout(CONNECTION_TIMEOUT, self.connection_complete(events, addr))
            .await
            .map_err(|_| Error::Timeout("ACL connection"))?
    }

    async fn connection_complete(
        &self,
        events: &mut broadcast::Receiver<Event>,
        expected: DeviceAddr,
    ) -> Result<u16> {
        loop {
            match events.recv().await {
                Ok(Event::ConnectionComplete {
                    status,
                    handle,
                    addr,
                    ..
                }) if addr == expected => {
                    if status == 0 {
                        return Ok(handle);
                    }
                    return Err(Error::HciStatus {
                        operation: "Create/Accept Connection",
                        status,
                    });
                }
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    if let Some(handle) = self.connected_handle(expected) {
                        return Ok(handle);
                    }
                }
                Err(broadcast::error::RecvError::Closed) => return Err(Error::ChannelClosed),
            }
        }
    }

    /// Holds the connection gate until a connection the host gave up on
    /// reaches its final ConnectionComplete, and disconnects it if it
    /// completed late.
    async fn abandon_connection(&self, events: &mut broadcast::Receiver<Event>, addr: DeviceAddr) {
        let completion = time::timeout(
            ABANDONED_CONNECTION_TIMEOUT,
            self.connection_complete(events, addr),
        )
        .await;
        if let Ok(Ok(handle)) = completion {
            let _ = self.disconnect(handle).await;
        }
    }

    pub async fn reject_connection(&self, addr: DeviceAddr) -> Result<()> {
        self.execute(
            &RejectConnectionRequest::new(addr.bd_addr(), RejectReason::UnacceptableBdAddr),
            "Reject Connection Request",
        )
        .await?;
        Ok(())
    }

    /// Identifies the ACL currently using `handle`. The controller may assign
    /// a freed handle to a later connection, which gets a new identity.
    pub fn link(&self, handle: u16) -> Option<u64> {
        self.links.get(&handle).map(|link| link.0)
    }

    /// Disconnects `handle` only while it still names the ACL `link`. No ACL
    /// can be created until the controller acknowledges the Disconnect, so a
    /// freed handle cannot be reassigned between the check and the command.
    pub async fn disconnect_link(&self, handle: u16, link: u64) -> Result<()> {
        let _gate = self.connection_gate.write().await;
        if self.link(handle) != Some(link) {
            return Ok(());
        }
        self.disconnect(handle).await
    }

    async fn disconnect(&self, handle: u16) -> Result<()> {
        self.execute(
            &Disconnect::new(
                ConnHandle::new(handle),
                DisconnectReason::RemoteUserTerminatedConn,
            ),
            "Disconnect",
        )
        .await?;
        Ok(())
    }

    /// Starts BR/EDR authentication and optionally enables link encryption.
    /// Returns the link key created for `addr` if authentication paired.
    /// `events` must be subscribed before the peer could start pairing, so
    /// its LinkKeyNotification is not missed.
    /// Do not call this for DualShock 3; its inbound connection intentionally
    /// skips standard authentication.
    pub async fn authenticate(
        &self,
        handle: u16,
        addr: DeviceAddr,
        encrypt: bool,
        mut events: broadcast::Receiver<Event>,
    ) -> Result<Option<LinkKey>> {
        self.execute(
            &AuthenticationRequested::new(ConnHandle::new(handle)),
            "Authentication Requested",
        )
        .await?;
        time::timeout(Duration::from_secs(30), async {
            let mut key = None;
            Self::wait_event(&mut events, |event| match event {
                Event::LinkKeyNotification {
                    addr: event_addr,
                    key: value,
                    key_type,
                } if event_addr == addr => {
                    key = Some(LinkKey { value, key_type });
                    None
                }
                Event::AuthenticationComplete {
                    status,
                    handle: event_handle,
                } if event_handle == handle => {
                    Some(Self::status_result("Authentication Requested", status, ()))
                }
                Event::DisconnectionComplete {
                    handle: event_handle,
                    reason,
                    ..
                } if event_handle == handle => Some(Err(Error::HciStatus {
                    operation: "Authentication Requested",
                    status: reason,
                })),
                _ => None,
            })
            .await?;
            if encrypt {
                self.enable_encryption(&mut events, handle).await?;
            }
            Ok(key)
        })
        .await
        .map_err(|_| Error::Timeout("BR/EDR authentication"))?
    }

    async fn enable_encryption(
        &self,
        events: &mut broadcast::Receiver<Event>,
        handle: u16,
    ) -> Result<()> {
        self.execute(
            &SetConnectionEncryption::new(ConnHandle::new(handle), true),
            "Set Connection Encryption",
        )
        .await?;
        let (operation, status, enabled) = Self::wait_event(events, |event| match event {
            Event::EncryptionChange {
                status,
                handle: event_handle,
                enabled,
            } if event_handle == handle => Some(Ok(("Set Connection Encryption", status, enabled))),
            // Enabling encryption on an already encrypted bonded link
            // completes as a key refresh on Realtek controllers.
            Event::EncryptionKeyRefreshComplete {
                status,
                handle: event_handle,
            } if event_handle == handle => {
                Some(Ok(("Refresh Connection Encryption", status, true)))
            }
            Event::DisconnectionComplete {
                handle: event_handle,
                reason,
                ..
            } if event_handle == handle => Some(Ok(("Set Connection Encryption", reason, false))),
            _ => None,
        })
        .await?;
        if status == 0 && enabled {
            return Ok(());
        }
        Err(Error::HciStatus { operation, status })
    }

    async fn wait_event<T>(
        events: &mut broadcast::Receiver<Event>,
        mut matcher: impl FnMut(Event) -> Option<Result<T>>,
    ) -> Result<T> {
        loop {
            if let Some(result) = matcher(events.recv().await.map_err(|_| Error::ChannelClosed)?) {
                return result;
            }
        }
    }

    async fn execute_and_wait<T, C: Cmd>(
        &self,
        command: &C,
        operation: &'static str,
        timeout: Duration,
        timeout_label: &'static str,
        matcher: impl FnMut(Event) -> Option<Result<T>>,
    ) -> Result<T> {
        let mut events = self.events.subscribe();
        self.execute(command, operation).await?;
        time::timeout(timeout, Self::wait_event(&mut events, matcher))
            .await
            .map_err(|_| Error::Timeout(timeout_label))?
    }

    fn status_result<T>(operation: &'static str, status: u8, value: T) -> Result<T> {
        if status == 0 {
            Ok(value)
        } else {
            Err(Error::HciStatus { operation, status })
        }
    }

    pub async fn execute<C: Cmd + ?Sized>(
        &self,
        command: &C,
        operation: &'static str,
    ) -> Result<Bytes> {
        self.controller.execute(command, operation).await
    }

    fn decode<T: for<'a> FromHciBytes<'a>>(bytes: &[u8]) -> T {
        T::from_hci_bytes_complete(bytes).expect("fixed-size HCI parameter")
    }

    pub async fn send_l2cap(&self, handle: u16, pdu: &[u8], flushable: bool) -> Result<()> {
        for packet in AclPacket::fragment(
            handle,
            pdu,
            self.info.acl_data_packet_length as usize,
            flushable,
        )? {
            let (tx, rx) = oneshot::channel();
            self.acl_worker
                .send(AclWorkerMessage::Send {
                    packet,
                    completion: tx,
                })
                .await
                .map_err(|_| Error::ChannelClosed)?;
            rx.await.map_err(|_| Error::ChannelClosed)??;
        }
        Ok(())
    }
}

impl Drop for HciHost {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}
