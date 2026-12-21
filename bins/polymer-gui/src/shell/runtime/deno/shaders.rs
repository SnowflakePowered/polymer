use crate::shell::document::ShellDocuments;
use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use polymer_composition::ShaderControl;
use polymer_renderer::ShaderViewport;
use polymer_shader::VertexData;
use serde::Serialize;
use std::{cell::RefCell, rc::Rc};

use crate::shell::document::{LoadedPreset, PresetOptions, PresetParameter, SharedShellDocument};

#[derive(Serialize)]
pub(super) struct ShaderPresetHandle {
    id: u32,
    parameters: Vec<PresetParameter>,
    viewport: &'static str,
}

#[op2]
#[serde]
pub(super) async fn op_shader_preset_load(
    state: Rc<RefCell<OpState>>,
    #[string] url: String,
    #[serde] options: PresetOptions,
) -> Result<ShaderPresetHandle, JsErrorBox> {
    let document = state.borrow().borrow::<SharedShellDocument>().clone();
    let path = document
        .0
        .borrow()
        .shader_preset_path(&url)
        .map_err(JsErrorBox::type_error)?;
    let preset = tokio::task::spawn_blocking(move || LoadedPreset::load(path, options))
        .await
        .map_err(JsErrorBox::from_err)?
        .map_err(JsErrorBox::generic)?;
    let parameters = preset.parameters().to_vec();
    let viewport = match preset.viewport() {
        ShaderViewport::Content => "content",
        ShaderViewport::Element => "element",
    };
    let id = document.0.borrow_mut().insert_shader_preset(preset);
    Ok(ShaderPresetHandle {
        id,
        parameters,
        viewport,
    })
}

#[op2(fast)]
pub(super) fn op_shader_attach(state: &OpState, node: f64, preset: u32) -> Result<(), JsErrorBox> {
    let documents = state.borrow::<ShellDocuments>();
    let target = documents
        .with_node_mut(node, |shell, node| shell.shader_target(node))
        .ok_or_else(|| JsErrorBox::type_error("no such node"))?
        .map_err(JsErrorBox::type_error)?;
    let loaded = state
        .borrow::<SharedShellDocument>()
        .0
        .borrow_mut()
        .take_shader_preset(preset)
        .ok_or_else(|| JsErrorBox::type_error("this ShaderPreset was already attached"))?;
    documents
        .with_node_mut(node, |shell, node| {
            shell.attach_shader(node, target, preset, loaded)
        })
        .ok_or_else(|| JsErrorBox::type_error("no such node"))
}

#[op2(fast)]
pub(super) fn op_shader_preset_drop(state: &OpState, preset: u32) {
    state
        .borrow::<SharedShellDocument>()
        .0
        .borrow_mut()
        .drop_shader_preset(preset);
}

shell_ops! {
    fn op_shader_attached(node: f64, attachment: u32) -> bool =>
        |shell, id| shell.shader_attached(id, attachment);
    fn op_shader_parameter(node: f64, attachment: u32, #[string] name: String, value: f32) =>
        |shell, id| shell.control_shader(id, attachment, ShaderControl::Parameter(name, value));
    fn op_shader_passes(node: f64, attachment: u32, passes: u32) =>
        |shell, id| shell.control_shader(id, attachment, ShaderControl::Passes(passes as usize));
    fn op_shader_detach(node: f64, attachment: u32) =>
        |shell, id| shell.control_shader(id, attachment, ShaderControl::Detach);
}

#[op2(fast)]
pub(super) fn op_glsl_attach(state: &OpState, node: f64, module: u32) -> Result<u32, JsErrorBox> {
    state
        .borrow::<ShellDocuments>()
        .with_node_mut(node, |shell, node| {
            shell
                .attach_glsl(node, module)
                .map_err(JsErrorBox::type_error)
        })
        .unwrap_or_else(|| Err(JsErrorBox::type_error("no such node")))
}

#[op2]
pub(super) fn op_glsl_uniform(
    state: &OpState,
    node: f64,
    attachment: u32,
    #[string] name: String,
    #[serde] values: Vec<f32>,
) {
    state
        .borrow::<ShellDocuments>()
        .with_node_mut(node, |shell, node| {
            shell.update_shader(node, attachment, |inputs| {
                inputs.uniforms.insert(name, values);
            })
        });
}

#[op2]
pub(super) fn op_glsl_sampler(
    state: &OpState,
    node: f64,
    attachment: u32,
    #[string] name: String,
    target: Option<f64>,
) {
    state
        .borrow::<ShellDocuments>()
        .with_node_mut(node, |shell, node| {
            let target = target.and_then(|target| shell.own_node(target));
            shell.bind_sampler(node, attachment, name, target);
        });
}

#[op2]
pub(super) fn op_glsl_attribute(
    state: &OpState,
    node: f64,
    attachment: u32,
    #[string] name: String,
    #[serde] values: Vec<f32>,
    components: u32,
) {
    state
        .borrow::<ShellDocuments>()
        .with_node_mut(node, |shell, node| {
            shell.update_shader(node, attachment, |inputs| {
                inputs
                    .attributes
                    .insert(name, VertexData { values, components });
            })
        });
}
