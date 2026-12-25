use crate::gpu::{Batch, Gpu, Vertex};
use polymer_composition::overlay::OverlayState;
use polymer_os_linux::PerformanceCounter;
use polymer_renderer::egui::EguiImage;
use polymer_statistics::RecorderHandle;
use std::{
    collections::HashMap,
    ops::{Deref, DerefMut},
};
use vello::wgpu;
use winit::{dpi::PhysicalSize, window::Window};

struct Texture {
    bind: wgpu::BindGroup,
    image: EguiImage,
}

/// Prompts, the loading card and the debug bar, painted over the shell.
pub(crate) struct EguiOverlay {
    state: OverlayState,
    textures: HashMap<egui::TextureId, Texture>,
    primitives: Vec<egui::ClippedPrimitive>,
    pixels_per_point: f32,
}

impl Deref for EguiOverlay {
    type Target = OverlayState;
    fn deref(&self) -> &OverlayState {
        &self.state
    }
}

impl DerefMut for EguiOverlay {
    fn deref_mut(&mut self) -> &mut OverlayState {
        &mut self.state
    }
}

impl EguiOverlay {
    pub fn new(window: &Window, recorder: RecorderHandle, debug: bool) -> Self {
        Self {
            state: OverlayState::new(
                window,
                recorder,
                "wgpu/Vulkan",
                "vulkan",
                PerformanceCounter::FREQUENCY,
                PerformanceCounter::now,
                debug,
            ),
            textures: HashMap::new(),
            primitives: Vec::new(),
            pixels_per_point: 1.,
        }
    }

    /// Runs egui when a repaint is due and keeps its meshes for later frames.
    /// Returns whether the overlay's appearance changed.
    pub fn update(&mut self, gpu: &Gpu, window: &Window) -> bool {
        if self.state.idle() {
            let shown = !self.primitives.is_empty();
            self.primitives.clear();
            return shown;
        }
        let Some(frame) = self.state.prepare(window) else {
            return false;
        };
        for (id, delta) in &frame.output.textures_delta.set {
            self.upload(gpu, *id, delta);
        }
        for id in &frame.output.textures_delta.free {
            self.textures.remove(id);
        }
        self.pixels_per_point = frame.output.pixels_per_point;
        self.primitives = frame.primitives;
        true
    }

    fn upload(&mut self, gpu: &Gpu, id: egui::TextureId, delta: &egui::epaint::ImageDelta) {
        let image = EguiImage::apply(self.textures.get(&id).map(|texture| &texture.image), delta);
        let [width, height] = image.size.map(|size| size.max(1) as u32);
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("polymer egui"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            texture.as_image_copy(),
            &image.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            size,
        );
        let bind = gpu.bind(&texture, &gpu.linear);
        self.textures.insert(id, Texture { bind, image });
    }

    pub fn batches(&self, size: PhysicalSize<u32>) -> Vec<Batch<'_>> {
        let scale = self.pixels_per_point;
        let bounds = [size.width as f32, size.height as f32];
        let mut batches = Vec::with_capacity(self.primitives.len());
        for primitive in &self.primitives {
            let egui::epaint::Primitive::Mesh(mesh) = &primitive.primitive else {
                continue;
            };
            let Some(texture) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let clip = primitive.clip_rect;
            let [x, right] = [clip.min.x, clip.max.x].map(|v| (v * scale).clamp(0., bounds[0]));
            let [y, bottom] = [clip.min.y, clip.max.y].map(|v| (v * scale).clamp(0., bounds[1]));
            batches.push(Batch {
                bind: &texture.bind,
                vertices: mesh
                    .vertices
                    .iter()
                    .map(|vertex| Vertex {
                        position: [vertex.pos.x * scale, vertex.pos.y * scale, 1.],
                        uv: [vertex.uv.x, vertex.uv.y],
                        color: vertex.color.to_array().map(|c| f32::from(c) / 255.),
                        premultiply: 0.,
                    })
                    .collect(),
                indices: mesh.indices.clone(),
                scissor: [
                    x as u32,
                    y as u32,
                    (right - x.floor()) as u32,
                    (bottom - y.floor()) as u32,
                ],
                screen: false,
            });
        }
        batches
    }
}
