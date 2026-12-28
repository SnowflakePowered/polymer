use super::{InputPriority, InputPublication, InputRouter};
use polymer_config::input::InputConfiguration;
use polymer_controllers::ControllerTopology;
use polymer_renderer::egui::{InputAxisDiagnostics, InputDiagnostics, InputSlotDiagnostics};
use polymer_runtime::{
    ControllerCommandOutcome, ControllerManagerEffect, ControllerTopologyTransaction,
};

impl InputRouter {
    pub fn configure_launch(
        &mut self,
        machine: &str,
        topology: &ControllerTopology,
        launchable: Option<String>,
    ) -> Result<(), String> {
        let transaction =
            topology.input_transaction(machine, self.configuration_snapshot().revision)?;
        let configuration = self.controllers.apply_configuration(transaction)?;
        let wire =
            topology.input_topology(configuration.revision as u32, Some(machine.to_owned()))?;
        if let Some(listener) = &self.listener {
            listener
                .publish_topology(&wire)
                .map_err(|error| error.to_string())?;
        }
        self.topology = Some(wire);
        self.controllers.initialize(topology.clone(), launchable)?;
        self.keyboard.configure(topology);
        self.rebuild_input_hooks(topology)
    }

    fn apply_controller_topology(
        &mut self,
        topology: &ControllerTopology,
        configuration: &InputConfiguration,
    ) -> Result<(), String> {
        self.controllers.sync_configuration(configuration)?;
        let mut input_topology = topology
            .input_topology(configuration.revision as u32, configuration.machine.clone())?;
        if let Some(previous) = &self.topology {
            // Raw HID bindings describe live channels rather than the projected
            // controller layout. Preserve them until rebuild_input_hooks has
            // compared them with the requested bindings, so an unrelated
            // topology change does not disconnect and reopen a Wii Remote.
            input_topology.raw_hid.clone_from(&previous.raw_hid);
        }
        self.topology = Some(input_topology);
        self.keyboard.configure(topology);
        self.rebuild_input_hooks(topology)
    }

    pub fn stage_controller_transaction(
        &mut self,
        transaction: &ControllerTopologyTransaction,
    ) -> Result<(), String> {
        tracing::info!(
            configuration_revision = transaction.candidate_configuration().revision,
            previous = %transaction.previous_topology().assignment_diagnostics(),
            requested = %transaction.requested_topology().assignment_diagnostics(),
            "polymer: staging controller topology transaction"
        );
        self.retain_raw_hid = true;
        let staged = self.apply_controller_topology(
            transaction.requested_topology(),
            transaction.candidate_configuration(),
        );
        self.retain_raw_hid = false;
        staged.map_err(|error| self.rollback_controller_transaction(transaction, error))
    }

    pub fn finish_controller_transaction(
        &mut self,
        transaction: ControllerTopologyTransaction,
        callback: Result<ControllerTopology, String>,
    ) -> Result<InputConfiguration, String> {
        let applied = match callback {
            Ok(applied) => applied,
            Err(error) => return Err(self.rollback_controller_transaction(&transaction, error)),
        };
        if let Err(error) =
            self.apply_controller_topology(&applied, transaction.candidate_configuration())
        {
            return Err(self.rollback_controller_transaction(&transaction, error));
        }
        self.controllers.commit(transaction, applied)
    }

    fn rollback_controller_transaction(
        &mut self,
        transaction: &ControllerTopologyTransaction,
        error: String,
    ) -> String {
        tracing::warn!(
            restored = %transaction.previous_topology().assignment_diagnostics(),
            "polymer: rolling back controller topology transaction"
        );
        match self.apply_controller_topology(
            transaction.previous_topology(),
            transaction.previous_configuration(),
        ) {
            Ok(()) => error,
            Err(rollback) => format!("{error}; rollback failed: {rollback}"),
        }
    }

    pub fn finish_controller_command(
        &mut self,
        mut outcome: ControllerCommandOutcome,
    ) -> Result<ControllerCommandOutcome, String> {
        let state_response = outcome.response.get("devices").is_some();
        for effect in std::mem::take(&mut outcome.effects) {
            self.apply_controller_manager_effect(effect)?;
        }
        self.publish_controller_api();
        if state_response {
            outcome.response = self.controller_api.controllers();
        }
        Ok(outcome)
    }

    pub fn settle_controller_session(
        &mut self,
        session_id: &str,
        committed: bool,
    ) -> Result<serde_json::Value, String> {
        let effect = self
            .controllers
            .settle_connection_session(session_id, committed)?;
        self.apply_controller_manager_effect(effect)?;
        if committed && std::mem::take(&mut self.reopen_raw_hid) {
            self.raw_hid.clear();
            if let Some(topology) = self.controllers.applied().cloned() {
                self.rebuild_input_hooks(&topology)?;
            }
        }
        self.publish_controller_api();
        Ok(self.controller_api.controllers())
    }

    fn apply_controller_manager_effect(
        &mut self,
        effect: ControllerManagerEffect,
    ) -> Result<(), String> {
        match effect {
            ControllerManagerEffect::SessionDiscovery(active) => {
                self.reopen_raw_hid |= active && !self.raw_hid.is_empty();
                self.discovering = active;
                self.bluetooth_ui.set_session_active(active);
            }
            ControllerManagerEffect::DisconnectSources(sources) => {
                for source in sources {
                    self.bluetooth_ui.disconnect(&source);
                }
            }
            ControllerManagerEffect::Connect(id) => {
                self.bluetooth_ui.connect(&id)?;
            }
            ControllerManagerEffect::Forget(id) => {
                self.bluetooth_ui.forget(&id)?;
            }
        }
        Ok(())
    }

    pub(super) fn slot_diagnostics(
        slot: u8,
        layout: &str,
        name: String,
        gamepad: &polymer_input::GamepadReport,
    ) -> InputSlotDiagnostics {
        InputSlotDiagnostics {
            slot: usize::from(slot),
            layout: layout.to_owned(),
            connected: true,
            name,
            pressed: polymer_input::GamepadButton::ALL
                .into_iter()
                .filter(|button| gamepad.buttons & button.mask() != 0)
                .map(|button| format!("{button:?}"))
                .collect(),
            mapped_buttons: gamepad.buttons,
            left_stick: gamepad.left_stick,
            right_stick: gamepad.right_stick,
            left_trigger: gamepad.left_trigger,
            right_trigger: gamepad.right_trigger,
            ..Default::default()
        }
    }

    pub fn build_publication(
        &mut self,
        mappings: &[polymer_controllers::ControllerMapping],
        game_active: bool,
    ) -> InputPublication {
        self.controllers.observe_session();
        self.publish_controller_api();
        let snapshots = self.hub.snapshot();
        let slots = mappings
            .iter()
            .map(|mapping| {
                if let Some(diagnostics) =
                    self.keyboard.diagnostics(mapping.gamepad, &mapping.layout)
                {
                    return diagnostics;
                }
                let state = snapshots.iter().find(|(index, _, _)| {
                    index.is_some_and(|index| index.get() == mapping.gamepad)
                });
                state.map_or_else(
                    || InputSlotDiagnostics {
                        slot: usize::from(mapping.gamepad),
                        layout: mapping.layout.clone(),
                        ..Default::default()
                    },
                    |(_, device, state)| {
                        let mut diagnostics = Self::slot_diagnostics(
                            mapping.gamepad,
                            &mapping.layout,
                            device.name.to_string(),
                            &state.gamepad,
                        );
                        diagnostics.axes = state
                            .gamepad
                            .left_stick
                            .into_iter()
                            .enumerate()
                            .map(|(index, value)| InputAxisDiagnostics {
                                name: format!("axis{index}"),
                                value,
                            })
                            .collect();
                        diagnostics.pointer = state.pointer.position;
                        diagnostics.accelerometer = state.sensor.accelerometer;
                        diagnostics.gyroscope = state.sensor.gyroscope;
                        diagnostics
                    },
                )
            })
            .collect();
        let revision = self.controller_api.revision();
        let api_state = (revision != self.last_controller_api_revision).then(|| {
            self.last_controller_api_revision = revision;
            self.controller_api.snapshot()
        });
        InputPublication {
            diagnostics: InputDiagnostics {
                active: self.priority == InputPriority::Game && game_active,
                slots,
            },
            api_state,
        }
    }

    fn publish_controller_api(&mut self) {
        let mut controllers = self.controllers.snapshot();
        self.bluetooth_ui.merge(&mut controllers);
        self.controller_api
            .publish(&controllers, self.controllers.assignment_snapshot());
    }
}
