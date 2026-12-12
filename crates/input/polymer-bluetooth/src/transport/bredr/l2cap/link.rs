use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::Duration,
};

use bytes::Bytes;
use tokio::{
    sync::{broadcast, mpsc, oneshot},
    time,
};

use crate::{
    Error, Result,
    transport::bredr::hci::{HciHost, L2capFrame, L2capFrames},
};

use super::{
    ConfigurationOption, DEFAULT_MTU, HID_CONTROL_PSM, HID_INTERRUPT_PSM, Packet, SIGNALING_CID,
    Signal, packet::FIRST_DYNAMIC_CID,
};

const OPEN_CHANNEL_TIMEOUT: Duration = Duration::from_secs(8);
const ACCEPT_CHANNEL_TIMEOUT: Duration = Duration::from_secs(30);

enum LinkCommand {
    Open {
        psm: u16,
        response: oneshot::Sender<Result<Channel>>,
    },
    Accept {
        psm: u16,
        response: oneshot::Sender<Result<Channel>>,
    },
    Send {
        remote_cid: u16,
        payload: Bytes,
        flushable: bool,
        response: oneshot::Sender<Result<()>>,
    },
    Close {
        local_cid: u16,
        remote_cid: u16,
    },
}

struct PendingChannel {
    psm: u16,
    local_cid: u16,
    remote_cid: u16,
    local_configured: bool,
    remote_configured: bool,
    response: oneshot::Sender<Result<Channel>>,
}

struct OpenChannel {
    remote_cid: u16,
    sender: mpsc::Sender<Bytes>,
}

struct StoredRequest {
    identifier: u8,
    psm: u16,
    remote_cid: u16,
}

#[derive(Clone)]
pub struct Link {
    commands: mpsc::Sender<LinkCommand>,
}

impl Link {
    pub fn new(host: Arc<HciHost>, handle: u16) -> Self {
        let frames = host.l2cap_frames();
        Self::new_with_frame_receiver(host, handle, frames)
    }

    pub fn new_with_frame_receiver(host: Arc<HciHost>, handle: u16, frames: L2capFrames) -> Self {
        let (commands, receiver) = mpsc::channel(64);
        let actor = LinkActor {
            host,
            handle: handle & 0x0fff,
            command_sender: commands.downgrade(),
            next_cid: FIRST_DYNAMIC_CID,
            next_identifier: 1,
            pending: HashMap::new(),
            connection_ids: HashMap::new(),
            configuration_ids: HashMap::new(),
            accepts: HashMap::new(),
            stored_requests: VecDeque::new(),
            channels: HashMap::new(),
        };
        tokio::spawn(actor.run(frames, receiver));
        Self { commands }
    }

    pub async fn open_channel(&self, psm: u16) -> Result<Channel> {
        self.request_channel(LinkRequest::Open, psm).await
    }

    pub async fn accept_channel(&self, psm: u16) -> Result<Channel> {
        self.request_channel(LinkRequest::Accept, psm).await
    }

    async fn request_channel(&self, request: LinkRequest, psm: u16) -> Result<Channel> {
        let (tx, rx) = oneshot::channel();
        let timeout = match request {
            LinkRequest::Open => OPEN_CHANNEL_TIMEOUT,
            LinkRequest::Accept => ACCEPT_CHANNEL_TIMEOUT,
        };
        let command = match request {
            LinkRequest::Open => LinkCommand::Open { psm, response: tx },
            LinkRequest::Accept => LinkCommand::Accept { psm, response: tx },
        };
        self.commands
            .send(command)
            .await
            .map_err(|_| Error::ChannelClosed)?;
        time::timeout(timeout, rx)
            .await
            .map_err(|_| Error::Timeout("L2CAP channel configuration"))?
            .map_err(|_| Error::ChannelClosed)?
    }
}

#[derive(Clone, Copy)]
enum LinkRequest {
    Open,
    Accept,
}

pub struct Channel {
    local_cid: u16,
    psm: u16,
    sender: ChannelSender,
    receiver: mpsc::Receiver<Bytes>,
}

#[derive(Clone)]
pub struct ChannelSender {
    remote_cid: u16,
    commands: mpsc::Sender<LinkCommand>,
}

impl Channel {
    pub fn psm(&self) -> u16 {
        self.psm
    }
    pub fn local_cid(&self) -> u16 {
        self.local_cid
    }
    pub fn remote_cid(&self) -> u16 {
        self.sender.remote_cid
    }

    pub fn sender(&self) -> ChannelSender {
        self.sender.clone()
    }

    pub async fn send(&self, payload: impl Into<Bytes>, flushable: bool) -> Result<()> {
        self.sender.send(payload, flushable).await
    }

    pub async fn receive(&mut self) -> Result<Bytes> {
        self.receiver.recv().await.ok_or(Error::ChannelClosed)
    }
}

impl ChannelSender {
    pub async fn send(&self, payload: impl Into<Bytes>, flushable: bool) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.commands
            .send(LinkCommand::Send {
                remote_cid: self.remote_cid,
                payload: payload.into(),
                flushable,
                response: tx,
            })
            .await
            .map_err(|_| Error::ChannelClosed)?;
        rx.await.map_err(|_| Error::ChannelClosed)?
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        let _ = self.sender.commands.try_send(LinkCommand::Close {
            local_cid: self.local_cid,
            remote_cid: self.sender.remote_cid,
        });
    }
}

struct LinkActor {
    host: Arc<HciHost>,
    handle: u16,
    command_sender: mpsc::WeakSender<LinkCommand>,
    next_cid: u16,
    next_identifier: u8,
    pending: HashMap<u16, PendingChannel>,
    connection_ids: HashMap<u8, u16>,
    configuration_ids: HashMap<u8, u16>,
    accepts: HashMap<u16, VecDeque<oneshot::Sender<Result<Channel>>>>,
    stored_requests: VecDeque<StoredRequest>,
    channels: HashMap<u16, OpenChannel>,
}

impl LinkActor {
    async fn run(mut self, mut frames: L2capFrames, mut commands: mpsc::Receiver<LinkCommand>) {
        loop {
            tokio::select! {
                command = commands.recv() => {
                    let Some(command) = command else { break; };
                    self.discard_abandoned().await;
                    self.handle_command(command).await;
                }
                frame = async {
                    tokio::select! {
                        biased;
                        frame = frames.signals.recv() => frame,
                        frame = frames.data.recv() => frame,
                    }
                } => self.handle_frame(frame).await,
            }
        }
        for (_, channel) in self.pending {
            let _ = channel.response.send(Err(Error::ChannelClosed));
        }
        for (_, waiters) in self.accepts {
            for waiter in waiters {
                let _ = waiter.send(Err(Error::ChannelClosed));
            }
        }
    }

    async fn handle_command(&mut self, command: LinkCommand) {
        match command {
            LinkCommand::Open { psm, response } => {
                if let Some(request) = self.take_stored_request(psm) {
                    let local_cid = self.allocate_cid_for_psm(request.psm);
                    self.accept_request(request, response, local_cid).await;
                } else {
                    self.send_connection_request(psm, response).await;
                }
            }
            LinkCommand::Accept { psm, response } => {
                if let Some(request) = self.take_stored_request(psm) {
                    let local_cid = self.allocate_cid_for_psm(request.psm);
                    self.accept_request(request, response, local_cid).await;
                } else {
                    self.accepts.entry(psm).or_default().push_back(response);
                }
            }
            LinkCommand::Send {
                remote_cid,
                payload,
                flushable,
                response,
            } => {
                let result = self
                    .host
                    .send_l2cap(
                        self.handle,
                        &Packet::new(remote_cid, payload).encode(),
                        flushable,
                    )
                    .await;
                let _ = response.send(result);
            }
            LinkCommand::Close {
                local_cid,
                remote_cid,
            } => {
                self.channels.remove(&local_cid);
                self.send_disconnection_request(remote_cid, local_cid).await;
            }
        }
    }

    fn take_stored_request(&mut self, psm: u16) -> Option<StoredRequest> {
        let index = self
            .stored_requests
            .iter()
            .position(|request| request.psm == psm)?;
        self.stored_requests.remove(index)
    }

    async fn send_connection_request(
        &mut self,
        psm: u16,
        response: oneshot::Sender<Result<Channel>>,
    ) {
        let local_cid = self.allocate_cid_for_psm(psm);
        let identifier = self.allocate_identifier();
        self.pending.insert(
            local_cid,
            PendingChannel {
                psm,
                local_cid,
                remote_cid: 0,
                local_configured: false,
                remote_configured: false,
                response,
            },
        );
        self.connection_ids.insert(identifier, local_cid);
        let signal = Signal::ConnectionRequest {
            identifier,
            psm,
            source_cid: local_cid,
        };
        if let Err(error) = self.send_signal(signal).await {
            self.fail_pending(local_cid, error);
        }
    }

    async fn handle_frame(&mut self, frame: Result<L2capFrame, broadcast::error::RecvError>) {
        let handle = self.handle;
        let frame = match frame {
            Ok(frame) => frame,
            Err(broadcast::error::RecvError::Lagged(skipped)) => {
                tracing::warn!(handle, skipped, "L2CAP frame stream lagged");
                return;
            }
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if frame.handle != handle {
            return;
        }
        let packet = match Packet::parse(&frame.pdu) {
            Ok(packet) => packet,
            Err(error) => {
                tracing::warn!(handle, %error, "invalid L2CAP PDU");
                return;
            }
        };
        if packet.channel_id != SIGNALING_CID {
            if let Some(channel) = self.channels.get(&packet.channel_id) {
                // A slow consumer must not stall HCI credit returns or other controllers.
                let _ = channel.sender.try_send(packet.payload);
            }
            return;
        }
        self.discard_abandoned().await;
        let signals = match Signal::parse_all(&packet.payload) {
            Ok(signals) => signals,
            Err(error) => {
                tracing::warn!(handle, %error, "invalid L2CAP signaling packet");
                return;
            }
        };
        for signal in signals {
            tracing::debug!(handle, ?signal, "received L2CAP signal");
            self.handle_signal(signal).await;
        }
    }

    async fn handle_signal(&mut self, signal: Signal) {
        match signal {
            Signal::ConnectionRequest {
                identifier,
                psm,
                source_cid,
            } => {
                let request = StoredRequest {
                    identifier,
                    psm,
                    remote_cid: source_cid,
                };
                self.on_connection_request(request).await;
            }
            Signal::ConnectionResponse {
                identifier,
                destination_cid,
                source_cid,
                result,
                ..
            } => {
                self.on_connection_response(identifier, destination_cid, source_cid, result)
                    .await
            }
            Signal::ConfigurationRequest {
                identifier,
                destination_cid,
                flags,
                options,
            } => {
                self.on_configuration_request(identifier, destination_cid, flags, options)
                    .await
            }
            Signal::ConfigurationResponse {
                identifier,
                source_cid,
                flags,
                result,
                ..
            } => {
                self.on_configuration_response(identifier, source_cid, flags, result)
                    .await
            }
            Signal::DisconnectionRequest {
                identifier,
                destination_cid,
                source_cid,
            } => {
                self.channels.remove(&destination_cid);
                self.fail_pending(
                    destination_cid,
                    Error::L2cap("peer disconnected during channel setup".into()),
                );
                let response = Signal::DisconnectionResponse {
                    identifier,
                    destination_cid,
                    source_cid,
                };
                let _ = self.send_signal(response).await;
            }
            Signal::EchoRequest { identifier, data } => {
                let _ = self
                    .send_signal(Signal::EchoResponse { identifier, data })
                    .await;
            }
            Signal::InformationRequest {
                identifier,
                info_type,
            } => {
                let (result, data) = Self::information_response(info_type);
                let response = Signal::InformationResponse {
                    identifier,
                    info_type,
                    result,
                    data,
                };
                let _ = self.send_signal(response).await;
            }
            Signal::CommandReject {
                identifier, reason, ..
            } => {
                if let Some(local_cid) = self
                    .connection_ids
                    .remove(&identifier)
                    .or_else(|| self.configuration_ids.remove(&identifier))
                {
                    self.fail_pending(
                        local_cid,
                        Error::L2cap(format!(
                            "signaling command rejected with reason 0x{reason:04x}"
                        )),
                    );
                }
            }
            _ => {}
        }
    }

    async fn on_connection_request(&mut self, request: StoredRequest) {
        let psm = request.psm;
        if let Some(response) = self.accepts.get_mut(&psm).and_then(VecDeque::pop_front) {
            let local_cid = self.allocate_cid_for_psm(psm);
            self.accept_request(request, response, local_cid).await;
        } else if let Some(outgoing_cid) = self.connection_ids.values().copied().find(|cid| {
            self.pending
                .get(cid)
                .is_some_and(|channel| channel.psm == psm)
        }) {
            self.coalesce_crossed_request(request, outgoing_cid).await;
        } else {
            self.stored_requests.push_back(request);
        }
    }

    /// Both peers may initiate the same HID PSM while authentication settles.
    /// Nintendo reports our request as pending and then sends its own. Merge
    /// the crossed requests by completing our caller with a freshly accepted
    /// channel. Reusing the outgoing CID leaves the peer's already-reserved
    /// endpoint ambiguous.
    async fn coalesce_crossed_request(&mut self, request: StoredRequest, outgoing_cid: u16) {
        let local_cid = self.allocate_cid_for_psm(request.psm);
        tracing::debug!(
            handle = self.handle,
            psm = request.psm,
            outgoing_cid,
            local_cid,
            source_cid = request.remote_cid,
            "coalescing crossed L2CAP connection requests"
        );
        self.connection_ids.retain(|_, cid| *cid != outgoing_cid);
        let Some(outgoing) = self.pending.remove(&outgoing_cid) else {
            return;
        };
        if outgoing.remote_cid != 0 {
            self.send_disconnection_request(outgoing.remote_cid, outgoing_cid)
                .await;
        }
        self.accept_request(request, outgoing.response, local_cid)
            .await;
    }

    async fn on_connection_response(
        &mut self,
        identifier: u8,
        destination_cid: u16,
        source_cid: u16,
        result: u16,
    ) {
        let Some(local_cid) = self.connection_ids.get(&identifier).copied() else {
            return;
        };
        if result == 1 {
            if destination_cid != 0
                && let Some(channel) = self.pending.get_mut(&local_cid)
            {
                channel.remote_cid = destination_cid;
            }
            return;
        }
        self.connection_ids.remove(&identifier);
        if local_cid == 0 {
            if result == 0 {
                self.send_disconnection_request(destination_cid, source_cid)
                    .await;
            }
            return;
        }
        if result != 0 || source_cid != local_cid {
            let psm = self.pending.get(&local_cid).map_or(0, |p| p.psm);
            self.fail_pending(
                local_cid,
                Error::L2cap(format!(
                    "connection to PSM 0x{psm:04x} rejected with result 0x{result:04x}"
                )),
            );
            return;
        }
        if let Some(channel) = self.pending.get_mut(&local_cid) {
            channel.remote_cid = destination_cid;
        }
        self.send_config_request(local_cid, destination_cid).await;
    }

    async fn on_configuration_request(
        &mut self,
        identifier: u8,
        destination_cid: u16,
        flags: u16,
        options: Vec<ConfigurationOption>,
    ) {
        let (result, response_options) = ConfigurationOption::negotiate(options);
        // Configuration Response carries the requester's Source CID,
        // i.e. the peer's endpoint. Echoing our Destination CID makes
        // the peer wait forever even though our local state looks ready.
        let source_cid = self
            .pending
            .get(&destination_cid)
            .map(|channel| channel.remote_cid)
            .or_else(|| {
                self.channels
                    .get(&destination_cid)
                    .map(|channel| channel.remote_cid)
            })
            .unwrap_or(destination_cid);
        let response = Signal::ConfigurationResponse {
            identifier,
            source_cid,
            flags,
            result,
            options: response_options,
        };
        let _ = self.send_signal(response).await;
        if result == 0 {
            if let Some(channel) = self.pending.get_mut(&destination_cid) {
                channel.remote_configured = flags & 1 == 0;
            }
            self.finish_if_ready(destination_cid);
        }
    }

    async fn on_configuration_response(
        &mut self,
        identifier: u8,
        source_cid: u16,
        flags: u16,
        result: u16,
    ) {
        let local_cid = self
            .configuration_ids
            .remove(&identifier)
            .unwrap_or(source_cid);
        let Some(remote_cid) = self
            .pending
            .get(&local_cid)
            .map(|channel| channel.remote_cid)
        else {
            return;
        };
        if result != 0 {
            self.fail_pending(
                local_cid,
                Error::L2cap(format!("configuration rejected with result 0x{result:04x}")),
            );
            self.send_disconnection_request(remote_cid, local_cid).await;
            return;
        }
        if flags & 1 != 0 {
            self.send_config_request(local_cid, remote_cid).await;
            return;
        }
        if let Some(channel) = self.pending.get_mut(&local_cid) {
            channel.local_configured = true;
        }
        self.finish_if_ready(local_cid);
    }

    fn information_response(info_type: u16) -> (u16, Bytes) {
        match info_type {
            // Connectionless MTU. Basic-mode HID itself uses dynamic channels,
            // but peers are allowed to query this mandatory information type.
            0x0001 => (0, Bytes::copy_from_slice(&DEFAULT_MTU.to_le_bytes())),
            // No extended L2CAP modes are implemented.
            0x0002 => (0, Bytes::copy_from_slice(&0u32.to_le_bytes())),
            // Signaling CID 0x0001 is the only fixed BR/EDR channel we expose.
            0x0003 => (0, Bytes::from_static(&[0x02, 0, 0, 0, 0, 0, 0, 0])),
            _ => (1, Bytes::new()), // not supported
        }
    }

    async fn accept_request(
        &mut self,
        request: StoredRequest,
        response: oneshot::Sender<Result<Channel>>,
        local_cid: u16,
    ) {
        self.pending.insert(
            local_cid,
            PendingChannel {
                psm: request.psm,
                local_cid,
                remote_cid: request.remote_cid,
                local_configured: false,
                remote_configured: false,
                response,
            },
        );
        let connection_response = Signal::ConnectionResponse {
            identifier: request.identifier,
            destination_cid: local_cid,
            source_cid: request.remote_cid,
            result: 0,
            status: 0,
        };
        if let Err(error) = self.send_signal(connection_response).await {
            self.fail_pending(local_cid, error);
            return;
        }
        self.send_config_request(local_cid, request.remote_cid)
            .await;
    }

    async fn send_config_request(&mut self, local_cid: u16, destination_cid: u16) {
        let config_id = self.allocate_identifier();
        self.configuration_ids.insert(config_id, local_cid);
        let config = Signal::ConfigurationRequest {
            identifier: config_id,
            destination_cid,
            flags: 0,
            // The default BR/EDR MTU is sufficient for controller HID reports.
            // Nintendo's reconnect state machine expects the host side of the
            // control channel to use the option-free request seen from BlueZ.
            options: Vec::new(),
        };
        if let Err(error) = self.send_signal(config).await {
            self.fail_pending(local_cid, error);
        }
    }

    async fn send_disconnection_request(&mut self, destination_cid: u16, source_cid: u16) {
        let identifier = self.allocate_identifier();
        let disconnect = Signal::DisconnectionRequest {
            identifier,
            destination_cid,
            source_cid,
        };
        let _ = self.send_signal(disconnect).await;
    }

    async fn discard_abandoned(&mut self) {
        for waiters in self.accepts.values_mut() {
            waiters.retain(|waiter| !waiter.is_closed());
        }
        let abandoned: Vec<u16> = self
            .pending
            .iter()
            .filter(|(_, channel)| channel.response.is_closed())
            .map(|(local_cid, _)| *local_cid)
            .collect();
        for local_cid in abandoned {
            let Some(channel) = self.pending.remove(&local_cid) else {
                continue;
            };
            for cid in self
                .connection_ids
                .values_mut()
                .chain(self.configuration_ids.values_mut())
                .filter(|cid| **cid == local_cid)
            {
                *cid = 0;
            }
            if channel.remote_cid != 0 {
                self.send_disconnection_request(channel.remote_cid, local_cid)
                    .await;
            }
        }
    }

    fn finish_if_ready(&mut self, local_cid: u16) {
        if !self
            .pending
            .get(&local_cid)
            .is_some_and(|channel| channel.local_configured && channel.remote_configured)
        {
            return;
        }
        let pending = self.pending.remove(&local_cid).unwrap();
        let (sender, receiver) = mpsc::channel(128);
        self.channels.insert(
            local_cid,
            OpenChannel {
                remote_cid: pending.remote_cid,
                sender,
            },
        );
        let Some(commands) = self.command_sender.upgrade() else {
            let _ = pending.response.send(Err(Error::ChannelClosed));
            return;
        };
        let channel = Channel {
            local_cid: pending.local_cid,
            psm: pending.psm,
            sender: ChannelSender {
                remote_cid: pending.remote_cid,
                commands,
            },
            receiver,
        };
        let _ = pending.response.send(Ok(channel));
    }

    fn fail_pending(&mut self, local_cid: u16, error: Error) {
        if let Some(channel) = self.pending.remove(&local_cid) {
            let _ = channel.response.send(Err(error));
        }
    }

    fn allocate_cid_for_psm(&mut self, psm: u16) -> u16 {
        let preferred = match psm {
            // Match the stable host CIDs used by BlueRetro's known-good Nintendo
            // page/reconnect path. They are scoped to one ACL link, so the same
            // values can be used for every physical controller.
            HID_CONTROL_PSM => Some(0x0080),
            HID_INTERRUPT_PSM => Some(0x0090),
            _ => None,
        };
        if let Some(cid) = preferred
            && !self.pending.contains_key(&cid)
            && !self.channels.contains_key(&cid)
        {
            return cid;
        }
        loop {
            let candidate = self.next_cid;
            self.next_cid = if self.next_cid == u16::MAX {
                FIRST_DYNAMIC_CID
            } else {
                self.next_cid + 1
            };
            if !self.pending.contains_key(&candidate) && !self.channels.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    fn allocate_identifier(&mut self) -> u8 {
        let identifier = self.next_identifier.max(1);
        self.next_identifier = if identifier == u8::MAX {
            1
        } else {
            identifier + 1
        };
        identifier
    }

    async fn send_signal(&self, signal: Signal) -> Result<()> {
        tracing::debug!(handle = self.handle, ?signal, "sending L2CAP signal");
        self.host
            .send_l2cap(
                self.handle,
                &Packet::new(SIGNALING_CID, signal.encode()).encode(),
                false,
            )
            .await
    }
}
