use librashader::presets::{ShaderFeatures, ShaderPreset, ShaderPresetPack, context::VideoDriver};
use polymer_renderer::ShaderViewport;
use std::path::Path;

#[derive(Clone)]
pub struct ShaderPresetParameter {
    pub id: String,
    pub description: String,
    pub initial: f32,
    pub minimum: f32,
    pub maximum: f32,
    pub step: f32,
    pub value: f32,
}

pub struct ParsedShaderPreset {
    pub pack: ShaderPresetPack,
    pub parameters: Vec<ShaderPresetParameter>,
}

impl ParsedShaderPreset {
    pub fn load(path: &Path) -> Result<Self, String> {
        let features =
            ShaderFeatures::ORIGINAL_ASPECT_UNIFORMS | ShaderFeatures::FRAMETIME_UNIFORMS;
        #[cfg(target_os = "macos")]
        let driver = VideoDriver::Metal;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let driver = VideoDriver::Vulkan;
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "android")))]
        let driver = VideoDriver::Direct3D12;
        let preset = ShaderPreset::try_parse_with_driver_context(path, features, driver)
            .map_err(|error| error.to_string())?;
        let pack =
            ShaderPresetPack::load_from_preset::<Box<dyn std::error::Error + Send + Sync>>(preset)
                .map_err(|error| error.to_string())?;
        let mut parameters = Vec::<ShaderPresetParameter>::new();
        for parameter in pack
            .passes
            .iter()
            .flat_map(|pass| pass.data.parameters.values())
        {
            if parameters
                .iter()
                .any(|existing| existing.id == *parameter.id)
            {
                continue;
            }
            let value = pack
                .parameters
                .iter()
                .find(|meta| meta.name == parameter.id)
                .map_or(parameter.initial, |meta| meta.value);
            parameters.push(ShaderPresetParameter {
                id: parameter.id.to_string(),
                description: parameter.description.clone(),
                initial: parameter.initial,
                minimum: parameter.minimum,
                maximum: parameter.maximum,
                step: parameter.step,
                value,
            });
        }
        Ok(Self { pack, parameters })
    }
}

/// A shader preset applied to one captured surface or surface group.
#[derive(Clone)]
pub struct SurfaceShader {
    pub pack: ShaderPresetPack,
    pub viewport: ShaderViewport,
    /// Aspect ratio of the source, or zero to infer it from the composed canvas.
    pub aspect_ratio: f32,
    pub input_size: Option<[u32; 2]>,
    pub parameters: Vec<(String, f32)>,
    pub passes: Option<usize>,
}

/// Where a shader drew the surfaces it composes, in its presenter's box pixels.
pub struct ShaderContent {
    pub presenter: u64,
    pub content: Option<[f32; 4]>,
}

pub enum ShaderControl {
    Attach(Box<SurfaceShader>),
    Detach,
    Parameter(String, f32),
    Passes(usize),
}
