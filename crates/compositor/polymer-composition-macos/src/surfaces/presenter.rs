use objc2::{Message, rc::Retained, runtime::ProtocolObject};
use objc2_metal::MTLDevice;
use polymer_composition::{
    ShaderContent, ShaderControl, SurfaceGroupLayout, SurfaceGroupMember, SurfaceShader,
};
use polymer_renderer::{
    CompositingPlan, Extent, Renderer, SurfaceContent, SurfacePlacement, layout::Rect,
};
use polymer_renderer_metal::{MetalCompositor, ShaderStage};
use polymer_runtime::SurfaceOffer;
use std::{
    collections::BTreeMap,
    error::Error,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

const MEASURE_DELAY: Duration = Duration::from_millis(250);

struct Member {
    surface: u64,
    extent: Extent,
}

#[derive(Default)]
struct ShaderState {
    parameters: Vec<(String, f32)>,
    passes: Option<usize>,
    built: Option<mpsc::Receiver<Result<ShaderStage, String>>>,
    measure_due: Option<Instant>,
}

/// One Core Animation layer presenting a captured stream alone, or several
/// streams stitched by a layout, optionally through a shader preset.
pub(crate) struct Presenter {
    id: u64,
    pub renderer: MetalCompositor,
    members: BTreeMap<u64, Member>,
    layout: Option<SurfaceGroupLayout>,
    plan: CompositingPlan,
    stale: bool,
    shader: ShaderState,
    wake: Arc<dyn Fn() + Send + Sync>,
    contents: mpsc::Sender<ShaderContent>,
}

impl Presenter {
    pub fn new(
        id: u64,
        device: Retained<ProtocolObject<dyn MTLDevice>>,
        wake: Arc<dyn Fn() + Send + Sync>,
        contents: mpsc::Sender<ShaderContent>,
    ) -> Result<Self, Box<dyn Error>> {
        let mut renderer = MetalCompositor::for_layer(device, Extent::new(1, 1))?;
        renderer.set_wake(wake.clone());
        Ok(Self {
            id,
            renderer,
            members: BTreeMap::new(),
            layout: None,
            plan: CompositingPlan::new([0.; 4], Vec::new()),
            stale: true,
            shader: ShaderState::default(),
            wake,
            contents,
        })
    }

    pub fn import(&mut self, offer: &SurfaceOffer, turns: u8) -> Result<(), Box<dyn Error>> {
        let stream = offer.stream();
        let (width, height) = if turns % 2 == 1 {
            (stream.height, stream.width)
        } else {
            (stream.width, stream.height)
        };
        self.renderer.import_surface_offer(offer, turns)?;
        self.members.insert(
            offer.connection_id(),
            Member {
                surface: stream.surface_id.0,
                extent: Extent::new(width.max(1), height.max(1)),
            },
        );
        self.replan();
        Ok(())
    }

    /// Disconnects a member, returning whether the presenter is now empty.
    pub fn remove(&mut self, connection: u64) -> bool {
        if self.members.remove(&connection).is_some() {
            if let Err(error) = self.renderer.disconnect_stream(connection) {
                tracing::error!("polymer: disconnecting a Metal stream failed: {error}");
            }
            self.replan();
        }
        self.members.is_empty()
    }

    pub fn arrange(&mut self, layout: SurfaceGroupLayout) {
        self.layout = Some(layout);
        self.replan();
        self.remeasure();
    }

    fn native_layout(&self) -> SurfaceGroupLayout {
        if !self.members.contains_key(&self.id) {
            return SurfaceGroupLayout {
                extent: Extent::new(1, 1),
                members: Vec::new(),
            };
        }
        let members = self
            .members
            .iter()
            .map(|(&connection, member)| {
                let rectangle = Rect::new(0, 0, member.extent.width, member.extent.height);
                SurfaceGroupMember {
                    connection,
                    rectangle,
                    corner_radius: 0.,
                    placement: SurfaceContent::fill(rectangle),
                }
            })
            .collect::<Vec<_>>();
        SurfaceGroupLayout {
            extent: self
                .members
                .values()
                .next()
                .map_or(Extent::new(1, 1), |member| member.extent),
            members,
        }
    }

    fn replan(&mut self) {
        let layout = self
            .layout
            .clone()
            .filter(|layout| !layout.extent.is_empty())
            .unwrap_or_else(|| self.native_layout());
        let placements = layout
            .members
            .iter()
            .filter_map(|member| {
                let surface = self.members.get(&member.connection)?.surface;
                let mut placement = SurfacePlacement::new(
                    member.connection,
                    surface,
                    member.rectangle,
                    member.corner_radius,
                );
                placement.content = member.placement;
                Some(placement)
            })
            .collect();
        self.plan = CompositingPlan::new([0.; 4], placements);
        self.renderer.resize_layer(layout.extent);
        self.stale = true;
    }

    pub fn control_shader(&mut self, control: ShaderControl) {
        match control {
            ShaderControl::Attach(shader) => self.build_shader(*shader),
            ShaderControl::Detach => self.detach_shader(),
            ShaderControl::Parameter(name, value) => {
                if let Some(stage) = self.renderer.shader() {
                    stage.set_parameter(&name, value);
                }
                self.shader
                    .parameters
                    .retain(|(existing, _)| *existing != name);
                self.shader.parameters.push((name, value));
                self.stale = true;
                self.remeasure();
            }
            ShaderControl::Passes(passes) => {
                if let Some(stage) = self.renderer.shader() {
                    stage.set_passes_enabled(passes);
                }
                self.shader.passes = Some(passes);
                self.stale = true;
                self.remeasure();
            }
        }
    }

    fn build_shader(&mut self, shader: SurfaceShader) {
        let (sender, receiver) = mpsc::channel();
        self.shader = ShaderState {
            parameters: shader.parameters,
            passes: shader.passes,
            built: Some(receiver),
            measure_due: None,
        };
        let device = self.renderer.device().retain();
        let wake = self.wake.clone();
        let spawned = std::thread::Builder::new()
            .name("polymer-shader-build".to_owned())
            .spawn(move || {
                let built =
                    ShaderStage::build(&device, shader.pack, shader.viewport, shader.aspect_ratio);
                let _ = sender.send(built);
                wake();
            });
        if let Err(error) = spawned {
            tracing::error!("polymer: starting a shader build failed: {error}");
        }
    }

    fn detach_shader(&mut self) {
        self.shader = ShaderState::default();
        self.renderer.set_shader(None);
        if self.members.contains_key(&self.id) {
            self.layout = None;
        }
        self.replan();
        let _ = self.contents.send(ShaderContent {
            presenter: self.id,
            content: None,
        });
    }

    fn install_built_shader(&mut self) {
        let Some(built) = &self.shader.built else {
            return;
        };
        let Ok(built) = built.try_recv() else {
            return;
        };
        self.shader.built = None;
        let stage = match built {
            Ok(stage) => stage,
            Err(error) => {
                tracing::error!("polymer: compiling a shader preset failed: {error}");
                return;
            }
        };
        for (name, value) in &self.shader.parameters {
            stage.set_parameter(name, *value);
        }
        if let Some(passes) = self.shader.passes {
            stage.set_passes_enabled(passes);
        }
        self.renderer.set_shader(Some(stage));
        self.stale = true;
        self.remeasure();
    }

    fn remeasure(&mut self) {
        if self.renderer.shader().is_some() || self.shader.built.is_some() {
            self.shader.measure_due = Some(Instant::now() + MEASURE_DELAY);
        }
    }

    fn measure(&mut self) {
        if self
            .shader
            .measure_due
            .is_none_or(|due| Instant::now() < due)
            || self.shader.built.is_some()
        {
            return;
        }
        self.shader.measure_due = None;
        match self.renderer.measure_shader_content() {
            Ok(content) => {
                let _ = self.contents.send(ShaderContent {
                    presenter: self.id,
                    content,
                });
                self.stale = true;
            }
            Err(error) => tracing::error!("polymer: measuring a shader preset failed: {error}"),
        }
    }

    pub fn pending(&self) -> bool {
        self.stale
            || self.renderer.has_pending_frame()
            || self.renderer.shader().is_some_and(ShaderStage::settling)
            || self.shader.built.is_some()
            || self.shader.measure_due.is_some()
    }

    pub fn present(&mut self, radius: f32, scale: f64) -> Result<bool, Box<dyn Error>> {
        self.install_built_shader();
        self.measure();
        let layer = self.renderer.layer();
        layer.setCornerRadius(radius as f64 / scale);
        layer.setMasksToBounds(radius > 0.);
        let settling = self.renderer.shader().is_some_and(ShaderStage::settling);
        if !self.stale && !settling && !self.renderer.has_pending_frame() {
            return Ok(false);
        }
        let presented = self.renderer.present(&self.plan)?;
        self.stale &= !presented;
        Ok(presented)
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        self.renderer.layer().removeFromSuperlayer();
    }
}
