use super::{Destination, source::Source};
use polymer_controllers::layout::InputLayout;
use polymer_protocol::input::GamepadReport;
use serde::Deserialize;
use std::collections::BTreeMap;

type Groups = BTreeMap<String, BTreeMap<String, Target>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(default)]
    mapping: Groups,
    #[serde(default)]
    layouts: BTreeMap<String, Groups>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Target {
    Id(i32),
    Options(Options),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    id: i32,
    component: Option<String>,
    #[serde(default)]
    signed: bool,
    scale: Option<f32>,
    threshold: Option<f32>,
}

pub struct Definition {
    pub(super) mapping: Vec<Binding>,
    pub(super) layouts: BTreeMap<String, Vec<Binding>>,
}

#[derive(Clone)]
pub(super) struct Binding {
    source: Source,
    destination: Destination,
    signed: bool,
    scale: f32,
    threshold: Option<f32>,
}

impl Definition {
    pub fn from_json(json: &str) -> Result<Self, String> {
        let document: Document = serde_json::from_str(json).map_err(|error| error.to_string())?;
        let mapping = Binding::compile(document.mapping, None)?;
        let mut layouts = BTreeMap::new();
        for (id, groups) in document.layouts {
            if InputLayout::get(&id).is_none() {
                return Err(format!("unknown hook input layout {id}"));
            }
            let overrides = Binding::compile(groups, Some(&id))?;
            let mut bindings = mapping
                .iter()
                .filter(|binding| {
                    !overrides.iter().any(|other| {
                        binding.source == other.source
                            && binding.destination.group == other.destination.group
                    })
                })
                .cloned()
                .collect::<Vec<_>>();
            bindings.extend(overrides);
            layouts.insert(id, bindings);
        }
        if mapping.is_empty() && layouts.is_empty() {
            return Err("hook input needs mapping or layouts".into());
        }
        Ok(Self { mapping, layouts })
    }
}

impl Binding {
    fn compile(groups: Groups, layout: Option<&str>) -> Result<Vec<Self>, String> {
        let mut bindings = Vec::new();
        for (group, entries) in groups {
            if group.is_empty() {
                return Err("hook input group is empty".into());
            }
            for (key, target) in entries {
                let options = match target {
                    Target::Id(id) => Options {
                        id,
                        component: None,
                        signed: false,
                        scale: None,
                        threshold: None,
                    },
                    Target::Options(options) => options,
                };
                let source = Source::compile(&key, layout)?;
                let scale = options.scale.unwrap_or(1.0);
                if scale.abs() != 1.0
                    || options
                        .threshold
                        .is_some_and(|value| !(0.0..=1.0).contains(&value))
                {
                    return Err(format!("invalid hook input transform for {key}"));
                }
                bindings.push(Self {
                    source,
                    destination: Destination {
                        group: group.clone(),
                        id: options.id,
                        component: options.component,
                    },
                    signed: options.signed,
                    scale,
                    threshold: options.threshold,
                });
            }
        }
        Ok(bindings)
    }

    pub(super) fn sample(
        bindings: &[Self],
        report: &GamepadReport,
        pointer: [f32; 2],
    ) -> BTreeMap<Destination, f32> {
        let mut values = BTreeMap::new();
        for binding in bindings {
            let value = binding.source.read(report, pointer);
            let value = if binding.signed {
                value
            } else {
                value.max(0.0)
            };
            let value = binding.threshold.map_or(value, |threshold| {
                f32::from(u8::from(
                    value > threshold || (threshold == 1.0 && value == 1.0),
                ))
            }) * binding.scale;
            let current = values.entry(binding.destination.clone()).or_insert(0.0_f32);
            *current += value;
        }
        for value in values.values_mut() {
            *value = value.clamp(-1.0, 1.0);
        }
        values
    }
}
