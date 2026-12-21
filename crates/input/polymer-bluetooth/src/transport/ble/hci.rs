use std::{
    cell::RefCell,
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant as StdInstant},
};

use async_trait::async_trait;
use bt_hci::param::LeAdvReportsIter;
use btleplug::api::WriteType;
use bytes::Bytes;
use futures::{StreamExt, future::LocalBoxFuture, stream::FuturesUnordered};
use tokio::sync::{Notify, broadcast, mpsc, oneshot};
use trouble_host::prelude::{
    AddrKind, Address, BleHostError, Central, ConnectConfig, Connection, ConnectionEvent,
    DefaultPacketPool, EventHandler, GattClient, HostResources, RequestedConnParams, ScanConfig,
    Scanner, Stack, Uuid as GattUuid,
};
use uuid::Uuid;

use crate::{
    AddressKind, ConnectionState, DeviceAddr, DisconnectReceiver, Error, ReportReceiver, Result,
    Transport,
    transport::{
        AtomicConnectionState,
        bredr::hci::{HciController, LeController},
    },
};

use super::{BleCentral, BleDevice, GattNotification, GattProfile};

type LeStack<'a> = Stack<'a, LeController, DefaultPacketPool>;
type LeConnection<'a> = Connection<'a, DefaultPacketPool>;
type Client<'a> = GattClient<'a, LeController, DefaultPacketPool, 8>;

const CONNECTIONS: usize = 4;
const SCAN_INTERVAL: Duration = Duration::from_millis(100);
const SCAN_WINDOW: Duration = Duration::from_millis(50);

enum Request {
    Scan {
        duration: Duration,
        reply: oneshot::Sender<Result<Vec<BleDevice>>>,
    },
    StopScan,
    Connect {
        addr: DeviceAddr,
        profile: GattProfile,
        channels: Channels,
        timeout: Duration,
        reply: oneshot::Sender<Result<Link>>,
    },
}

enum Operation {
    Write {
        data: Vec<u8>,
        reply: oneshot::Sender<Result<()>>,
    },
    Disconnect,
}

struct Link {
    operations: mpsc::UnboundedSender<Operation>,
    input: Uuid,
}

#[derive(Clone)]
struct Channels {
    reports: broadcast::Sender<Bytes>,
    notifications: broadcast::Sender<GattNotification>,
    responses: broadcast::Sender<Bytes>,
    disconnects: broadcast::Sender<()>,
    state: AtomicConnectionState,
}

struct Handles {
    input: (u16, Uuid),
    output: u16,
    response: Option<u16>,
}

#[derive(Default)]
struct Reports {
    found: RefCell<Option<HashMap<DeviceAddr, BleDevice>>>,
    stop: Notify,
}

#[derive(Clone)]
pub struct HciLe {
    requests: mpsc::UnboundedSender<Request>,
    address: DeviceAddr,
}

impl HciLe {
    pub fn start(controller: Arc<HciController>, address: DeviceAddr) -> Result<Self> {
        let (requests, receiver) = mpsc::unbounded_channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        std::thread::Builder::new()
            .name("polymer-ble".into())
            .spawn(move || runtime.block_on(Self::serve(controller, receiver)))?;
        Ok(Self { requests, address })
    }

    async fn serve(controller: Arc<HciController>, mut requests: mpsc::UnboundedReceiver<Request>) {
        let mut resources = HostResources::<DefaultPacketPool, CONNECTIONS, 1>::new();
        let stack = trouble_host::new(LeController(controller), &mut resources).build();
        let reports = Reports::default();
        let mut runner = stack.runner();
        let serve = async {
            let mut tasks = FuturesUnordered::<LocalBoxFuture<'_, ()>>::new();
            loop {
                tokio::select! {
                    request = requests.recv() => match request {
                        Some(request) => tasks.push(Box::pin(Self::handle(&stack, &reports, request))),
                        None => break,
                    },
                    Some(()) = tasks.next(), if !tasks.is_empty() => {}
                }
            }
        };
        tokio::select! {
            result = runner.run_with_handler(&reports) => {
                if let Err(error) = result {
                    tracing::error!(?error, "Bluetooth LE host stopped");
                }
            }
            () = serve => {}
        }
    }

    async fn handle(stack: &LeStack<'_>, reports: &Reports, request: Request) {
        match request {
            Request::Scan { duration, reply } => {
                let _ = reply.send(Self::scan_reports(stack, reports, duration).await);
            }
            Request::StopScan => reports.stop.notify_waiters(),
            Request::Connect {
                addr,
                profile,
                channels,
                timeout,
                reply,
            } => match Self::connect_link(stack, addr, timeout).await {
                Ok(connection) => {
                    Self::run_link(stack, connection, profile, channels, reply).await;
                }
                Err(error) => {
                    let _ = reply.send(Err(error));
                }
            },
        }
    }

    async fn scan_reports(
        stack: &LeStack<'_>,
        reports: &Reports,
        duration: Duration,
    ) -> Result<Vec<BleDevice>> {
        let mut central = stack.central();
        let mut scanner = Scanner::new(&mut central);
        reports.found.replace(Some(HashMap::new()));
        let config = ScanConfig {
            interval: Self::duration(SCAN_INTERVAL),
            window: Self::duration(SCAN_WINDOW),
            ..ScanConfig::default()
        };
        let session = scanner.scan(&config).await.map_err(Self::error)?;
        tokio::select! {
            () = tokio::time::sleep(duration) => {}
            () = reports.stop.notified() => {}
        }
        session.stop().await;
        let mut found: Vec<_> = reports
            .found
            .take()
            .unwrap_or_default()
            .into_values()
            .collect();
        found.sort_by_key(|device| std::cmp::Reverse(device.rssi));
        Ok(found)
    }

    async fn connect_link<'a>(
        stack: &'a LeStack<'_>,
        addr: DeviceAddr,
        timeout: Duration,
    ) -> Result<LeConnection<'a>> {
        let kind = match addr.kind() {
            AddressKind::Public => AddrKind::PUBLIC,
            AddressKind::Random => AddrKind::RANDOM,
        };
        let target = [Address {
            kind,
            addr: addr.bd_addr(),
        }];
        let config = ConnectConfig {
            scan_config: ScanConfig {
                filter_accept_list: &target,
                interval: Self::duration(SCAN_INTERVAL),
                window: Self::duration(SCAN_WINDOW),
                ..ScanConfig::default()
            },
            connect_params: RequestedConnParams {
                min_connection_interval: embassy_time::Duration::from_micros(7_500),
                max_connection_interval: embassy_time::Duration::from_millis(15),
                supervision_timeout: embassy_time::Duration::from_secs(4),
                ..RequestedConnParams::default()
            },
        };
        let mut central: Central<'_, LeController, DefaultPacketPool> = stack.central();
        tokio::time::timeout(timeout, central.connect(&config))
            .await
            .map_err(|_| Error::Timeout("BLE advertisement"))?
            .map_err(Self::error)
    }

    async fn run_link(
        stack: &LeStack<'_>,
        connection: LeConnection<'_>,
        profile: GattProfile,
        channels: Channels,
        reply: oneshot::Sender<Result<Link>>,
    ) {
        let client = match Client::new(stack, &connection).await {
            Ok(client) => client,
            Err(error) => {
                let _ = reply.send(Err(Self::error(error)));
                return;
            }
        };
        let session = Self::session(&connection, &client, profile, channels.clone(), reply);
        tokio::select! {
            _ = client.task() => {}
            () = session => {}
        }
        connection.disconnect();
        channels.state.store(ConnectionState::Disconnected);
        let _ = channels.disconnects.send(());
    }

    async fn session(
        connection: &LeConnection<'_>,
        client: &Client<'_>,
        profile: GattProfile,
        channels: Channels,
        reply: oneshot::Sender<Result<Link>>,
    ) {
        let mut listener = match client.listen_all() {
            Ok(listener) => listener,
            Err(error) => {
                let _ = reply.send(Err(Self::error(error)));
                return;
            }
        };
        let handles = match Self::configure(client, &profile).await {
            Ok(handles) => handles,
            Err(error) => {
                let _ = reply.send(Err(error));
                return;
            }
        };
        let (operations, mut pending) = mpsc::unbounded_channel();
        channels.state.store(ConnectionState::Connected);
        if reply
            .send(Ok(Link {
                operations,
                input: handles.input.1,
            }))
            .is_err()
        {
            return;
        }
        loop {
            tokio::select! {
                notification = listener.next() => {
                    channels.publish(&handles, notification.handle(), notification.as_ref());
                }
                operation = pending.recv() => match operation {
                    Some(Operation::Write { data, reply }) => {
                        let _ = reply.send(Self::write(client, &profile, handles.output, &data).await);
                    }
                    Some(Operation::Disconnect) | None => break,
                },
                event = connection.next() => {
                    if matches!(event, ConnectionEvent::Disconnected { .. }) {
                        break;
                    }
                }
            }
        }
    }

    async fn configure(client: &Client<'_>, profile: &GattProfile) -> Result<Handles> {
        let service = client
            .services_by_uuid(&Self::uuid(profile.service))
            .await
            .map_err(Self::error)?
            .into_iter()
            .next()
            .ok_or(Error::Unsupported("BLE controller service is missing"))?;
        let mut input = None;
        for uuid in std::iter::once(&profile.input).chain(&profile.input_fallbacks) {
            if let Ok(characteristic) = client
                .characteristic_by_uuid::<[u8]>(&service, &Self::uuid(*uuid))
                .await
            {
                input = Some((characteristic, *uuid));
                break;
            }
        }
        let (input, input_uuid) = input.ok_or(Error::Unsupported(
            "BLE input notification characteristic is missing",
        ))?;
        let output = client
            .characteristic_by_uuid::<[u8]>(&service, &Self::uuid(profile.output))
            .await
            .map_err(|_| Error::Unsupported("BLE output characteristic is missing"))?;
        let response = match profile.response {
            Some(uuid) => Some(
                client
                    .characteristic_by_uuid::<[u8]>(&service, &Self::uuid(uuid))
                    .await
                    .map_err(|_| {
                        Error::Unsupported("BLE command response characteristic is missing")
                    })?,
            ),
            None => None,
        };
        let cccds: Vec<u16> = response
            .iter()
            .chain([&input])
            .map(|characteristic| {
                characteristic.cccd_handle.ok_or(Error::Unsupported(
                    "BLE characteristic does not support notifications",
                ))
            })
            .collect::<Result<_>>()?;
        for cccd in &cccds {
            client
                .write_handle(*cccd, &[0x01, 0x00])
                .await
                .map_err(Self::error)?;
        }
        Ok(Handles {
            input: (input.handle, input_uuid),
            output: output.handle,
            response: response.map(|response| response.handle),
        })
    }

    async fn write(
        client: &Client<'_>,
        profile: &GattProfile,
        handle: u16,
        data: &[u8],
    ) -> Result<()> {
        let result = match profile.output_write_type {
            WriteType::WithResponse => client.write_handle(handle, data).await,
            WriteType::WithoutResponse => client.write_handle_without_response(handle, data).await,
        };
        result.map_err(Self::error)
    }

    fn uuid(uuid: Uuid) -> GattUuid {
        GattUuid::from(uuid.as_u128())
    }

    fn duration(duration: Duration) -> embassy_time::Duration {
        embassy_time::Duration::from_micros(duration.as_micros() as u64)
    }

    fn error<E: std::fmt::Debug>(error: BleHostError<E>) -> Error {
        match error {
            BleHostError::BleHost(trouble_host::Error::Timeout) => {
                Error::Timeout("BLE advertisement")
            }
            error => Error::Platform(format!("Bluetooth LE host error: {error:?}")),
        }
    }

    fn submit(&self, request: Request) -> Result<()> {
        self.requests
            .send(request)
            .map_err(|_| Error::ChannelClosed)
    }
}

impl Channels {
    fn new() -> Self {
        Self {
            reports: broadcast::channel(256).0,
            notifications: broadcast::channel(512).0,
            responses: broadcast::channel(32).0,
            disconnects: broadcast::channel(8).0,
            state: AtomicConnectionState::default(),
        }
    }

    fn publish(&self, handles: &Handles, handle: u16, value: &[u8]) {
        let value = Bytes::copy_from_slice(value);
        if handle == handles.input.0 {
            let _ = self.reports.send(value.clone());
            let _ = self.notifications.send(GattNotification {
                uuid: handles.input.1,
                value,
                received_at: StdInstant::now(),
            });
        } else if Some(handle) == handles.response {
            let _ = self.responses.send(value);
        }
    }
}

impl EventHandler for Reports {
    fn on_adv_reports(&self, reports: LeAdvReportsIter) {
        let mut found = self.found.borrow_mut();
        let Some(found) = found.as_mut() else {
            return;
        };
        for report in reports.flatten() {
            let kind = if report.addr_kind == AddrKind::PUBLIC {
                AddressKind::Public
            } else {
                AddressKind::Random
            };
            let mut bytes = report.addr.into_inner();
            bytes.reverse();
            let addr = DeviceAddr::new(bytes, kind);
            let device = found.entry(addr).or_insert_with(|| BleDevice {
                addr,
                name: None,
                rssi: None,
                services: Vec::new(),
                manufacturer_data: HashMap::new(),
            });
            device.rssi = Some(i16::from(report.rssi));
            device.merge_advertisement(report.data);
        }
    }
}

#[async_trait]
impl BleCentral for HciLe {
    async fn scan(&self, duration: Duration) -> Result<Vec<BleDevice>> {
        let (reply, response) = oneshot::channel();
        self.submit(Request::Scan { duration, reply })?;
        response.await.map_err(|_| Error::ChannelClosed)?
    }

    async fn stop_scan(&self) -> Result<()> {
        self.submit(Request::StopScan)
    }

    async fn local_address(&self) -> Result<DeviceAddr> {
        Ok(self.address)
    }

    fn gatt(&self, profile: GattProfile) -> Box<dyn Transport> {
        Box::new(HciGatt {
            le: self.clone(),
            profile,
            channels: Channels::new(),
            link: None,
        })
    }
}

pub struct HciGatt {
    le: HciLe,
    profile: GattProfile,
    channels: Channels,
    link: Option<Link>,
}

#[async_trait]
impl Transport for HciGatt {
    async fn connect(&mut self, addr: DeviceAddr) -> Result<()> {
        self.disconnect().await?;
        self.channels.state.store(ConnectionState::Connecting);
        let (reply, response) = oneshot::channel();
        self.le.submit(Request::Connect {
            addr,
            profile: self.profile.clone(),
            channels: self.channels.clone(),
            timeout: Duration::from_secs(20),
            reply,
        })?;
        let link = response.await.map_err(|_| Error::ChannelClosed)?;
        if link.is_err() {
            self.channels.state.store(ConnectionState::Disconnected);
        }
        self.link = Some(link?);
        Ok(())
    }

    fn reports(&self) -> ReportReceiver {
        self.channels.reports.subscribe()
    }

    fn input_characteristic_uuid(&self) -> Option<Uuid> {
        self.link.as_ref().map(|link| link.input)
    }

    fn responses(&self) -> Option<ReportReceiver> {
        self.profile.response?;
        Some(self.channels.responses.subscribe())
    }

    fn disconnections(&self) -> Option<DisconnectReceiver> {
        Some(self.channels.disconnects.subscribe())
    }

    async fn send(&mut self, data: &[u8]) -> Result<()> {
        let link = self.link.as_ref().ok_or(Error::ChannelClosed)?;
        let (reply, response) = oneshot::channel();
        link.operations
            .send(Operation::Write {
                data: data.to_vec(),
                reply,
            })
            .map_err(|_| Error::ChannelClosed)?;
        response.await.map_err(|_| Error::ChannelClosed)?
    }

    async fn disconnect(&mut self) -> Result<()> {
        if let Some(link) = self.link.take() {
            let _ = link.operations.send(Operation::Disconnect);
        }
        self.channels.state.store(ConnectionState::Disconnected);
        Ok(())
    }

    fn state(&self) -> ConnectionState {
        self.channels.state.load()
    }
}

impl Drop for HciGatt {
    fn drop(&mut self) {
        if let Some(link) = self.link.take() {
            let _ = link.operations.send(Operation::Disconnect);
        }
    }
}
