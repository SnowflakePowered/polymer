use super::InputRouter;
use polymer_config::input::SourceSelector;
use polymer_controllers::ControllerTopology;
use polymer_controllers::{
    layout::InputLayout,
    mapping::{HostSample, Mapping},
};
use polymer_input::GamepadReport;
use polymer_renderer::egui::InputSlotDiagnostics;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct KeyboardInput {
    pub sample: HostSample,
    mappings: BTreeMap<u8, Mapping>,
}

impl KeyboardInput {
    pub fn configure(&mut self, topology: &ControllerTopology) {
        self.mappings = topology
            .mappings
            .iter()
            .filter_map(|port| {
                if !port.connected || port.source != Some(SourceSelector::KeyboardMouse) {
                    return None;
                }
                let layout = InputLayout::get(&port.layout)?;
                let mapping = Mapping::compile(
                    layout,
                    port.projection_mode,
                    port.orientation,
                    &port.mapping,
                )
                .ok()?;
                Some((port.gamepad, mapping))
            })
            .collect();
    }

    pub fn diagnostics(&self, player: u8, layout: &str) -> Option<InputSlotDiagnostics> {
        let mapping = self.mappings.get(&player)?;
        let state = mapping.apply(&GamepadReport::default(), &self.sample);
        Some(InputRouter::slot_diagnostics(
            player,
            layout,
            "Keyboard and mouse".to_owned(),
            &state,
        ))
    }
}
