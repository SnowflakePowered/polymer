use dashmap::DashMap;
use tokio::sync::Notify;

use super::*;

const WAKE_SCAN: Duration = Duration::from_secs(4);
const WAKE_BACKOFF: Duration = Duration::from_secs(2);
const WAKE_BACKOFF_LIMIT: Duration = Duration::from_secs(30);

/// Saved BLE controllers waiting for a wake advertisement, all found by one
/// shared scan.
#[derive(Default)]
pub(super) struct BleWake {
    records: Arc<DashMap<DeviceAddr, ControllerRecord>>,
    armed: Arc<Notify>,
    task: Option<JoinHandle<()>>,
}

impl BleWake {
    pub(super) fn disarm(&self, address: &DeviceAddr) -> bool {
        self.records.remove(address).is_some()
    }

    pub(super) fn stop(&mut self) -> Option<JoinHandle<()>> {
        self.records.clear();
        let task = self.task.take()?;
        task.abort();
        Some(task)
    }
}

struct WakeScan {
    records: Arc<DashMap<DeviceAddr, ControllerRecord>>,
    armed: Arc<Notify>,
    controllers: ControllerRegistry,
    commands: Internal,
    gate: Arc<tokio::sync::Mutex<()>>,
    ble: Arc<dyn BleCentral>,
}

impl WakeScan {
    async fn run(self) {
        let local_address = self.ble.local_address().await.ok();
        let mut backoff = WAKE_BACKOFF;
        loop {
            if self.records.is_empty() {
                self.armed.notified().await;
                continue;
            }
            self.scan(local_address).await;
            tokio::select! {
                () = time::sleep(backoff) => backoff = (backoff * 2).min(WAKE_BACKOFF_LIMIT),
                () = self.armed.notified() => backoff = WAKE_BACKOFF,
            }
        }
    }

    async fn scan(&self, local_address: Option<DeviceAddr>) {
        let devices = {
            let _guard = self.gate.lock().await;
            self.ble.scan(WAKE_SCAN).await.unwrap_or_default()
        };
        for device in devices {
            let Some(record) = self
                .records
                .get(&device.addr)
                .map(|record| record.value().clone())
            else {
                continue;
            };
            let identity = BluetoothActor::ble_identity(&device);
            let accepted = self
                .controllers
                .get(&record.profile_id)
                .is_some_and(|controller| {
                    controller.accepts_reconnect_advertisement(&identity, local_address)
                });
            if accepted && let Some(actor) = self.commands.upgrade() {
                actor.do_send(WakeDiscovered(record, device));
            }
        }
    }
}

impl BluetoothActor {
    pub(super) fn arm_ble_wake(&mut self, record: ControllerRecord) {
        self.wake.records.insert(record.address, record);
        if self.wake.task.is_some() {
            self.wake.armed.notify_one();
            return;
        }
        let scan = WakeScan {
            records: Arc::clone(&self.wake.records),
            armed: Arc::clone(&self.wake.armed),
            controllers: self.config.controllers.clone(),
            commands: self.internal.clone(),
            gate: self.wake_gate.clone(),
            ble: self.ble.clone(),
        };
        self.wake.task = Some(tokio::spawn(scan.run()));
    }
}
