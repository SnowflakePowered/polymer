use cssparser::{ParseError, Parser, Token};
use std::ops::Range;

#[derive(Clone)]
pub(crate) struct CssRule {
    pub(crate) selector_text: String,
    pub(crate) selector_start: usize,
    pub(crate) selector_end: usize,
    pub(crate) selectors: Vec<(String, usize, usize)>,
    pub(crate) declarations: Vec<CssDeclaration>,
    pub(crate) body_start: usize,
    pub(crate) body_end: usize,
}

#[derive(Clone)]
pub(crate) struct CssDeclaration {
    pub(crate) name: String,
    pub(crate) value: String,
    pub(crate) important: bool,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

pub(crate) struct CssParser;

impl CssParser {
    pub(crate) fn rules(css: &str) -> Vec<CssRule> {
        let mut parser = Parser::new(css);
        let mut rules = Vec::new();
        Self::rule_list(css, &mut parser, &mut rules);
        rules
    }

    pub(crate) fn inline_declarations(style: &str) -> impl Iterator<Item = (&str, &str)> {
        Self::split_declarations(style, 0, style.len())
            .into_iter()
            .map(|[name, value, _]| (&style[name], &style[value]))
    }

    fn rule_list(css: &str, parser: &mut Parser, rules: &mut Vec<CssRule>) {
        loop {
            parser.skip_whitespace();
            let header_start = parser.position().byte_index();
            let at_rule = css[header_start..].starts_with('@');
            let Some(open) = Self::next_block(parser, at_rule) else {
                if parser.is_exhausted() {
                    break;
                }
                continue;
            };
            let header_end = Self::trim_end(css, header_start, open);
            let header = &css[header_start..header_end];
            if header.starts_with("@media")
                || header.starts_with("@supports")
                || header.starts_with("@layer")
                || header.starts_with("@container")
            {
                let _ = parser.parse_nested_block(|block| {
                    Self::rule_list(css, block, rules);
                    Ok::<_, ParseError<()>>(())
                });
                continue;
            }
            let _ = parser.parse_nested_block(|block| {
                while block.next().is_ok() {}
                Ok::<_, ParseError<()>>(())
            });
            let close = parser.position().byte_index() - 1;
            if css.as_bytes()[close] != b'}' {
                break;
            }
            if !at_rule && !header.is_empty() {
                rules.push(CssRule {
                    selector_text: header.to_owned(),
                    selector_start: header_start,
                    selector_end: header_end,
                    selectors: Self::split(css, header_start, header_end, &Token::Comma)
                        .into_iter()
                        .map(|(start, end)| (css[start..end].to_owned(), start, end))
                        .collect(),
                    declarations: Self::rule_declarations(css, open + 1, close),
                    body_start: open + 1,
                    body_end: close,
                });
            }
        }
    }

    fn next_block(parser: &mut Parser, at_rule: bool) -> Option<usize> {
        loop {
            match parser.next() {
                Ok(Token::CurlyBracketBlock) => return Some(parser.position().byte_index() - 1),
                Ok(Token::Semicolon) if at_rule => return None,
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }

    fn rule_declarations(css: &str, start: usize, end: usize) -> Vec<CssDeclaration> {
        Self::split_declarations(css, start, end)
            .into_iter()
            .filter(|[name, value, _]| !name.is_empty() && !value.is_empty())
            .map(|[name, value, segment]| {
                let mut value = css[value].to_owned();
                let important = value
                    .to_ascii_lowercase()
                    .strip_suffix("!important")
                    .is_some();
                if important {
                    value.truncate(value.len() - "!important".len());
                    value = value.trim_end().to_owned();
                }
                CssDeclaration {
                    name: css[name].to_owned(),
                    value,
                    important,
                    start: segment.start,
                    end: segment.end,
                }
            })
            .collect()
    }

    fn split_declarations(css: &str, start: usize, end: usize) -> Vec<[Range<usize>; 3]> {
        Self::split(css, start, end, &Token::Semicolon)
            .into_iter()
            .filter_map(|(start, end)| {
                let colon = Self::find(css, start, end, &Token::Colon)?;
                let name_end = Self::trim_end(css, start, colon);
                let value_start = Self::trim_start(css, colon + 1, end);
                let value_end = Self::trim_end(css, value_start, end);
                Some([start..name_end, value_start..value_end, start..end])
            })
            .collect()
    }

    fn split(css: &str, start: usize, end: usize, separator: &Token) -> Vec<(usize, usize)> {
        let mut segments = Vec::new();
        let mut cursor = start;
        loop {
            let found = Self::find(css, cursor, end, separator);
            let segment_end = found.unwrap_or(end);
            let trimmed_start = Self::trim_start(css, cursor, segment_end);
            let trimmed_end = Self::trim_end(css, trimmed_start, segment_end);
            if trimmed_start < trimmed_end {
                segments.push((trimmed_start, trimmed_end));
            }
            let Some(found) = found else {
                return segments;
            };
            cursor = found + 1;
        }
    }

    fn find(css: &str, start: usize, end: usize, token: &Token) -> Option<usize> {
        let mut parser = Parser::new(&css[start..end]);
        loop {
            if parser.next_including_whitespace_and_comments().ok()? == token {
                return Some(start + parser.position().byte_index() - 1);
            }
        }
    }

    fn trim_start(css: &str, mut start: usize, end: usize) -> usize {
        while start < end && css.as_bytes()[start].is_ascii_whitespace() {
            start += 1;
        }
        start
    }

    fn trim_end(css: &str, start: usize, mut end: usize) -> usize {
        while end > start && css.as_bytes()[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
        end
    }
}
