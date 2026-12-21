use super::{navigation::NavAction, widgets::Widgets};
use crate::input::BluetoothAssignment;
use eframe::egui::{self, Color32, RichText};
use polymer_bluetooth::{
    DeviceAddr,
    transport::bredr::hci::{AdapterInfo, HciTransport},
};
use std::time::{Duration, Instant};

const ASSIGN_LABEL: &str = "Assign Bluetooth Adapter to Polymer";
const RELEASE_LABEL: &str = "Return Bluetooth Adapter to the Desktop";
const HANDOVER_NOTICE: &str = "Polymer turns the assigned adapter off in the desktop's Bluetooth \
service while it runs, so devices connected through the desktop disconnect until Polymer exits. \
Changes apply the next time Polymer starts.";
const REFRESH_INTERVAL: Duration = Duration::from_secs(2);

pub(crate) struct BluetoothPanel {
    runtime: tokio::runtime::Handle,
    assignment: BluetoothAssignment,
    assigned: Option<DeviceAddr>,
    adapters: Vec<AdapterInfo>,
    selected: Option<DeviceAddr>,
    error: Option<String>,
    refreshed: Instant,
}

impl BluetoothPanel {
    pub(crate) fn new(runtime: tokio::runtime::Handle, assignment: BluetoothAssignment) -> Self {
        let mut panel = Self {
            runtime,
            assigned: assignment.adapter(),
            assignment,
            adapters: Vec::new(),
            selected: None,
            error: None,
            refreshed: Instant::now(),
        };
        panel.refresh();
        panel
    }

    fn refresh(&mut self) {
        match self.runtime.block_on(HciTransport::adapters()) {
            Ok(adapters) => self.adapters = adapters,
            Err(error) => self.error = Some(error.to_string()),
        }
        if self.index().is_none() {
            self.selected = None;
        }
        self.refreshed = Instant::now();
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, actions: &[NavAction]) {
        if self.refreshed.elapsed() >= REFRESH_INTERVAL {
            self.refresh();
        }
        ui.ctx().request_repaint_after(REFRESH_INTERVAL);
        let confirm = self.navigate(actions);
        self.show_readiness(ui);
        self.show_adapters(ui);
        let change = self.change();
        let label = change.map_or(ASSIGN_LABEL, |(label, _)| label);
        if (Widgets::button(ui, label, change.is_some(), false) || confirm)
            && let Some((_, adapter)) = change
        {
            match self.assignment.assign(adapter) {
                Ok(()) => self.assigned = adapter,
                Err(error) => self.error = Some(error.to_string()),
            }
        }
        ui.label(
            RichText::new(HANDOVER_NOTICE)
                .size(12.0)
                .color(Color32::from_white_alpha(160)),
        );
    }

    fn name(adapter: &AdapterInfo) -> String {
        adapter.product.clone().unwrap_or_else(|| {
            format!(
                "hci{} ({:04x}:{:04x})",
                adapter.index, adapter.vendor_id, adapter.product_id
            )
        })
    }

    fn show_readiness(&self, ui: &mut egui::Ui) {
        let assigned = self
            .adapters
            .iter()
            .find(|adapter| Some(adapter.address) == self.assigned)
            .map(Self::name);
        let desktop = self
            .adapters
            .iter()
            .find(|adapter| Some(adapter.address) != self.assigned)
            .map(Self::name);
        let classic = assigned
            .as_deref()
            .ok_or("Needs an adapter assigned to Polymer");
        let low_energy = assigned
            .as_deref()
            .or(desktop.as_deref())
            .ok_or("Needs a Bluetooth adapter");
        Widgets::readiness(ui, low_energy, classic);
    }

    fn show_adapters(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(Widgets::ERROR));
        } else if self.adapters.is_empty() {
            ui.label(
                RichText::new("No Bluetooth adapters were found.")
                    .color(Color32::from_white_alpha(170)),
            );
        }
        let mut clicked = None;
        ui.horizontal_wrapped(|ui| {
            for adapter in &self.adapters {
                let selected = self.selected == Some(adapter.address);
                let assigned = self.assigned == Some(adapter.address);
                if Widgets::adapter_tile(ui, &Self::name(adapter), selected, assigned).clicked() {
                    clicked = Some(adapter.address);
                }
            }
        });
        if clicked.is_some() {
            self.selected = clicked;
        }
    }

    fn index(&self) -> Option<usize> {
        let selected = self.selected?;
        self.adapters
            .iter()
            .position(|adapter| adapter.address == selected)
    }

    fn change(&self) -> Option<(&'static str, Option<DeviceAddr>)> {
        let selected = self.selected?;
        Some(if self.assigned == Some(selected) {
            (RELEASE_LABEL, None)
        } else {
            (ASSIGN_LABEL, Some(selected))
        })
    }

    fn navigate(&mut self, actions: &[NavAction]) -> bool {
        let mut confirm = false;
        for action in actions {
            if *action == NavAction::Confirm {
                confirm = true;
            } else if let Some(index) = action.step(self.index(), self.adapters.len()) {
                self.selected = index.map(|index| self.adapters[index].address);
            }
        }
        confirm
    }
}
