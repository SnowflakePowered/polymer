mod shared;

pub(super) use shared::ModelRenderer;

use super::gpu::MsaaTarget;
use super::renderer::{Camera, Matrix};
use crate::model::{ModelAlpha, ModelMaterial, ModelScene, ModelView};
use glam::camera::rh::proj::directx::perspective;
use glam::{Mat4, Vec3, Vec4};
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
    pub(super) msaa: MsaaTarget,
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
        Some(Self {
            view,
            scene,
            globals,
            global_bindings,
            materials: Vec::new(),
            label_revision: u64::MAX,
            drawn_revision: None,
            msaa: MsaaTarget::new(
                device,
                "polymer model",
                [width, height],
                ModelRenderer::COLOR_FORMAT,
                Some(ModelRenderer::DEPTH_FORMAT),
            ),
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
        let center = Vec3::from(scene.center);
        let rotation =
            Mat4::from_rotation_y(yaw) * Mat4::from_rotation_x(pitch) * Mat4::from_rotation_z(roll);
        (Mat4::from_translation(center) * rotation * Mat4::from_translation(-center))
            .to_cols_array_2d()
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
        let center = Vec3::from(scene.center);
        let eye = center
            + distance
                * Vec3::new(
                    camera.phi.sin() * theta.sin(),
                    camera.phi.cos(),
                    camera.phi.sin() * theta.cos(),
                );
        let near = (distance - scene.radius * 1.5).max(distance * 0.01);
        let view_projection = perspective(fov, self.aspect, near, distance + scene.radius * 2.0)
            * Camera::look_at(eye, center);
        let backward = (eye - center).normalize_or_zero();
        let side = Vec3::Y.cross(backward).normalize_or_zero();
        let up = backward.cross(side);
        let relative =
            |s: f32, u: f32, b: f32| (side * s + up * u + backward * b).extend(0.0).to_array();
        Globals {
            view_projection: view_projection.to_cols_array_2d(),
            model: Self::model(scene, camera.orientation),
            eye: eye.extend(1.0).to_array(),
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
        let model = Mat4::from_cols_array_2d(&globals.model);
        let eye = Vec4::from(globals.eye).truncate();
        let distance = |primitive: &&shared::Primitive| {
            model
                .transform_point3(Vec3::from(primitive.center))
                .distance_squared(eye)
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
            let mut pass = self.msaa.begin(&mut encoder);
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
