mod definition;
mod source;

use definition::Binding;
use polymer_protocol::input::GamepadReport;
use std::collections::BTreeMap;

pub use definition::Definition;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Destination {
    pub group: String,
    pub id: i32,
    pub component: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ControlEvent {
    pub player: u8,
    pub destination: Destination,
    pub value: f32,
}

#[derive(Default)]
struct Player {
    layout: Option<String>,
    report: Option<GamepadReport>,
    pointer: [f32; 2],
    values: BTreeMap<Destination, f32>,
}

pub struct Mapping {
    definition: Definition,
    players: BTreeMap<u8, Player>,
}

impl Mapping {
    pub fn new(definition: Definition) -> Self {
        Self {
            definition,
            players: BTreeMap::new(),
        }
    }

    pub fn update(
        &mut self,
        player: u8,
        layout: Option<&str>,
        report: Option<&GamepadReport>,
        pointer: [f32; 2],
    ) -> Vec<ControlEvent> {
        let state = self.players.entry(player).or_default();
        if state.layout.as_deref() == layout
            && state.report.as_ref() == report
            && state.pointer == pointer
        {
            return Vec::new();
        }
        let mut events = Vec::new();
        if state.layout.as_deref() != layout {
            for (destination, value) in std::mem::take(&mut state.values) {
                if value != 0.0 {
                    events.push(ControlEvent {
                        player,
                        destination,
                        value: 0.0,
                    });
                }
            }
            state.layout = layout.map(str::to_owned);
        }
        let bindings = layout
            .and_then(|id| self.definition.layouts.get(id))
            .unwrap_or(&self.definition.mapping);
        let values = report
            .map(|report| Binding::sample(bindings, report, pointer))
            .unwrap_or_default();
        let mut changes = Vec::new();
        for (destination, value) in &values {
            let before = state.values.remove(destination).unwrap_or_default();
            if before != *value {
                changes.push(ControlEvent {
                    player,
                    destination: destination.clone(),
                    value: *value,
                });
            }
        }
        for (destination, value) in std::mem::take(&mut state.values) {
            if value != 0.0 {
                changes.push(ControlEvent {
                    player,
                    destination,
                    value: 0.0,
                });
            }
        }
        changes.sort_by_key(|event| event.value != 0.0);
        events.extend(changes);
        state.values = values;
        state.report = report.copied();
        state.pointer = pointer;
        events
    }
}
