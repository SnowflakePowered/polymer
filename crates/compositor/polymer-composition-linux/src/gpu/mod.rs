mod commands;
mod memory;

pub(crate) use commands::Commands;
pub(crate) use memory::Target;

use ash::vk;
use bytemuck::{Pod, Zeroable};
use std::{error::Error, ffi::CStr};
use vello::wgpu::{self, hal};

const CAPTURE_EXTENSIONS: [&CStr; 2] = [
    ash::khr::external_semaphore_fd::NAME,
    ash::ext::queue_family_foreign::NAME,
];
const PACING_EXTENSIONS: [&CStr; 2] = [ash::khr::present_id::NAME, ash::khr::present_wait::NAME];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Vertex {
    pub position: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub premultiply: f32,
}

/// Textured triangles drawn within one scissor rectangle, in window pixels.
pub(crate) struct Batch<'a> {
    pub bind: &'a wgpu::BindGroup,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub scissor: [u32; 4],
    /// Whether the batch screens what lies beneath it instead of covering it.
    pub screen: bool,
}

/// wgpu's own Vulkan objects, for work wgpu cannot express.
#[derive(Clone)]
pub(crate) struct Vulkan {
    pub entry: ash::Entry,
    pub instance: ash::Instance,
    pub device: ash::Device,
    pub physical_device: vk::PhysicalDevice,
    pub queue: vk::Queue,
    pub family: u32,
}

/// The device shared by rasterization, composition and the overlay.
pub(crate) struct Gpu {
    pub instance: wgpu::Instance,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub textures: wgpu::BindGroupLayout,
    pub nearest: wgpu::Sampler,
    pub linear: wgpu::Sampler,
    pub capture: bool,
    pub pacing: bool,
}

impl Gpu {
    pub async fn new() -> Result<Self, Box<dyn Error>> {
        let mut options = wgpu::InstanceDescriptor::new_without_display_handle();
        options.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(options);
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await?;
        let (device, queue, [capture, pacing]) = Self::open(&adapter)?;
        let fragment = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let textures = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("polymer composition texture"),
            entries: &[
                fragment(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                fragment(
                    1,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let sampler = |label, filter| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            })
        };
        Ok(Self {
            nearest: sampler("polymer composition nearest", wgpu::FilterMode::Nearest),
            linear: sampler("polymer composition linear", wgpu::FilterMode::Linear),
            instance,
            device,
            queue,
            textures,
            capture,
            pacing,
        })
    }

    /// Opens the device with the extensions that importing captured frames
    /// and waiting on presents need, when the adapter has them.
    fn open(
        adapter: &wgpu::Adapter,
    ) -> Result<(wgpu::Device, wgpu::Queue, [bool; 2]), Box<dyn Error>> {
        let descriptor = wgpu::DeviceDescriptor::default();
        let raw = unsafe { adapter.as_hal::<hal::api::Vulkan>() }
            .ok_or("the Linux compositor requires a Vulkan adapter")?;
        let instance = raw.shared_instance().raw_instance();
        let physical_device = raw.raw_physical_device();
        let supported = unsafe { instance.enumerate_device_extension_properties(physical_device)? };
        let supports = |names: &[&CStr]| {
            names.iter().all(|name| {
                supported
                    .iter()
                    .any(|property| property.extension_name_as_c_str() == Ok(*name))
            })
        };
        let capture = supports(&CAPTURE_EXTENSIONS);
        let mut present_id = vk::PhysicalDevicePresentIdFeaturesKHR::default();
        let mut present_wait = vk::PhysicalDevicePresentWaitFeaturesKHR::default();
        if supports(&PACING_EXTENSIONS) {
            let mut features = vk::PhysicalDeviceFeatures2::default()
                .push_next(&mut present_id)
                .push_next(&mut present_wait);
            unsafe { instance.get_physical_device_features2(physical_device, &mut features) };
        }
        let pacing = present_id.present_id == vk::TRUE && present_wait.present_wait == vk::TRUE;
        let present_id = &mut vk::PhysicalDevicePresentIdFeaturesKHR::default().present_id(true);
        let present_wait =
            &mut vk::PhysicalDevicePresentWaitFeaturesKHR::default().present_wait(true);
        let open = unsafe {
            raw.open_with_callback(
                descriptor.required_features,
                &descriptor.required_limits,
                &descriptor.memory_hints,
                Some(Box::new(
                    move |arguments: hal::vulkan::CreateDeviceCallbackArgs| {
                        if capture {
                            arguments.extensions.extend(CAPTURE_EXTENSIONS);
                        }
                        if pacing {
                            arguments.extensions.extend(PACING_EXTENSIONS);
                            *arguments.create_info = arguments
                                .create_info
                                .push_next(present_id)
                                .push_next(present_wait);
                        }
                    },
                )),
            )?
        };
        drop(raw);
        let (device, queue) = unsafe { adapter.create_device_from_hal(open, &descriptor)? };
        Ok((device, queue, [capture, pacing]))
    }

    pub fn vulkan(&self) -> Option<Vulkan> {
        let device = unsafe { self.device.as_hal::<hal::api::Vulkan>() }?;
        Some(Vulkan {
            entry: device.shared_instance().entry().clone(),
            instance: device.shared_instance().raw_instance().clone(),
            device: device.raw_device().clone(),
            physical_device: device.raw_physical_device(),
            queue: device.raw_queue(),
            family: device.queue_family_index(),
        })
    }

    pub fn bind(&self, texture: &wgpu::Texture, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("polymer composition texture"),
            layout: &self.textures,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    /// Hands wgpu a Vulkan image in `state` that it samples, and renders to
    /// when `usage` asks; `release` runs once wgpu has finished with it.
    pub fn wrap(
        &self,
        image: vk::Image,
        format: vk::Format,
        (width, height): (u32, u32),
        (usage, state): (wgpu::TextureUsages, wgpu::TextureUses),
        release: hal::DropCallback,
    ) -> Result<wgpu::Texture, Box<dyn Error>> {
        let format = match format {
            vk::Format::B8G8R8A8_UNORM => wgpu::TextureFormat::Bgra8Unorm,
            vk::Format::R8G8B8A8_UNORM => wgpu::TextureFormat::Rgba8Unorm,
            vk::Format::A2B10G10R10_UNORM_PACK32 => wgpu::TextureFormat::Rgb10a2Unorm,
            vk::Format::R16G16B16A16_SFLOAT => wgpu::TextureFormat::Rgba16Float,
            _ => return Err(format!("unsupported image format {format:?}").into()),
        };
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let mut uses = wgpu::TextureUses::RESOURCE;
        if usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT) {
            uses |= wgpu::TextureUses::COLOR_TARGET;
        }
        let device = unsafe { self.device.as_hal::<hal::api::Vulkan>() }
            .ok_or("the compositor device is not Vulkan")?;
        let raw = unsafe {
            device.texture_from_raw(
                image,
                &hal::TextureDescriptor {
                    label: Some("polymer composition image"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: uses,
                    memory_flags: hal::MemoryFlags::empty(),
                    view_formats: Vec::new(),
                },
                Some(release),
                hal::vulkan::TextureMemory::External,
            )
        };
        drop(device);
        Ok(unsafe {
            self.device.create_texture_from_hal::<hal::api::Vulkan>(
                raw,
                &wgpu::TextureDescriptor {
                    label: Some("polymer composition image"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                },
                state,
            )
        })
    }
}
