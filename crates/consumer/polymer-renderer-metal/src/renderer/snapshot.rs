use super::*;

impl MetalCompositor {
    /// Read back a retained producer image without releasing its display lease.
    pub fn snapshot(
        &self,
        connection: u64,
    ) -> Result<Option<polymer_runtime::RgbaScreenshot>, Box<dyn Error>> {
        let Some(surface) = self.surfaces.get(&connection) else {
            return Ok(None);
        };
        let Some(frame) = surface.frames.frame() else {
            return Ok(None);
        };
        let texture = surface.imported.texture(frame)?;
        let bgra = match texture.pixelFormat() {
            MTLPixelFormat::BGRA8Unorm | MTLPixelFormat::BGRA8Unorm_sRGB => true,
            MTLPixelFormat::RGBA8Unorm | MTLPixelFormat::RGBA8Unorm_sRGB => false,
            _ => return Err("snapshot requires an RGBA8 or BGRA8 Metal surface".into()),
        };
        let width = texture.width();
        let height = texture.height();
        let stride = (width * 4).div_ceil(256) * 256;
        let buffer = self
            .device
            .newBufferWithLength_options(stride * height, MTLResourceOptions::StorageModeShared)
            .ok_or("snapshot buffer allocation failed")?;
        let commands = self
            .queue
            .commandBuffer()
            .ok_or("snapshot command buffer allocation failed")?;
        let blit = commands
            .blitCommandEncoder()
            .ok_or("snapshot blit encoder allocation failed")?;
        // The destination covers the complete texture with aligned rows and lives
        // through GPU completion; the retained frame cannot be recycled here.
        unsafe {
            blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
            texture, 0, 0, MTLOrigin { x:0,y:0,z:0 }, MTLSize { width,height,depth:1 }, &buffer, 0, stride, stride*height,
        );
        }
        blit.endEncoding();
        commands.commit();
        commands.waitUntilCompleted();
        if commands.status() == MTLCommandBufferStatus::Error {
            return Err("Metal snapshot failed".into());
        }
        let bytes = unsafe {
            std::slice::from_raw_parts(buffer.contents().as_ptr().cast::<u8>(), stride * height)
        };
        let mut rgba = Vec::with_capacity(width * height * 4);
        for row in bytes.chunks_exact(stride) {
            for pixel in row[..width * 4].as_chunks::<4>().0 {
                if bgra {
                    rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
                } else {
                    rgba.extend_from_slice(pixel);
                }
            }
        }
        let (width, height, pixels) = polymer_renderer::renderer::normalize_rgba(
            width as u32,
            height as u32,
            &rgba,
            false,
            surface.quarter_turns,
        );
        Ok(Some(polymer_runtime::RgbaScreenshot {
            width,
            height,
            pixels,
        }))
    }
}
