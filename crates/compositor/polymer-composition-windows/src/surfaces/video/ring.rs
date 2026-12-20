use super::reader::{DecodedFrame, VideoFormat};
use polymer_consumer_d3d12::{FenceWaiter, ImportedD3d12Stream};
use polymer_protocol::FrameReady;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::{
    Foundation::{CloseHandle, E_POINTER, GENERIC_ALL, HANDLE},
    Graphics::{
        Direct3D11::*,
        Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Device, ID3D12Fence, ID3D12Resource},
        Dxgi::{Common::*, IDXGIResource1},
    },
    System::Threading::{CreateEventW, INFINITE, WaitForSingleObject},
};
use windows::core::{Interface, PCWSTR};

const SLOTS: usize = 3;

pub(super) struct FrameRing {
    context: ID3D11DeviceContext4,
    lock: ID3D11Multithread,
    copied: ID3D11Fence,
    copied_event: OwnedHandle,
    copied_value: u64,
    released: ID3D12Fence,
    waiter: FenceWaiter,
    slots: Vec<ID3D11Texture2D>,
    slot_values: [u64; SLOTS],
    sequence: u64,
    crop: D3D11_BOX,
}

impl FrameRing {
    pub fn new(
        device: &ID3D12Device,
        decoder: &ID3D11Device,
        format: &VideoFormat,
    ) -> windows::core::Result<(Self, ImportedD3d12Stream)> {
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: format.width,
                Height: format.height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: (D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0 | D3D11_RESOURCE_MISC_SHARED.0)
                    as u32,
            };
            let mut slots = Vec::with_capacity(SLOTS);
            let mut shared = Vec::with_capacity(SLOTS);
            for _ in 0..SLOTS {
                let mut texture = None;
                decoder.CreateTexture2D(&desc, None, Some(&mut texture))?;
                let texture: ID3D11Texture2D =
                    texture.ok_or_else(|| windows::core::Error::from_hresult(E_POINTER))?;
                let handle = texture.cast::<IDXGIResource1>()?.CreateSharedHandle(
                    None,
                    GENERIC_ALL.0,
                    PCWSTR::null(),
                )?;
                let mut resource: Option<ID3D12Resource> = None;
                let opened = device.OpenSharedHandle(handle, &mut resource);
                let _ = CloseHandle(handle);
                opened?;
                shared.push(resource.ok_or_else(|| windows::core::Error::from_hresult(E_POINTER))?);
                slots.push(texture);
            }
            let mut copied: Option<ID3D11Fence> = None;
            decoder
                .cast::<ID3D11Device5>()?
                .CreateFence(0, D3D11_FENCE_FLAG_NONE, &mut copied)?;
            let copied = copied.ok_or_else(|| windows::core::Error::from_hresult(E_POINTER))?;
            let copied_event =
                OwnedHandle::from_raw_handle(CreateEventW(None, false, false, None)?.0);
            let released: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            let stream = ImportedD3d12Stream::new(
                shared,
                released.clone(),
                format.width,
                format.height,
                DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
            );
            let context = decoder.GetImmediateContext()?;
            Ok((
                Self {
                    context: context.cast()?,
                    lock: context.cast()?,
                    copied,
                    copied_event,
                    copied_value: 0,
                    released,
                    waiter: FenceWaiter::new()?,
                    slots,
                    slot_values: [0; SLOTS],
                    sequence: 0,
                    crop: format.crop,
                },
                stream,
            ))
        }
    }

    pub fn publish(&mut self, frame: &DecodedFrame) -> windows::core::Result<Option<FrameReady>> {
        let sequence = self.sequence + 1;
        let slot = (sequence % SLOTS as u64) as usize;
        if !self
            .waiter
            .wait(&self.released, self.slot_values[slot], 0)?
        {
            return Ok(None);
        }
        self.copied_value += 1;
        let signalled = unsafe {
            self.lock.Enter();
            self.context.CopySubresourceRegion(
                &self.slots[slot],
                0,
                0,
                0,
                0,
                &frame.texture,
                frame.subresource,
                Some(&self.crop),
            );
            let signalled = self.context.Signal(&self.copied, self.copied_value);
            self.context.Flush();
            self.lock.Leave();
            signalled
        };
        signalled?;
        unsafe {
            let event = HANDLE(self.copied_event.as_raw_handle());
            self.copied.SetEventOnCompletion(self.copied_value, event)?;
            if self.copied.GetCompletedValue() < self.copied_value {
                WaitForSingleObject(event, INFINITE);
            }
        }
        self.sequence = sequence;
        let ready = FrameReady {
            slot: slot as u32,
            frame_number: sequence,
            sync_value: FrameReady::ready_value(sequence, slot as u32),
        };
        self.slot_values[slot] = ready.sync_value;
        Ok(Some(ready))
    }
}
