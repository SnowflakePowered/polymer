use super::Surfaces;
use super::stream::{Corners, Stream};
use crate::gpu::Gpu;
use crate::shader::{ShaderInput, Shading};
use polymer_composition::{
    ShaderContent, ShaderControl, SurfaceGroupLayout, SurfaceGroupMember, SurfaceLayer,
};
use polymer_renderer::renderer::{ShaderViewport, shader::ShaderCanvas};
use polymer_renderer::{CompositingPlan, SurfacePlacement};
use std::collections::HashMap;
use vello::wgpu;

pub(crate) type Quad<'a> = (&'a wgpu::BindGroup, Corners, Corners);

/// What draws a surface group, or a stream shown alone through a shader:
/// where its streams sit in the group's box, and the shader over them.
#[derive(Default)]
pub(super) struct Presenter {
    layout: Option<SurfaceGroupLayout>,
    shading: Option<Shading>,
}

impl Presenter {
    pub fn pending(&self) -> bool {
        self.shading.as_ref().is_some_and(Shading::pending)
    }

    fn layout(&self) -> Option<&SurfaceGroupLayout> {
        self.layout
            .as_ref()
            .filter(|layout| !layout.extent.is_empty())
    }

    /// The members of `layout` with a frame to draw.
    fn members<'a>(
        layout: &'a SurfaceGroupLayout,
        streams: &'a HashMap<u64, Stream>,
    ) -> Vec<(&'a SurfaceGroupMember, &'a Stream)> {
        layout
            .members
            .iter()
            .filter_map(|member| {
                let stream = streams.get(&member.connection)?;
                stream.held.map(|_| (member, stream))
            })
            .collect()
    }

    /// The canvas a shader composes the members onto, and what its chain
    /// reads: a lone member's image itself when the canvas would only copy it.
    fn compose<'a>(
        members: &[(&SurfaceGroupMember, &'a Stream)],
        layout: &SurfaceGroupLayout,
        viewport: ShaderViewport,
    ) -> Option<(ShaderCanvas, ShaderInput<'a>)> {
        let placements = members
            .iter()
            .map(|(member, stream)| {
                let mut placement = SurfacePlacement::new(
                    member.connection,
                    stream.stream.surface_id.0,
                    member.rectangle,
                    member.corner_radius,
                );
                placement.content = member.placement;
                placement
            })
            .collect();
        let plan = CompositingPlan::new([0.; 4], placements);
        let scale = members
            .iter()
            .map(|(member, stream)| {
                let image = polymer_renderer::renderer::image_extent(
                    stream.ring.width,
                    stream.ring.height,
                    stream.quarter_turns,
                );
                let [left, top, right, bottom] = member.placement.destination;
                let [u0, v0, u1, v1] = member.placement.source;
                let horizontal = (u1 - u0) * image.width as f32 / (right - left).max(1.0);
                let vertical = (v1 - v0) * image.height as f32 / (bottom - top).max(1.0);
                horizontal.max(vertical)
            })
            .reduce(f32::max)?;
        let extent = (layout.extent.width, layout.extent.height);
        let canvas = ShaderCanvas::new(&plan, scale, extent, viewport)?;
        let input = match members {
            [(member, stream)]
                if stream.quarter_turns.is_multiple_of(4)
                    && member.placement.source == [0., 0., 1., 1.] =>
            {
                ShaderInput::Image(stream.image()?)
            }
            _ => ShaderInput::Canvas(
                canvas
                    .plan
                    .placements()
                    .zip(members)
                    .filter_map(|(placement, (_, stream))| {
                        stream.batch(placement.content, canvas.canvas)
                    })
                    .collect(),
                canvas.canvas,
            ),
        };
        Some((canvas, input))
    }
}

impl Surfaces {
    pub fn arrange(&mut self, id: u64, layout: SurfaceGroupLayout) {
        let presenter = self.presenters.entry(id).or_default();
        presenter.layout = Some(layout);
        if let Some(shading) = presenter.shading.as_mut() {
            shading.arranged();
        }
    }

    /// Controls the shader of a surface group or of a stream shown alone.
    pub fn control_shader(&mut self, id: u64, control: ShaderControl) -> bool {
        let known =
            self.streams.contains_key(&id) || self.groups.values().any(|&group| group == id);
        let Some(vulkan) = self.vulkan.as_ref().filter(|_| known) else {
            return false;
        };
        let alone = self.streams.contains_key(&id);
        let presenter = self.presenters.entry(id).or_default();
        match control {
            ShaderControl::Attach(shader) => {
                let shading = Shading::attach(vulkan.clone(), *shader, self.wake.clone());
                presenter.shading = Some(shading);
            }
            ShaderControl::Detach => {
                presenter.shading = None;
                if alone {
                    self.presenters.remove(&id);
                }
                self.contents.push_back(ShaderContent {
                    presenter: id,
                    content: None,
                });
            }
            control => {
                if let Some(shading) = presenter.shading.as_mut() {
                    shading.control(control);
                }
            }
        }
        true
    }

    pub fn try_shader_content(&mut self) -> Option<ShaderContent> {
        self.contents.pop_front()
    }

    /// After a latch: runs each shader over its streams' newest frames.
    pub fn shade(&mut self, gpu: &Gpu) {
        for (&id, presenter) in &mut self.presenters {
            let Some(shading) = presenter.shading.as_mut() else {
                continue;
            };
            if let Some(content) = shading.prepare(gpu) {
                self.contents.push_back(ShaderContent {
                    presenter: id,
                    content,
                });
            }
            let (Some(layout), Some(viewport)) = (
                presenter
                    .layout
                    .as_ref()
                    .filter(|layout| !layout.extent.is_empty()),
                shading.viewport(),
            ) else {
                continue;
            };
            let members = Presenter::members(layout, &self.streams);
            let carried = members.iter().any(|(_, stream)| stream.fresh);
            let Some((canvas, input)) = Presenter::compose(&members, layout, viewport) else {
                continue;
            };
            if let Err(error) = shading.render(gpu, &canvas, input, carried) {
                tracing::warn!(%error, "polymer: running a shader preset failed");
            }
        }
        for stream in self.streams.values_mut() {
            stream.fresh = false;
        }
    }

    /// What a composite draws for a layer: a stream or video as placed, or
    /// a presenter's members inside the layer's box, through its shader once
    /// that has run.
    pub fn quads(&self, layer: &SurfaceLayer) -> Vec<Quad<'_>> {
        let placement = layer.placement;
        let rectangle = |[left, top, right, bottom]: [f32; 4]| {
            [[left, top], [right, top], [right, bottom], [left, bottom]]
        };
        let Some(layout) = self
            .presenters
            .get(&layer.connection)
            .and_then(Presenter::layout)
        else {
            let quad = match self.streams.get(&layer.connection) {
                Some(stream) => stream.bind().map(|bind| {
                    (
                        bind,
                        Stream::corners(placement.source, stream.quarter_turns),
                    )
                }),
                None => self
                    .videos
                    .get(&layer.connection)
                    .and_then(|video| video.bind())
                    .map(|bind| (bind, Stream::corners(placement.source, 0))),
            };
            return quad
                .map(|(bind, uvs)| (bind, rectangle(placement.destination), uvs))
                .into_iter()
                .collect();
        };
        let [x0, y0, x1, y1] = placement.destination;
        let scale_x = (x1 - x0) / layout.extent.width as f32;
        let scale_y = (y1 - y0) / layout.extent.height as f32;
        let place = |[left, top, right, bottom]: [f32; 4]| {
            rectangle([
                x0 + left * scale_x,
                y0 + top * scale_y,
                x0 + right * scale_x,
                y0 + bottom * scale_y,
            ])
        };
        let shaded = self.presenters[&layer.connection]
            .shading
            .as_ref()
            .and_then(Shading::output);
        if let Some((output, placed)) = shaded {
            return vec![(output, place(placed), Stream::corners([0., 0., 1., 1.], 0))];
        }
        Presenter::members(layout, &self.streams)
            .into_iter()
            .filter_map(|(member, stream)| {
                let uvs = Stream::corners(member.placement.source, stream.quarter_turns);
                Some((stream.bind()?, place(member.placement.destination), uvs))
            })
            .collect()
    }
}
