use super::InputRouter;
use polymer_controllers::ControllerTopology;
use polymer_ipc::input::host::RawHidSpec;

impl InputRouter {
    pub fn configure_input_hooks(
        &mut self,
        hooks: &[polymer_runtime::InputHook],
        namespace: &str,
    ) -> Result<(), String> {
        self.input_hooks = hooks.to_vec();
        self.input_namespace = namespace.to_owned();
        match self.controllers.applied().cloned() {
            Some(topology) => self.rebuild_input_hooks(&topology),
            None => Ok(()),
        }
    }

    pub fn clear_input_hooks(&mut self) {
        self.raw_hid.clear();
        if let Some(listener) = &self.listener {
            listener.clear_raw_hid();
        }
        self.input_hooks.clear();
        self.controllers.clear_applied();
        if let Some(topology) = &mut self.topology {
            topology.raw_hid.clear();
        }
    }

    pub(super) fn rebuild_input_hooks(
        &mut self,
        controller_topology: &ControllerTopology,
    ) -> Result<(), String> {
        let enabled = self.input_hooks.iter().any(|hook| {
            matches!(
                hook,
                polymer_runtime::InputHook::BluetoothApiWin32 | polymer_runtime::InputHook::Bluez
            )
        });
        let devices = self.hub.devices();
        let mut bindings = if enabled {
            controller_topology
                .mappings
                .iter()
                .filter(|mapping| {
                    mapping.connected
                        && mapping.device.as_ref().is_some_and(|device| {
                            device.capabilities.iter().any(|value| value == "rawHid")
                        })
                })
                .map(|mapping| {
                    let source_id = &mapping
                        .device
                        .as_ref()
                        .expect("filtered mappings have a device")
                        .id;
                    let (source_player, source_device) = devices
                        .iter()
                        .find(|(_, device)| device.id.as_str() == source_id)
                        .ok_or_else(|| format!("raw HID source '{source_id}' is not connected"))?;
                    let source_player = (*source_player).ok_or_else(|| {
                        format!("raw HID source '{source_id}' has no input assignment")
                    })?;
                    Ok(polymer_controllers::topology::RawHidBinding {
                        player: source_player.get(),
                        port: u8::try_from(mapping.target.port).map_err(|_| {
                            format!("raw HID target port {} exceeds 255", mapping.target.port)
                        })?,
                        vendor_id: source_device.vendor_id.ok_or_else(|| {
                            format!("raw HID source '{source_id}' does not report a vendor ID")
                        })?,
                        product_id: source_device.product_id.ok_or_else(|| {
                            format!("raw HID source '{source_id}' does not report a product ID")
                        })?,
                        #[cfg(not(target_os = "linux"))]
                        pipe: format!(
                            r"\\.\pipe\polymer-{}-hid-{}",
                            self.input_namespace, mapping.target.port
                        ),
                        #[cfg(target_os = "linux")]
                        pipe: format!(
                            "polymer-{}-hid-{}",
                            self.input_namespace, mapping.target.port
                        ),
                    })
                })
                .collect::<Result<Vec<_>, String>>()?
        } else {
            Vec::new()
        };
        let Some(topology) = &mut self.topology else {
            return Ok(());
        };
        if self.retain_raw_hid {
            for binding in &topology.raw_hid {
                if !bindings.iter().any(|kept| kept.port == binding.port) {
                    bindings.push(binding.clone());
                }
            }
            bindings.sort_by_key(|binding| binding.port);
        }
        tracing::info!(
            hook_enabled = enabled,
            previous = ?topology.raw_hid,
            requested = ?bindings,
            open_channels = self.raw_hid.len(),
            "polymer: host resolved raw HID controller bindings"
        );
        if topology.raw_hid == bindings
            && (self.listener.is_none() || self.raw_hid.len() == bindings.len())
        {
            if let Some(listener) = &self.listener {
                listener
                    .publish_topology(topology)
                    .map_err(|error| error.to_string())?;
            }
            return Ok(());
        }
        topology.raw_hid = bindings;
        self.raw_hid.clear();
        if let Some(listener) = &self.listener {
            listener.clear_raw_hid();
            for binding in &topology.raw_hid {
                let spec = RawHidSpec {
                    pipe_name: binding.pipe.clone(),
                    vendor_id: binding.vendor_id,
                    product_id: binding.product_id,
                    report_size: 22,
                };
                self.raw_hid.push(
                    listener
                        .open_raw_hid(polymer_input::PlayerIndex::new(binding.player), spec)
                        .map_err(|error| error.to_string())?,
                );
            }
            listener
                .publish_topology(topology)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}
