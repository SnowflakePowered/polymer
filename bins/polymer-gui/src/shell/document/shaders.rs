use super::image::ImageWidget;
use super::media::VideoWidget;
use super::{DomTreeExt, ShellDocument, enclosing_surface_group, is_tracked_surface_element};
use crate::shell::protocol::{ShaderTarget, ShellEvent, ShellOutbox, SurfaceGroupBounds};
use anyrender::PaintScene as _;
use blitz_dom::{NodeId, local_name};
use blitz_traits::net::Url;
use polymer_composition::{
    ParsedShaderPreset, ShaderControl, ShaderPresetParameter, ShellCapture, SurfaceShader,
};
use polymer_renderer::ShaderViewport;
use polymer_shader::{ShaderAttachment, ShaderInputs, ShaderModule, ShaderProgram, ShaderSlot};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum PresetViewport {
    #[default]
    Auto,
    Content,
    Element,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PresetOptions {
    #[serde(default)]
    viewport: PresetViewport,
    #[serde(default)]
    aspect_ratio: Option<f32>,
    input_size: Option<[u32; 2]>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PresetParameter {
    id: String,
    description: String,
    initial: f32,
    minimum: f32,
    maximum: f32,
    step: f32,
    value: f32,
}

impl From<ShaderPresetParameter> for PresetParameter {
    fn from(parameter: ShaderPresetParameter) -> Self {
        Self {
            id: parameter.id,
            description: parameter.description,
            initial: parameter.initial,
            minimum: parameter.minimum,
            maximum: parameter.maximum,
            step: parameter.step,
            value: parameter.value,
        }
    }
}

pub(crate) struct LoadedPreset {
    preset: ParsedShaderPreset,
    parameters: Vec<PresetParameter>,
    viewport: ShaderViewport,
    aspect_ratio: f32,
    input_size: Option<[u32; 2]>,
}

impl LoadedPreset {
    pub(crate) fn load(path: PathBuf, options: PresetOptions) -> Result<Self, String> {
        let preset = ParsedShaderPreset::load(&path)?;
        let parameters = preset
            .parameters
            .iter()
            .cloned()
            .map(PresetParameter::from)
            .collect();
        let viewport = match options.viewport {
            PresetViewport::Content => ShaderViewport::Content,
            PresetViewport::Element => ShaderViewport::Element,
            #[cfg(windows)]
            PresetViewport::Auto => {
                polymer_composition_windows::ShaderStage::probe_viewport(preset.pack.clone())
                    .unwrap_or_else(|error| {
                        tracing::warn!(%error, "polymer: probing a shader preset failed");
                        ShaderViewport::Content
                    })
            }
            #[cfg(target_os = "android")]
            PresetViewport::Auto => {
                polymer_composition_android::ShaderStage::probe_viewport(preset.pack.clone())
                    .unwrap_or_else(|error| {
                        tracing::warn!(%error, "polymer: probing a shader preset failed");
                        ShaderViewport::Content
                    })
            }
            #[cfg(target_os = "macos")]
            PresetViewport::Auto => {
                polymer_composition_macos::ShaderStage::probe_viewport(preset.pack.clone())
                    .unwrap_or_else(|error| {
                        tracing::warn!(%error, "polymer: probing a shader preset failed");
                        ShaderViewport::Content
                    })
            }
            #[cfg(target_os = "linux")]
            PresetViewport::Auto => {
                polymer_composition_linux::ShaderStage::probe_viewport(preset.pack.clone())
                    .unwrap_or_else(|error| {
                        tracing::warn!(%error, "polymer: probing a shader preset failed");
                        ShaderViewport::Content
                    })
            }
        };
        Ok(Self {
            preset,
            parameters,
            viewport,
            aspect_ratio: options.aspect_ratio.unwrap_or_default(),
            input_size: options.input_size,
        })
    }

    pub(crate) fn parameters(&self) -> &[PresetParameter] {
        &self.parameters
    }

    pub(crate) const fn viewport(&self) -> ShaderViewport {
        self.viewport
    }
}

/// Loaded presets waiting to be attached, and the elements that own a chain
/// along with the id of the preset attached to them.
pub(crate) struct ShaderPresets {
    outbox: ShellOutbox,
    next: u32,
    presets: HashMap<u32, LoadedPreset>,
    attached: HashMap<NodeId, (ShaderTarget, u32)>,
    slots: HashMap<NodeId, ShaderSlot>,
    elements: HashMap<NodeId, (Arc<ShaderAttachment>, u32)>,
}

impl ShaderPresets {
    pub(super) fn new(outbox: ShellOutbox) -> Self {
        Self {
            outbox,
            next: 0,
            presets: HashMap::new(),
            attached: HashMap::new(),
            slots: HashMap::new(),
            elements: HashMap::new(),
        }
    }

    pub(super) fn slot(&self, node: NodeId) -> Option<ShaderSlot> {
        self.slots.get(&node).cloned()
    }

    fn element(&self, node: NodeId, attachment: u32) -> Option<&Arc<ShaderAttachment>> {
        self.elements
            .get(&node)
            .filter(|(_, attached)| *attached == attachment)
            .map(|(element, _)| element)
    }

    fn send(&self, target: ShaderTarget, control: ShaderControl) {
        self.outbox.send(ShellEvent::Shader { target, control });
    }
}

impl ShellDocument {
    /// Resolves an absolute preset URL to the file it names.
    pub(crate) fn shader_preset_path(&self, url: &str) -> Result<PathBuf, String> {
        let url = Url::parse(url).map_err(|error| format!("{url} is not a URL: {error}"))?;
        match url.scheme() {
            "file" => url.to_file_path().ok(),
            _ => self.urls.local_file(&url),
        }
        .ok_or_else(|| format!("shader presets load from file: or theme: URLs, not {url}"))
    }

    pub(crate) fn insert_shader_preset(&mut self, preset: LoadedPreset) -> u32 {
        let shaders = &mut self.shaders;
        shaders.next = shaders.next.wrapping_add(1);
        shaders.presets.insert(shaders.next, preset);
        shaders.next
    }

    pub(crate) fn drop_shader_preset(&mut self, preset: u32) {
        self.shaders.presets.remove(&preset);
    }

    pub(crate) fn take_shader_preset(&mut self, preset: u32) -> Option<LoadedPreset> {
        self.shaders.presets.remove(&preset)
    }

    fn rasterized(&self, node: NodeId) -> bool {
        self.document
            .as_ref()
            .get_node(node)
            .and_then(blitz_dom::Node::element_data)
            .is_some_and(|element| {
                element.name.local == local_name!("img")
                    || element.name.local == local_name!("video")
            })
    }

    fn attach_element(&mut self, node: NodeId, program: ShaderProgram, id: u32) {
        let attachment = ShaderAttachment::new(program);
        let slot = self.shaders.slots.entry(node).or_default().clone();
        slot.set(Some(attachment.clone()));
        self.shaders.elements.insert(node, (attachment, id));
        let video = self
            .document
            .as_ref()
            .get_node(node)
            .and_then(blitz_dom::Node::element_data)
            .filter(|element| element.name.local == local_name!("video"))
            .map(|element| VideoWidget::new(node, element, Some(slot.clone())));
        if let Some(widget) = video {
            self.document
                .as_mut()
                .set_custom_widget(node, Box::new(widget));
        } else {
            ImageWidget::attach(self.document.as_mut(), &self.image_loader, node, Some(slot));
        }
        self.mark_changed();
    }

    /// Attaches the compiled GLSL module `module` to an `<img>`, returning the
    /// id of the attachment.
    pub(crate) fn attach_glsl(&mut self, node: NodeId, module: u32) -> Result<u32, String> {
        if !self.rasterized(node) {
            return Err("GLSL shaders attach to <img> and <video>".into());
        }
        let module =
            ShaderModule::registered(module).ok_or("this shader module did not compile")?;
        let shaders = &mut self.shaders;
        shaders.next = shaders.next.wrapping_add(1);
        let id = shaders.next;
        self.attach_element(node, ShaderProgram::Glsl(module), id);
        Ok(id)
    }

    /// Changes the inputs of the GLSL module `attachment` on `node`.
    pub(crate) fn update_shader(
        &mut self,
        node: NodeId,
        attachment: u32,
        change: impl FnOnce(&mut ShaderInputs),
    ) {
        if let Some(element) = self.shaders.element(node, attachment) {
            element.update(change);
            self.invalidate();
        }
    }

    /// What a shader attached to `node` would apply to, or `None` for an
    /// `<img>` or `<video>` that the rasterizer shades.
    pub(crate) fn shader_target(&self, node: NodeId) -> Result<Option<ShaderTarget>, String> {
        if self.rasterized(node) {
            return Ok(None);
        }
        let element = self
            .document
            .as_ref()
            .get_node(node)
            .and_then(blitz_dom::Node::element_data)
            .ok_or("shaders attach to elements")?;
        let target = if &*element.name.local == "tracked-surface-group" {
            ShaderTarget::Group(polymer_composition::in_window(
                SurfaceGroupBounds::id_for(node),
                self.slot,
            ))
        } else if is_tracked_surface_element(element) && element.attr(local_name!("src")).is_some()
        {
            if enclosing_surface_group(self.document.as_ref(), node).is_some() {
                return Err("attach shaders to the enclosing <tracked-surface-group>".into());
            }
            ShaderTarget::Surface(self.script_id(node))
        } else {
            return Err(
                "shaders attach to <img>, <video>, <tracked-surface> or <tracked-surface-group>"
                    .into(),
            );
        };
        Ok(Some(target))
    }

    /// Moves a loaded preset, which any window may have loaded, onto `node`.
    pub(crate) fn attach_shader(
        &mut self,
        node: NodeId,
        target: Option<ShaderTarget>,
        id: u32,
        preset: LoadedPreset,
    ) {
        let Some(target) = target else {
            self.attach_element(node, ShaderProgram::Preset(preset.preset.pack), id);
            return;
        };
        self.shaders.attached.insert(node, (target, id));
        let shader = SurfaceShader {
            pack: preset.preset.pack,
            viewport: preset.viewport,
            aspect_ratio: preset.aspect_ratio,
            input_size: preset.input_size,
            parameters: Vec::new(),
            passes: None,
        };
        self.shaders
            .send(target, ShaderControl::Attach(Box::new(shader)));
    }

    /// Whether the preset `attachment` is still the one attached to `node`.
    pub(crate) fn shader_attached(&self, node: NodeId, attachment: u32) -> bool {
        self.shaders.element(node, attachment).is_some()
            || self
                .shaders
                .attached
                .get(&node)
                .is_some_and(|(_, attached)| *attached == attachment)
    }

    fn control_element(&mut self, node: NodeId, attachment: u32, control: ShaderControl) {
        match control {
            ShaderControl::Parameter(name, value) => {
                self.update_shader(node, attachment, |inputs| {
                    inputs.parameters.insert(name, value);
                })
            }
            ShaderControl::Passes(passes) => {
                self.update_shader(node, attachment, |inputs| inputs.passes = Some(passes))
            }
            ShaderControl::Detach => {
                self.shaders.elements.remove(&node);
                if let Some(slot) = self.shaders.slots.remove(&node) {
                    slot.set(None);
                }
                self.mark_changed();
            }
            _ => {}
        }
    }

    /// Binds the sampler `name` of an element's program to what `target`
    /// paints, or back to the element's own content.
    pub(crate) fn bind_sampler(
        &mut self,
        node: NodeId,
        attachment: u32,
        name: String,
        target: Option<NodeId>,
    ) {
        let key = target.map(|target| self.script_id(target));
        self.update_shader(node, attachment, |inputs| match key {
            Some(key) => {
                inputs.samplers.insert(name, key);
            }
            None => {
                inputs.samplers.remove(&name);
            }
        });
    }

    /// Paints every element a sampler is bound to, apart from the rest of the
    /// document, by painting again with the viewport scrolled over them.
    pub(super) fn paint_captures(&mut self) -> Vec<ShellCapture> {
        let keys = self
            .shaders
            .elements
            .values()
            .flat_map(|(attachment, _)| attachment.inputs().samplers.into_values())
            .filter(|key| Self::slot_of(*key) == self.slot)
            .collect::<HashSet<_>>();
        let mut ordered = Vec::new();
        let mut pending = keys;
        while !pending.is_empty() {
            let ready = pending.iter().copied().find(|key| {
                !self
                    .shaders
                    .elements
                    .iter()
                    .any(|(&node, (attachment, _))| {
                        self.document
                            .as_ref()
                            .is_descendant(node, Self::local_node(*key), true)
                            && attachment
                                .inputs()
                                .samplers
                                .values()
                                .any(|input| pending.contains(input))
                    })
            });
            let Some(key) = ready.or_else(|| pending.iter().copied().min()) else {
                break;
            };
            pending.remove(&key);
            ordered.push(key);
        }
        let scroll = self.document.as_ref().viewport_scroll();
        let captures = ordered
            .into_iter()
            .filter_map(|key| {
                self.document.as_mut().set_viewport_scroll(scroll);
                let node = self.document.as_ref().get_node(Self::local_node(key))?;
                let rect = self.client_rect(node);
                if rect.width() < 1.0 || rect.height() < 1.0 {
                    return None;
                }
                self.document
                    .as_mut()
                    .set_viewport_scroll(blitz_dom::Point {
                        x: scroll.x + rect.x0,
                        y: scroll.y + rect.y0,
                    });
                let mut painted = anyrender::Scene::new();
                blitz_paint::paint_scene(
                    &mut painted,
                    self.document.as_mut(),
                    1.0,
                    rect.width().ceil() as u32,
                    rect.height().ceil() as u32,
                    0,
                    0,
                );
                let scale = f64::from(self.scale_factor);
                let mut scene = anyrender::Scene::with_tolerance(painted.tolerance);
                scene.append_scene(painted, kurbo::Affine::scale(scale));
                Some(ShellCapture {
                    key,
                    scene,
                    width: (rect.width() * scale).ceil().max(1.0) as u32,
                    height: (rect.height() * scale).ceil().max(1.0) as u32,
                })
            })
            .collect();
        self.document.as_mut().set_viewport_scroll(scroll);
        captures
    }

    pub(crate) fn control_shader(&mut self, node: NodeId, attachment: u32, control: ShaderControl) {
        if self.shaders.element(node, attachment).is_some() {
            return self.control_element(node, attachment, control);
        }
        if !self.shader_attached(node, attachment) {
            return;
        }
        let target = match control {
            ShaderControl::Detach => self.shaders.attached.remove(&node),
            _ => self.shaders.attached.get(&node).copied(),
        };
        if let Some((target, _)) = target {
            self.shaders.send(target, control);
        }
    }

    pub(super) fn is_within_shaded_element(&self, node: NodeId) -> bool {
        self.document
            .as_ref()
            .ancestors(node)
            .any(|node| self.shaders.attached.contains_key(&node))
    }

    pub(super) fn detach_shaders(&mut self, root: NodeId, inclusive: bool) {
        let document = self.document.as_ref();
        let removed = self
            .shaders
            .attached
            .iter()
            .map(|(&node, &(_, attachment))| (node, attachment))
            .chain(
                self.shaders
                    .elements
                    .iter()
                    .map(|(&node, (_, attachment))| (node, *attachment)),
            )
            .filter(|(node, _)| document.is_descendant(*node, root, inclusive))
            .collect::<Vec<_>>();
        for (node, attachment) in removed {
            self.control_shader(node, attachment, ShaderControl::Detach);
        }
    }
}
