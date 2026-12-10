use super::*;

impl D3d12Compositor {
    /// Reads the primary imported surface's last displayed frame as normalized RGBA pixels.
    #[allow(clippy::type_complexity)]
    pub fn snapshot_rgba(&mut self) -> Result<Option<(u32, u32, Vec<u8>)>, Box<dyn Error>> {
        let Some(connection) = self.surfaces.first().map(|surface| surface.connection) else {
            return Ok(None);
        };
        self.snapshot_stream_rgba(connection)
    }

    /// Reads one imported stream's last displayed frame as normalized RGBA pixels.
    #[allow(clippy::type_complexity)]
    pub fn snapshot_stream_rgba(
        &mut self,
        connection: u64,
    ) -> Result<Option<(u32, u32, Vec<u8>)>, Box<dyn Error>> {
        let Some((texture, state, flip_y, quarter_turns)) = self
            .surfaces
            .iter()
            .find(|surface| surface.connection == connection)
            .and_then(|surface| {
                let frame = surface.frames.displayed()?;
                Some((
                    surface
                        .cache
                        .as_ref()
                        .or_else(|| surface.imported.resource(frame.slot))?
                        .clone(),
                    D3D12_RESOURCE_STATE_COMMON,
                    surface.flip_y,
                    surface.quarter_turns,
                ))
            })
        else {
            return Ok(None);
        };
        self.wait_idle()?;
        let device = self.receiver.device();
        let readback = unsafe { Readback::new(device, &texture)? };
        let allocator: ID3D12CommandAllocator =
            unsafe { device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)? };
        let list: ID3D12GraphicsCommandList = unsafe {
            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?
        };
        unsafe { list.SetName(windows::core::w!("Polymer compositor snapshot"))? };
        unsafe {
            readback.record(&list, &texture, state);
            list.Close()?;
            let command: ID3D12CommandList = list.cast()?;
            self.receiver.queue().ExecuteCommandLists(&[Some(command)]);
        }
        self.wait_idle()?;

        let desc = readback.desc;
        let convert: fn(&[u8], &mut Vec<u8>) = match desc.Format {
            DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => |pixel, rgba| {
                rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
            },
            DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => |pixel, rgba| {
                rgba.extend_from_slice(pixel);
            },
            DXGI_FORMAT_R10G10B10A2_UNORM => |pixel, rgba| {
                let value = u32::from_le_bytes(pixel.try_into().expect("four-byte pixel"));
                rgba.extend_from_slice(&[
                    ((value & 0x3ff) * 255 / 1023) as u8,
                    (((value >> 10) & 0x3ff) * 255 / 1023) as u8,
                    (((value >> 20) & 0x3ff) * 255 / 1023) as u8,
                    255,
                ]);
            },
            format => {
                return Err(
                    format!("surface screenshot does not support DXGI format {format:?}").into(),
                );
            }
        };
        let pixels = unsafe { readback.read()? };
        let width = desc.Width as usize;
        let height = desc.Height as usize;
        let mut rgba = Vec::with_capacity(width * height * 4);
        for pixel in pixels.chunks_exact(4) {
            convert(pixel, &mut rgba);
        }
        let (width, height, rgba) =
            normalize_rgba(width as u32, height as u32, &rgba, flip_y, quarter_turns);
        Ok(Some((width, height, rgba)))
    }
}

pub(super) fn normalize_rgba(
    width: u32,
    height: u32,
    pixels: &[u8],
    flip_y: bool,
    quarter_turns: u8,
) -> (u32, u32, Vec<u8>) {
    let rotation = quarter_turns % 4;
    let (output_width, output_height) = if rotation.is_multiple_of(2) {
        (width, height)
    } else {
        (height, width)
    };
    let mut output = vec![0; pixels.len()];
    for y in 0..output_height {
        for x in 0..output_width {
            let (source_x, mut source_y) = match rotation {
                0 => (x, y),
                1 => (width - 1 - y, x),
                2 => (width - 1 - x, height - 1 - y),
                _ => (y, height - 1 - x),
            };
            if flip_y {
                source_y = height - 1 - source_y;
            }
            let source = ((source_y * width + source_x) * 4) as usize;
            let destination = ((y * output_width + x) * 4) as usize;
            output[destination..destination + 4].copy_from_slice(&pixels[source..source + 4]);
        }
    }
    (output_width, output_height, output)
}
