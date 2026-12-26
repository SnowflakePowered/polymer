use super::*;

impl<'a> Serializer<'a> {
    pub fn serialize_document(
        &self,
        document: Document<'a>,
        mut emitter: Box<dyn Emitter>,
    ) -> Result<Vec<u8>> {
        let document_ref = DocumentRef {
            target: document.path,
            output: document.output,
        };
        emitter.begin_document(document_ref)?;
        self.write_values(document.target, None, emitter.as_mut())?;
        for child in self.target_graph.children(document.target) {
            if self.is_active(child, None) {
                self.write_section(child, None, emitter.as_mut())?;
            }
        }
        emitter.end_document(document_ref)?;
        let mut bytes = Vec::new();
        emitter.finish(&mut bytes)?;
        Ok(bytes)
    }

    /// Serializes every output-bearing root into a path-to-bytes map.
    pub fn serialize(&self, options: &RenderOptions) -> Result<BTreeMap<Box<str>, Vec<u8>>> {
        let mut outputs = BTreeMap::new();
        for document in self.documents() {
            if !self.is_active(document.target, None) {
                continue;
            }
            if outputs.contains_key(document.output.path.as_ref()) {
                return Err(Error::DuplicateOutputPath(document.output.path.clone()));
            }
            let format = options.format.as_ref().unwrap_or(&document.output.format);
            let emitter = Self::emitter(format, options)
                .ok_or_else(|| Error::UnsupportedFormat(format.clone()))?;
            let bytes = self.serialize_document(document, emitter)?;
            outputs.insert(document.output.path.clone(), bytes);
        }
        Ok(outputs)
    }

    pub(super) fn emitter(format: &str, options: &RenderOptions) -> Option<Box<dyn Emitter>> {
        match format {
            "bml" => Some(Box::new(BmlEmitter::new())),
            "ini" => Some(Box::new(IniEmitter::new(options.ini))),
            "datastore" => Some(Box::new(PreferencesEmitter::new(
                PreferencesEncoding::DataStore,
            ))),
            "harmony" => Some(Box::new(PreferencesEmitter::new(
                PreferencesEncoding::Harmony,
            ))),
            "preferences" => Some(Box::new(PreferencesEmitter::new(
                PreferencesEncoding::Shared,
            ))),
            "sqlite" => Some(Box::new(SqliteEmitter::new())),
            "toml" => Some(Box::new(TomlEmitter::new())),
            "yaml" => Some(Box::new(YamlEmitter::new())),
            "xml" => Some(Box::new(XmlEmitter::new())),
            _ => None,
        }
    }

    pub(super) fn write_section(
        &self,
        handle: Handle<TargetDefinition>,
        parent_instance: Option<&str>,
        emitter: &mut dyn Emitter,
    ) -> Result<()> {
        let target = &self.definition.targets[handle];
        if target.repeat {
            for instance in self.writes[handle.index()]
                .keys()
                .filter_map(Option::as_deref)
                .filter(|instance| Self::belongs_to(instance, parent_instance))
            {
                self.write_section_instance(handle, Some(instance), emitter)?;
            }
        } else {
            self.write_section_instance(handle, parent_instance, emitter)?;
        }
        Ok(())
    }

    pub(super) fn write_section_instance(
        &self,
        handle: Handle<TargetDefinition>,
        instance: Option<&str>,
        emitter: &mut dyn Emitter,
    ) -> Result<()> {
        let target = &self.definition.targets[handle];
        let attributes = self
            .plans(handle, instance)
            .into_iter()
            .flatten()
            .filter(|plan| plan.attribute)
            .map(|plan| {
                self.scalar_for_plan(plan).map(|value| {
                    value.map(|value| EmittedAttribute {
                        key: plan.key,
                        value,
                    })
                })
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        let section = SectionRef {
            path: target.path.as_str(),
            name: target
                .path
                .components()
                .last()
                .unwrap_or(target.path.as_str()),
            attributes: &attributes,
            repeated: target.repeat,
        };
        emitter.enter_section(section)?;
        self.write_values(handle, instance, emitter)?;
        for child in self.target_graph.children(handle) {
            if self.is_active(child, instance) {
                self.write_section(child, instance, emitter)?;
            }
        }
        emitter.exit_section(section)?;
        Ok(())
    }

    pub(super) fn write_values(
        &self,
        handle: Handle<TargetDefinition>,
        instance: Option<&str>,
        emitter: &mut dyn Emitter,
    ) -> Result<()> {
        for plan in self.plans(handle, instance).into_iter().flatten() {
            if plan.attribute {
                continue;
            }
            let Some(value) = self.scalar_for_plan(plan)? else {
                continue;
            };
            emitter.write_value(EmittedValue {
                key: plan.key,
                value,
            })?;
        }
        if instance.is_none() {
            for binding in &self.bindings[handle.index()] {
                Self::write_binding(
                    binding,
                    self.definition.targets[handle].path.as_str(),
                    emitter,
                )?;
            }
        }
        Ok(())
    }

    pub(super) fn write_binding(
        binding: &BindingPlan<'_>,
        path: &str,
        emitter: &mut dyn Emitter,
    ) -> Result<()> {
        let Some(shape) = binding.shape else {
            return emitter.write_value(EmittedValue {
                key: &binding.key,
                value: (&binding.value).into(),
            });
        };
        let section = SectionRef {
            path,
            name: &shape.section,
            attributes: &[],
            repeated: true,
        };
        emitter.enter_section(section)?;
        for (key, field) in &shape.values {
            let value = match field {
                BindingField::Key => ScalarValue::String(&binding.key),
                BindingField::Value => (&binding.value).into(),
                BindingField::Literal(text) => ScalarValue::String(text),
            };
            emitter.write_value(EmittedValue { key, value })?;
        }
        emitter.exit_section(section)
    }

    pub(super) fn scalar_for_plan<'b>(
        &'b self,
        plan: &'b WritePlan<'a>,
    ) -> Result<Option<ScalarValue<'b>>> {
        let (value, path, option) = match &plan.source {
            WriteSource::Setting {
                path,
                value,
                option,
            } => (*value, path.as_ref(), Some(*option)),
            WriteSource::Literal(value) => (*value, "<literal>", None),
            WriteSource::OwnedString(value) => return Ok(Some(ScalarValue::String(value))),
        };
        self.scalar(value, path, option, plan)
    }

    pub(super) fn plans(
        &self,
        handle: Handle<TargetDefinition>,
        instance: Option<&str>,
    ) -> Option<&[WritePlan<'a>]> {
        self.writes[handle.index()]
            .get(&instance.map(Box::<str>::from))
            .map(Vec::as_slice)
    }

    pub(super) fn scalar<'b>(
        &'b self,
        value: &'a Value,
        path: &str,
        option: Option<Handle<OptionDefinition>>,
        plan: &'b WritePlan<'a>,
    ) -> Result<Option<ScalarValue<'b>>> {
        let value = match value {
            Value::Null => return Ok(None),
            Value::Choice(choice) => {
                let option = option.expect("literal emit values cannot be choices");
                let selected = self
                    .instance
                    .definition()
                    .choices(option)
                    .and_then(|choices| choices.iter().find(|item| item.key.as_str() == &**choice))
                    .ok_or_else(|| Error::UnknownChoice {
                        path: path.into(),
                        choice: choice.clone(),
                    })?;
                if matches!(selected.value, Value::Null | Value::Choice(_)) {
                    return Err(Error::NonScalarChoice {
                        path: path.into(),
                        choice: choice.clone(),
                    });
                }
                &selected.value
            }
            value => value,
        };

        Ok(Some(match value {
            Value::Boolean(value) => ScalarValue::Boolean {
                value: *value,
                style: plan.bool_style,
            },
            Value::Integer(value) => ScalarValue::Integer {
                value: *value,
                style: plan.int_style,
            },
            Value::Float(value) => ScalarValue::Float {
                value: *value,
                style: plan.float_style,
            },
            Value::String(value) => ScalarValue::String(value),
            Value::Path(value) => ScalarValue::Path(value),
            Value::Null | Value::Choice(_) => unreachable!(),
        }))
    }

    pub(super) fn is_active(
        &self,
        handle: Handle<TargetDefinition>,
        instance: Option<&str>,
    ) -> bool {
        let target = &self.definition.targets[handle];
        let own_writes = if target.repeat {
            self.writes[handle.index()]
                .keys()
                .filter_map(Option::as_deref)
                .any(|candidate| Self::belongs_to(candidate, instance))
        } else {
            self.plans(handle, instance).is_some_and(|plans| {
                plans.iter().any(|plan| match &plan.source {
                    WriteSource::Setting { value, .. } | WriteSource::Literal(value) => {
                        !matches!(value, Value::Null)
                    }
                    WriteSource::OwnedString(_) => true,
                })
            }) || instance.is_none() && !self.bindings[handle.index()].is_empty()
        };
        own_writes
            || self
                .target_graph
                .children(handle)
                .any(|child| self.is_active(child, instance))
    }

    pub(super) fn belongs_to(instance: &str, parent: Option<&str>) -> bool {
        parent.is_none_or(|parent| {
            instance.starts_with(parent)
                && instance
                    .as_bytes()
                    .get(parent.len())
                    .is_some_and(|byte| *byte == b'.')
        })
    }
}
