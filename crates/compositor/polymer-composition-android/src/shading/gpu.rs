use ash::{
    android::external_memory_android_hardware_buffer as hardware_buffers,
    khr::external_semaphore_fd, vk,
};
use ndk::hardware_buffer::HardwareBuffer;
use std::{
    error::Error,
    ffi::c_void,
    os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd},
    ptr::NonNull,
    sync::{Arc, Mutex, OnceLock},
};

pub(crate) type GpuResult<T> = Result<T, Box<dyn Error>>;

/// The canvas a shader preset reads, and the format of every buffer Polymer
/// allocates for shading.
pub(crate) const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;

/// What one composed screen draws: its canvas rectangle in clip space, the
/// buffer coordinates of its four corners, and its clip and opacity.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Quad {
    pub destination: [f32; 4],
    pub top: [f32; 4],
    pub bottom: [f32; 4],
    pub size: [f32; 2],
    pub radius: f32,
    pub opacity: f32,
}

/// The pipeline that draws guest screens into a shader's canvas.
struct Compose {
    render_pass: vk::RenderPass,
    sampler: vk::Sampler,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    descriptors: Mutex<vk::DescriptorPool>,
}

impl Compose {
    const SETS: u32 = 256;

    unsafe fn new(device: &ash::Device) -> GpuResult<Self> {
        let module = naga::front::wgsl::parse_str(include_str!("compose.wgsl"))?;
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::IMMEDIATES,
        )
        .validate(&module)?;
        let words =
            naga::back::spv::write_vec(&module, &info, &naga::back::spv::Options::default(), None)?;
        let shader = unsafe {
            device
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)?
        };

        let attachments = [vk::AttachmentDescription::default()
            .format(FORMAT)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let color = [vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
        let subpasses = [vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&color)];
        let dependencies = [
            vk::SubpassDependency::default()
                .src_subpass(vk::SUBPASS_EXTERNAL)
                .dst_subpass(0)
                .src_stage_mask(vk::PipelineStageFlags::ALL_COMMANDS)
                .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .src_access_mask(vk::AccessFlags::MEMORY_READ)
                .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE),
            vk::SubpassDependency::default()
                .src_subpass(0)
                .dst_subpass(vk::SUBPASS_EXTERNAL)
                .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .dst_stage_mask(vk::PipelineStageFlags::ALL_COMMANDS)
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(vk::AccessFlags::MEMORY_READ),
        ];
        let render_pass = unsafe {
            device.create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments)
                    .subpasses(&subpasses)
                    .dependencies(&dependencies),
                None,
            )?
        };

        let sampler = unsafe {
            device.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::LINEAR)
                    .min_filter(vk::Filter::LINEAR)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE),
                None,
            )?
        };
        let samplers = [sampler];
        let bindings = [
            vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT),
            vk::DescriptorSetLayoutBinding::default()
                .binding(1)
                .descriptor_type(vk::DescriptorType::SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)
                .immutable_samplers(&samplers),
        ];
        let set_layout = unsafe {
            device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )?
        };
        let set_layouts = [set_layout];
        let ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .size(size_of::<Quad>() as u32)];
        let layout = unsafe {
            device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&set_layouts)
                    .push_constant_ranges(&ranges),
                None,
            )?
        };

        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(shader)
                .name(c"compose_vertex"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(shader)
                .name(c"compose_fragment"),
        ];
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_STRIP);
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .line_width(1.0);
        let multisample = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let blend = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let blending = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend);
        let dynamic = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic);
        let created = unsafe {
            device.create_graphics_pipelines(
                vk::PipelineCache::null(),
                &[vk::GraphicsPipelineCreateInfo::default()
                    .stages(&stages)
                    .vertex_input_state(&vertex_input)
                    .input_assembly_state(&assembly)
                    .viewport_state(&viewport)
                    .rasterization_state(&rasterization)
                    .multisample_state(&multisample)
                    .color_blend_state(&blending)
                    .dynamic_state(&dynamic)
                    .layout(layout)
                    .render_pass(render_pass)],
                None,
            )
        };
        unsafe { device.destroy_shader_module(shader, None) };
        let pipeline = created.map_err(|(_, error)| error)?[0];

        let sizes = [
            vk::DescriptorPoolSize {
                ty: vk::DescriptorType::SAMPLED_IMAGE,
                descriptor_count: Self::SETS,
            },
            vk::DescriptorPoolSize {
                ty: vk::DescriptorType::SAMPLER,
                descriptor_count: Self::SETS,
            },
        ];
        let descriptors = unsafe {
            device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
                    .max_sets(Self::SETS)
                    .pool_sizes(&sizes),
                None,
            )?
        };
        Ok(Self {
            render_pass,
            sampler,
            set_layout,
            layout,
            pipeline,
            descriptors: Mutex::new(descriptors),
        })
    }
}

/// A Vulkan device of Polymer's own that composes guest screens and runs
/// shader presets over them. Buffers cross to the guest and the display as
/// hardware buffers, owned by the foreign queue family between uses, and
/// their fences as sync files.
pub struct Gpu {
    _entry: ash::Entry,
    pub(crate) instance: ash::Instance,
    pub(crate) physical: vk::PhysicalDevice,
    pub(crate) device: ash::Device,
    pub(crate) family: u32,
    queue: Mutex<vk::Queue>,
    hardware_buffers: hardware_buffers::Device,
    fences: external_semaphore_fd::Device,
    memory: vk::PhysicalDeviceMemoryProperties,
    compose: Compose,
}

impl Gpu {
    /// The process's shading device, created on first use.
    pub fn shared() -> Result<Arc<Self>, String> {
        static GPU: OnceLock<Result<Arc<Gpu>, String>> = OnceLock::new();
        GPU.get_or_init(|| {
            unsafe { Self::new() }
                .map(Arc::new)
                .map_err(|error| error.to_string())
        })
        .clone()
    }

    unsafe fn new() -> GpuResult<Self> {
        let entry = unsafe { ash::Entry::load()? };
        let application = vk::ApplicationInfo::default()
            .application_name(c"Polymer")
            .api_version(vk::API_VERSION_1_1);
        let instance = unsafe {
            entry.create_instance(
                &vk::InstanceCreateInfo::default().application_info(&application),
                None,
            )?
        };
        let physical = unsafe { instance.enumerate_physical_devices()? }
            .into_iter()
            .next()
            .ok_or("the device has no Vulkan GPU")?;
        let family = unsafe { instance.get_physical_device_queue_family_properties(physical) }
            .iter()
            .position(|family| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))
            .ok_or("the Vulkan GPU has no graphics queue")? as u32;
        let extensions = [
            hardware_buffers::NAME.as_ptr(),
            ash::ext::queue_family_foreign::NAME.as_ptr(),
            external_semaphore_fd::NAME.as_ptr(),
        ];
        let priorities = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(family)
            .queue_priorities(&priorities)];
        let device = unsafe {
            instance.create_device(
                physical,
                &vk::DeviceCreateInfo::default()
                    .queue_create_infos(&queues)
                    .enabled_extension_names(&extensions),
                None,
            )?
        };
        let queue = unsafe { device.get_device_queue(family, 0) };
        let memory = unsafe { instance.get_physical_device_memory_properties(physical) };
        let compose = unsafe { Compose::new(&device)? };
        Ok(Self {
            hardware_buffers: hardware_buffers::Device::new(&instance, &device),
            fences: external_semaphore_fd::Device::new(&instance, &device),
            _entry: entry,
            instance,
            physical,
            device,
            family,
            queue: Mutex::new(queue),
            memory,
            compose,
        })
    }

    pub(crate) fn queue(&self) -> vk::Queue {
        *self
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn memory_type(&self, bits: u32, flags: vk::MemoryPropertyFlags) -> GpuResult<u32> {
        (0..self.memory.memory_type_count)
            .find(|&index| {
                bits & (1 << index) != 0
                    && self.memory.memory_types[index as usize]
                        .property_flags
                        .contains(flags)
            })
            .ok_or_else(|| "no Vulkan memory type fits the image".into())
    }

    /// Imports a hardware buffer as an image with `usage`, sampled through
    /// a descriptor set when `usage` includes sampling.
    ///
    /// # Safety
    /// `buffer` must be a live hardware buffer.
    pub(crate) unsafe fn import(
        self: &Arc<Self>,
        buffer: NonNull<c_void>,
        usage: vk::ImageUsageFlags,
    ) -> GpuResult<Imported> {
        let description = unsafe { HardwareBuffer::from_ptr(buffer.cast()) }.describe();
        let mut format = vk::AndroidHardwareBufferFormatPropertiesANDROID::default();
        let mut properties =
            vk::AndroidHardwareBufferPropertiesANDROID::default().push_next(&mut format);
        unsafe {
            self.hardware_buffers
                .get_android_hardware_buffer_properties(buffer.as_ptr().cast(), &mut properties)?
        };
        let (allocation_size, memory_type_bits) =
            (properties.allocation_size, properties.memory_type_bits);
        if format.format == vk::Format::UNDEFINED {
            return Err(format!(
                "the hardware buffer has an external format {:#x}",
                format.external_format
            )
            .into());
        }
        let mut imported = Imported {
            gpu: self.clone(),
            image: vk::Image::null(),
            memory: vk::DeviceMemory::null(),
            view: vk::ImageView::null(),
            set: vk::DescriptorSet::null(),
            format: format.format,
            size: (description.width, description.height),
        };
        let mut external = vk::ExternalMemoryImageCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::ANDROID_HARDWARE_BUFFER_ANDROID);
        imported.image = unsafe {
            self.device.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format.format)
                    .extent(vk::Extent3D {
                        width: description.width,
                        height: description.height,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(usage)
                    .initial_layout(vk::ImageLayout::UNDEFINED)
                    .push_next(&mut external),
                None,
            )?
        };
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(imported.image);
        let mut source =
            vk::ImportAndroidHardwareBufferInfoANDROID::default().buffer(buffer.as_ptr().cast());
        let index = self.memory_type(memory_type_bits, vk::MemoryPropertyFlags::empty())?;
        imported.memory = unsafe {
            self.device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(allocation_size)
                    .memory_type_index(index)
                    .push_next(&mut source)
                    .push_next(&mut dedicated),
                None,
            )?
        };
        unsafe {
            self.device
                .bind_image_memory(imported.image, imported.memory, 0)?
        };
        if usage.contains(vk::ImageUsageFlags::SAMPLED) {
            imported.view = unsafe { self.view(imported.image, format.format)? };
            imported.set = unsafe { self.descriptor(imported.view)? };
        }
        Ok(imported)
    }

    /// Allocates a device-local image of Polymer's own.
    pub(crate) unsafe fn allocate(
        self: &Arc<Self>,
        size: (u32, u32),
        usage: vk::ImageUsageFlags,
    ) -> GpuResult<Imported> {
        let mut allocated = Imported {
            gpu: self.clone(),
            image: vk::Image::null(),
            memory: vk::DeviceMemory::null(),
            view: vk::ImageView::null(),
            set: vk::DescriptorSet::null(),
            format: FORMAT,
            size,
        };
        allocated.image = unsafe {
            self.device.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(FORMAT)
                    .extent(vk::Extent3D {
                        width: size.0,
                        height: size.1,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(usage)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )?
        };
        let requirements = unsafe { self.device.get_image_memory_requirements(allocated.image) };
        let index = self.memory_type(
            requirements.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )?;
        allocated.memory = unsafe {
            self.device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(index),
                None,
            )?
        };
        unsafe {
            self.device
                .bind_image_memory(allocated.image, allocated.memory, 0)?
        };
        allocated.view = unsafe { self.view(allocated.image, FORMAT)? };
        Ok(allocated)
    }

    unsafe fn view(&self, image: vk::Image, format: vk::Format) -> GpuResult<vk::ImageView> {
        Ok(unsafe {
            self.device.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format)
                    .subresource_range(Self::COLOR),
                None,
            )?
        })
    }

    unsafe fn descriptor(&self, view: vk::ImageView) -> GpuResult<vk::DescriptorSet> {
        let layouts = [self.compose.set_layout];
        let pool = self
            .compose
            .descriptors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let set = unsafe {
            self.device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(*pool)
                    .set_layouts(&layouts),
            )?[0]
        };
        let images = [vk::DescriptorImageInfo::default()
            .image_view(view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        unsafe {
            self.device.update_descriptor_sets(
                &[vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .image_info(&images)],
                &[],
            )
        };
        Ok(set)
    }

    const COLOR: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: 1,
        base_array_layer: 0,
        layer_count: 1,
    };

    /// Takes an image from the foreign queue family, which last wrote it in
    /// `GENERAL` or, for `UNDEFINED`, whose contents are discarded.
    pub(crate) unsafe fn acquire(
        &self,
        command: vk::CommandBuffer,
        image: vk::Image,
        (from, to): (vk::ImageLayout, vk::ImageLayout),
        access: vk::AccessFlags,
        stage: vk::PipelineStageFlags,
    ) {
        let barrier = vk::ImageMemoryBarrier::default()
            .old_layout(from)
            .new_layout(to)
            .src_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT)
            .dst_queue_family_index(self.family)
            .dst_access_mask(access)
            .image(image)
            .subresource_range(Self::COLOR);
        unsafe {
            self.device.cmd_pipeline_barrier(
                command,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                stage,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            )
        };
    }

    /// Hands an image back to the foreign queue family in `GENERAL`.
    pub(crate) unsafe fn release(
        &self,
        command: vk::CommandBuffer,
        image: vk::Image,
        from: vk::ImageLayout,
        access: vk::AccessFlags,
        stage: vk::PipelineStageFlags,
    ) {
        let barrier = vk::ImageMemoryBarrier::default()
            .old_layout(from)
            .new_layout(vk::ImageLayout::GENERAL)
            .src_queue_family_index(self.family)
            .dst_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT)
            .src_access_mask(access)
            .image(image)
            .subresource_range(Self::COLOR);
        unsafe {
            self.device.cmd_pipeline_barrier(
                command,
                stage,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            )
        };
    }

    /// Draws `quads`, each sampling its descriptor set, into `canvas`, which
    /// ends ready for sampling.
    pub(crate) unsafe fn compose(
        &self,
        command: vk::CommandBuffer,
        canvas: &Canvas,
        quads: &[(vk::DescriptorSet, Quad)],
    ) {
        let (width, height) = canvas.image.size;
        let area = vk::Rect2D::default().extent(vk::Extent2D { width, height });
        let clear = [vk::ClearValue {
            color: vk::ClearColorValue {
                float32: [0.0, 0.0, 0.0, 1.0],
            },
        }];
        let compose = &self.compose;
        unsafe {
            self.device.cmd_begin_render_pass(
                command,
                &vk::RenderPassBeginInfo::default()
                    .render_pass(compose.render_pass)
                    .framebuffer(canvas.framebuffer)
                    .render_area(area)
                    .clear_values(&clear),
                vk::SubpassContents::INLINE,
            );
            self.device.cmd_bind_pipeline(
                command,
                vk::PipelineBindPoint::GRAPHICS,
                compose.pipeline,
            );
            self.device.cmd_set_viewport(
                command,
                0,
                &[vk::Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: width as f32,
                    height: height as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                }],
            );
            self.device.cmd_set_scissor(command, 0, &[area]);
            for (set, quad) in quads {
                self.device.cmd_bind_descriptor_sets(
                    command,
                    vk::PipelineBindPoint::GRAPHICS,
                    compose.layout,
                    0,
                    &[*set],
                    &[],
                );
                let bytes = std::slice::from_raw_parts(
                    (quad as *const Quad).cast::<u8>(),
                    size_of::<Quad>(),
                );
                self.device.cmd_push_constants(
                    command,
                    compose.layout,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    bytes,
                );
                self.device.cmd_draw(command, 4, 1, 0, 0);
            }
            self.device.cmd_end_render_pass(command);
        }
    }

    /// A semaphore the next submission waits on until `fence` signals.
    pub(crate) unsafe fn waiting(&self, fence: OwnedFd) -> GpuResult<vk::Semaphore> {
        let semaphore = unsafe {
            self.device
                .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?
        };
        let imported = unsafe {
            self.fences.import_semaphore_fd(
                &vk::ImportSemaphoreFdInfoKHR::default()
                    .semaphore(semaphore)
                    .flags(vk::SemaphoreImportFlags::TEMPORARY)
                    .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD)
                    .fd(fence.as_raw_fd()),
            )
        };
        match imported {
            Ok(()) => {
                let _ = fence.into_raw_fd();
                Ok(semaphore)
            }
            Err(error) => {
                unsafe { self.device.destroy_semaphore(semaphore, None) };
                Err(error.into())
            }
        }
    }

    /// A semaphore that submissions signal and that exports as a sync file.
    pub(crate) unsafe fn signalling(&self) -> GpuResult<vk::Semaphore> {
        let mut export = vk::ExportSemaphoreCreateInfo::default()
            .handle_types(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);
        Ok(unsafe {
            self.device.create_semaphore(
                &vk::SemaphoreCreateInfo::default().push_next(&mut export),
                None,
            )?
        })
    }

    /// The sync file of the submission that last signalled `semaphore`, or
    /// `None` once it already signalled.
    pub(crate) unsafe fn exported(&self, semaphore: vk::Semaphore) -> GpuResult<Option<OwnedFd>> {
        let fd = unsafe {
            self.fences.get_semaphore_fd(
                &vk::SemaphoreGetFdInfoKHR::default()
                    .semaphore(semaphore)
                    .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD),
            )?
        };
        Ok((fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    pub(crate) unsafe fn submit(
        &self,
        command: vk::CommandBuffer,
        waits: &[(vk::Semaphore, vk::PipelineStageFlags)],
        signal: &[vk::Semaphore],
        fence: vk::Fence,
    ) -> GpuResult<()> {
        let (semaphores, stages): (Vec<_>, Vec<_>) = waits.iter().copied().unzip();
        let commands = [command];
        let submit = vk::SubmitInfo::default()
            .wait_semaphores(&semaphores)
            .wait_dst_stage_mask(&stages)
            .command_buffers(&commands)
            .signal_semaphores(signal);
        let queue = self
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        unsafe { self.device.queue_submit(*queue, &[submit], fence)? };
        Ok(())
    }

    /// Records commands into a command buffer of their own and blocks until
    /// the GPU has run them.
    pub(crate) unsafe fn run<T>(
        &self,
        record: impl FnOnce(vk::CommandBuffer) -> GpuResult<T>,
    ) -> GpuResult<T> {
        let pool = unsafe {
            self.device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .flags(vk::CommandPoolCreateFlags::TRANSIENT)
                    .queue_family_index(self.family),
                None,
            )?
        };
        let result = (|| unsafe {
            let command = self.device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?[0];
            self.device.begin_command_buffer(
                command,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            let value = record(command)?;
            self.device.end_command_buffer(command)?;
            let fence = self
                .device
                .create_fence(&vk::FenceCreateInfo::default(), None)?;
            let submitted = self
                .submit(command, &[], &[], fence)
                .and_then(|()| Ok(self.device.wait_for_fences(&[fence], true, u64::MAX)?));
            self.device.destroy_fence(fence, None);
            submitted.map(|()| value)
        })();
        unsafe { self.device.destroy_command_pool(pool, None) };
        result
    }
}

/// An image on the shading device, imported from a hardware buffer or of
/// Polymer's own, with a view and descriptor set when sampled.
pub(crate) struct Imported {
    gpu: Arc<Gpu>,
    pub image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    pub set: vk::DescriptorSet,
    pub format: vk::Format,
    pub size: (u32, u32),
}

impl Imported {
    pub(crate) fn input(&self) -> librashader::runtime::vk::VulkanImage {
        librashader::runtime::vk::VulkanImage {
            image: self.image,
            size: librashader::runtime::Size::new(self.size.0, self.size.1),
            format: self.format,
        }
    }
}

impl Drop for Imported {
    fn drop(&mut self) {
        let device = &self.gpu.device;
        unsafe {
            if self.set != vk::DescriptorSet::null() {
                let pool = self
                    .gpu
                    .compose
                    .descriptors
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let _ = device.free_descriptor_sets(*pool, &[self.set]);
            }
            device.destroy_image_view(self.view, None);
            device.destroy_image(self.image, None);
            device.free_memory(self.memory, None);
        }
    }
}

/// The image a shader preset reads: every composed screen drawn at its
/// native density.
pub(crate) struct Canvas {
    pub image: Imported,
    framebuffer: vk::Framebuffer,
}

impl Canvas {
    pub(crate) unsafe fn new(gpu: &Arc<Gpu>, size: (u32, u32)) -> GpuResult<Self> {
        let image = unsafe {
            gpu.allocate(
                size,
                vk::ImageUsageFlags::COLOR_ATTACHMENT
                    | vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::TRANSFER_SRC,
            )?
        };
        let views = [image.view];
        let framebuffer = unsafe {
            gpu.device.create_framebuffer(
                &vk::FramebufferCreateInfo::default()
                    .render_pass(gpu.compose.render_pass)
                    .attachments(&views)
                    .width(size.0)
                    .height(size.1)
                    .layers(1),
                None,
            )?
        };
        Ok(Self { image, framebuffer })
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            self.image
                .gpu
                .device
                .destroy_framebuffer(self.framebuffer, None)
        };
    }
}
