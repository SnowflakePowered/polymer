use super::*;

pub(in crate::render) struct WiiRenderer {
    shader: wgpu::ShaderModule,
    material_layout: wgpu::BindGroupLayout,
    texture_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    pipelines: HashMap<Blend, wgpu::RenderPipeline>,
    samplers: HashMap<[u8; 2], wgpu::Sampler>,
    blank: wgpu::TextureView,
}

impl WiiRenderer {
    pub(in crate::render) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("polymer wii banner shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("wii.wgsl").into()),
        });
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("polymer wii banner material"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(size_of::<MaterialUniform>() as u64),
                },
                count: None,
            }],
        });
        let textures = (0..TEXTURE_SLOTS as u32).map(|binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        });
        let samplers = (0..TEXTURE_SLOTS as u32).map(|slot| wgpu::BindGroupLayoutEntry {
            binding: TEXTURE_SLOTS as u32 + slot,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("polymer wii banner textures"),
            entries: &textures.chain(samplers).collect::<Vec<_>>(),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("polymer wii banner layout"),
            bind_group_layouts: &[Some(&material_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let blank = Self::upload(device, queue, "polymer wii banner blank", 1, 1, &[255; 4]);
        Self {
            shader,
            material_layout,
            texture_layout,
            pipeline_layout,
            pipelines: HashMap::new(),
            samplers: HashMap::new(),
            blank,
        }
    }

    fn upload(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> wgpu::TextureView {
        let texture = texture_2d(
            device,
            label,
            width,
            height,
            1,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        queue.write_texture(
            texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            texture.size(),
        );
        texture.create_view(&Default::default())
    }

    fn materials(&self, device: &wgpu::Device, size: u64) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("polymer wii banner materials"),
            size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("polymer wii banner materials"),
            layout: &self.material_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(size_of::<MaterialUniform>() as u64),
                }),
            }],
        });
        (buffer, bindings)
    }

    fn vertex_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("polymer wii banner vertices"),
            size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn pipeline(&mut self, device: &wgpu::Device, blend: Blend) {
        if self.pipelines.contains_key(&blend) {
            return;
        }
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("polymer wii banner pipeline"),
            layout: Some(&self.pipeline_layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: MsaaTarget::SAMPLES,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: Some(blend.state()),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        self.pipelines.insert(blend, pipeline);
    }

    /// GX wrap modes: clamp, repeat, and mirror.
    fn sampler(&mut self, device: &wgpu::Device, wrap: [u8; 2]) -> wgpu::Sampler {
        self.samplers
            .entry(wrap)
            .or_insert_with(|| {
                let mode = |wrap: u8| match wrap {
                    1 => wgpu::AddressMode::Repeat,
                    2 => wgpu::AddressMode::MirrorRepeat,
                    _ => wgpu::AddressMode::ClampToEdge,
                };
                device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("polymer wii banner sampler"),
                    address_mode_u: mode(wrap[0]),
                    address_mode_v: mode(wrap[1]),
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    ..Default::default()
                })
            })
            .clone()
    }

    fn bindings(
        &mut self,
        device: &wgpu::Device,
        target: &mut WiiTarget,
        slots: [Slot; TEXTURE_SLOTS],
    ) {
        if target.bindings.contains_key(&slots) {
            return;
        }
        let samplers = slots.map(|slot| self.sampler(device, slot.wrap));
        let views = slots.map(|slot| {
            slot.texture
                .and_then(|texture| target.views.get(texture))
                .unwrap_or(&self.blank)
                .clone()
        });
        let entries = views
            .iter()
            .enumerate()
            .map(|(binding, view)| wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: wgpu::BindingResource::TextureView(view),
            })
            .chain(
                samplers
                    .iter()
                    .enumerate()
                    .map(|(slot, sampler)| wgpu::BindGroupEntry {
                        binding: (TEXTURE_SLOTS + slot) as u32,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    }),
            )
            .collect::<Vec<_>>();
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("polymer wii banner textures"),
            layout: &self.texture_layout,
            entries: &entries,
        });
        target.bindings.insert(slots, group);
    }

    pub(in crate::render) fn target(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        banner: Arc<WiiBanner>,
        width: u32,
        height: u32,
    ) -> WiiTarget {
        let mut names = HashMap::new();
        let mut views = Vec::new();
        for (name, image) in &banner.textures {
            names.insert(name.clone(), views.len());
            views.push(Self::upload(
                device,
                queue,
                "polymer wii banner texture",
                u32::from(image.width).max(1),
                u32::from(image.height).max(1),
                &image.rgba,
            ));
        }
        for (name, font) in &banner.fonts {
            for (index, sheet) in font.glyphs.sheets.iter().enumerate() {
                names.insert(WiiTarget::font_sheet(name, index), views.len());
                views.push(Self::upload(
                    device,
                    queue,
                    "polymer wii banner glyphs",
                    u32::from(font.glyphs.width).max(1),
                    u32::from(font.glyphs.height).max(1),
                    &sheet.rgba,
                ));
            }
        }
        let (material_buffer, material_bindings) = self.materials(device, MATERIAL_STRIDE);
        let vertex_buffer = Self::vertex_buffer(device, 6 * size_of::<Vertex>() as u64);
        WiiTarget {
            banner,
            names,
            views,
            bindings: HashMap::new(),
            material_buffer,
            material_bindings,
            vertex_buffer,
            msaa: MsaaTarget::new(
                device,
                "polymer wii banner",
                [width, height],
                COLOR_FORMAT,
                None,
            ),
            started: Instant::now(),
        }
    }

    pub(in crate::render) fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &mut WiiTarget,
    ) {
        let elapsed = target.started.elapsed().as_secs_f32() * FRAMES_PER_SECOND;
        let frame = Frame::build(
            &target.banner,
            &target.names,
            target.banner.timeline.frame(elapsed),
        );
        for draw in &frame.draws {
            self.pipeline(device, draw.blend);
            self.bindings(device, target, draw.slots);
        }
        let material_size =
            (frame.materials.len().max(1) as u64 * MATERIAL_STRIDE).next_power_of_two();
        if target.material_buffer.size() < material_size {
            (target.material_buffer, target.material_bindings) =
                self.materials(device, material_size);
        }
        let vertex_size = (frame.vertices.len().max(1) * size_of::<Vertex>()) as u64;
        if target.vertex_buffer.size() < vertex_size {
            target.vertex_buffer = Self::vertex_buffer(device, vertex_size.next_power_of_two());
        }
        let stride = MATERIAL_STRIDE as usize;
        let mut materials = vec![0; frame.materials.len() * stride];
        for (index, material) in frame.materials.iter().enumerate() {
            let start = index * stride;
            materials[start..start + size_of::<MaterialUniform>()]
                .copy_from_slice(bytemuck::bytes_of(material));
        }
        queue.write_buffer(&target.material_buffer, 0, &materials);
        queue.write_buffer(
            &target.vertex_buffer,
            0,
            bytemuck::cast_slice(&frame.vertices),
        );
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("polymer wii banner"),
        });
        {
            let mut pass = target.msaa.begin(&mut encoder);
            pass.set_vertex_buffer(0, target.vertex_buffer.slice(..));
            for (index, draw) in frame.draws.iter().enumerate() {
                pass.set_pipeline(&self.pipelines[&draw.blend]);
                pass.set_bind_group(0, &target.material_bindings, &[(index * stride) as u32]);
                pass.set_bind_group(1, &target.bindings[&draw.slots], &[]);
                pass.draw(draw.vertices.clone(), 0..1);
            }
        }
        queue.submit([encoder.finish()]);
    }
}

/// GPU resources for one Wii banner placeholder, redrawn in place every frame.
pub(in crate::render) struct WiiTarget {
    banner: Arc<WiiBanner>,
    names: HashMap<String, usize>,
    views: Vec<wgpu::TextureView>,
    bindings: HashMap<[Slot; TEXTURE_SLOTS], wgpu::BindGroup>,
    material_buffer: wgpu::Buffer,
    material_bindings: wgpu::BindGroup,
    vertex_buffer: wgpu::Buffer,
    pub(in crate::render) msaa: MsaaTarget,
    started: Instant,
}

impl WiiTarget {
    pub(super) fn font_sheet(font: &str, sheet: usize) -> String {
        format!("{font}#{sheet}")
    }
}
