//! Vulkan external-resource import and synchronization backend.
#![cfg(any(windows, target_os = "linux"))]

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

use ash::vk;
use polymer_ipc::StreamReady;
use polymer_protocol::{ExternalImageKind, FrameReady};
use std::fmt;

#[cfg(target_os = "linux")]
pub use self::linux::{ProducerTimeline, physical_device_matches};
#[cfg(target_os = "linux")]
use self::linux::{SharedResources, import_resources};
#[cfg(windows)]
pub use self::windows::physical_device_matches_luid;
#[cfg(windows)]
use self::windows::{SharedResources, import_resources, physical_device_matches};

pub const BACKEND_NAME: &str = "vulkan";

pub fn format_for_stream(stream: &StreamReady) -> Result<vk::Format, ImportError> {
    let format = match stream.image_kind {
        ExternalImageKind::D3d11Resource | ExternalImageKind::D3d12Resource => {
            match stream.format {
                10 => vk::Format::R16G16B16A16_SFLOAT,
                24 => vk::Format::A2B10G10R10_UNORM_PACK32,
                28 => vk::Format::R8G8B8A8_UNORM,
                29 => vk::Format::R8G8B8A8_SRGB,
                87 => vk::Format::B8G8R8A8_UNORM,
                91 => vk::Format::B8G8R8A8_SRGB,
                _ => return Err(ImportError::InvalidStream("unsupported DXGI format")),
            }
        }
        ExternalImageKind::OpaqueFd => match stream.format {
            10 => vk::Format::R16G16B16A16_SFLOAT,
            24 => vk::Format::A2B10G10R10_UNORM_PACK32,
            28 | 29 => vk::Format::R8G8B8A8_UNORM,
            87 | 91 => vk::Format::B8G8R8A8_UNORM,
            _ => return Err(ImportError::InvalidStream("unsupported DXGI format")),
        },
        ExternalImageKind::IOSurface => {
            return Err(ImportError::InvalidStream(
                "unsupported external image kind",
            ));
        }
    };
    Ok(format)
}

/// Imported capture resources that use a caller-owned Vulkan device. This is
/// the direct-composition path used by the viewer swapchain.
pub struct ImportedImageRing {
    device: ash::Device,
    images: Vec<vk::Image>,
    memories: Vec<vk::DeviceMemory>,
    consumer_timeline: Option<vk::Semaphore>,
    image_kind: ExternalImageKind,
    pub width: u32,
    pub height: u32,
    pub format: vk::Format,
}

impl ImportedImageRing {
    pub fn import_into(
        instance: &ash::Instance,
        device: ash::Device,
        physical_device: vk::PhysicalDevice,
        stream: &StreamReady,
        shared: &SharedResources,
    ) -> Result<Self, ImportError> {
        if stream.slot_count == 0 || stream.slot_count as usize > stream.image_handles.len() {
            return Err(ImportError::InvalidStream("invalid slot count"));
        }
        validate_consumer_semaphore(stream)?;
        if !physical_device_matches(instance, physical_device, stream) {
            return Err(ImportError::NoCompatibleDevice);
        }
        // SAFETY: the caller-owned instance/device are live, and this object
        // owns every imported child resource until Drop.
        let (images, memories, consumer_timeline) =
            unsafe { import_resources(instance, &device, physical_device, stream, shared)? };
        Ok(Self {
            device,
            images,
            memories,
            consumer_timeline,
            image_kind: stream.image_kind,
            width: stream.width,
            height: stream.height,
            format: format_for_stream(stream)?,
        })
    }

    pub fn image(&self, slot: u32) -> Option<vk::Image> {
        self.images.get(slot as usize).copied()
    }

    pub fn consumer_timeline(&self) -> Option<vk::Semaphore> {
        self.consumer_timeline
    }

    /// The caller must finish all GPU accesses and release external ownership first.
    pub fn release_all_idle(&self, last_received: u64) -> Result<(), vk::Result> {
        let Some(semaphore) = self.consumer_timeline else {
            return Ok(());
        };
        let current = unsafe { self.device.get_semaphore_counter_value(semaphore)? };
        // Every unreleased publication holds a ring slot, so none can be more
        // than the ring's length past the newest released or received frame.
        // A near-u64::MAX sentinel exceeds Vulkan's permitted timeline difference.
        let value = FrameReady::ready_value(
            FrameReady::sequence(current.max(last_received)) + self.images.len() as u64 + 1,
            0,
        );
        if value > current {
            unsafe {
                self.device.signal_semaphore(
                    &vk::SemaphoreSignalInfo::default()
                        .semaphore(semaphore)
                        .value(value),
                )?;
            }
        }
        Ok(())
    }

    pub fn memory(&self, slot: u32) -> Option<vk::DeviceMemory> {
        self.memories.get(slot as usize).copied()
    }

    pub fn uses_external_queue_family(&self) -> bool {
        matches!(
            self.image_kind,
            ExternalImageKind::D3d12Resource | ExternalImageKind::D3d11Resource
        )
    }

    pub fn images(&self) -> &[vk::Image] {
        &self.images
    }
}

impl Drop for ImportedImageRing {
    fn drop(&mut self) {
        unsafe {
            if let Some(semaphore) = self.consumer_timeline.take() {
                self.device.destroy_semaphore(semaphore, None);
            }
            for image in self.images.drain(..) {
                self.device.destroy_image(image, None);
            }
            for memory in self.memories.drain(..) {
                self.device.free_memory(memory, None);
            }
        }
    }
}

#[derive(Debug)]
pub enum ImportError {
    Vulkan(vk::Result),
    NoCompatibleDevice,
    InvalidStream(&'static str),
}

impl fmt::Display for ImportError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vulkan(error) => write!(output, "Vulkan import failed: {error}"),
            Self::NoCompatibleDevice => write!(output, "no compatible Vulkan device was found"),
            Self::InvalidStream(message) => write!(output, "invalid stream: {message}"),
        }
    }
}

impl std::error::Error for ImportError {}
impl From<vk::Result> for ImportError {
    fn from(value: vk::Result) -> Self {
        Self::Vulkan(value)
    }
}

fn validate_consumer_semaphore(stream: &StreamReady) -> Result<(), ImportError> {
    if matches!(
        stream.image_kind,
        ExternalImageKind::D3d12Resource | ExternalImageKind::D3d11Resource
    ) && stream.consumer_semaphore_handle == 0
    {
        Err(ImportError::InvalidStream(
            "D3D12 consumer semaphore handle is missing",
        ))
    } else {
        Ok(())
    }
}
