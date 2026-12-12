use std::{mem::ManuallyDrop, ptr};

use windows::{
    Win32::Graphics::{
        Direct3D::{Fxc::D3DCompile, ID3DBlob},
        Direct3D12::*,
        Dxgi::Common::*,
    },
    core::PCSTR,
};

/// A persistently mapped upload heap that one frame's vertex and index data is
/// suballocated from.
///
/// Every draw call used to create its own committed resource. That put a pair
/// of kernel allocations between every quad, which the driver serialises
/// against the same device the guest is rendering on, and it landed as
/// present-time jitter rather than as an obvious cost anywhere.
pub(crate) struct UploadArena {
    buffer: Option<ID3D12Resource>,
    address: u64,
    /// The persistent mapping, held as an integer so the arena keeps the
    /// auto traits the rest of the compositor has.
    mapped: usize,
    capacity: u64,
    used: u64,
}

impl UploadArena {
    pub(crate) const ALIGNMENT: u64 = 16;
    pub(crate) const INITIAL_CAPACITY: u64 = 256 * 1024;

    pub(crate) const fn new() -> Self {
        Self {
            buffer: None,
            address: 0,
            mapped: 0,
            capacity: 0,
            used: 0,
        }
    }

    /// Hands the whole arena back at the start of a frame. Safe only once that
    /// frame's fence has been waited on, since the GPU reads these bytes.
    pub(crate) const fn reset(&mut self) {
        self.used = 0;
    }

    /// Where `length` bytes starting from `used` land, or `None` when they do
    /// not fit and the arena has to grow first.
    pub(crate) const fn placement(used: u64, capacity: u64, length: u64) -> Option<u64> {
        // Rounding up is itself fallible: `used` is bounded by `capacity` in
        // practice, but an unchecked round would panic rather than report the
        // miss it is supposed to report.
        let Some(offset) = used.checked_next_multiple_of(Self::ALIGNMENT) else {
            return None;
        };
        match offset.checked_add(length) {
            Some(end) if end <= capacity => Some(offset),
            _ => None,
        }
    }

    /// The capacity a grown arena needs to hold `length` bytes.
    pub(crate) const fn grown_capacity(capacity: u64, length: u64) -> u64 {
        // Geometric, so a steady-state frame stops reallocating after the
        // first few passes rather than growing once per draw call.
        let doubled = capacity.saturating_mul(2);
        let floor = if doubled > Self::INITIAL_CAPACITY {
            doubled
        } else {
            Self::INITIAL_CAPACITY
        };
        let needed = length.next_multiple_of(Self::ALIGNMENT);
        if floor > needed { floor } else { needed }
    }

    /// Copies `bytes` into the arena and returns the GPU address they live at.
    pub(crate) fn write(
        &mut self,
        device: &ID3D12Device,
        bytes: &[u8],
        garbage: &mut Vec<ID3D12Resource>,
    ) -> windows::core::Result<u64> {
        let length = (bytes.len() as u64).max(1);
        let mut offset = Self::placement(self.used, self.capacity, length);
        if self.buffer.is_none() || offset.is_none() {
            // The retired buffer stays alive in this frame's garbage, so views
            // already recorded against it remain valid until the frame's fence
            // passes.
            self.replace(device, Self::grown_capacity(self.capacity, length), garbage)?;
            offset = Self::placement(0, self.capacity, length);
        }
        let offset = offset.ok_or_else(|| {
            windows::core::Error::from_hresult(windows::Win32::Foundation::E_OUTOFMEMORY)
        })?;
        // SAFETY: the buffer is mapped for its whole lifetime and the range
        // [offset, offset + bytes.len()) was just checked to fit in it.
        unsafe {
            ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                (self.mapped as *mut u8).add(offset as usize),
                bytes.len(),
            );
        }
        self.used = offset + length;
        Ok(self.address + offset)
    }

    pub(crate) fn replace(
        &mut self,
        device: &ID3D12Device,
        capacity: u64,
        garbage: &mut Vec<ID3D12Resource>,
    ) -> windows::core::Result<()> {
        // SAFETY: the resource is created and mapped here and stays owned by
        // this arena until it is retired into the frame's garbage.
        let (buffer, address, mapped) = unsafe {
            let buffer = create_upload_buffer(device, capacity)?;
            let mut mapped = ptr::null_mut();
            // An upload heap may stay mapped for its whole life; the empty read
            // range says the CPU never reads back what it wrote.
            buffer.Map(
                0,
                Some(&D3D12_RANGE { Begin: 0, End: 0 }),
                Some(&mut mapped),
            )?;
            let address = buffer.GetGPUVirtualAddress();
            (buffer, address, mapped)
        };
        self.address = address;
        self.mapped = mapped as usize;
        self.capacity = capacity;
        self.used = 0;
        if let Some(previous) = self.buffer.replace(buffer) {
            garbage.push(previous);
        }
        Ok(())
    }
}

pub(crate) struct Readback {
    pub(crate) desc: D3D12_RESOURCE_DESC,
    buffer: ID3D12Resource,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    total: u64,
}

impl Readback {
    pub(crate) unsafe fn new(
        device: &ID3D12Device,
        texture: &ID3D12Resource,
    ) -> windows::core::Result<Self> {
        let desc = unsafe { texture.GetDesc() };
        let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut total = 0;
        let mut buffer: Option<ID3D12Resource> = None;
        unsafe {
            device.GetCopyableFootprints(
                &raw const desc,
                0,
                1,
                0,
                Some(&raw mut footprint),
                None,
                None,
                Some(&raw mut total),
            );
            device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_READBACK,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: total.max(1),
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut buffer,
            )?;
        }
        let buffer = buffer.ok_or_else(|| {
            windows::core::Error::from_hresult(windows::Win32::Foundation::E_POINTER)
        })?;
        Ok(Self {
            desc,
            buffer,
            footprint,
            total,
        })
    }

    pub(crate) unsafe fn record(
        &self,
        list: &ID3D12GraphicsCommandList,
        texture: &ID3D12Resource,
        state: D3D12_RESOURCE_STATES,
    ) {
        unsafe {
            transition(list, texture, state, D3D12_RESOURCE_STATE_COPY_SOURCE);
            let mut destination = D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(self.buffer.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: self.footprint,
                },
            };
            let mut source = D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(texture.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            };
            list.CopyTextureRegion(&destination, 0, 0, 0, &source, None);
            ManuallyDrop::drop(&mut destination.pResource);
            ManuallyDrop::drop(&mut source.pResource);
            transition(list, texture, D3D12_RESOURCE_STATE_COPY_SOURCE, state);
        }
    }

    pub(crate) unsafe fn read(&self) -> windows::core::Result<Vec<u8>> {
        let row = self.desc.Width as usize * 4;
        let height = self.desc.Height as usize;
        let pitch = self.footprint.Footprint.RowPitch as usize;
        let mut pixels = Vec::with_capacity(row * height);
        unsafe {
            let mut mapped = ptr::null_mut();
            self.buffer.Map(0, None, Some(&mut mapped))?;
            let bytes = std::slice::from_raw_parts(mapped.cast::<u8>(), self.total as usize);
            // GetCopyableFootprints need not include padding after the final row.
            for y in 0..height {
                let start = self.footprint.Offset as usize + y * pitch;
                pixels.extend_from_slice(&bytes[start..start + row]);
            }
            self.buffer.Unmap(0, None);
        }
        Ok(pixels)
    }
}

#[allow(clippy::missing_safety_doc)]
pub unsafe fn create_texture(
    device: &ID3D12Device,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    state: D3D12_RESOURCE_STATES,
) -> windows::core::Result<ID3D12Resource> {
    let mut resource: Option<ID3D12Resource> = None;
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                ..Default::default()
            },
            D3D12_HEAP_FLAG_NONE,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(width),
                Height: height,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
                Flags: D3D12_RESOURCE_FLAG_NONE,
                Alignment: 0,
            },
            state,
            None,
            &mut resource,
        )?;
    }
    resource
        .ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_POINTER))
}

pub(crate) unsafe fn create_srv(
    device: &ID3D12Device,
    heap: &ID3D12DescriptorHeap,
    stride: u32,
    index: u32,
    resource: &ID3D12Resource,
) {
    let desc = unsafe { resource.GetDesc() };
    unsafe {
        device.CreateShaderResourceView(
            resource,
            Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: desc.Format,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV {
                        MipLevels: 1,
                        ..Default::default()
                    },
                },
            }),
            cpu_handle(heap, stride, index),
        )
    };
}

pub(crate) unsafe fn create_upload_buffer(
    device: &ID3D12Device,
    size: u64,
) -> windows::core::Result<ID3D12Resource> {
    let mut resource: Option<ID3D12Resource> = None;
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_UPLOAD,
                ..Default::default()
            },
            D3D12_HEAP_FLAG_NONE,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: size.max(1),
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            },
            D3D12_RESOURCE_STATE_GENERIC_READ,
            None,
            &mut resource,
        )?;
    }
    resource
        .ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_POINTER))
}

pub(crate) unsafe fn transition(
    list: &ID3D12GraphicsCommandList,
    resource: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) {
    if before == after {
        return;
    }
    let mut barrier = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: ManuallyDrop::new(Some(resource.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    };
    unsafe {
        list.ResourceBarrier(std::slice::from_ref(&barrier));
        let transition = &mut *barrier.Anonymous.Transition;
        ManuallyDrop::drop(&mut transition.pResource);
    }
}

pub(crate) fn cpu_handle(
    heap: &ID3D12DescriptorHeap,
    stride: u32,
    index: u32,
) -> D3D12_CPU_DESCRIPTOR_HANDLE {
    let mut h = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
    h.ptr += (stride * index) as usize;
    h
}

pub(crate) fn gpu_handle(
    heap: &ID3D12DescriptorHeap,
    stride: u32,
    index: u32,
) -> D3D12_GPU_DESCRIPTOR_HANDLE {
    let mut h = unsafe { heap.GetGPUDescriptorHandleForHeapStart() };
    h.ptr += u64::from(stride * index);
    h
}

pub(crate) fn as_bytes<T>(items: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(items.as_ptr().cast(), size_of_val(items)) }
}

pub(crate) fn create_root_signature(
    device: &ID3D12Device,
) -> windows::core::Result<ID3D12RootSignature> {
    unsafe {
        let range = D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: 0,
        };
        let table = D3D12_ROOT_DESCRIPTOR_TABLE {
            NumDescriptorRanges: 1,
            pDescriptorRanges: &range,
        };
        let parameter = D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: table,
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
        };
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: f32::MAX,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            ..Default::default()
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: 1,
            pParameters: &parameter,
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT,
        };
        let mut blob = None;
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
        let blob = blob.ok_or_else(|| {
            windows::core::Error::from_hresult(windows::Win32::Foundation::E_POINTER)
        })?;
        device.CreateRootSignature(
            0,
            std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()),
        )
    }
}

pub(crate) unsafe fn compile(
    source: &[u8],
    entry: &[u8],
    target: &[u8],
) -> windows::core::Result<ID3DBlob> {
    let mut blob = None;
    unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            None,
            None,
            None,
            PCSTR(entry.as_ptr()),
            PCSTR(target.as_ptr()),
            0,
            0,
            &mut blob,
            None,
        )?;
    }
    blob.ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_POINTER))
}
