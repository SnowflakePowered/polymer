mod shared;

pub(super) use shared::ModelRenderer;

use super::renderer::{Camera, Matrix};
use crate::model::{ModelAlpha, ModelMaterial, ModelScene, ModelView};
use shared::ModelGpuScene;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;
use wgpu::util::DeviceExt as _;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_projection: Matrix,
    model: Matrix,
    eye: [f32; 4],
    key_direction: [f32; 4],
    key_color: [f32; 4],
    fill_direction: [f32; 4],
    fill_color: [f32; 4],
    sky: [f32; 4],
    ground: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MaterialUniforms {
    base_color: [f32; 4],
    factors: [f32; 4],
    finish: [f32; 4],
}

/// The render targets, camera uniforms and material bindings of one
/// `<model-viewer>` placeholder over the scene it shares with other elements.
pub(super) struct ModelTarget {
    view: Arc<ModelView>,
    scene: Arc<ModelGpuScene>,
    globals: wgpu::Buffer,
    global_bindings: wgpu::BindGroup,
    materials: Vec<wgpu::BindGroup>,
    label_revision: u64,
    drawn_revision: Option<u64>,
    multisampled_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    pub(super) output: wgpu::Texture,
    output_view: wgpu::TextureView,
    aspect: f32,
    started: Instant,
}

impl ModelTarget {
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut ModelRenderer,
        view: Arc<ModelView>,
        width: u32,
        height: u32,
    ) -> Option<Self> {
        let scene = renderer.scene(device, queue, &view.scene)?;
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("polymer model globals"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let global_bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("polymer model globals"),
            layout: &renderer.global_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&renderer.sampler),
                },
            ],
        });
        let target = |label, samples, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let output = target(
            "polymer model output",
            1,
            ModelRenderer::COLOR_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        Some(Self {
            view,
            scene,
            globals,
            global_bindings,
            materials: Vec::new(),
            label_revision: u64::MAX,
            drawn_revision: None,
            multisampled_view: target(
                "polymer model multisample",
                ModelRenderer::SAMPLES,
                ModelRenderer::COLOR_FORMAT,
                wgpu::TextureUsages::RENDER_ATTACHMENT,
            )
            .create_view(&Default::default()),
            depth_view: target(
                "polymer model depth",
                ModelRenderer::SAMPLES,
                ModelRenderer::DEPTH_FORMAT,
                wgpu::TextureUsages::RENDER_ATTACHMENT,
            )
            .create_view(&Default::default()),
            output_view: output.create_view(&Default::default()),
            output,
            aspect: width as f32 / height as f32,
            started: Instant::now(),
        })
    }

    /// Whether the element spins or changed since this target last drew it.
    pub(super) fn needs_redraw(&self) -> bool {
        self.drawn_revision != Some(self.view.revision.load(Ordering::Acquire))
            || self.view.label.lock().expect("model label lock").revision != self.label_revision
            || self.view.camera.lock().expect("model camera lock").spin != 0.0
    }

    fn bind_materials(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &ModelRenderer,
        parsed: &ModelScene,
    ) {
        let label = self.view.label.lock().expect("model label lock");
        self.label_revision = label.revision;
        let label_view = label
            .image
            .as_ref()
            .map(|image| ModelRenderer::upload(device, queue, image, true));
        let default = ModelMaterial {
            name: String::new(),
            base_color: [1.0; 4],
            metallic: 0.0,
            roughness: 0.5,
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            double_sided: false,
            alpha: ModelAlpha::Opaque,
            base_color_texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
            occlusion_texture: None,
        };
        let texture = |index: Option<usize>, srgb, fallback: &wgpu::TextureView| {
            index
                .and_then(|index| self.scene.textures.get(&(index, srgb)))
                .unwrap_or(fallback)
                .clone()
        };
        self.materials =
            parsed
                .materials
                .iter()
                .chain(std::iter::once(&default))
                .map(|material| {
                    let labelled = label_view.as_ref().filter(|_| {
                        !label.material.is_empty()
                            && material
                                .name
                                .trim_end_matches(|c: char| c.is_ascii_digit())
                                .eq_ignore_ascii_case(&label.material)
                    });
                    let views = [
                        labelled.cloned().unwrap_or_else(|| {
                            texture(material.base_color_texture, true, &renderer.white)
                        }),
                        texture(material.metallic_roughness_texture, false, &renderer.white),
                        texture(material.normal_texture, false, &renderer.flat),
                        texture(material.occlusion_texture, false, &renderer.white),
                    ];
                    let uniforms = MaterialUniforms {
                        base_color: if labelled.is_some() {
                            [1.0; 4]
                        } else {
                            material.base_color
                        },
                        factors: [
                            material.metallic,
                            material.roughness,
                            material.normal_scale,
                            if material.occlusion_texture.is_some() {
                                material.occlusion_strength
                            } else {
                                0.0
                            },
                        ],
                        finish: {
                            let (mode, cutoff) = match material.alpha {
                                ModelAlpha::Opaque => (0.0, 0.0),
                                ModelAlpha::Mask(cutoff) => (1.0, cutoff),
                                ModelAlpha::Blend => (2.0, 0.0),
                            };
                            let scan = f32::from(u8::from(labelled.is_some() && label.disc));
                            [Self::finish(&material.name), mode, cutoff, scan]
                        },
                    };
                    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("polymer model material"),
                        contents: bytemuck::bytes_of(&uniforms),
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                    let mut entries = vec![wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }];
                    entries.extend(views.iter().zip(1..).map(|(view, binding)| {
                        wgpu::BindGroupEntry {
                            binding,
                            resource: wgpu::BindingResource::TextureView(view),
                        }
                    }));
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("polymer model material"),
                        layout: &renderer.material_layout,
                        entries: &entries,
                    })
                })
                .collect();
    }

    /// Socket's compact disc finishes: 1 for a grating over the whole surface,
    /// 2 for the label artwork inside a grating hub and rim.
    fn finish(name: &str) -> f32 {
        let name = name.to_ascii_lowercase();
        match (name.starts_with("disc"), name.contains("label")) {
            (true, true) => 2.0,
            (true, false) => 1.0,
            _ => 0.0,
        }
    }

    /// Turns the model by roll about z, then pitch about x, then yaw about y,
    /// around the center the camera orbits.
    fn model(scene: &ModelScene, [roll, pitch, yaw]: [f32; 3]) -> Matrix {
        let (rs, rc) = roll.sin_cos();
        let (ps, pc) = pitch.sin_cos();
        let (ys, yc) = yaw.sin_cos();
        let roll = [
            [rc, rs, 0.0, 0.0],
            [-rs, rc, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let pitch = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, pc, ps, 0.0],
            [0.0, -ps, pc, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let yaw = [
            [yc, 0.0, -ys, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [ys, 0.0, yc, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let translate = |[x, y, z]: [f32; 3]| {
            [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [x, y, z, 1.0],
            ]
        };
        let [x, y, z] = scene.center;
        let rotation = Camera::multiply(&yaw, &Camera::multiply(&pitch, &roll));
        Camera::multiply(
            &translate([x, y, z]),
            &Camera::multiply(&rotation, &translate([-x, -y, -z])),
        )
    }

    fn globals(&self, scene: &ModelScene) -> Globals {
        let camera = *self.view.camera.lock().expect("model camera lock");
        let theta = camera.theta + camera.spin * self.started.elapsed().as_secs_f32();
        let fov = if self.aspect < 1.0 {
            2.0 * ((camera.fov * 0.5).tan() / self.aspect).atan()
        } else {
            camera.fov
        };
        let distance = scene.radius / (camera.fov * 0.5).sin() * camera.distance;
        let center = scene.center;
        let eye = [
            center[0] + distance * camera.phi.sin() * theta.sin(),
            center[1] + distance * camera.phi.cos(),
            center[2] + distance * camera.phi.sin() * theta.cos(),
        ];
        let near = (distance - scene.radius * 1.5).max(distance * 0.01);
        let view_projection = Camera::multiply(
            &Camera::perspective(fov, self.aspect, near, distance + scene.radius * 2.0),
            &Camera::look_at(eye, center),
        );
        let backward =
            Camera::normalize([eye[0] - center[0], eye[1] - center[1], eye[2] - center[2]]);
        let side = Camera::normalize(Camera::cross([0.0, 1.0, 0.0], backward));
        let up = Camera::cross(backward, side);
        let relative = |s: f32, u: f32, b: f32| {
            let [x, y, z] =
                std::array::from_fn(|axis| side[axis] * s + up[axis] * u + backward[axis] * b);
            [x, y, z, 0.0]
        };
        Globals {
            view_projection,
            model: Self::model(scene, camera.orientation),
            eye: [eye[0], eye[1], eye[2], 1.0],
            key_direction: relative(-0.5, 0.8, 0.6),
            key_color: [2.6, 2.5, 2.4, 0.0],
            fill_direction: relative(0.7, 0.1, 0.4),
            fill_color: [0.6, 0.65, 0.75, 0.0],
            sky: [0.75, 0.78, 0.85, 0.0],
            ground: [0.12, 0.11, 0.1, 0.0],
        }
    }

    pub(super) fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &ModelRenderer,
    ) {
        if !self.needs_redraw() {
            return;
        }
        let view = self.view.clone();
        let Some(parsed) = view.scene.get() else {
            return;
        };
        self.drawn_revision = Some(view.revision.load(Ordering::Acquire));
        if view.label.lock().expect("model label lock").revision != self.label_revision {
            self.bind_materials(device, queue, renderer, parsed);
        }
        let globals = self.globals(parsed);
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        let distance = |primitive: &&shared::Primitive| {
            let world: [f32; 3] = std::array::from_fn(|row| {
                (0..3)
                    .map(|column| globals.model[column][row] * primitive.center[column])
                    .sum::<f32>()
                    + globals.model[3][row]
            });
            (0..3)
                .map(|axis| (world[axis] - globals.eye[axis]).powi(2))
                .sum::<f32>()
        };
        let mut blended = self
            .scene
            .primitives
            .iter()
            .filter(|primitive| primitive.blend)
            .collect::<Vec<_>>();
        blended.sort_by(|near, far| distance(far).total_cmp(&distance(near)));
        let order = self
            .scene
            .primitives
            .iter()
            .filter(|primitive| !primitive.blend)
            .chain(blended);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("polymer model"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("polymer model"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.multisampled_view,
                    depth_slice: None,
                    resolve_target: Some(&self.output_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.global_bindings, &[]);
            for primitive in order {
                pass.set_pipeline(&renderer.pipelines[primitive.pipeline]);
                pass.set_bind_group(1, &self.materials[primitive.material], &[]);
                pass.set_vertex_buffer(0, primitive.vertices.slice(..));
                pass.set_index_buffer(primitive.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..primitive.count, 0, 0..1);
            }
        }
        queue.submit([encoder.finish()]);
    }
}
