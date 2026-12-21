use super::{Commands, Gpu, Vulkan};
use ash::vk;
use std::error::Error;
use vello::wgpu;

/// A mapped buffer the host reads and writes directly.
pub(crate) struct HostBuffer {
    device: ash::Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    bytes: *mut u8,
    size: usize,
}

impl HostBuffer {
    pub fn new(
        vulkan: &Vulkan,
        size: usize,
        usage: vk::BufferUsageFlags,
    ) -> Result<Self, Box<dyn Error>> {
        let device = &vulkan.device;
        let buffer = unsafe {
            device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size as u64)
                    .usage(usage),
                None,
            )?
        };
        let mut host = Self {
            device: device.clone(),
            buffer,
            memory: vk::DeviceMemory::null(),
            bytes: std::ptr::null_mut(),
            size,
        };
        let requirements = unsafe { device.get_buffer_memory_requirements(buffer) };
        host.memory = vulkan.allocate(
            requirements,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        unsafe {
            device.bind_buffer_memory(buffer, host.memory, 0)?;
            host.bytes = device
                .map_memory(host.memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?
                .cast();
        }
        Ok(host)
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bytes, self.size) }
    }
}

impl Drop for HostBuffer {
    fn drop(&mut self) {
        unsafe {
            self.device.destroy_buffer(self.buffer, None);
            self.device.free_memory(self.memory, None);
        }
    }
}

/// A device-local RGBA8 image that shader chains read or render into and
/// wgpu samples, kept in the shader-read layout between uses.
pub(crate) struct Target {
    pub image: vk::Image,
    pub extent: (u32, u32),
    pub texture: wgpu::Texture,
    pub bind: wgpu::BindGroup,
}

impl Target {
    pub const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;

    pub fn new(
        gpu: &Gpu,
        vulkan: &Vulkan,
        commands: &mut Commands,
        extent: (u32, u32),
    ) -> Result<Self, Box<dyn Error>> {
        let device = vulkan.device.clone();
        let image = unsafe {
            device.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(Self::FORMAT)
                    .extent(vk::Extent3D {
                        width: extent.0,
                        height: extent.1,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(
                        vk::ImageUsageFlags::COLOR_ATTACHMENT
                            | vk::ImageUsageFlags::SAMPLED
                            | vk::ImageUsageFlags::TRANSFER_SRC
                            | vk::ImageUsageFlags::TRANSFER_DST,
                    ),
                None,
            )?
        };
        let requirements = unsafe { device.get_image_memory_requirements(image) };
        let memory = vulkan
            .allocate(requirements, vk::MemoryPropertyFlags::DEVICE_LOCAL)
            .and_then(|memory| {
                unsafe { device.bind_image_memory(image, memory, 0)? };
                Ok(memory)
            });
        let release = {
            let device = device.clone();
            let memory = memory.as_ref().ok().copied();
            move || unsafe {
                device.destroy_image(image, None);
                if let Some(memory) = memory {
                    device.free_memory(memory, None);
                }
            }
        };
        if let Err(error) = memory {
            release();
            return Err(error);
        }
        let texture = gpu.wrap(
            image,
            Self::FORMAT,
            extent,
            (
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                wgpu::TextureUses::RESOURCE,
            ),
            Box::new(release),
        )?;
        let command = commands.begin()?;
        vulkan.transition(
            command,
            image,
            vk::ImageLayout::UNDEFINED,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        );
        commands.submit(&[])?;
        Ok(Self {
            image,
            extent,
            bind: gpu.bind(&texture, &gpu.linear),
            texture,
        })
    }
}

impl Vulkan {
    pub fn allocate(
        &self,
        requirements: vk::MemoryRequirements,
        flags: vk::MemoryPropertyFlags,
    ) -> Result<vk::DeviceMemory, Box<dyn Error>> {
        let properties = unsafe {
            self.instance
                .get_physical_device_memory_properties(self.physical_device)
        };
        let index = (0..properties.memory_type_count)
            .find(|&index| {
                requirements.memory_type_bits & (1 << index) != 0
                    && properties.memory_types[index as usize]
                        .property_flags
                        .contains(flags)
            })
            .ok_or("no Vulkan memory type fits")?;
        Ok(unsafe {
            self.device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(index),
                None,
            )?
        })
    }

    /// Moves a whole color image between layouts, ordered after and before
    /// everything else on the queue.
    pub fn transition(
        &self,
        command: vk::CommandBuffer,
        image: vk::Image,
        from: vk::ImageLayout,
        to: vk::ImageLayout,
    ) {
        let access = vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE;
        let barrier = vk::ImageMemoryBarrier::default()
            .image(image)
            .old_layout(from)
            .new_layout(to)
            .src_access_mask(access)
            .dst_access_mask(access)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .level_count(1)
                    .layer_count(1),
            );
        unsafe {
            self.device.cmd_pipeline_barrier(
                command,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
        }
    }

    /// Copies a four-byte-per-pixel image to or from tightly packed host
    /// memory, waiting for the copy and leaving the image in `layout`.
    pub fn copy_image(
        &self,
        commands: &mut Commands,
        image: vk::Image,
        layout: vk::ImageLayout,
        (width, height): (u32, u32),
        upload: Option<&[u8]>,
    ) -> Result<Vec<u8>, Box<dyn Error>> {
        let size = width as usize * height as usize * 4;
        let usage = match upload {
            Some(_) => vk::BufferUsageFlags::TRANSFER_SRC,
            None => vk::BufferUsageFlags::TRANSFER_DST,
        };
        let mut host = HostBuffer::new(self, size, usage)?;
        if let Some(pixels) = upload {
            host.bytes().copy_from_slice(pixels);
        }
        let transfer = match upload {
            Some(_) => vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            None => vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        };
        let region = vk::BufferImageCopy::default()
            .image_subresource(
                vk::ImageSubresourceLayers::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .layer_count(1),
            )
            .image_extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            });
        let command = commands.begin()?;
        self.transition(command, image, layout, transfer);
        unsafe {
            match upload {
                Some(_) => self.device.cmd_copy_buffer_to_image(
                    command,
                    host.buffer,
                    image,
                    transfer,
                    &[region],
                ),
                None => self.device.cmd_copy_image_to_buffer(
                    command,
                    image,
                    transfer,
                    host.buffer,
                    &[region],
                ),
            }
        }
        self.transition(command, image, transfer, layout);
        commands.submit(&[])?;
        commands.wait()?;
        Ok(host.bytes().to_vec())
    }
}
