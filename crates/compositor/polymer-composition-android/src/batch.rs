use kurbo::{Affine, Rect};
use vello::{AaConfig, RenderParams, Renderer, Scene, wgpu};

#[derive(Default)]
pub(crate) struct RasterBatch {
    texture: Option<wgpu::Texture>,
    pending: Vec<Draw>,
}

struct Draw {
    scene: Scene,
    region: Rect,
    target: wgpu::Texture,
}

struct Copy {
    at: wgpu::Origin3d,
    draw: Draw,
}

impl RasterBatch {
    pub(crate) fn push(&mut self, scene: Scene, region: Rect, target: wgpu::Texture) {
        self.pending.push(Draw {
            scene,
            region,
            target,
        });
    }

    pub(crate) fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut Renderer,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if self.pending.is_empty() {
            return Ok(());
        }
        if let [draw] = self.pending.as_slice()
            && draw.region.x0 == 0.
            && draw.region.y0 == 0.
            && draw.region.x1 == f64::from(draw.target.width())
            && draw.region.y1 == f64::from(draw.target.height())
        {
            let result = Self::flush(
                device,
                queue,
                renderer,
                &draw.target,
                &draw.scene,
                &[],
                (draw.target.width(), draw.target.height()),
            );
            self.pending.clear();
            return result;
        }
        let limit = device.limits().max_texture_dimension_2d;
        let side = 2048.min(limit);
        let (width, height) = self
            .pending
            .iter()
            .fold((side, side), |(width, height), draw| {
                (
                    width.max(draw.region.width() as u32),
                    height.max(draw.region.height() as u32),
                )
            });
        if self
            .texture
            .as_ref()
            .is_none_or(|texture| (texture.width(), texture.height()) != (width, height))
        {
            self.texture = Some(device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Polymer raster batch"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            }));
        }
        let texture = self.texture.as_ref().expect("raster batch allocated");
        let mut pending = std::mem::take(&mut self.pending);
        pending.sort_by(|a, b| b.region.height().total_cmp(&a.region.height()));
        let mut scene = Scene::new();
        let mut copies = Vec::new();
        let (mut x, mut y, mut row, mut used) = (0, 0, 0, 0);
        for draw in pending {
            let (w, h) = (draw.region.width() as u32, draw.region.height() as u32);
            if x + w > width {
                x = 0;
                y += row;
                row = 0;
            }
            if y + h > height {
                Self::flush(
                    device,
                    queue,
                    renderer,
                    texture,
                    &scene,
                    &copies,
                    (used, y + row),
                )?;
                scene.reset();
                copies.clear();
                (x, y, row, used) = (0, 0, 0, 0);
            }
            let at = wgpu::Origin3d { x, y, z: 0 };
            let clip = Rect::new(
                f64::from(x),
                f64::from(y),
                f64::from(x + w),
                f64::from(y + h),
            );
            scene.push_clip_layer(peniko::Fill::NonZero, Affine::IDENTITY, &clip);
            scene.append(
                &draw.scene,
                Some(Affine::translate(clip.origin() - draw.region.origin())),
            );
            scene.pop_layer();
            copies.push(Copy { at, draw });
            x += w;
            used = used.max(x);
            row = row.max(h);
        }
        Self::flush(
            device,
            queue,
            renderer,
            texture,
            &scene,
            &copies,
            (used, y + row),
        )
    }

    fn flush(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut Renderer,
        texture: &wgpu::Texture,
        scene: &Scene,
        copies: &[Copy],
        (width, height): (u32, u32),
    ) -> Result<(), Box<dyn std::error::Error>> {
        renderer.render_to_texture(
            device,
            queue,
            scene,
            &texture.create_view(&Default::default()),
            &RenderParams {
                base_color: peniko::Color::TRANSPARENT,
                width,
                height,
                antialiasing_method: AaConfig::Area,
            },
        )?;
        if copies.is_empty() {
            return Ok(());
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        for Copy { at, draw } in copies {
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    origin: *at,
                    ..texture.as_image_copy()
                },
                wgpu::TexelCopyTextureInfo {
                    origin: wgpu::Origin3d {
                        x: draw.region.x0 as u32,
                        y: draw.region.y0 as u32,
                        z: 0,
                    },
                    ..draw.target.as_image_copy()
                },
                wgpu::Extent3d {
                    width: draw.region.width() as u32,
                    height: draw.region.height() as u32,
                    depth_or_array_layers: 1,
                },
            );
        }
        queue.submit([encoder.finish()]);
        Ok(())
    }
}
