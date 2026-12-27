mod attachment;
mod glsl;
mod message;
mod reflect;
#[cfg(feature = "render")]
mod render;

use naga::valid::{Capabilities, ModuleInfo, ValidationFlags, Validator};

pub use attachment::{
    ShaderAttachment, ShaderBinding, ShaderInputs, ShaderProgram, ShaderSlot, VertexData,
};
pub use message::{CompilationMessage, MessageType};
pub use reflect::{Attribute, Binding, BindingKind, Member, Reflection};
#[cfg(feature = "render")]
pub use render::{FrameBlit, ShaderTextures};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    Vertex,
    Fragment,
}

#[derive(Debug, Clone, Copy)]
pub enum ShaderCode<'a> {
    Wgsl(&'a str),
    GlslEs100 { vertex: &'a str, fragment: &'a str },
}

#[derive(Debug, Clone, Copy)]
pub struct ShaderModuleDescriptor<'a> {
    pub label: Option<&'a str>,
    pub code: ShaderCode<'a>,
}

#[derive(Debug)]
pub struct CompiledModule {
    pub module: naga::Module,
    pub info: ModuleInfo,
}

#[derive(Debug)]
pub struct ShaderModule {
    pub label: Option<String>,
    modules: Vec<CompiledModule>,
    messages: Vec<CompilationMessage>,
}

impl ShaderModule {
    pub fn new(descriptor: &ShaderModuleDescriptor) -> Self {
        let mut messages = Vec::new();
        let modules = match descriptor.code {
            ShaderCode::Wgsl(code) => naga::front::wgsl::parse_str(code)
                .map_err(|error| messages.push(CompilationMessage::wgsl(&error, code)))
                .into_iter()
                .collect(),
            ShaderCode::GlslEs100 { vertex, fragment } => {
                glsl::Upgrade::compile(vertex, fragment, &mut messages)
            }
        };
        let modules = modules
            .into_iter()
            .filter_map(|module| CompiledModule::validate(module, &mut messages))
            .collect();
        Self {
            label: descriptor.label.map(str::to_owned),
            modules,
            messages,
        }
    }

    pub fn compilation_info(&self) -> &[CompilationMessage] {
        &self.messages
    }

    pub fn validate_image(&self) -> Result<(), CompilationMessage> {
        let stages = self.modules.iter().flat_map(|m| &m.module.entry_points);
        for stage in [naga::ShaderStage::Vertex, naga::ShaderStage::Fragment] {
            if stages.clone().filter(|entry| entry.stage == stage).count() != 1 {
                return Err(CompilationMessage::error(
                    None,
                    format!("Image shaders require exactly one {stage:?} entry point"),
                ));
            }
        }
        if let [compiled] = self.modules.as_slice() {
            compiled.validate_image_bindings()?;
        }
        Ok(())
    }

    pub fn modules(&self) -> &[CompiledModule] {
        &self.modules
    }

    pub fn stage(&self, stage: Stage) -> Option<&CompiledModule> {
        let stage = match stage {
            Stage::Vertex => naga::ShaderStage::Vertex,
            Stage::Fragment => naga::ShaderStage::Fragment,
        };
        self.modules.iter().find(|compiled| {
            compiled
                .module
                .entry_points
                .iter()
                .any(|entry| entry.stage == stage)
        })
    }

    pub fn reflect(&self) -> Reflection {
        Reflection::new(&self.modules)
    }
}

impl CompiledModule {
    fn validate_image_bindings(&self) -> Result<(), CompilationMessage> {
        use naga::{AddressSpace, ImageClass, ImageDimension, ScalarKind, TypeInner};

        let mut uniforms = 0;
        for (_, var) in self.module.global_variables.iter() {
            let Some(binding) = var.binding else { continue };
            let supported = match self.module.types[var.ty].inner {
                TypeInner::Struct { .. } if var.space == AddressSpace::Uniform => {
                    uniforms += 1;
                    uniforms == 1
                }
                TypeInner::Sampler { comparison: false }
                | TypeInner::Image {
                    dim: ImageDimension::D2,
                    arrayed: false,
                    class:
                        ImageClass::Sampled {
                            kind: ScalarKind::Float,
                            multi: false,
                        },
                } => true,
                _ => false,
            };
            if binding.group != 0 || !supported {
                return Err(CompilationMessage::error(
                    None,
                    "Image shaders support one uniform struct, 2D float textures and samplers in group 0".into(),
                ));
            }
        }
        Ok(())
    }

    fn validate(module: naga::Module, messages: &mut Vec<CompilationMessage>) -> Option<Self> {
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .map_err(|error| {
                messages.push(CompilationMessage::error(
                    None,
                    error.as_inner().to_string(),
                ))
            })
            .ok()
            .map(|info| Self { module, info })
    }

    pub fn wgsl(&self) -> Result<String, naga::back::wgsl::Error> {
        naga::back::wgsl::write_string(
            &self.module,
            &self.info,
            naga::back::wgsl::WriterFlags::empty(),
        )
    }
}
