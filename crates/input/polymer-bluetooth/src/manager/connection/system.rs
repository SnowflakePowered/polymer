use super::super::*;

impl BluetoothActor {
    /// Pairs a Classic controller with the operating system's own Bluetooth
    /// stack. The system then owns the HID link; no session is created here.
    pub(in super::super) fn begin_system_pair(
        &mut self,
        system: Arc<SystemBluetooth>,
        address: DeviceAddr,
        options: ConnectOptions,
        device: Discovered,
    ) -> ResponseActFuture<Self, Result<()>> {
        let transport = TransportKind::BrEdr;
        self.connecting_transports.insert(transport);
        self.scan_tasks.remove(&transport);
        if self.active_scans.remove(&transport) {
            self.suspended_scans.insert(transport);
            system.stop_inquiry();
        }
        let id = SessionId(self.next_session_id);
        self.next_session_id = self.next_session_id.wrapping_add(1).max(1);
        let (abort, registration) = AbortHandle::new_pair();
        self.connect_tasks
            .insert(address, PendingOperation { id, abort });
        let config = self.config.clone();
        let events = self.events.clone();
        let pair = async move {
            let identity = device.identity;
            let controller = config
                .controllers
                .identify(&identity)?
                .ok_or(Error::Unsupported(
                    "no controller profile matched the device",
                ))?;
            let controller_id = ControllerId::new(transport, address);
            let profile_id = controller.id();
            let _ = events.send(ManagerEvent::Connecting {
                controller_id,
                profile_id: profile_id.clone(),
            });
            let policy = controller.connection_policy(&identity, &options);
            let pin = PinCode::for_policy(policy.pairing)
                .and_then(|pin| pin.resolve(DeviceAddr::public(system.address()), address));
            system.pair(address.bytes(), pin).await?;
            Ok(ManagerEvent::Paired {
                controller_id,
                profile_id,
                vendor_product: controller.vendor_product(&identity),
                name: identity
                    .name
                    .unwrap_or_else(|| controller.display_name().to_owned()),
            })
        };
        let pair = time::timeout(CONNECTION_ATTEMPT_TIMEOUT, pair);
        Box::pin(Abortable::new(pair, registration).into_actor(self).map(
            move |result, actor, _| {
                let result = result
                    .map_err(|_| Error::Unsupported("connection was cancelled"))
                    .and_then(|result| {
                        result.unwrap_or(Err(Error::Timeout("system Bluetooth pairing")))
                    });
                actor.finish_system_pair(id, address, result)
            },
        ))
    }

    fn finish_system_pair(
        &mut self,
        id: SessionId,
        address: DeviceAddr,
        result: Result<ManagerEvent>,
    ) -> Result<()> {
        if !self
            .connect_tasks
            .get(&address)
            .is_some_and(|task| task.id == id)
        {
            return Err(Error::Unsupported("connection was cancelled"));
        }
        self.connect_tasks.remove(&address);
        self.connecting_transports.remove(&TransportKind::BrEdr);
        if self.suspended_scans.remove(&TransportKind::BrEdr) {
            let _ = self.events.send(ManagerEvent::ScanState {
                transport: TransportKind::BrEdr,
                active: false,
            });
        }
        match result {
            Ok(event) => {
                let _ = self.events.send(event);
                Ok(())
            }
            Err(error) => {
                let _ = self.events.send(ManagerEvent::Error {
                    address: Some(address),
                    message: error.to_string(),
                });
                Err(error)
            }
        }
    }
}
