use crate::gpu::{Batch, Vertex};
use ash::vk;
use librashader::runtime::Size;
use librashader::runtime::vk::VulkanImage;
use polymer_consumer_vulkan::ImportedImageRing;
use polymer_ipc::StreamReady;
use polymer_renderer::renderer::frame_ownership::{Retention, SurfaceFrames};
use polymer_renderer::{ReceivedSurface, SurfaceContent};
use vello::wgpu;

/// Four points, clockwise from top left.
pub(super) type Corners = [[f32; 2]; 4];

pub(super) struct Stream {
    pub(super) binds: Vec<wgpu::BindGroup>,
    pub(super) textures: Vec<wgpu::Texture>,
    pub(super) ring: ImportedImageRing,
    pub(super) stream: StreamReady,
    pub(super) quarter_turns: u8,
    pub(super) frames: SurfaceFrames,
    pub(super) held: Option<u32>,
    pub(super) fresh: bool,
}

impl Stream {
    pub(super) fn ownership(
        &self,
        slot: u32,
        acquire: bool,
        family: u32,
    ) -> vk::ImageMemoryBarrier<'static> {
        let (layouts, families) = if acquire {
            (
                (
                    vk::ImageLayout::GENERAL,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                ),
                (vk::QUEUE_FAMILY_FOREIGN_EXT, family),
            )
        } else {
            (
                (
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::ImageLayout::GENERAL,
                ),
                (family, vk::QUEUE_FAMILY_FOREIGN_EXT),
            )
        };
        vk::ImageMemoryBarrier::default()
            .image(self.ring.image(slot).unwrap_or_default())
            .old_layout(layouts.0)
            .new_layout(layouts.1)
            .src_queue_family_index(families.0)
            .dst_queue_family_index(families.1)
            .dst_access_mask(if acquire {
                vk::AccessFlags::SHADER_READ
            } else {
                vk::AccessFlags::empty()
            })
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .level_count(1)
                    .layer_count(1),
            )
    }

    /// Holds the newest frame's slot and hands back the one it replaces.
    pub(super) fn latch(
        &mut self,
        barriers: &mut Vec<vk::ImageMemoryBarrier<'static>>,
        family: u32,
    ) -> Option<u64> {
        let frame = self.frames.pending()?;
        let release = self.frames.release_value(Retention::Retained);
        if self.held != Some(frame.slot) {
            barriers.extend(self.held.map(|slot| self.ownership(slot, false, family)));
            barriers.push(self.ownership(frame.slot, true, family));
            self.held = Some(frame.slot);
        }
        self.frames.commit(Retention::Retained);
        self.fresh = true;
        release
    }

    /// Texture coordinates of a destination's corners, clockwise from top
    /// left, sampling `source` of an image turned `turns` quarters.
    pub(super) fn corners([left, top, right, bottom]: [f32; 4], turns: u8) -> Corners {
        let raw = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        let turns = usize::from(turns % 4);
        let corner = |[x, y]: [f32; 2]| {
            let edge = |from: [f32; 2], to: [f32; 2]| {
                [
                    from[0] + (to[0] - from[0]) * x,
                    from[1] + (to[1] - from[1]) * x,
                ]
            };
            let upper = edge(raw[turns], raw[(turns + 1) % 4]);
            let lower = edge(raw[(turns + 3) % 4], raw[(turns + 2) % 4]);
            [
                upper[0] + (lower[0] - upper[0]) * y,
                upper[1] + (lower[1] - upper[1]) * y,
            ]
        };
        [
            corner([left, top]),
            corner([right, top]),
            corner([right, bottom]),
            corner([left, bottom]),
        ]
    }

    pub(super) fn batch(
        &self,
        content: SurfaceContent,
        (width, height): (u32, u32),
    ) -> Option<Batch<'_>> {
        let [left, top, right, bottom] = content.destination;
        let positions = [[left, top], [right, top], [right, bottom], [left, bottom]];
        let uvs = Self::corners(content.source, self.quarter_turns);
        Some(Batch {
            bind: self.bind()?,
            vertices: positions
                .into_iter()
                .zip(uvs)
                .map(|(position, uv)| Vertex {
                    position: [position[0], position[1], 1.],
                    uv,
                    color: [1.; 4],
                    premultiply: 2.,
                })
                .collect(),
            indices: vec![0, 1, 2, 0, 2, 3],
            scissor: [0, 0, width, height],
            screen: false,
        })
    }

    /// The held image as a shader chain reads it.
    pub(super) fn image(&self) -> Option<VulkanImage> {
        Some(VulkanImage {
            image: self.ring.image(self.held?)?,
            size: Size::new(self.ring.width, self.ring.height),
            format: self.ring.format,
        })
    }

    pub(super) fn bind(&self) -> Option<&wgpu::BindGroup> {
        self.binds.get(self.held? as usize)
    }

    pub(super) fn received(&self, connection: u64) -> Option<ReceivedSurface> {
        Some(ReceivedSurface {
            connection,
            surface_id: self.stream.surface_id.0,
            target_window: self.stream.source_window,
            image_extent: polymer_renderer::renderer::image_extent(
                self.stream.width,
                self.stream.height,
                self.quarter_turns,
            ),
            quarter_turns: self.quarter_turns,
            flip_y: false,
            frame: self.frames.frame()?,
        })
    }
}
