mod commands;
mod memory;

pub(crate) use commands::Commands;

use ash::vk;
use bytemuck::{Pod, Zeroable};
use std::{error::Error, ffi::CStr};
use vello::wgpu::{self, hal};

const CAPTURE_EXTENSIONS: [&CStr; 2] = [
    ash::khr::external_semaphore_fd::NAME,
    ash::ext::queue_family_foreign::NAME,
];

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
}

/// wgpu's own Vulkan objects, for work wgpu cannot express.
#[derive(Clone)]
pub(crate) struct Vulkan {
    pub instance: ash::Instance,
    pub device: ash::Device,
    pub physical_device: vk::PhysicalDevice,
    pub queue: vk::Queue,
    pub family: u32,
}

/// The device shared by rasterization, composition and the overlay.
pub(crate) struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub textures: wgpu::BindGroupLayout,
    pub nearest: wgpu::Sampler,
    pub linear: wgpu::Sampler,
    pub capture: bool,
}

impl Gpu {
    pub async fn new() -> Result<Self, Box<dyn Error>> {
        let mut options = wgpu::InstanceDescriptor::new_without_display_handle();
        options.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(options);
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await?;
        let (device, queue, capture) = Self::open(&adapter)?;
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
            adapter,
            device,
            queue,
            textures,
            capture,
        })
    }

    /// Opens the device with the extensions that importing captured frames
    /// needs, when the adapter has them.
    fn open(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue, bool), Box<dyn Error>> {
        let descriptor = wgpu::DeviceDescriptor::default();
        let raw = unsafe { adapter.as_hal::<hal::api::Vulkan>() }
            .ok_or("the Linux compositor requires a Vulkan adapter")?;
        let supported = unsafe {
            raw.shared_instance()
                .raw_instance()
                .enumerate_device_extension_properties(raw.raw_physical_device())?
        };
        let capture = CAPTURE_EXTENSIONS.iter().all(|name| {
            supported
                .iter()
                .any(|property| property.extension_name_as_c_str() == Ok(*name))
        });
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
                    },
                )),
            )?
        };
        drop(raw);
        let (device, queue) = unsafe { adapter.create_device_from_hal(open, &descriptor)? };
        Ok((device, queue, capture))
    }

    pub fn vulkan(&self) -> Option<Vulkan> {
        let device = unsafe { self.device.as_hal::<hal::api::Vulkan>() }?;
        Some(Vulkan {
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
}
