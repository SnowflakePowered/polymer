use naga::common::wgsl::TypeContext;
use naga::{AddressSpace, Binding as NagaBinding, ShaderStage, TypeInner};

use crate::CompiledModule;
use crate::glsl::Rewriter;

#[derive(Debug, Clone)]
pub struct Member {
    pub name: String,
    pub offset: u32,
    pub ty: String,
}

#[derive(Debug, Clone)]
pub enum BindingKind {
    Uniform { size: u32, members: Vec<Member> },
    Texture,
    Sampler,
}

#[derive(Debug, Clone)]
pub struct Binding {
    pub group: u32,
    pub binding: u32,
    pub name: String,
    pub kind: BindingKind,
}

#[derive(Debug, Clone)]
pub struct Attribute {
    pub name: String,
    pub location: u32,
    pub ty: String,
}

#[derive(Debug, Clone, Default)]
pub struct Reflection {
    pub bindings: Vec<Binding>,
    pub attributes: Vec<Attribute>,
}

impl Reflection {
    pub(crate) fn new(modules: &[CompiledModule]) -> Self {
        let mut reflection = Self::default();
        for CompiledModule { module, .. } in modules {
            reflection.bindings_of(module);
            reflection.attributes_of(module);
        }
        reflection
            .bindings
            .sort_by_key(|binding| (binding.group, binding.binding));
        reflection
    }

    fn bindings_of(&mut self, module: &naga::Module) {
        for (_, variable) in module.global_variables.iter() {
            let Some(resource) = &variable.binding else {
                continue;
            };
            if self.bindings.iter().any(|binding| {
                (binding.group, binding.binding) == (resource.group, resource.binding)
            }) {
                continue;
            }
            let kind = match &module.types[variable.ty].inner {
                TypeInner::Struct { members, span } if variable.space == AddressSpace::Uniform => {
                    BindingKind::Uniform {
                        size: *span,
                        members: members
                            .iter()
                            .map(|member| Member {
                                name: Rewriter::original(
                                    member.name.as_deref().unwrap_or_default(),
                                )
                                .to_owned(),
                                offset: member.offset,
                                ty: module.types.type_to_string(member.ty),
                            })
                            .collect(),
                    }
                }
                TypeInner::Image { .. } => BindingKind::Texture,
                TypeInner::Sampler { .. } => BindingKind::Sampler,
                _ => continue,
            };
            self.bindings.push(Binding {
                group: resource.group,
                binding: resource.binding,
                name: Rewriter::original(variable.name.as_deref().unwrap_or_default()).to_owned(),
                kind,
            });
        }
    }

    fn attributes_of(&mut self, module: &naga::Module) {
        let vertex = module
            .entry_points
            .iter()
            .filter(|entry| entry.stage == ShaderStage::Vertex);
        for argument in vertex.flat_map(|entry| &entry.function.arguments) {
            let Some(NagaBinding::Location { location, .. }) = argument.binding else {
                continue;
            };
            self.attributes.push(Attribute {
                name: Rewriter::original(argument.name.as_deref().unwrap_or_default()).to_owned(),
                location,
                ty: module.types.type_to_string(argument.ty),
            });
        }
    }
}
