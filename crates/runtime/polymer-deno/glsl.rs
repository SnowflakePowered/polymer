use deno_core::op2;
use deno_error::JsErrorBox;
use polymer_shader::{
    CompilationMessage, MessageType, ShaderCode, ShaderModule, ShaderModuleDescriptor, Stage,
};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GlslCompilationMessage {
    message: String,
    #[serde(rename = "type")]
    kind: &'static str,
    stage: Option<&'static str>,
    line_num: u32,
    line_pos: u32,
    offset: u32,
    length: u32,
}

impl From<&CompilationMessage> for GlslCompilationMessage {
    fn from(message: &CompilationMessage) -> Self {
        Self {
            message: message.message.clone(),
            kind: match message.kind {
                MessageType::Error => "error",
                MessageType::Warning => "warning",
                MessageType::Info => "info",
            },
            stage: message.stage.map(|stage| match stage {
                Stage::Vertex => "vertex",
                Stage::Fragment => "fragment",
            }),
            line_num: message.line_num,
            line_pos: message.line_pos,
            offset: message.offset,
            length: message.length,
        }
    }
}

#[derive(Serialize)]
pub(super) struct GlslCompilation {
    id: Option<u32>,
    messages: Vec<GlslCompilationMessage>,
}

#[op2]
#[serde]
pub(super) async fn op_glsl_compile(
    #[string] vertex: String,
    #[string] fragment: String,
) -> Result<GlslCompilation, JsErrorBox> {
    tokio::task::spawn_blocking(move || {
        let module = ShaderModule::new(&ShaderModuleDescriptor {
            label: None,
            code: ShaderCode::GlslEs100 {
                vertex: &vertex,
                fragment: &fragment,
            },
        });
        let messages = module.compilation_info().iter().map(Into::into).collect();
        let compiled = module.modules().len() == 2;
        GlslCompilation {
            id: compiled.then(|| module.register()),
            messages,
        }
    })
    .await
    .map_err(JsErrorBox::from_err)
}

#[op2(fast)]
pub(super) fn op_glsl_drop(id: u32) {
    ShaderModule::unregister(id);
}
