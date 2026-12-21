use std::{sync::Arc, time::Duration};

use bt_hci::{
    ControllerToHostPacket, FromHciBytes, PacketKind, WriteHci,
    cmd::{
        AsyncCmd, Cmd, Error as CmdError, Opcode, SyncCmd,
        controller_baseband::{
            HostBufferSize, Reset, SetControllerToHostFlowControl, SetEventMask, SetEventMaskPage2,
        },
    },
    controller::{Controller, ControllerCmdAsync, ControllerCmdSync},
    data,
    event::{Event as RawEvent, le::LeEvent},
    param::Status,
};
use bytes::Bytes;
use dashmap::DashSet;
use tokio::{
    sync::{Mutex, mpsc, oneshot},
    task::JoinHandle,
    time,
};

use crate::{Error, Result};

use super::{
    AclPacket, Event,
    dispatch::Incoming,
    transport::{AclSender, CommandSender, HciReceiver},
};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(6);
const LE_PACKET_SIZE: usize = 4 + 1024;

type Pending = Option<(Opcode, oneshot::Sender<(u8, Bytes)>)>;

pub struct HciController {
    command: CommandSender,
    acl: Mutex<AclSender>,
    command_lock: Mutex<()>,
    pending: std::sync::Mutex<Pending>,
    le_handles: DashSet<u16>,
    le_packets: Mutex<mpsc::Receiver<(PacketKind, Bytes)>>,
}

struct Router {
    controller: Arc<HciController>,
    classic: mpsc::Sender<Incoming>,
    le: mpsc::Sender<(PacketKind, Bytes)>,
}

impl HciController {
    pub(super) fn start(
        command: CommandSender,
        receiver: HciReceiver,
        acl: AclSender,
    ) -> (Arc<Self>, mpsc::Receiver<Incoming>, JoinHandle<()>) {
        let (classic, classic_packets) = mpsc::channel(256);
        let (le, le_packets) = mpsc::channel(256);
        let controller = Arc::new(Self {
            command,
            acl: Mutex::new(acl),
            command_lock: Mutex::new(()),
            pending: std::sync::Mutex::new(None),
            le_handles: DashSet::new(),
            le_packets: Mutex::new(le_packets),
        });
        let router = Router {
            controller: controller.clone(),
            classic,
            le,
        };
        (
            controller,
            classic_packets,
            tokio::spawn(router.run(receiver)),
        )
    }

    pub async fn execute<C: Cmd + ?Sized>(
        &self,
        command: &C,
        operation: &'static str,
    ) -> Result<Bytes> {
        let (status, parameters) = self.run(command).await?;
        if status != 0 {
            return Err(Error::HciStatus { operation, status });
        }
        Ok(parameters)
    }

    async fn run<C: Cmd + ?Sized>(&self, command: &C) -> Result<(u8, Bytes)> {
        let mut packet = Vec::with_capacity(WriteHci::size(command));
        WriteHci::write_hci(command, &mut packet)
            .map_err(|_| Error::InvalidPacket("could not encode HCI command"))?;
        let _guard = self.command_lock.lock().await;
        let (sender, receiver) = oneshot::channel();
        *self.pending.lock().expect("pending command lock") = Some((C::OPCODE, sender));
        tracing::trace!(opcode = ?C::OPCODE, "HCI command");
        self.command.send(&packet).await?;
        time::timeout(COMMAND_TIMEOUT, receiver)
            .await
            .map_err(|_| Error::Timeout("HCI command completion"))?
            .map_err(|_| Error::ChannelClosed)
    }

    fn complete(&self, opcode: Opcode, status: u8, parameters: &[u8]) {
        let mut pending = self.pending.lock().expect("pending command lock");
        if pending
            .as_ref()
            .is_some_and(|(expected, _)| *expected == opcode)
            && let Some((_, sender)) = pending.take()
        {
            let _ = sender.send((status, Bytes::copy_from_slice(parameters)));
        }
    }

    pub async fn write_acl(&self, packet: &[u8]) -> Result<()> {
        self.acl.lock().await.send(packet).await
    }

    fn is_shared_setup(opcode: Opcode) -> bool {
        [
            Reset::OPCODE,
            SetEventMask::OPCODE,
            SetEventMaskPage2::OPCODE,
            HostBufferSize::OPCODE,
            SetControllerToHostFlowControl::OPCODE,
        ]
        .contains(&opcode)
    }
}

impl Router {
    async fn run(self, mut receiver: HciReceiver) {
        loop {
            let (kind, bytes) = match receiver.receive().await {
                Ok(packet) => packet,
                Err(error) => {
                    tracing::error!(%error, "Bluetooth HCI receiver stopped");
                    break;
                }
            };
            let routed = match kind {
                PacketKind::Event => self.route_event(bytes).await,
                PacketKind::AclData => self.route_acl(bytes).await,
                _ => true,
            };
            if !routed {
                break;
            }
        }
    }

    async fn route_event(&self, bytes: Bytes) -> bool {
        let event = match RawEvent::from_hci_bytes_complete(&bytes) {
            Ok(event) => event,
            Err(error) => {
                tracing::debug!(?error, "dropping unparsable HCI event");
                return true;
            }
        };
        let le_handles = &self.controller.le_handles;
        match event {
            RawEvent::CommandComplete(complete) => {
                if let Some((&status, parameters)) = complete.bytes.split_first() {
                    self.controller
                        .complete(complete.cmd_opcode, status, parameters);
                }
            }
            RawEvent::CommandStatus(status) => {
                self.controller
                    .complete(status.cmd_opcode, status.status.into_inner(), &[]);
            }
            RawEvent::Le(event) => {
                if let Some(handle) = Self::le_connection(&event) {
                    le_handles.insert(handle);
                }
                self.forward_le(bytes.clone());
            }
            RawEvent::DisconnectionComplete(event)
                if le_handles.remove(&event.handle.raw()).is_some() =>
            {
                self.forward_le(bytes.clone());
            }
            RawEvent::EncryptionChangeV1(event) if le_handles.contains(&event.handle.raw()) => {
                self.forward_le(bytes.clone());
            }
            RawEvent::EncryptionKeyRefreshComplete(event)
                if le_handles.contains(&event.handle.raw()) =>
            {
                self.forward_le(bytes.clone());
            }
            RawEvent::NumberOfCompletedPackets(event) => {
                let (le, classic): (Vec<_>, Vec<_>) = event
                    .completed_packets
                    .iter()
                    .filter_map(|entry| {
                        Some((
                            entry.handle().ok()?.raw(),
                            entry.num_completed_packets().ok()?,
                        ))
                    })
                    .partition(|(handle, _)| le_handles.contains(handle));
                if !le.is_empty() {
                    self.forward_le(Self::completed_packets(&le));
                }
                if !classic.is_empty() {
                    return self
                        .classic
                        .send(Incoming::Event(Event::NumberOfCompletedPackets(classic)))
                        .await
                        .is_ok();
                }
            }
            event => {
                if let Some(event) = Event::from_raw(event) {
                    return self.classic.send(Incoming::Event(event)).await.is_ok();
                }
            }
        }
        true
    }

    fn le_connection(event: &LeEvent) -> Option<u16> {
        let (status, handle) = match event {
            LeEvent::LeConnectionComplete(event) => (event.status, event.handle),
            LeEvent::LeEnhancedConnectionComplete(event) => (event.status, event.handle),
            LeEvent::LeEnhancedConnectionCompleteV2(event) => (event.status, event.handle),
            _ => return None,
        };
        (status == Status::SUCCESS).then_some(handle.raw())
    }

    fn completed_packets(entries: &[(u16, u16)]) -> Bytes {
        let mut event = vec![0x13, (1 + entries.len() * 4) as u8, entries.len() as u8];
        for (handle, count) in entries {
            event.extend_from_slice(&handle.to_le_bytes());
            event.extend_from_slice(&count.to_le_bytes());
        }
        Bytes::from(event)
    }

    fn forward_le(&self, bytes: Bytes) {
        let _ = self.le.try_send((PacketKind::Event, bytes));
    }

    async fn route_acl(&self, bytes: Bytes) -> bool {
        let handle = bytes.get(..2).map_or(0, |header| {
            u16::from_le_bytes([header[0], header[1]]) & 0x0fff
        });
        if self.controller.le_handles.contains(&handle) {
            let _ = self.le.try_send((PacketKind::AclData, bytes));
            return true;
        }
        match AclPacket::parse(&bytes) {
            Ok(packet) => self.classic.send(Incoming::Acl(packet)).await.is_ok(),
            Err(error) => {
                tracing::warn!(%error, "dropping malformed ACL packet");
                true
            }
        }
    }
}

impl embedded_io::Error for Error {
    fn kind(&self) -> embedded_io::ErrorKind {
        embedded_io::ErrorKind::Other
    }
}

#[derive(Clone)]
pub struct LeController(pub Arc<HciController>);

impl embedded_io::ErrorType for LeController {
    type Error = Error;
}

impl LeController {
    async fn run<C: Cmd + ?Sized>(
        &self,
        command: &C,
    ) -> std::result::Result<Bytes, CmdError<Error>> {
        if HciController::is_shared_setup(C::OPCODE) {
            return Ok(Bytes::new());
        }
        let (status, parameters) = self.0.run(command).await.map_err(CmdError::Io)?;
        Status::from(status).to_result()?;
        Ok(parameters)
    }
}

impl<C: SyncCmd + ?Sized> ControllerCmdSync<C> for LeController {
    async fn exec(&self, command: &C) -> std::result::Result<C::Return, CmdError<Error>> {
        let parameters = self.run(command).await?;
        C::Return::from_hci_bytes_complete(&parameters)
            .map_err(|_| CmdError::Io(Error::InvalidPacket("short HCI command return")))
    }
}

impl<C: AsyncCmd + ?Sized> ControllerCmdAsync<C> for LeController {
    async fn exec(&self, command: &C) -> std::result::Result<(), CmdError<Error>> {
        self.run(command).await.map(|_| ())
    }
}

impl Controller for LeController {
    type Buffer<'a> = [u8; LE_PACKET_SIZE];

    fn alloc_buf(&self) -> std::result::Result<Self::Buffer<'_>, Self::Error> {
        Ok([0; LE_PACKET_SIZE])
    }

    async fn write_acl_data(&self, packet: &data::AclPacket<'_>) -> Result<()> {
        let mut bytes = Vec::with_capacity(packet.size());
        packet
            .write_hci(&mut bytes)
            .map_err(|_| Error::InvalidPacket("could not encode ACL packet"))?;
        self.0.write_acl(&bytes).await
    }

    async fn write_sync_data(&self, _packet: &data::SyncPacket<'_>) -> Result<()> {
        Err(Error::Unsupported("synchronous data"))
    }

    async fn write_iso_data(&self, _packet: &data::IsoPacket<'_>) -> Result<()> {
        Err(Error::Unsupported("isochronous data"))
    }

    async fn read<'a>(
        &self,
        buffer: &'a mut Self::Buffer<'_>,
    ) -> Result<ControllerToHostPacket<'a>> {
        let (kind, bytes) = self
            .0
            .le_packets
            .lock()
            .await
            .recv()
            .await
            .ok_or(Error::ChannelClosed)?;
        let length = bytes.len().min(buffer.len());
        buffer[..length].copy_from_slice(&bytes[..length]);
        ControllerToHostPacket::from_hci_bytes_with_kind(kind, &buffer[..length])
            .map(|(packet, _)| packet)
            .map_err(|_| Error::InvalidPacket("malformed LE packet"))
    }
}
