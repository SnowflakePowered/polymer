mod blit;
mod glsl;
mod preset;

pub use blit::FrameBlit;

use peniko::ImageData;
use std::collections::{HashMap, hash_map::Entry};
use std::sync::Arc;

use crate::attachment::{ShaderAttachment, ShaderProgram, ShaderSlot};
use glsl::GlslRunner;
use preset::PresetRunner;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

enum Runner {
    Glsl(GlslRunner),
    Preset(Box<PresetRunner>),
}

struct Target {
    image: ImageData,
    attachment: Arc<ShaderAttachment>,
    runner: Runner,
    input: Option<wgpu::Texture>,
    output: wgpu::Texture,
    rendered: u64,
    last_used: u64,
}

impl Target {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        image: &ImageData,
        attachment: Arc<ShaderAttachment>,
    ) -> Option<Self> {
        let runner = match &attachment.program {
            ShaderProgram::Glsl(module) => Runner::Glsl(GlslRunner::new(device, module)?),
            ShaderProgram::Preset(pack) => {
                Runner::Preset(Box::new(PresetRunner::new(device, queue, pack)?))
            }
        };
        let output = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("polymer shader output"),
            size: wgpu::Extent3d {
                width: image.width.max(1),
                height: image.height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        Some(Self {
            image: image.clone(),
            attachment,
            runner,
            input: None,
            output,
            rendered: 0,
            last_used: 0,
        })
    }

    fn render(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let Some(input) = &self.input else {
            return;
        };
        let revision = self.attachment.revision();
        let inputs = self.attachment.inputs();
        match &mut self.runner {
            Runner::Glsl(runner) => runner.draw(device, queue, &inputs, input, &self.output),
            Runner::Preset(runner) => runner.draw(device, queue, &inputs, input, &self.output),
        }
        self.rendered = revision;
    }
}

/// Rasterizer-side programs that elements attached, each drawing its element's
/// content into the texture that overrides the element's placeholder.
#[derive(Default)]
pub struct ShaderTextures {
    targets: HashMap<u64, Target>,
    frame: u64,
}

impl ShaderTextures {
    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    /// Takes the texture `base` that would otherwise override `image` when its
    /// content changed, and returns the texture that should override it.
    /// `current` gives the content when it did not change.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        image: &ImageData,
        base: Option<wgpu::Texture>,
        current: impl FnOnce() -> Option<wgpu::Texture>,
    ) -> Option<wgpu::Texture> {
        let id = image.data.id();
        let Some(attachment) = ShaderSlot::attachment(image) else {
            let detached = self.targets.remove(&id).is_some();
            return base.or_else(|| detached.then(current).flatten());
        };
        let replaced = self
            .targets
            .get(&id)
            .is_some_and(|target| !Arc::ptr_eq(&target.attachment, &attachment));
        let carried = replaced
            .then(|| self.targets.remove(&id))
            .flatten()
            .and_then(|target| target.input);
        let target = match self.targets.entry(id) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let mut target = Target::new(device, queue, image, attachment)?;
                target.input = carried;
                entry.insert(target)
            }
        };
        target.last_used = self.frame;
        let changed = base.is_some() || target.input.is_none();
        if changed {
            target.input = base.or_else(current).or_else(|| {
                Some(device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("polymer shader blank input"),
                    size: wgpu::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: FORMAT,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC
                        | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                }))
            });
        }
        if !changed && target.rendered == target.attachment.revision() {
            return None;
        }
        target.render(device, queue);
        Some(target.output.clone())
    }

    /// Whether `image` must be drawn again because its program or inputs
    /// changed since it was last drawn.
    pub fn is_animated(&self, image: &ImageData) -> bool {
        let target = self.targets.get(&image.data.id());
        match ShaderSlot::attachment(image) {
            Some(attachment) => target.is_none_or(|target| {
                !Arc::ptr_eq(&target.attachment, &attachment)
                    || target.rendered != attachment.revision()
            }),
            None => target.is_some(),
        }
    }

    pub fn is_rendered(&self, image: &ImageData) -> bool {
        self.targets.contains_key(&image.data.id()) || ShaderSlot::attachment(image).is_some()
    }

    /// Forgets targets whose placeholders were released, returning the images
    /// whose texture overrides must be removed.
    pub fn release_stale(&mut self) -> Vec<ImageData> {
        let stale: Vec<u64> = self
            .targets
            .iter()
            .filter(|(_, target)| {
                target.last_used != self.frame && ShaderSlot::attachment(&target.image).is_none()
            })
            .map(|(id, _)| *id)
            .collect();
        stale
            .into_iter()
            .filter_map(|id| self.targets.remove(&id))
            .map(|target| target.image)
            .collect()
    }
}
