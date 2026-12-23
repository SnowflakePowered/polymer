use crate::model::{ModelAlpha, ModelImage, ModelScene, ModelVertex};
use crate::render::gpu::MsaaTarget;
use glam::Vec3;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, Weak};
use wgpu::util::DeviceExt as _;

pub(super) type Pipelines = Arc<[wgpu::RenderPipeline; 4]>;

/// The pipeline, layouts, sampler and fallback textures every model shares.
pub(in crate::render) struct ModelRenderer {
    /// Opaque then blended pipelines, each culling back faces then not.
    pub(super) pipelines: Pipelines,
    finishes: HashMap<Arc<str>, Pipelines>,
    pipeline_layout: wgpu::PipelineLayout,
    pub(super) global_layout: wgpu::BindGroupLayout,
    pub(super) material_layout: wgpu::BindGroupLayout,
    pub(super) sampler: wgpu::Sampler,
    pub(super) white: wgpu::TextureView,
    pub(super) flat: wgpu::TextureView,
    scenes: HashMap<usize, (Weak<OnceLock<ModelScene>>, Arc<ModelGpuScene>)>,
}

pub(super) struct Primitive {
    pub(super) vertices: wgpu::Buffer,
    pub(super) indices: wgpu::Buffer,
    pub(super) count: u32,
    pub(super) material: usize,
    pub(super) pipeline: usize,
    pub(super) blend: bool,
    pub(super) center: [f32; 3],
}

/// One parsed scene's geometry and textures, uploaded once for every element
/// that shows it.
pub(super) struct ModelGpuScene {
    pub(super) primitives: Vec<Primitive>,
    pub(super) textures: HashMap<(usize, bool), wgpu::TextureView>,
}

const MODEL: &str = include_str!("model.wgsl");
const FINISH: &str = include_str!("finish.wgsl");

impl ModelRenderer {
    pub(super) const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
    pub(super) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

    pub(in crate::render) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let global_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("polymer model globals"),
            entries: &[
                entry(0, uniform),
                entry(
                    1,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("polymer model material"),
            entries: &[
                entry(0, uniform),
                entry(1, texture),
                entry(2, texture),
                entry(3, texture),
                entry(4, texture),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("polymer model layout"),
            bind_group_layouts: &[Some(&global_layout), Some(&material_layout)],
            immediate_size: 0,
        });
        let pipelines = Self::pipelines(device, &pipeline_layout, FINISH);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("polymer model sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let solid = |rgba: [u8; 4]| ModelImage {
            width: 1,
            height: 1,
            levels: vec![rgba.to_vec()],
        };
        Self {
            pipelines: Arc::new(pipelines),
            finishes: HashMap::new(),
            pipeline_layout,
            global_layout,
            material_layout,
            sampler,
            white: Self::upload(device, queue, &solid([255; 4]), false),
            flat: Self::upload(device, queue, &solid([128, 128, 255, 255]), false),
            scenes: HashMap::new(),
        }
    }

    fn pipelines(
        device: &wgpu::Device,
        pipeline_layout: &wgpu::PipelineLayout,
        finish: &str,
    ) -> [wgpu::RenderPipeline; 4] {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("polymer model shader"),
            source: wgpu::ShaderSource::Wgsl(format!("{MODEL}\n{finish}").into()),
        });
        let pipeline = |cull_mode, blend: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("polymer model pipeline"),
            layout: Some(pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<ModelVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x2],
                })],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: Self::DEPTH_FORMAT,
                depth_write_enabled: Some(!blend),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MsaaTarget::SAMPLES,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: Self::COLOR_FORMAT,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
        };
        [
            pipeline(Some(wgpu::Face::Back), false),
            pipeline(None, false),
            pipeline(Some(wgpu::Face::Back), true),
            pipeline(None, true),
        ]
    }

    /// The pipelines drawing with a theme's `finish` function, or the default
    /// ones when that source does not compile.
    pub(super) fn finish(&mut self, device: &wgpu::Device, source: Option<&Arc<str>>) -> Pipelines {
        let Some(source) = source else {
            return self.pipelines.clone();
        };
        if let Some(pipelines) = self.finishes.get(source) {
            return pipelines.clone();
        }
        let pipelines = match Self::validate(source) {
            Ok(()) => Arc::new(Self::pipelines(device, &self.pipeline_layout, source)),
            Err(error) => {
                eprintln!("model finish does not compile: {error}");
                self.pipelines.clone()
            }
        };
        self.finishes.insert(source.clone(), pipelines.clone());
        pipelines
    }

    fn validate(finish: &str) -> Result<(), String> {
        let source = format!("{MODEL}\n{finish}");
        let module =
            naga::front::wgsl::parse_str(&source).map_err(|error| error.emit_to_string(&source))?;
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .map(drop)
        .map_err(|error| error.emit_to_string(&source))
    }

    pub(super) fn upload(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        image: &ModelImage,
        srgb: bool,
    ) -> wgpu::TextureView {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("polymer model texture"),
            size: wgpu::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: image.levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: if srgb {
                wgpu::TextureFormat::Rgba8UnormSrgb
            } else {
                wgpu::TextureFormat::Rgba8Unorm
            },
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, pixels) in image.levels.iter().enumerate() {
            let size = wgpu::Extent3d {
                width: (image.width >> level).max(1),
                height: (image.height >> level).max(1),
                depth_or_array_layers: 1,
            };
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size.width * 4),
                    rows_per_image: None,
                },
                size,
            );
        }
        texture.create_view(&Default::default())
    }

    /// The uploaded form of `scene`, shared while any element still shows it.
    pub(super) fn scene(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Arc<OnceLock<ModelScene>>,
    ) -> Option<Arc<ModelGpuScene>> {
        let key = Arc::as_ptr(scene) as usize;
        if let Some((owner, uploaded)) = self.scenes.get(&key)
            && owner.strong_count() > 0
        {
            return Some(uploaded.clone());
        }
        let parsed = scene.get()?;
        let mut textures = HashMap::new();
        for material in &parsed.materials {
            let slots = [
                (material.base_color_texture, true),
                (material.metallic_roughness_texture, false),
                (material.normal_texture, false),
                (material.occlusion_texture, false),
            ];
            for (index, srgb) in slots
                .into_iter()
                .filter_map(|(index, srgb)| Some((index?, srgb)))
            {
                let Some(Some(image)) = parsed.images.get(index) else {
                    continue;
                };
                textures
                    .entry((index, srgb))
                    .or_insert_with(|| Self::upload(device, queue, image, srgb));
            }
        }
        let primitives = parsed
            .primitives
            .iter()
            .map(|primitive| {
                let material = primitive
                    .material
                    .and_then(|material| parsed.materials.get(material));
                let blend = material.is_some_and(|material| material.alpha == ModelAlpha::Blend);
                let double_sided = material.is_some_and(|material| material.double_sided);
                let count = primitive.vertices.len().max(1) as f32;
                let center = primitive
                    .vertices
                    .iter()
                    .fold(Vec3::ZERO, |sum, vertex| {
                        sum + Vec3::from(vertex.position) / count
                    })
                    .to_array();
                Primitive {
                    vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("polymer model vertices"),
                        contents: bytemuck::cast_slice(&primitive.vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
                    indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("polymer model indices"),
                        contents: bytemuck::cast_slice(&primitive.indices),
                        usage: wgpu::BufferUsages::INDEX,
                    }),
                    count: primitive.indices.len() as u32,
                    material: primitive.material.unwrap_or(parsed.materials.len()),
                    pipeline: usize::from(double_sided) + 2 * usize::from(blend),
                    blend,
                    center,
                }
            })
            .collect();
        let uploaded = Arc::new(ModelGpuScene {
            primitives,
            textures,
        });
        self.scenes
            .insert(key, (Arc::downgrade(scene), uploaded.clone()));
        Some(uploaded)
    }

    pub(in crate::render) fn release_stale(&mut self) {
        self.scenes.retain(|_, (owner, _)| owner.strong_count() > 0);
    }
}
