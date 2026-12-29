use super::{ShaderInput, ShaderStage};
use crate::gpu::{Gpu, Vulkan};
use crate::video::Wake;
use polymer_composition::{ShaderControl, SurfaceShader};
use polymer_renderer::renderer::{ShaderViewport, shader::ShaderCanvas};
use std::{
    error::Error,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use vello::wgpu;

const MEASURE_DELAY: Duration = Duration::from_millis(250);

/// A preset attached to one captured stream: compiled off the compositor's
/// thread, then run whenever the stream, the preset or its layout changes.
pub(crate) struct Shading {
    parameters: Vec<(String, f32)>,
    passes: Option<usize>,
    built: Option<mpsc::Receiver<Result<ShaderStage, String>>>,
    stage: Option<ShaderStage>,
    measure_due: Option<Instant>,
    stale: bool,
    placed: Option<[f32; 4]>,
}

impl Shading {
    pub fn attach(vulkan: Vulkan, shader: SurfaceShader, wake: Wake) -> Self {
        let SurfaceShader {
            pack,
            viewport,
            aspect_ratio,
            input_size: _,
            parameters,
            passes,
        } = shader;
        let (sender, receiver) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("polymer-shader-build".to_owned())
            .spawn(move || {
                let _ = sender.send(ShaderStage::build(vulkan, pack, viewport, aspect_ratio));
                wake();
            });
        if let Err(error) = spawned {
            tracing::error!("polymer: starting a shader build failed: {error}");
        }
        Self {
            parameters,
            passes,
            built: Some(receiver),
            stage: None,
            measure_due: None,
            stale: true,
            placed: None,
        }
    }

    pub fn control(&mut self, control: ShaderControl) {
        match control {
            ShaderControl::Parameter(name, value) => {
                if let Some(stage) = &self.stage {
                    stage.set_parameter(&name, value);
                }
                self.parameters.retain(|(existing, _)| *existing != name);
                self.parameters.push((name, value));
            }
            ShaderControl::Passes(passes) => {
                if let Some(stage) = &self.stage {
                    stage.set_passes_enabled(passes);
                }
                self.passes = Some(passes);
            }
            ShaderControl::Attach(_) | ShaderControl::Detach => return,
        }
        self.arranged();
    }

    pub fn arranged(&mut self) {
        self.stale = true;
        if self.stage.is_some() || self.built.is_some() {
            self.measure_due = Some(Instant::now() + MEASURE_DELAY);
        }
    }

    pub fn pending(&self) -> bool {
        self.stale
            || self.built.is_some()
            || self.measure_due.is_some()
            || self.stage.as_ref().is_some_and(ShaderStage::settling)
    }

    pub fn viewport(&self) -> Option<ShaderViewport> {
        self.stage.as_ref().map(ShaderStage::viewport)
    }

    /// The chain's output and where it belongs, in the layout's pixels.
    pub fn output(&self) -> Option<(&wgpu::BindGroup, [f32; 4])> {
        let output = self.stage.as_ref()?.output()?;
        Some((&output.bind, self.placed?))
    }

    /// Installs a finished build, and measures the preset once it settles.
    /// Returns a measurement when one was taken.
    pub fn prepare(&mut self, gpu: &Gpu) -> Option<Option<[f32; 4]>> {
        self.install();
        if self.measure_due.is_none_or(|due| Instant::now() < due) || self.built.is_some() {
            return None;
        }
        self.measure_due = None;
        match self.stage.as_mut()?.measure(gpu) {
            Ok(content) => {
                self.stale = true;
                Some(content)
            }
            Err(error) => {
                tracing::error!("polymer: measuring a shader preset failed: {error}");
                None
            }
        }
    }

    fn install(&mut self) {
        let Some(receiver) = &self.built else {
            return;
        };
        let built = match receiver.try_recv() {
            Ok(built) => built,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("the shader build stopped".to_owned()),
        };
        self.built = None;
        let installed = built.and_then(|mut stage| {
            stage.upload().map_err(|error| error.to_string())?;
            Ok(stage)
        });
        let stage = match installed {
            Ok(stage) => stage,
            Err(error) => {
                tracing::error!("polymer: compiling a shader preset failed: {error}");
                return;
            }
        };
        for (name, value) in &self.parameters {
            stage.set_parameter(name, *value);
        }
        if let Some(passes) = self.passes {
            stage.set_passes_enabled(passes);
        }
        self.stage = Some(stage);
        self.arranged();
    }

    pub fn render(
        &mut self,
        gpu: &Gpu,
        canvas: &ShaderCanvas,
        input: ShaderInput<'_>,
        carried: bool,
    ) -> Result<(), Box<dyn Error>> {
        let Some(stage) = self.stage.as_mut() else {
            return Ok(());
        };
        if !(carried || self.stale || stage.settling()) {
            return Ok(());
        }
        self.stale = false;
        stage.render(gpu, input, canvas.output, carried)?;
        self.placed = Some(canvas.viewport);
        Ok(())
    }
}
