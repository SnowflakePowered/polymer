use super::*;

impl<'a> Serializer<'a> {
    pub(super) fn plan_section_writes(&mut self) -> Result<()> {
        for section in self.definition.root_sections() {
            self.plan_section(section, None, None)?;
        }
        Ok(())
    }

    pub(super) fn plan_section(
        &mut self,
        handle: Handle<crate::ast::SectionDefinition>,
        concrete_parent: Option<&str>,
        instance_prefix: Option<&str>,
    ) -> Result<()> {
        let section = &self.definition.sections[handle];
        let local = section
            .path
            .components()
            .last()
            .unwrap_or(section.path.as_str());
        let concrete = concrete_parent.map_or_else(
            || section.path.as_str().to_owned(),
            |parent| format!("{parent}.{local}"),
        );
        if section.repeat {
            let count = self
                .instance
                .repeated_instances()
                .get(concrete.as_str())
                .copied()
                .unwrap_or(0);
            for index in 0..count {
                let prefix = format!("{concrete}.{index}");
                self.plan_section_options(handle, &prefix, Some(prefix.as_str()))?;
                for child in section.children.iter().copied() {
                    self.plan_section(child, Some(&prefix), Some(&prefix))?;
                }
            }
        } else {
            self.plan_section_options(handle, &concrete, instance_prefix)?;
            for child in section.children.iter().copied() {
                self.plan_section(child, Some(&concrete), instance_prefix)?;
            }
        }
        Ok(())
    }

    pub(super) fn plan_section_options(
        &mut self,
        handle: Handle<crate::ast::SectionDefinition>,
        concrete: &str,
        instance_prefix: Option<&str>,
    ) -> Result<()> {
        let section = &self.definition.sections[handle];
        if section.repeat
            && let Some(target) = section.target.as_ref()
        {
            let target = self
                .target_graph
                .resolve(target.as_str())
                .ok_or_else(|| Error::UnknownTarget(target.as_str().into()))?;
            self.writes[target.index()]
                .entry(instance_prefix.map(Into::into))
                .or_default();
        }
        for option_handle in section.options.iter().copied() {
            self.plan_option(
                SettingPath::child(concrete, &self.definition.options[option_handle].key),
                option_handle,
                section.target.as_ref(),
                instance_prefix.map(Into::into),
            )?;
        }
        Ok(())
    }

    pub(super) fn plan_option(
        &mut self,
        path: SettingPath,
        option_handle: Handle<OptionDefinition>,
        inherited_target: Option<&'a OwnedTargetPath>,
        instance_prefix: Option<Box<str>>,
    ) -> Result<()> {
        let option = &self.definition.options[option_handle];
        let Some(value) = self.instance.get(path.as_str()) else {
            return Ok(());
        };
        let source = option.emit.value.as_ref().map_or(
            WriteSource::Setting {
                path: path.as_str().into(),
                value,
                option: option_handle,
            },
            WriteSource::Literal,
        );
        self.add_emit(inherited_target, &option.emit, instance_prefix, source)
    }

    pub(super) fn plan_input_writes(&mut self) -> Result<()> {
        let Some(input) = self.definition.input.as_ref() else {
            return Ok(());
        };
        for option_handle in input.options.iter().copied() {
            self.plan_option(
                SettingPath::input(&self.definition.options[option_handle].key),
                option_handle,
                None,
                None,
            )?;
        }
        Ok(())
    }

    pub(super) fn plan_port_writes(&mut self) -> Result<()> {
        let Some(input) = self.definition.input.as_ref() else {
            return Ok(());
        };
        let Some(platform) = input.platforms.get(self.instance.console()) else {
            return Ok(());
        };

        for (group_name, group) in platform {
            let assignments = self.instance.port_assignments().get(group_name.as_ref());
            for port in group {
                let assignment = assignments.and_then(|assignments| assignments.get(port.index));
                let layout_name = assignment.map_or("unplugged", |assignment| &*assignment.layout);
                let mouse = assignment.is_some_and(|assignment| assignment.mouse);

                let layout = input.layouts.get(layout_name);
                let device = layout
                    .map(|_| {
                        let index = self
                            .gamepad_bindings
                            .remove(&(group_name.clone(), port.index))
                            .ok_or_else(|| Error::MissingGamepadBinding {
                                group: group_name.clone(),
                                index: port.index,
                            })?;
                        expand_device(&input.device, index)
                    })
                    .transpose()?;

                if let Some(emits) = port.emit.get(layout_name) {
                    for emit in emits {
                        let Some(value) = emit.value.as_ref() else {
                            continue;
                        };
                        let source = match (value, device.as_deref()) {
                            (Value::String(value), Some(device)) => WriteSource::OwnedString(
                                expand_template(value, device)?.into_boxed_str(),
                            ),
                            _ => WriteSource::Literal(value),
                        };
                        self.add_emit(Some(&port.target), emit, None, source)?;
                    }
                }

                let Some(layout) = layout else {
                    continue;
                };
                let device = device.expect("a known layout has a virtual device");
                self.plan_layout_bindings(
                    input,
                    &port.target,
                    layout_name,
                    layout,
                    mouse,
                    &device,
                )?;
                for option_handle in layout.options.iter().copied() {
                    self.plan_option(
                        SettingPath::port(
                            self.instance.console(),
                            group_name,
                            port.index,
                            &self.definition.options[option_handle].key,
                        ),
                        option_handle,
                        Some(&port.target),
                        None,
                    )?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn plan_action_writes(&mut self) -> Result<()> {
        let Some(actions) = self.definition.actions.as_ref() else {
            return Ok(());
        };
        for emit in &actions.emit {
            let Some(value) = emit.value.as_ref() else {
                continue;
            };
            self.add_emit(
                Some(&actions.target),
                emit,
                None,
                WriteSource::Literal(value),
            )?;
        }
        for action in actions.map.values() {
            self.add_binding(
                &actions.target,
                &action.name,
                BindingValue::Text(action.expression.clone()),
                None,
            )?;
        }
        Ok(())
    }

    pub(super) fn plan_layout_bindings(
        &mut self,
        input: &'a InputDefinition,
        target: &'a OwnedTargetPath,
        layout_name: &str,
        layout: &LayoutDefinition,
        mouse: bool,
        device: &str,
    ) -> Result<()> {
        for (logical_key, emulator_key) in &layout.mapping {
            if let Some(mapping) = input.mouse.get(logical_key).filter(|_| mouse) {
                self.add_binding(
                    target,
                    emulator_key,
                    mapping.map_text(|text| expand_template(text, device))?,
                    input.binding.as_ref(),
                )?;
                continue;
            }
            let projected = match Projection::shared().target(layout_name, *logical_key) {
                Some(ProjectionTarget::Key(key)) => key,
                Some(ProjectionTarget::Transport(_) | ProjectionTarget::None) => continue,
                Some(ProjectionTarget::Both(_, _)) => {
                    return Err(Error::CompositeProjection {
                        layout: layout_name.into(),
                        key: *logical_key,
                    });
                }
                None => {
                    return Err(Error::MissingProjection {
                        layout: layout_name.into(),
                        key: *logical_key,
                    });
                }
            };
            let mapping = input
                .mapping
                .get(&projected)
                .ok_or(Error::MissingInputMapping(projected))?;
            self.add_binding(
                target,
                emulator_key,
                mapping.map_text(|text| expand_template(text, device))?,
                input.binding.as_ref(),
            )?;
        }
        Ok(())
    }

    pub(super) fn add_binding(
        &mut self,
        target: &'a OwnedTargetPath,
        key: &str,
        value: BindingValue,
        shape: Option<&'a BindingShape>,
    ) -> Result<()> {
        let handle = self
            .target_graph
            .resolve(target.as_str())
            .ok_or_else(|| Error::UnknownTarget(target.as_str().into()))?;
        self.bindings[handle.index()].push(BindingPlan {
            key: key.into(),
            value,
            shape,
        });
        Ok(())
    }

    pub(super) fn add_emit(
        &mut self,
        inherited_target: Option<&'a OwnedTargetPath>,
        emit: &'a EmitDefinition,
        instance: Option<Box<str>>,
        source: WriteSource<'a>,
    ) -> Result<()> {
        let Some(target) = emit.target.as_ref().or(inherited_target) else {
            return Ok(());
        };
        let handle = self
            .target_graph
            .resolve(target.as_str())
            .ok_or_else(|| Error::UnknownTarget(target.as_str().into()))?;
        let target_definition = &self.definition.targets[handle];
        let bool_style = emit
            .bool_style
            .as_ref()
            .map(|name| {
                self.definition
                    .bool_styles
                    .get(name.as_ref())
                    .ok_or_else(|| Error::UnknownBoolStyle(name.clone()))
            })
            .transpose()?;
        self.validate_attribute(target_definition, emit)?;
        self.writes[handle.index()]
            .entry(instance)
            .or_default()
            .push(WritePlan {
                key: &emit.key,
                source,
                bool_style,
                int_style: emit.int_style.as_deref(),
                float_style: emit.float_style.as_deref(),
                attribute: emit.attribute,
            });
        Ok(())
    }

    pub(super) fn validate_repetition(&self) -> Result<()> {
        let mut repeated_sections = HashSet::new();
        for (_, target) in self.definition.targets.iter() {
            if target.repeat && target.is_document_root() {
                return Err(Error::RepeatWithoutParent(target.path.as_str().into()));
            }
        }
        for (_, section) in self.definition.sections.iter() {
            let Some(target_path) = section.target.as_ref() else {
                if section.repeat {
                    return Err(Error::RepeatMismatch {
                        section: section.path.as_str().into(),
                        target: "<none>".into(),
                    });
                }
                continue;
            };
            let target = self
                .target_graph
                .resolve(target_path.as_str())
                .ok_or_else(|| Error::UnknownTarget(target_path.as_str().into()))?;
            if section.repeat != self.definition.targets[target].repeat {
                return Err(Error::RepeatMismatch {
                    section: section.path.as_str().into(),
                    target: target_path.as_str().into(),
                });
            }
            if section.repeat {
                repeated_sections.insert(target);
            }
            for option in section.options.iter().copied() {
                let emit = &self.definition.options[option].emit;
                let emit_target = emit.target.as_ref().unwrap_or(target_path);
                let emit_handle = self
                    .target_graph
                    .resolve(emit_target.as_str())
                    .ok_or_else(|| Error::UnknownTarget(emit_target.as_str().into()))?;
                self.validate_attribute(&self.definition.targets[emit_handle], emit)?;
            }
        }
        for (handle, target) in self.definition.targets.iter() {
            if target.repeat && !repeated_sections.contains(&handle) {
                return Err(Error::RepeatMismatch {
                    section: "<none>".into(),
                    target: target.path.as_str().into(),
                });
            }
        }
        Ok(())
    }

    pub(super) fn validate_attribute(
        &self,
        target: &TargetDefinition,
        emit: &EmitDefinition,
    ) -> Result<()> {
        if emit.attribute && target.is_document_root() {
            return Err(Error::AttributeOnDocumentRoot(target.path.as_str().into()));
        }
        Ok(())
    }
}

fn expand_device(template: &str, index: usize) -> Result<String> {
    let name = SdlGamepadIdentity::NAME;
    let guid = SdlGamepadIdentity::GUID.simple().to_string();
    let expanded = template
        .replace("{index}", &index.to_string())
        .replace("{number}", &(index + 1).to_string())
        .replace("{name}", name)
        .replace("{guid}", &guid);
    reject_unknown_template(template, expanded)
}

fn expand_template(template: &str, device: &str) -> Result<String> {
    reject_unknown_template(template, template.replace("{device}", device))
}

fn reject_unknown_template(original: &str, expanded: String) -> Result<String> {
    if expanded.contains(['{', '}']) {
        Err(Error::UnknownTemplateField(original.into()))
    } else {
        Ok(expanded)
    }
}
