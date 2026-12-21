use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use super::interface::Declaration;
use super::lexer::{Token, TokenKind};

const RESERVED: &[&str] = &[
    "active",
    "buffer",
    "case",
    "centroid",
    "coherent",
    "common",
    "default",
    "filter",
    "flat",
    "input",
    "layout",
    "noperspective",
    "output",
    "partition",
    "patch",
    "precise",
    "readonly",
    "resource",
    "restrict",
    "sample",
    "shared",
    "smooth",
    "subroutine",
    "switch",
    "uint",
    "volatile",
    "writeonly",
    "texture",
    "textureSize",
    "texelFetch",
    "textureLod",
    "textureProj",
    "textureGrad",
    "textureOffset",
    "round",
    "roundEven",
    "trunc",
    "sinh",
    "cosh",
    "tanh",
    "asinh",
    "acosh",
    "atanh",
    "isnan",
    "isinf",
    "modf",
    "fma",
    "frexp",
    "ldexp",
    "inverse",
    "transpose",
    "determinant",
    "outerProduct",
    "sampler",
];

const SAMPLING: &[(&str, &str)] = &[
    ("texture2D", "texture"),
    ("textureCube", "texture"),
    ("texture2DProj", "textureProj"),
    ("texture2DLod", "textureLod"),
    ("textureCubeLod", "textureLod"),
    ("texture2DLodEXT", "textureLod"),
    ("textureCubeLodEXT", "textureLod"),
    ("texture2DProjLod", "textureProjLod"),
    ("texture2DProjLodEXT", "textureProjLod"),
    ("texture2DGradEXT", "textureGrad"),
    ("textureCubeGradEXT", "textureGrad"),
];

pub(crate) struct Rewriter<'a> {
    source: &'a str,
    samplers: HashMap<&'a str, &'a str>,
    parameters: HashMap<&'a str, &'a str>,
    depth: usize,
    calls: Vec<Option<&'a str>>,
    code: String,
    cursor: usize,
}

impl<'a> Rewriter<'a> {
    pub fn new(source: &'a str, declared: &'a [Declaration]) -> Self {
        Self {
            source,
            samplers: declared
                .iter()
                .filter(|declaration| declaration.opaque())
                .map(|declaration| (declaration.name.as_str(), declaration.base()))
                .collect(),
            parameters: HashMap::new(),
            depth: 0,
            calls: Vec::new(),
            code: String::with_capacity(source.len()),
            cursor: 0,
        }
    }

    pub fn identifier(name: &str) -> Cow<'_, str> {
        match RESERVED.contains(&name) {
            true => Cow::Owned(format!("polymer_{name}")),
            false => Cow::Borrowed(name),
        }
    }

    pub fn original(name: &str) -> &str {
        name.strip_prefix("polymer_")
            .filter(|name| RESERVED.contains(name))
            .unwrap_or(name)
    }

    pub fn texture(combined: &str) -> &'static str {
        match combined {
            "samplerCube" => "textureCube",
            _ => "texture2D",
        }
    }

    pub fn rewrite(mut self, tokens: &[Token<'a>], declared: &[Declaration]) -> String {
        let mut previous: Option<&Token> = None;
        for token in tokens {
            if let Some(declaration) = declared
                .iter()
                .find(|declaration| declaration.span.contains(&token.start))
            {
                self.blank(declaration.span.clone());
                continue;
            }
            self.track(token, previous);
            if let Some(replacement) = self.replacement(token, previous) {
                self.splice(token.start..token.end(), &replacement);
            }
            previous = Some(token);
        }
        self.code.push_str(&self.source[self.cursor..]);
        self.code
    }

    fn splice(&mut self, range: Range<usize>, replacement: &str) {
        self.code.push_str(&self.source[self.cursor..range.start]);
        self.code.push_str(replacement);
        self.cursor = range.end;
    }

    fn blank(&mut self, span: Range<usize>) {
        if span.start >= self.cursor {
            let blank: String = self.source[span.clone()]
                .chars()
                .map(|c| if c == '\n' { c } else { ' ' })
                .collect();
            self.splice(span, &blank);
        }
    }

    fn track(&mut self, token: &Token<'a>, previous: Option<&Token<'a>>) {
        match token.text {
            "(" => self.calls.push(
                previous
                    .filter(|previous| previous.kind == TokenKind::Ident)
                    .map(|previous| previous.text),
            ),
            ")" => drop(self.calls.pop()),
            "{" => self.depth += 1,
            "}" => self.depth = self.depth.saturating_sub(1),
            _ => {}
        }
        if self.depth == 0 && matches!(token.text, "}" | ";") {
            self.parameters.clear();
        }
    }

    fn replacement(
        &mut self,
        token: &Token<'a>,
        previous: Option<&Token<'a>>,
    ) -> Option<Cow<'static, str>> {
        let parameter = previous
            .map(|previous| previous.text)
            .filter(|text| matches!(*text, "sampler2D" | "samplerCube"));
        if let Some(combined) = parameter {
            self.parameters.insert(token.text, combined);
            return Some(Cow::Owned(format!(
                "{}, sampler polymer_sampler_{}",
                Self::identifier(token.text),
                token.text
            )));
        }
        if let Some(combined) = self
            .parameters
            .get(token.text)
            .or_else(|| self.samplers.get(token.text))
        {
            let sampling = self
                .calls
                .last()
                .copied()
                .flatten()
                .is_some_and(|call| SAMPLING.iter().any(|(name, _)| *name == call));
            let texture = Self::identifier(token.text);
            return Some(Cow::Owned(match sampling {
                true => format!("{combined}({texture}, polymer_sampler_{})", token.text),
                false => format!("{texture}, polymer_sampler_{}", token.text),
            }));
        }
        Self::rename(token)
    }

    fn rename(token: &Token) -> Option<Cow<'static, str>> {
        let renamed = match token.text {
            "sampler2D" | "samplerCube" => Self::texture(token.text),
            "gl_FragColor" => "polymer_FragColor",
            "gl_FragData" => "polymer_FragData",
            text if token.kind == TokenKind::Directive => {
                return (text.starts_with("#version") || text.starts_with("#extension"))
                    .then_some(Cow::Borrowed(""));
            }
            text if RESERVED.contains(&text) => return Some(Cow::Owned(format!("polymer_{text}"))),
            text => SAMPLING.iter().find(|(name, _)| *name == text)?.1,
        };
        Some(Cow::Borrowed(renamed))
    }
}
