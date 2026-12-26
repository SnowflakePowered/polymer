mod emit;
mod plan;

use std::collections::{BTreeMap, HashSet};

use indexmap::IndexMap;

use crate::{
    Handle,
    ast::{
        BindingField, BindingShape, BindingValue, BoolStyleDefinition, ConfigurationDefinition,
        ConfigurationInstance, EmitDefinition, InputDefinition, LayoutDefinition, OptionDefinition,
        OwnedTargetPath, SettingPath, TargetDefinition, TargetGraph, TargetOutputDefinition, Value,
    },
    error::{Error, Result},
};

use super::{
    BmlEmitter, DocumentRef, EmittedAttribute, EmittedValue, Emitter, IniEmitter,
    PreferencesEmitter, PreferencesEncoding, RenderOptions, ScalarValue, SectionRef, SqliteEmitter,
    TomlEmitter, XmlEmitter, YamlEmitter,
};
use crate::input::{
    gamepad::SdlGamepadIdentity,
    projection::{Projection, Target as ProjectionTarget},
};

/// The compiled serialization state for one configuration instance.
pub struct Serializer<'a> {
    instance: &'a ConfigurationInstance,
    definition: &'a ConfigurationDefinition,
    target_graph: &'a TargetGraph,
    writes: Vec<IndexMap<Option<Box<str>>, Vec<WritePlan<'a>>>>,
    bindings: Vec<Vec<BindingPlan<'a>>>,
    gamepad_bindings: BTreeMap<(Box<str>, usize), usize>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GamepadBinding {
    pub group: Box<str>,
    pub port: usize,
    pub gamepad: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Document<'a> {
    target: Handle<TargetDefinition>,
    path: &'a str,
    output: &'a TargetOutputDefinition,
}

impl<'a> Document<'a> {
    pub fn target(&self) -> Handle<TargetDefinition> {
        self.target
    }

    pub fn target_path(&self) -> &'a str {
        self.path
    }

    pub fn output(&self) -> &'a TargetOutputDefinition {
        self.output
    }
}

struct WritePlan<'a> {
    key: &'a str,
    source: WriteSource<'a>,
    bool_style: Option<&'a BoolStyleDefinition>,
    int_style: Option<&'a str>,
    float_style: Option<&'a str>,
    attribute: bool,
}

enum WriteSource<'a> {
    Setting {
        path: Box<str>,
        value: &'a Value,
        option: Handle<OptionDefinition>,
    },
    Literal(&'a Value),
    OwnedString(Box<str>),
}

struct BindingPlan<'a> {
    key: Box<str>,
    value: BindingValue,
    shape: Option<&'a BindingShape>,
}

impl<'a> Serializer<'a> {
    pub fn new(
        instance: &'a ConfigurationInstance,
        bindings: impl IntoIterator<Item = GamepadBinding>,
    ) -> Result<Self> {
        let mut assigned = HashSet::new();
        let mut gamepad_bindings = BTreeMap::new();
        for binding in bindings {
            if !assigned.insert(binding.gamepad) {
                return Err(Error::DuplicateGamepadBinding {
                    index: binding.gamepad,
                });
            }
            let target = (binding.group, binding.port);
            if gamepad_bindings
                .insert(target.clone(), binding.gamepad)
                .is_some()
            {
                return Err(Error::DuplicatePortGamepadBinding {
                    group: target.0,
                    index: target.1,
                });
            }
        }
        let definition = instance.definition();
        let target_graph = definition.target_graph()?;

        let mut serializer = Self {
            instance,
            definition,
            target_graph,
            writes: (0..definition.targets.len())
                .map(|_| IndexMap::new())
                .collect(),
            bindings: (0..definition.targets.len()).map(|_| Vec::new()).collect(),
            gamepad_bindings,
        };
        serializer.validate_repetition()?;
        serializer.plan_section_writes()?;
        serializer.plan_input_writes()?;
        serializer.plan_port_writes()?;
        serializer.plan_action_writes()?;
        if let Some(((group, index), _)) = serializer.gamepad_bindings.first_key_value() {
            return Err(Error::UnexpectedGamepadBinding {
                group: group.clone(),
                index: *index,
            });
        }
        Ok(serializer)
    }

    pub fn instance(&self) -> &'a ConfigurationInstance {
        self.instance
    }

    pub fn definition(&self) -> &'a ConfigurationDefinition {
        self.definition
    }

    pub fn documents(&self) -> impl ExactSizeIterator<Item = Document<'a>> + '_ {
        self.target_graph
            .output_roots()
            .iter()
            .copied()
            .map(|handle| {
                let target = &self.definition.targets[handle];
                Document {
                    target: handle,
                    path: target.path.as_str(),
                    output: target
                        .output
                        .as_ref()
                        .expect("the target graph only retains output-bearing roots"),
                }
            })
    }
}
