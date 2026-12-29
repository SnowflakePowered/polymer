use std::collections::HashMap;

use blitz_dom::{BaseDocument, ElementData, Node, NodeData, NodeId, local_name};
use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use serde::Serialize;
use style::properties::{PropertyDeclarationId, PropertyId};

use super::scroll::ScrollSnapshot;
use super::state::BridgeState;
use crate::shell::document::{FailedFetches, ShellDocument, ShellDocuments};

pub(crate) trait ScriptNodeId {
    fn to_script(self, shell: &ShellDocument) -> f64;
}

impl ScriptNodeId for NodeId {
    fn to_script(self, shell: &ShellDocument) -> f64 {
        shell.script_id(self) as f64
    }
}

impl ScriptNodeId for Option<NodeId> {
    fn to_script(self, shell: &ShellDocument) -> f64 {
        self.map_or(0.0, |node| node.to_script(shell))
    }
}

fn selector_error(error: impl std::fmt::Debug) -> JsErrorBox {
    JsErrorBox::new("SyntaxError", format!("invalid selector: {error:?}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct NodeInfo {
    kind: &'static str,
    parent: f64,
    tag: Option<String>,
    namespace: Option<String>,
}

#[op2]
#[serde]
pub(super) fn op_dom_node_info(state: &OpState, node: f64) -> Option<NodeInfo> {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            let node = shell.base().get_node(id)?;
            let (kind, element) = match &node.data {
                NodeData::Document(_) => ("document", None),
                NodeData::Element(element) if &*element.name.local == "#document-fragment" => {
                    ("fragment", None)
                }
                NodeData::Element(element) => ("element", Some(element)),
                NodeData::Text(_) => ("text", None),
                NodeData::Comment { .. } => ("comment", None),
                _ => return None,
            };
            Some(NodeInfo {
                kind,
                parent: node.parent.to_script(shell),
                tag: element.map(|element| element.name.local.to_string()),
                namespace: element.map(|element| element.name.ns.to_string()),
            })
        })
        .flatten()
}

#[op2(fast)]
pub(super) fn op_dom_relative(state: &OpState, node: f64, relation: u32) -> f64 {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            let base = shell.base();
            let Some(node) = base.get_node(id) else {
                return 0.0;
            };
            let sibling = |offset: isize| {
                let siblings = &base.get_node(node.parent?)?.children;
                let index = siblings.iter().position(|child| *child == id)?;
                siblings.get(index.checked_add_signed(offset)?).copied()
            };
            match relation {
                0 => node.parent,
                1 => node.children.first().copied(),
                2 => node.children.last().copied(),
                3 => sibling(1),
                4 => sibling(-1),
                _ => None,
            }
            .to_script(shell)
        })
        .unwrap_or(0.0)
}

#[op2]
#[serde]
pub(super) fn op_dom_children(state: &OpState, node: f64) -> Vec<f64> {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            shell
                .base()
                .get_node(id)
                .map(|node| {
                    node.children
                        .iter()
                        .map(|child| child.to_script(shell))
                        .collect()
                })
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

#[op2]
#[string]
pub(super) fn op_dom_text(state: &OpState, node: f64) -> String {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            match shell.base().get_node(id).map(|node| &node.data) {
                Some(NodeData::Text(text)) => text.content.clone(),
                Some(NodeData::Comment { contents }) => contents.clone(),
                _ => String::new(),
            }
        })
        .unwrap_or_default()
}

#[op2]
#[string]
pub(super) fn op_dom_text_content(state: &OpState, node: f64) -> String {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            shell
                .base()
                .get_node(id)
                .map(Node::text_content)
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

#[op2(fast)]
pub(super) fn op_dom_is_connected(state: &OpState, node: f64) -> bool {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            shell
                .base()
                .get_node(id)
                .is_some_and(|node| node.flags.is_in_document())
        })
        .unwrap_or(false)
}

#[op2]
#[serde]
pub(super) fn op_dom_attributes(state: &OpState, node: f64) -> Vec<(String, String)> {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            shell
                .base()
                .get_node(id)
                .and_then(Node::element_data)
                .map(|element| {
                    element
                        .attrs()
                        .iter()
                        .map(|attribute| {
                            (
                                attribute.name.local.to_string(),
                                attribute.value.to_string(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

#[op2]
#[string]
pub(super) fn op_dom_get_attribute(
    state: &OpState,
    node: f64,
    #[string] name: String,
) -> Option<String> {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            shell
                .base()
                .get_node(id)
                .and_then(Node::element_data)
                .and_then(|element| element.attr(blitz_dom::LocalName::from(name)))
                .map(str::to_owned)
        })
        .flatten()
}

#[derive(Default, Serialize)]
pub(super) struct CssDiscovery {
    targets: Vec<f64>,
    events: Vec<(String, f64, serde_json::Value)>,
}

#[op2]
#[serde]
pub(super) fn op_dom_css_discovery(state: &OpState, scope: f64, subtree: bool) -> CssDiscovery {
    state
        .borrow::<ShellDocuments>()
        .with_node_mut(scope, |shell, id| {
            let (targets, events) = shell.css_targets(id, subtree);
            let events = events
                .iter()
                .map(|event| {
                    let (_, init) = crate::shell::runtime::events::event_init(&event.data);
                    (event.name().to_owned(), event.target.to_script(shell), init)
                })
                .collect();
            CssDiscovery { targets, events }
        })
        .unwrap_or_default()
}

#[op2]
#[serde]
pub(super) fn op_dom_css_keyframes(
    state: &OpState,
    node: f64,
    #[string] name: &str,
) -> Vec<(f32, String)> {
    use style::stylesheets::{
        CssRule, Origin, StylesheetInDocument,
        keyframes_rule::{KeyframesAnimation, KeyframesStepValue},
    };

    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, _| {
            let doc = shell.base();
            let guard = doc.guard().read();
            let stylist = doc.stylist();
            let origin = Origin::Author;
            let media = stylist
                .cascade_data()
                .borrow_for_origin(origin)
                .custom_media_map();
            let name = style::Atom::from(name);
            let rule = (0..stylist.sheet_count(origin)).rev().find_map(|index| {
                let sheet = stylist.sheet_at(origin, index)?;
                if !sheet.enabled()
                    || !sheet.is_effective_for_device(stylist.device(), media, &guard)
                {
                    return None;
                }
                sheet
                    .contents(&guard)
                    .effective_rules(stylist.device(), media, &guard)
                    .filter_map(|rule| match rule {
                        CssRule::Keyframes(rule) => Some(rule.read_with(&guard)),
                        _ => None,
                    })
                    .filter(|rule| rule.name.as_atom() == &name)
                    .last()
            })?;
            let animation = KeyframesAnimation::from_keyframes(
                &rule.keyframes,
                rule.vendor_prefix.clone(),
                &guard,
            );
            Some(
                animation
                    .steps
                    .into_iter()
                    .filter_map(|step| {
                        let KeyframesStepValue::Declarations { block } = step.value else {
                            return None;
                        };
                        let mut text = String::new();
                        block.read_with(&guard).to_css(&mut text).ok()?;
                        Some((step.start_offset.percentage.0, text))
                    })
                    .collect(),
            )
        })
        .flatten()
        .unwrap_or_default()
}

#[op2]
pub(super) fn op_dom_playback(
    state: &OpState,
    node: f64,
    id: u32,
    #[serde] playback: Option<crate::shell::document::Playback>,
) -> bool {
    state
        .borrow::<ShellDocuments>()
        .with_node_mut(node, |shell, node| {
            shell.animations.schedule(node, id, playback)
        })
        .unwrap_or(false)
}

#[op2]
#[string]
pub(super) fn op_dom_computed_style(
    state: &OpState,
    node: f64,
    #[string] name: String,
    #[string] pseudo: &str,
    underlying: bool,
) -> Option<String> {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            let doc = shell.base();
            let id = match pseudo {
                "::before" => doc.get_node(id)?.before()?,
                "::after" => doc.get_node(id)?.after()?,
                "" => id,
                _ => return None,
            };
            if !underlying && let Some(value) = shell.animated_value(id, &name) {
                return Some(value);
            }
            let styles = doc.get_node(id)?.primary_styles()?;
            let property = PropertyId::parse_enabled_for_all_content(&name).ok()?;
            if underlying {
                use style::rule_tree::CascadeOrigin;
                let guard = doc.guard().read();
                return styles
                    .rules
                    .as_ref()?
                    .self_and_ancestors()
                    .filter(|rule| rule.cascade_level().origin() != CascadeOrigin::Transitions)
                    .find_map(|rule| {
                        let mut text = String::new();
                        rule.style_source()?
                            .read(&guard)
                            .property_value_to_css(&property, &mut text)
                            .ok()?;
                        (!text.is_empty()).then_some(text)
                    });
            }
            let declaration = match &property {
                PropertyId::Custom(name) => PropertyDeclarationId::Custom(name),
                PropertyId::NonCustom(_) => {
                    PropertyDeclarationId::Longhand(property.longhand_id()?)
                }
            };
            Some(styles.computed_value_to_string(declaration))
        })
        .flatten()
}

#[op2]
#[serde]
pub(super) fn op_dom_query(
    state: &OpState,
    scope: f64,
    #[string] selector: String,
    all: bool,
) -> Result<Vec<f64>, JsErrorBox> {
    state
        .borrow::<ShellDocuments>()
        .with_node(scope, |shell, scope| {
            let base = shell.base();
            if base.get_node(scope).is_none() {
                return Ok(Vec::new());
            }
            let nodes = if all {
                base.query_selector_all_in(scope, &selector)
                    .map_err(selector_error)?
                    .into_iter()
                    .collect()
            } else {
                base.query_selector_in(scope, &selector)
                    .map_err(selector_error)?
                    .into_iter()
                    .collect::<Vec<_>>()
            };
            Ok(nodes
                .into_iter()
                .map(|node| node.to_script(shell))
                .collect())
        })
        .unwrap_or_else(|| Ok(Vec::new()))
}

#[op2(fast)]
pub(super) fn op_dom_matches(
    state: &OpState,
    node: f64,
    #[string] selector: &str,
) -> Result<bool, JsErrorBox> {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, node| {
            if shell.base().get_node(node).is_none() {
                return Ok(false);
            }
            shell
                .base()
                .matches_selector(node, selector)
                .map_err(selector_error)
        })
        .unwrap_or(Ok(false))
}

#[op2(fast)]
pub(super) fn op_dom_closest(
    state: &OpState,
    node: f64,
    #[string] selector: &str,
) -> Result<f64, JsErrorBox> {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, node| {
            if shell.base().get_node(node).is_none() {
                return Ok(0.0);
            }
            Ok(shell
                .base()
                .closest(node, selector)
                .map_err(selector_error)?
                .to_script(shell))
        })
        .unwrap_or(Ok(0.0))
}

#[op2(fast)]
pub(super) fn op_dom_element_by_id(state: &OpState, #[string] id: &str, slot: u32) -> f64 {
    state
        .borrow::<ShellDocuments>()
        .with_slot(slot, |shell| {
            shell.base().get_element_by_id(id).to_script(shell)
        })
        .unwrap_or(0.0)
}

#[op2(fast)]
pub(super) fn op_dom_focused(state: &OpState, slot: u32) -> f64 {
    state
        .borrow::<ShellDocuments>()
        .with_slot(slot, |shell| {
            shell.base().get_focussed_node_id().to_script(shell)
        })
        .unwrap_or(0.0)
}

#[op2(fast)]
pub(super) fn op_dom_element_from_point(state: &OpState, slot: u32, x: f32, y: f32) -> f64 {
    state
        .borrow::<ShellDocuments>()
        .with_slot(slot, |shell| {
            let (width, height) = shell.logical_size();
            if !(0.0..width as f32).contains(&x) || !(0.0..height as f32).contains(&y) {
                return 0.0;
            }
            shell.hit_test(x, y).map(|hit| hit.node_id).to_script(shell)
        })
        .unwrap_or(0.0)
}

#[op2]
#[serde]
pub(super) fn op_dom_rect(state: &OpState, node: f64) -> Vec<f32> {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            shell
                .base()
                .get_node(id)
                .filter(|node| node.is_element())
                .map_or(vec![0.0; 4], |node| {
                    let rect = shell.client_rect(node);
                    vec![
                        rect.x0 as f32,
                        rect.y0 as f32,
                        rect.width() as f32,
                        rect.height() as f32,
                    ]
                })
        })
        .unwrap_or_else(|| vec![0.0; 4])
}

#[op2]
#[serde]
pub(super) fn op_dom_view_rect(state: &OpState, node: f64, source: f64) -> Option<[f32; 4]> {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            let doc = shell.base();
            let mut current = doc.get_node(id)?;
            if !current.has_boxes() {
                return None;
            }
            let size = current.final_layout().size;
            let mut rect = [0., 0., size.width, size.height];
            while current.id.to_script(shell) != source {
                let offset = current.final_layout().location;
                rect[0] += offset.x;
                rect[1] += offset.y;
                current = doc.get_node(current.layout_parent.get().or(current.parent)?)?;
                if current.id.to_script(shell) != source {
                    rect[0] -= current.scroll_offset().x as f32;
                    rect[1] -= current.scroll_offset().y as f32;
                }
            }
            Some(rect)
        })
        .flatten()
}

#[op2]
#[serde]
pub(super) fn op_dom_scroll_metrics(state: &OpState, node: f64) -> ScrollSnapshot {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            let base = shell.base();
            base.get_node(id)
                .map(|node| ScrollSnapshot::from_node(base, node))
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

#[op2]
#[serde]
pub(super) fn op_dom_image_size(state: &OpState, node: f64) -> Vec<f32> {
    state
        .borrow::<ShellDocuments>()
        .with_node(node, |shell, id| {
            shell.base().get_node(id).map_or(vec![0.0; 2], |node| {
                LayoutSnapshot::image_size(node).to_vec()
            })
        })
        .unwrap_or_else(|| vec![0.0; 2])
}

#[op2]
pub(super) fn op_dom_replace_children(state: &OpState, parent: f64, #[serde] children: Vec<f64>) {
    state
        .borrow::<ShellDocuments>()
        .with_node_mut(parent, |shell, parent| {
            let children: Vec<NodeId> = children
                .into_iter()
                .filter_map(|child| shell.own_node(child))
                .collect();
            shell.replace_children(parent, &children);
        });
}

/// Moves a subtree into the document of `slot`, returning each moved node's
/// old and new script ids so wrappers keep their identity.
#[op2]
#[serde]
pub(super) fn op_dom_adopt(state: &OpState, node: f64, slot: u32) -> Vec<f64> {
    let (Some((source, id)), Some(target)) = (
        state.borrow::<ShellDocuments>().node(node),
        state.borrow::<ShellDocuments>().get(slot as u8),
    ) else {
        return Vec::new();
    };
    if source.slot() == target.slot() {
        return Vec::new();
    }
    let mut moved = Vec::new();
    let mut source = source.0.borrow_mut();
    let mut target = target.0.borrow_mut();
    target.adopt_from(&mut source, id, &mut moved);
    moved
}

macro_rules! create_ops {
    ($(fn $name:ident($($(#[$attr:ident])? $arg:ident: $(&$borrowed:ident)? $($owned:ident)?),*) => |$shell:ident| $body:expr;)*) => {
        $(
            #[op2(fast)]
            pub(super) fn $name(state: &OpState, $($(#[$attr])? $arg: $(&$borrowed)? $($owned)?,)* slot: u32) -> f64 {
                let Some(document) = state.borrow::<ShellDocuments>().get(slot as u8) else {
                    return 0.0;
                };
                let mut $shell = document.0.borrow_mut();
                let node = $body;
                node.to_script(&$shell)
            }
        )*
    };
}

#[op2(fast)]
pub(super) fn op_dom_clear_image_mip_chains(state: &OpState) {
    for document in state.borrow::<ShellDocuments>().all() {
        document.0.borrow_mut().clear_image_mip_chains();
    }
}

create_ops! {
    fn op_dom_create_element(#[string] tag: &str, #[string] namespace: &str) =>
        |shell| shell.create_element(tag, Some(namespace));
    fn op_dom_create_text(#[string] text: &str) => |shell| shell.create_text(text);
    fn op_dom_create_comment(#[string] text: &str) => |shell| shell.create_comment(text);
    fn op_dom_create_fragment() => |shell| shell.create_fragment();
}

shell_ops! {
    fn op_dom_release_detached(node: f64) =>
        |shell, id| shell.release_detached(id);
    fn op_dom_template_content(node: f64) -> f64 =>
        |shell, id| { let content = shell.template_content(id); content.to_script(shell) };
    fn op_dom_clone(node: f64, deep: bool) -> f64 =>
        |shell, id| { let clone = shell.clone_node(id, deep); clone.to_script(shell) };
    fn op_dom_set_inner_html(node: f64, #[string] html: &str) =>
        |shell, id| shell.set_inner_html(id, html);
    fn op_dom_append_child(parent: f64, child: f64) => |shell, id| {
        if let Some(child) = shell.own_node(child) {
            shell.append_child(id, child);
        }
    };
    fn op_dom_insert_before(parent: f64, child: f64, before: f64) => |shell, id| {
        if let (Some(child), Some(before)) = (shell.own_node(child), shell.own_node(before)) {
            shell.insert_before(id, child, before);
        }
    };
    fn op_dom_remove_child(parent: f64, child: f64) => |shell, id| {
        if let Some(child) = shell.own_node(child) {
            shell.remove_child(id, child);
        }
    };
    fn op_dom_set_text(node: f64, #[string] text: &str) =>
        |shell, id| shell.set_text(id, text);
    fn op_dom_set_attribute(node: f64, #[string] name: &str, #[string] value: &str) =>
        |shell, id| shell.set_attribute(id, name, value);
    fn op_dom_style_property(node: f64, #[string] name: &str, #[string] value: &str, #[string] text: &str) =>
        |shell, id| shell.style_property(id, name, value, Some(text));
    fn op_dom_sample(node: f64, id: u32, progress: f64) =>
        |shell, _node| shell.animations.sample(id, progress);
    fn op_dom_animation(node: f64, #[string] animation: &str, #[string] will_change: &str, #[string] opacity: &str, #[string] transform: &str) =>
        |shell, id| {
            if animation != "-" { shell.style_property(id, "animation", animation, None); }
            shell.style_property(id, "will-change", will_change, None);
            if opacity != "-" { shell.style_property(id, "opacity", opacity, None); }
            if transform != "-" { shell.style_property(id, "transform", transform, None); }
        };
    fn op_dom_remove_attribute(node: f64, #[string] name: &str) =>
        |shell, id| shell.remove_attribute(id, name);
    fn op_dom_focus(node: f64) -> bool => |shell, id| shell.focus(id);
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LayoutSnapshot {
    slot: u8,
    width: u32,
    height: u32,
    device_pixel_ratio: f32,
    #[serde(skip)]
    moved: bool,
    resized: Vec<f64>,
    scrolled: Vec<f64>,
    images: Vec<f64>,
    failed_images: Vec<f64>,
}

pub(super) type LayoutCache = HashMap<NodeId, ([f32; 6], u64, ScrollSnapshot)>;

impl LayoutSnapshot {
    fn image_size(node: &Node) -> [f32; 2] {
        let NodeData::Element(element) = &node.data else {
            return [0.0; 2];
        };
        if let Some(data) = element.custom_widget_data() {
            let sizes = data.widget.intrinsic_sizes();
            return [sizes.width.unwrap_or(0.0), sizes.height.unwrap_or(0.0)];
        }
        if let Some(image) = element.raster_image_data() {
            return [image.width as f32, image.height as f32];
        }
        if let Some(image) = element.svg_data() {
            return [image.size().width(), image.size().height()];
        }
        [0.0; 2]
    }

    const FAILED_IMAGE: u64 = 1 << 63;

    fn failed_image(document: &BaseDocument, failed: &FailedFetches, element: &ElementData) -> u64 {
        let source = element
            .attr(local_name!("src"))
            .filter(|_| element.name.local == local_name!("img") && element.svg_data().is_none())
            .and_then(|source| document.base_url().join(source).ok());
        source
            .filter(|url| failed.contains(url.as_str()))
            .map_or(0, |url| {
                let mut hasher = std::hash::DefaultHasher::new();
                std::hash::Hash::hash(url.as_str(), &mut hasher);
                std::hash::Hasher::finish(&hasher) | Self::FAILED_IMAGE
            })
    }

    fn image_identity(document: &BaseDocument, failed: &FailedFetches, node: &Node) -> u64 {
        match &node.data {
            NodeData::Element(element) if element.custom_widget_data().is_some() => {
                element.attr(local_name!("src")).map_or(0, |source| {
                    let mut hasher = std::hash::DefaultHasher::new();
                    std::hash::Hash::hash(source, &mut hasher);
                    std::hash::Hasher::finish(&hasher) & !Self::FAILED_IMAGE
                })
            }
            NodeData::Element(element) => element.raster_image_data().map_or_else(
                || Self::failed_image(document, failed, element),
                |image| image.data.id(),
            ),
            _ => 0,
        }
    }

    pub(super) fn has_changes(&self) -> bool {
        self.moved
            || !self.resized.is_empty()
            || !self.scrolled.is_empty()
            || !self.images.is_empty()
            || !self.failed_images.is_empty()
    }

    pub(super) fn view_state(&self) -> (u32, u32, u32) {
        (self.width, self.height, self.device_pixel_ratio.to_bits())
    }

    pub(super) fn capture(
        document: &BaseDocument,
        failed: &FailedFetches,
        slot: u8,
        width: u32,
        height: u32,
        device_pixel_ratio: f32,
        previous: &mut LayoutCache,
    ) -> Self {
        let mut snapshot = Self {
            slot,
            width,
            height,
            device_pixel_ratio,
            ..Self::default()
        };
        let mut current = LayoutCache::new();
        for (id, node) in document.tree().iter() {
            if !node.is_element() || !node.flags.is_in_document() {
                continue;
            }
            let size = node.final_layout().size;
            let size = if node.has_boxes() {
                [size.width, size.height]
            } else {
                [0.0; 2]
            };
            let image = Self::image_size(node);
            let pos = node.final_layout().location;
            let geometry = [size[0], size[1], image[0], image[1], pos.x, pos.y];
            let scroll = ScrollSnapshot::from_node(document, node);
            let identity = Self::image_identity(document, failed, node);
            let (old_geometry, old_identity, old_scroll) =
                previous.get(&id).copied().unwrap_or_default();
            let script_id = ShellDocument::script_id_in(slot, id) as f64;
            if old_geometry[..2] != geometry[..2] {
                snapshot.resized.push(script_id);
            }
            if (old_scroll.left, old_scroll.top) != (scroll.left, scroll.top) {
                snapshot.scrolled.push(script_id);
            }
            snapshot.moved |= old_geometry[4..] != geometry[4..]
                || (
                    old_scroll.width,
                    old_scroll.height,
                    old_scroll.client_width,
                    old_scroll.client_height,
                ) != (
                    scroll.width,
                    scroll.height,
                    scroll.client_width,
                    scroll.client_height,
                );
            if old_geometry[2..4] != geometry[2..4] || old_identity != identity {
                snapshot.images.push(script_id);
            }
            if identity & Self::FAILED_IMAGE != 0 && old_identity != identity {
                snapshot.failed_images.push(script_id);
            }
            current.insert(id, (geometry, identity, scroll));
        }
        snapshot.moved |= previous.len() != current.len();
        *previous = current;
        snapshot
    }
}

#[op2]
#[serde]
pub(super) fn op_dom_take_layout(state: &mut OpState) -> Vec<LayoutSnapshot> {
    std::mem::take(&mut state.borrow_mut::<BridgeState>().layout)
        .into_values()
        .collect()
}
