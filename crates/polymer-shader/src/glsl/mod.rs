mod interface;
mod lexer;
pub(crate) mod rewrite;

use glslang::error::GlslangError;
use glslang::{
    Compiler, CompilerOptions, ShaderInput, ShaderMessage, ShaderSource, ShaderStage,
    SourceLanguage, SpirvVersion, Target, VulkanVersion,
};

use crate::{CompilationMessage, Stage};
use interface::{Declaration, Interface};
use lexer::Token;
pub(crate) use rewrite::Rewriter;

pub(crate) struct Upgrade<'a> {
    stage: Stage,
    original: &'a str,
    source: String,
}

impl<'a> Upgrade<'a> {
    pub fn compile(
        vertex: &str,
        fragment: &str,
        messages: &mut Vec<CompilationMessage>,
    ) -> Vec<naga::Module> {
        let Some(compiler) = Compiler::acquire() else {
            messages.push(CompilationMessage::error(
                None,
                "glslang failed to initialize".to_owned(),
            ));
            return Vec::new();
        };
        let stages: Vec<Upgrade> = [(Stage::Vertex, vertex), (Stage::Fragment, fragment)]
            .into_iter()
            .filter_map(|(stage, original)| {
                Upgrade::preprocess(compiler, stage, original, messages)
            })
            .collect();
        if stages.len() != 2 {
            return Vec::new();
        }
        let tokens: Vec<Vec<Token>> = stages
            .iter()
            .map(|stage| Token::lex(&stage.source))
            .collect();
        let declared: Vec<Vec<Declaration>> = tokens
            .iter()
            .map(|tokens| Declaration::scan(tokens))
            .collect();
        let interface = Interface::new(&declared[0], &declared[1], &tokens[1], messages);
        stages
            .iter()
            .zip(tokens.iter().zip(&declared))
            .filter_map(|(stage, (tokens, declared))| {
                stage.lower(compiler, &interface, tokens, declared, messages)
            })
            .collect()
    }

    fn options(target: Target, messages: ShaderMessage) -> CompilerOptions {
        CompilerOptions {
            source_language: SourceLanguage::GLSL,
            target,
            version_profile: None,
            messages,
        }
    }

    fn glslang_stage(stage: Stage) -> ShaderStage {
        match stage {
            Stage::Vertex => ShaderStage::Vertex,
            Stage::Fragment => ShaderStage::Fragment,
        }
    }

    fn log(error: GlslangError) -> String {
        match error {
            GlslangError::PreprocessError(log)
            | GlslangError::ParseError(log)
            | GlslangError::LinkError(log)
            | GlslangError::MapIoError(log) => log.log,
            error => error.to_string(),
        }
    }

    fn preprocess(
        compiler: &Compiler,
        stage: Stage,
        original: &'a str,
        messages: &mut Vec<CompilationMessage>,
    ) -> Option<Self> {
        let source = ShaderSource::from(
            original
                .split_inclusive('\n')
                .map(|line| match line.trim_start().starts_with("#pragma") {
                    true => "\n",
                    false => line,
                })
                .collect::<String>(),
        );
        let options = Self::options(Target::None(None), ShaderMessage::ONLY_PREPROCESSOR);
        let shader = ShaderInput::new(
            &source,
            Self::glslang_stage(stage),
            &options,
            None::<&[(&str, Option<&str>)]>,
            None,
        )
        .and_then(|input| compiler.create_shader(input))
        .map_err(|error| {
            messages.extend(CompilationMessage::glslang(
                stage,
                &Self::log(error),
                original,
            ))
        })
        .ok()?;
        Some(Self {
            stage,
            original,
            source: shader.get_preprocessed_code(),
        })
    }

    fn lower(
        &self,
        compiler: &Compiler,
        interface: &Interface,
        tokens: &[Token],
        declared: &[Declaration],
        messages: &mut Vec<CompilationMessage>,
    ) -> Option<naga::Module> {
        let output = match self.stage {
            Stage::Fragment if tokens.iter().any(|token| token.text == "gl_FragData") => {
                Some("polymer_FragData[1]")
            }
            Stage::Fragment if tokens.iter().any(|token| token.text == "gl_FragColor") => {
                Some("polymer_FragColor")
            }
            _ => None,
        };
        let code = interface.prelude(self.stage, declared, output)
            + Rewriter::new(&self.source, declared)
                .rewrite(tokens, declared)
                .as_str();
        let source = ShaderSource::from(code);
        let options = Self::options(
            Target::Vulkan {
                version: VulkanVersion::Vulkan1_0,
                spirv_version: SpirvVersion::SPIRV1_0,
            },
            ShaderMessage::SUPPRESS_WARNINGS,
        );
        let words = ShaderInput::new(
            &source,
            Self::glslang_stage(self.stage),
            &options,
            None::<&[(&str, Option<&str>)]>,
            None,
        )
        .and_then(|input| compiler.create_shader(input))
        .and_then(|shader| shader.compile())
        .map_err(|error| {
            messages.extend(CompilationMessage::glslang(
                self.stage,
                &Self::log(error),
                self.original,
            ))
        })
        .ok()?;
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        let options = naga::front::spv::Options {
            adjust_coordinate_space: false,
            ..Default::default()
        };
        naga::front::spv::parse_u8_slice(&bytes, &options)
            .map_err(|error| {
                messages.push(CompilationMessage::error(
                    Some(self.stage),
                    error.to_string(),
                ))
            })
            .ok()
    }
}
