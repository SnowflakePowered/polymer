use std::fmt::Write;
use std::ops::Range;

use super::lexer::{Token, TokenKind};
use super::rewrite::Rewriter;
use crate::{CompilationMessage, Stage};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Storage {
    Uniform,
    Varying,
    Attribute,
}

#[derive(Debug, Clone)]
pub(crate) struct Declaration {
    pub storage: Storage,
    pub ty: String,
    pub name: String,
    pub array: String,
    pub span: Range<usize>,
}

impl Declaration {
    pub fn scan(tokens: &[Token]) -> Vec<Self> {
        let mut declarations = Vec::new();
        let (mut depth, mut start) = (0usize, 0);
        for (index, token) in tokens.iter().enumerate() {
            match token.text {
                "{" => depth += 1,
                "}" => {
                    depth = depth.saturating_sub(1);
                    start = index + 1;
                }
                ";" if depth == 0 => {
                    Self::parse(&tokens[start..=index], &mut declarations);
                    start = index + 1;
                }
                _ if depth == 0 && token.kind == TokenKind::Directive => start = index + 1,
                _ => {}
            }
        }
        declarations
    }

    fn parse(statement: &[Token], declarations: &mut Vec<Self>) {
        let statement = match statement.first().map(|token| token.text) {
            Some("invariant") => &statement[1..],
            _ => statement,
        };
        let storage = match statement.first().map(|token| token.text) {
            Some("uniform") => Storage::Uniform,
            Some("varying") => Storage::Varying,
            Some("attribute") => Storage::Attribute,
            _ => return,
        };
        let qualifiers = statement[1..]
            .iter()
            .take_while(|token| matches!(token.text, "lowp" | "mediump" | "highp"))
            .count();
        if statement.len() < 4 + qualifiers {
            return;
        }
        let ty = statement[1..=1 + qualifiers]
            .iter()
            .map(|token| token.text)
            .collect::<Vec<_>>()
            .join(" ");
        let span = statement[0].start..statement[statement.len() - 1].end();
        let declarators = &statement[2 + qualifiers..statement.len() - 1];
        for declarator in declarators.split(|token| token.text == ",") {
            let Some(name) = declarator
                .first()
                .filter(|token| token.kind == TokenKind::Ident)
            else {
                continue;
            };
            declarations.push(Self {
                storage,
                ty: ty.clone(),
                name: name.text.to_owned(),
                array: declarator[1..].iter().map(|token| token.text).collect(),
                span: span.clone(),
            });
        }
    }

    pub fn opaque(&self) -> bool {
        self.base().starts_with("sampler")
    }

    pub fn base(&self) -> &str {
        self.ty.rsplit(' ').next().unwrap_or(&self.ty)
    }

    fn slots(&self) -> u32 {
        let columns = match self.base() {
            "mat2" => 2,
            "mat3" => 3,
            "mat4" => 4,
            _ => 1,
        };
        let count = self
            .array
            .trim_matches(['[', ']'])
            .parse::<u32>()
            .unwrap_or(1);
        columns * count
    }
}

#[derive(Debug, Default)]
pub(super) struct Interface {
    uniforms: Vec<Declaration>,
    samplers: Vec<Declaration>,
    varyings: Vec<(Declaration, u32)>,
    attributes: Vec<(Declaration, u32)>,
}

impl Interface {
    pub fn new(
        vertex: &[Declaration],
        fragment: &[Declaration],
        tokens: &[Token],
        messages: &mut Vec<CompilationMessage>,
    ) -> Self {
        let mut interface = Self::default();
        for declaration in vertex.iter().chain(fragment) {
            match (declaration.storage, declaration.opaque()) {
                (Storage::Uniform, false) => {
                    Self::merge(&mut interface.uniforms, declaration, messages)
                }
                (Storage::Uniform, true) => {
                    Self::merge(&mut interface.samplers, declaration, messages)
                }
                (Storage::Varying, _) => {
                    Self::locate(&mut interface.varyings, declaration, messages)
                }
                (Storage::Attribute, _) => {
                    Self::locate(&mut interface.attributes, declaration, messages)
                }
            }
        }
        let unwritten = fragment.iter().filter(|varying| {
            varying.storage == Storage::Varying
                && !vertex.iter().any(|written| {
                    written.storage == Storage::Varying && written.name == varying.name
                })
                && tokens
                    .iter()
                    .any(|token| token.text == varying.name && !varying.span.contains(&token.start))
        });
        for varying in unwritten {
            messages.push(CompilationMessage::error(
                Some(Stage::Fragment),
                format!("varying '{}' is read by the fragment stage but not declared by the vertex stage", varying.name),
            ));
        }
        interface
    }

    fn fresh(
        existing: Option<&Declaration>,
        declaration: &Declaration,
        messages: &mut Vec<CompilationMessage>,
    ) -> bool {
        let Some(existing) = existing else {
            return true;
        };
        if existing.base() != declaration.base() || existing.array != declaration.array {
            messages.push(CompilationMessage::error(
                None,
                format!(
                    "'{}' is declared as both {} and {}",
                    declaration.name, existing.ty, declaration.ty
                ),
            ));
        }
        false
    }

    fn merge(
        list: &mut Vec<Declaration>,
        declaration: &Declaration,
        messages: &mut Vec<CompilationMessage>,
    ) {
        if Self::fresh(
            list.iter()
                .find(|existing| existing.name == declaration.name),
            declaration,
            messages,
        ) {
            list.push(declaration.clone());
        }
    }

    fn locate(
        list: &mut Vec<(Declaration, u32)>,
        declaration: &Declaration,
        messages: &mut Vec<CompilationMessage>,
    ) {
        let existing = list
            .iter()
            .map(|(existing, _)| existing)
            .find(|existing| existing.name == declaration.name);
        if Self::fresh(existing, declaration, messages) {
            let location = list
                .last()
                .map_or(0, |(last, location)| location + last.slots());
            list.push((declaration.clone(), location));
        }
    }

    pub fn prelude(&self, stage: Stage, declared: &[Declaration], output: Option<&str>) -> String {
        let mut prelude = String::from("#version 450\n");
        if !self.uniforms.is_empty() {
            prelude.push_str("layout(set = 0, binding = 0, std140) uniform polymer_Uniforms {\n");
            for uniform in &self.uniforms {
                let _ = writeln!(
                    prelude,
                    "    {} {}{};",
                    uniform.ty,
                    Rewriter::identifier(&uniform.name),
                    uniform.array
                );
            }
            prelude.push_str("};\n");
        }
        let first = u32::from(!self.uniforms.is_empty());
        for (binding, sampler) in (first..).step_by(2).zip(&self.samplers) {
            let texture = Rewriter::texture(sampler.base());
            let _ = writeln!(
                prelude,
                "layout(set = 0, binding = {binding}) uniform {texture} {};",
                Rewriter::identifier(&sampler.name)
            );
            let _ = writeln!(
                prelude,
                "layout(set = 0, binding = {}) uniform sampler polymer_sampler_{};",
                binding + 1,
                sampler.name
            );
        }
        let direction = match stage {
            Stage::Vertex => "out",
            Stage::Fragment => "in",
        };
        let located = self
            .varyings
            .iter()
            .map(|varying| (varying, direction))
            .chain(self.attributes.iter().map(|attribute| (attribute, "in")));
        for ((declaration, location), direction) in located {
            if declared
                .iter()
                .any(|own| own.name == declaration.name && own.storage == declaration.storage)
            {
                let _ = writeln!(
                    prelude,
                    "layout(location = {location}) {direction} {} {}{};",
                    declaration.ty,
                    Rewriter::identifier(&declaration.name),
                    declaration.array
                );
            }
        }
        if let Some(output) = output {
            let _ = writeln!(prelude, "layout(location = 0) out vec4 {output};");
        }
        prelude.push_str("#line 1\n");
        prelude
    }
}
