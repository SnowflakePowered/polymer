//! CSS stylesheet discovery, parsing, and CDP style projection.

use super::protocol::DocumentProtocol;
use crate::shell::document::css::{CssParser, CssRule};
use blitz_dom::{BaseDocument, CopyStyleGetters, Node, NodeId};
use serde_json::{Value, json};

#[derive(Clone)]
pub(super) struct InspectorStylesheet {
    pub(super) id: String,
    pub(super) node_id: NodeId,
    pub(super) title: String,
    pub(super) source_url: String,
    pub(super) text: String,
}

pub(super) struct Stylesheets<'a> {
    document: &'a BaseDocument,
}

impl<'a> Stylesheets<'a> {
    pub(super) fn new(document: &'a BaseDocument) -> Self {
        Self { document }
    }

    pub(super) fn all(&self) -> Vec<InspectorStylesheet> {
        self.document
            .tree()
            .iter()
            .filter_map(|(node_id, node)| InspectorStylesheet::from_node(node_id, node))
            .collect()
    }
}

impl InspectorStylesheet {
    fn from_node(node_id: NodeId, node: &Node) -> Option<Self> {
        let element = node.element_data()?;
        if &*element.name.local != "style" {
            return None;
        }
        let source = element
            .attrs
            .iter()
            .find(|attribute| &*attribute.name.local == "data-vite-dev-id")
            .map(|attribute| attribute.value.clone())
            .unwrap_or_default();
        let title = if source.is_empty() {
            format!(
                "inline stylesheet {}",
                DocumentProtocol::protocol_id(node_id)
            )
        } else {
            source.replace('\\', "/")
        };
        Some(Self {
            id: format!("polymer-style-{}", DocumentProtocol::protocol_id(node_id)),
            node_id,
            title,
            source_url: Self::source_path_url(&source),
            text: node.text_content(),
        })
    }

    fn source_path_url(source: &str) -> String {
        let normalized = source.replace('\\', "/");
        if normalized.len() >= 3
            && normalized.as_bytes()[1] == b':'
            && normalized.as_bytes()[2] == b'/'
        {
            format!("file:///{normalized}")
        } else {
            normalized
        }
    }
}

impl InspectorStylesheet {
    pub(super) fn position(&self, offset: usize) -> (usize, usize) {
        let prefix = &self.text[..offset.min(self.text.len())];
        let line = prefix.bytes().filter(|byte| *byte == b'\n').count();
        let column = prefix
            .rsplit_once('\n')
            .map_or(prefix.chars().count(), |(_, tail)| tail.chars().count());
        (line, column)
    }

    fn range(&self, start: usize, end: usize) -> Value {
        let start = self.position(start);
        let end = self.position(end);
        json!({
            "startLine": start.0,
            "startColumn": start.1,
            "endLine": end.0,
            "endColumn": end.1,
        })
    }
}

impl Stylesheets<'_> {
    fn inline_declarations(node: &Node) -> Vec<(String, String)> {
        node.attrs()
            .into_iter()
            .flatten()
            .find(|attribute| &*attribute.name.local == "style")
            .map(|attribute| {
                CssParser::inline_declarations(&attribute.value)
                    .filter(|(name, _)| !name.is_empty())
                    .map(|(name, value)| (name.to_owned(), value.to_owned()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(super) fn inline_style(node: &Node) -> Value {
        let declarations = Self::inline_declarations(node);
        let css_text = declarations
            .iter()
            .map(|(name, value)| format!("{name}: {value};"))
            .collect::<Vec<_>>()
            .join(" ");
        let css_properties = declarations
        .into_iter()
        .map(|(name, value)| json!({"name": name, "value": value, "important": false, "implicit": false, "disabled": false}))
        .collect::<Vec<_>>();
        json!({"cssProperties": css_properties, "shorthandEntries": [], "cssText": css_text})
    }

    pub(super) fn matched_styles(&self, node: &Node) -> Vec<Value> {
        let mut matched = Vec::new();
        for sheet in self.all() {
            for rule in CssParser::rules(&sheet.text) {
                let matching_selectors = self.matching_selector_indexes(node, &rule);
                if matching_selectors.is_empty() {
                    continue;
                }
                matched.push(json!({
                    "rule": sheet.protocol_rule(&rule),
                    "matchingSelectors": matching_selectors,
                }));
            }
        }
        matched
    }

    fn matching_selector_indexes(&self, node: &Node, rule: &CssRule) -> Vec<usize> {
        rule.selectors
            .iter()
            .enumerate()
            .filter_map(|(index, (selector, _, _))| {
                self.document
                    .matches_selector(node.id, selector)
                    .unwrap_or(false)
                    .then_some(index)
            })
            .collect()
    }
}

impl InspectorStylesheet {
    fn protocol_rule(&self, rule: &CssRule) -> Value {
        let selectors = rule
            .selectors
            .iter()
            .map(|(selector, start, end)| {
                json!({
                    "text": selector,
                    "range": self.range(*start, *end),
                })
            })
            .collect::<Vec<_>>();
        json!({
            "styleSheetId": self.id,
            "selectorList": {
                "selectors": selectors,
                "text": rule.selector_text,
                "range": self.range(rule.selector_start, rule.selector_end),
            },
            "origin": "regular",
            "style": self.protocol_style(rule),
            "media": [],
            "containerQueries": [],
            "supports": [],
            "layers": [],
            "scopes": [],
        })
    }

    fn protocol_style(&self, rule: &CssRule) -> Value {
        let properties = rule
            .declarations
            .iter()
            .map(|declaration| {
                json!({
                    "name": declaration.name,
                    "value": declaration.value,
                    "important": declaration.important,
                    "implicit": false,
                    "disabled": false,
                    "text": self.text[declaration.start..declaration.end].trim(),
                    "range": self.range(declaration.start, declaration.end),
                })
            })
            .collect::<Vec<_>>();
        json!({
            "styleSheetId": self.id,
            "cssProperties": properties,
            "shorthandEntries": [],
            "cssText": self.text[rule.body_start..rule.body_end].trim(),
            "range": self.range(rule.body_start, rule.body_end),
        })
    }
}

impl Stylesheets<'_> {
    pub(super) fn computed_style(&self, node: &Node) -> Vec<Value> {
        let mut properties = Vec::<(String, String)>::new();
        for sheet in self.all() {
            for rule in CssParser::rules(&sheet.text) {
                if self.matching_selector_indexes(node, &rule).is_empty() {
                    continue;
                }
                for declaration in rule.declarations {
                    Self::set_property(&mut properties, declaration.name, declaration.value);
                }
            }
        }
        for (name, value) in Self::inline_declarations(node) {
            Self::set_property(&mut properties, name, value);
        }
        let layout = node.final_layout();
        let styles = node.primary_styles();
        let layout_properties = [
            (
                "display",
                styles
                    .as_ref()
                    .map(|styles| format!("{:?}", styles.clone_display()).to_ascii_lowercase())
                    .unwrap_or_default(),
            ),
            (
                "position",
                styles
                    .as_ref()
                    .map(|styles| format!("{:?}", styles.clone_position()).to_ascii_lowercase())
                    .unwrap_or_default(),
            ),
            ("width", format!("{}px", layout.content_box_width())),
            ("height", format!("{}px", layout.content_box_height())),
            ("margin-top", format!("{}px", layout.margin.top)),
            ("margin-right", format!("{}px", layout.margin.right)),
            ("margin-bottom", format!("{}px", layout.margin.bottom)),
            ("margin-left", format!("{}px", layout.margin.left)),
            ("padding-top", format!("{}px", layout.padding.top)),
            ("padding-right", format!("{}px", layout.padding.right)),
            ("padding-bottom", format!("{}px", layout.padding.bottom)),
            ("padding-left", format!("{}px", layout.padding.left)),
            ("border-top-width", format!("{}px", layout.border.top)),
            ("border-right-width", format!("{}px", layout.border.right)),
            ("border-bottom-width", format!("{}px", layout.border.bottom)),
            ("border-left-width", format!("{}px", layout.border.left)),
        ];
        for (name, value) in layout_properties {
            Self::set_property(&mut properties, name.into(), value);
        }
        properties
            .into_iter()
            .map(|(name, value)| json!({"name": name, "value": value}))
            .collect()
    }

    fn set_property(properties: &mut Vec<(String, String)>, name: String, value: String) {
        if let Some(property) = properties
            .iter_mut()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(&name))
        {
            property.1 = value;
        } else {
            properties.push((name, value));
        }
    }
}
