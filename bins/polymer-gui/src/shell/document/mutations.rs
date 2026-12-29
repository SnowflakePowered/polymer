use super::css::CssParser;
use super::image::ImageWidget;
use super::liquid_glass::LiquidGlassWidget;
use super::media::VideoWidget;
use super::model_viewer::ModelViewerWidget;
use super::scrolling::Scroller;
use super::tracked_surface::TrackedSurfaceWidget;
use super::{DomTreeExt, ShellDocument};
use crate::shell::runtime::deno::{ScrollBehavior, ScrollCommand};
use blitz_dom::node::NodeData;
use blitz_dom::node::Widget;
use blitz_dom::{LocalName, NodeId, QualName, local_name, ns};
use std::collections::HashMap;
use style::selector_parser::RestyleDamage;

impl ShellDocument {
    fn mark_structure_changed(&mut self) {
        self.dom_structure_revision = self.dom_structure_revision.wrapping_add(1);
        self.mark_changed();
    }

    fn exists(&self, nodes: &[NodeId]) -> bool {
        nodes
            .iter()
            .all(|node| self.document.as_ref().get_node(*node).is_some())
    }

    fn attach_custom_widgets(&mut self, root: NodeId) {
        let mut widgets: Vec<(NodeId, Box<dyn Widget>)> = Vec::new();
        let mut images = Vec::new();
        let mut media = Vec::new();
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            let Some(node) = self.document.as_ref().get_node(id) else {
                continue;
            };
            pending.extend(node.children.iter().copied());
            let Some(element) = node.element_data() else {
                continue;
            };
            if element.custom_widget_data().is_none()
                && let Some(widget) = TrackedSurfaceWidget::for_element(element)
            {
                widgets.push((id, Box::new(widget)));
            } else if element.custom_widget_data().is_none()
                && &*element.name.local == ModelViewerWidget::TAG
            {
                let mut widget = ModelViewerWidget::new(self.model_loader.clone());
                for attribute in element.attrs() {
                    widget.attribute_changed(&attribute.name.local, None, Some(&attribute.value));
                }
                widgets.push((id, Box::new(widget)));
            } else if element.custom_widget_data().is_none()
                && &*element.name.local == LiquidGlassWidget::TAG
            {
                widgets.push((id, Box::new(LiquidGlassWidget::default())));
            } else if element.custom_widget_data().is_none()
                && element.name.local == local_name!("video")
            {
                let widget = VideoWidget::new(id, element, self.shaders.slot(id));
                widgets.push((id, Box::new(widget)));
            }
            if element.name.local == local_name!("img") {
                images.push(id);
            } else if (element.name.local == local_name!("audio")
                || element.name.local == local_name!("video"))
                && !self.media.contains(id)
            {
                media.push(id);
            }
        }
        for (node, widget) in widgets {
            self.document.as_mut().set_custom_widget(node, widget);
        }
        for node in images {
            let slot = self.shaders.slot(node);
            ImageWidget::attach(self.document.as_mut(), &self.image_loader, node, slot);
        }
        for node in media {
            self.load_media(node);
        }
    }

    pub(crate) fn create_element(&mut self, tag: &str, namespace: Option<&str>) -> NodeId {
        let namespace = match namespace {
            Some("http://www.w3.org/2000/svg") => ns!(svg),
            _ => ns!(html),
        };
        let node = self.document.as_mut().mutate().create_element(
            QualName::new(None, namespace, LocalName::from(tag)),
            Vec::new(),
        );
        self.attach_custom_widgets(node);
        node
    }

    pub(crate) fn create_text(&mut self, text: &str) -> NodeId {
        self.document.as_mut().mutate().create_text_node(text)
    }

    pub(crate) fn create_comment(&mut self, text: &str) -> NodeId {
        self.document.as_mut().mutate().create_comment_node(text)
    }

    pub(crate) fn create_fragment(&mut self) -> NodeId {
        self.create_element("#document-fragment", None)
    }

    pub(crate) fn template_content(&mut self, template: NodeId) -> Option<NodeId> {
        self.exists(&[template])
            .then(|| self.document.as_mut().mutate().template_contents(template))
    }

    pub(crate) fn clone_node(&mut self, node: NodeId, deep: bool) -> Option<NodeId> {
        let document = self.document.as_mut();
        let clone = match (&document.get_node(node)?.data, deep) {
            (_, true) => document.deep_clone_node(node),
            (NodeData::Element(element), false) => {
                let (name, attributes) = (element.name.clone(), element.attrs().to_vec());
                document.mutate().create_element(name, attributes)
            }
            (NodeData::Text(text), false) => {
                let text = text.content.clone();
                document.mutate().create_text_node(&text)
            }
            (NodeData::Comment { contents }, false) => {
                let contents = contents.clone();
                document.mutate().create_comment_node(&contents)
            }
            _ => return None,
        };
        self.attach_custom_widgets(clone);
        Some(clone)
    }

    /// Rebuilds `root` and its subtree from `source` in this document and drops
    /// it from `source`, recording each node's old and new script ids.
    pub(crate) fn adopt_from(
        &mut self,
        source: &mut ShellDocument,
        root: NodeId,
        moved: &mut Vec<f64>,
    ) {
        let mut pending = vec![(root, None)];
        while let Some((id, parent)) = pending.pop() {
            let Some(node) = source.document.as_ref().get_node(id) else {
                continue;
            };
            let mut mutator = self.document.as_mut().mutate();
            let copy = match &node.data {
                NodeData::Element(element) => {
                    mutator.create_element(element.name.clone(), element.attrs().to_vec())
                }
                NodeData::Text(text) => mutator.create_text_node(&text.content),
                NodeData::Comment { contents } => mutator.create_comment_node(contents),
                _ => continue,
            };
            if let Some(parent) = parent {
                mutator.append_children(parent, &[copy]);
            }
            drop(mutator);
            moved.extend([source.script_id(id) as f64, self.script_id(copy) as f64]);
            pending.extend(node.children.iter().rev().map(|child| (*child, Some(copy))));
        }
        let Some(&copy) = moved.get(1) else {
            return;
        };
        self.attach_custom_widgets(Self::local_node(copy as u64));
        let parent = source
            .document
            .as_ref()
            .get_node(root)
            .and_then(|node| node.parent);
        if let Some(parent) = parent {
            source.remove_child(parent, root);
        }
        source.detach_media(root);
        source.detach_shaders(root, true);
        source.document.as_mut().mutate().remove_and_drop_node(root);
        if parent.is_some() {
            source.mark_structure_changed();
        }
    }

    pub(crate) fn set_inner_html(&mut self, node: NodeId, html: &str) {
        if !self.exists(&[node]) {
            return;
        }
        self.detach_media(node);
        self.detach_shaders(node, false);
        self.document.as_mut().mutate().set_inner_html(node, html);
        self.attach_custom_widgets(node);
        self.mark_structure_changed();
    }

    pub(crate) fn append_child(&mut self, parent: NodeId, child: NodeId) {
        if !self.exists(&[parent, child]) {
            return;
        }
        self.document
            .as_mut()
            .mutate()
            .append_children(parent, &[child]);
        self.attach_custom_widgets(child);
        self.mark_structure_changed();
    }

    pub(crate) fn insert_before(&mut self, parent: NodeId, child: NodeId, before: NodeId) {
        if child == before
            || !self.exists(&[parent, child, before])
            || self
                .document
                .as_ref()
                .get_node(before)
                .and_then(|node| node.parent)
                != Some(parent)
        {
            return;
        }
        self.document
            .as_mut()
            .mutate()
            .insert_nodes_before(before, &[child]);
        self.attach_custom_widgets(child);
        self.mark_structure_changed();
    }

    pub(crate) fn release_detached(&mut self, id: NodeId) {
        let document = self.document.as_mut();
        let Some(node) = document.get_node(id) else {
            return;
        };
        if node.parent.is_none() && !matches!(node.data, NodeData::Document(_)) {
            document.mutate().remove_and_drop_node(id);
        }
    }

    pub(crate) fn remove_child(&mut self, parent: NodeId, child: NodeId) {
        self.detach_media(child);
        if self
            .document
            .as_ref()
            .get_node(child)
            .and_then(|node| node.parent)
            != Some(parent)
        {
            return;
        }
        self.detach_shaders(child, true);
        let document = self.document.as_mut();
        if let Some(focused) = document.get_focussed_node_id()
            && document.is_descendant(focused, child, true)
        {
            document.clear_focus();
        }
        let containers = hoisted_layout_containers(document, child);
        let mut mutator = document.mutate();
        mutator.remove_node(child);
        for container in containers {
            if let Some(node) = mutator.doc.get_node_mut(container) {
                node.insert_damage(RestyleDamage::from_bits_retain(u16::MAX));
                node.mark_ancestors_dirty();
            }
        }
        drop(mutator);
        self.mark_structure_changed();
    }

    pub(crate) fn replace_children(&mut self, parent: NodeId, children: &[NodeId]) {
        if !self.exists(&[parent]) || !self.exists(children) {
            return;
        }
        let current = self
            .document
            .as_ref()
            .get_node(parent)
            .map(|node| node.children.clone())
            .unwrap_or_default();
        for child in current
            .into_iter()
            .filter(|child| !children.contains(child))
        {
            self.remove_child(parent, child);
        }
        self.document
            .as_mut()
            .mutate()
            .append_children(parent, children);
        for &child in children {
            self.attach_custom_widgets(child);
        }
        self.mark_structure_changed();
    }

    pub(crate) fn set_text(&mut self, node: NodeId, text: &str) {
        if !self.exists(&[node]) {
            return;
        }
        self.document.as_mut().mutate().set_node_text(node, text);
        self.mark_changed();
    }

    fn attribute(&self, node: NodeId, name: &LocalName) -> Option<String> {
        self.document
            .as_ref()
            .get_node(node)
            .and_then(blitz_dom::Node::element_data)
            .and_then(|element| element.attr(name.clone()))
            .map(str::to_owned)
    }

    fn attribute_changed(
        &mut self,
        name: &LocalName,
        previous: Option<&str>,
        current: Option<&str>,
    ) {
        self.dirty = true;
        self.needs_resolve = true;
        self.needs_geometry_sync |=
            name != "style" || style_change_requires_geometry(previous, current);
    }

    pub(crate) fn style_property(
        &mut self,
        node: NodeId,
        name: &str,
        value: &str,
        text: Option<&str>,
    ) {
        let document = self.document.as_mut();
        let Some(element) = document
            .get_node_mut(node)
            .and_then(|node| node.element_data_mut())
        else {
            return;
        };
        if let Some(text) = text {
            element
                .attrs
                .set(QualName::new(None, ns!(), local_name!("style")), text);
        }
        if value.is_empty() {
            document.mutate().remove_style_property(node, name);
        } else {
            document.mutate().set_style_property(node, name, value);
        }
        self.dirty = true;
        self.needs_resolve = true;
        self.needs_geometry_sync |= !matches!(
            name,
            "transform" | "transform-origin" | "opacity" | "will-change"
        );
    }

    pub(crate) fn set_attribute(&mut self, node: NodeId, name: &str, value: &str) {
        let name = LocalName::from(name);
        let previous = self.attribute(node, &name);
        let is_element = self
            .document
            .as_ref()
            .get_node(node)
            .is_some_and(|node| node.element_data().is_some());
        if !is_element || previous.as_deref() == Some(value) {
            return;
        }
        // HTML attributes are in the null namespace. Using the HTML element
        // namespace here creates a second attribute instead of replacing one
        // parsed from markup.
        self.document.as_mut().mutate().set_attribute(
            node,
            QualName::new(None, ns!(), name.clone()),
            value,
        );
        if ImageWidget::is_trigger(&name) {
            let slot = self.shaders.slot(node);
            ImageWidget::attach(self.document.as_mut(), &self.image_loader, node, slot);
        }
        self.media_attribute_changed(node, &name);
        self.attribute_changed(&name, previous.as_deref(), Some(value));
    }

    pub(crate) fn remove_attribute(&mut self, node: NodeId, name: &str) {
        let name = LocalName::from(name);
        let Some(previous) = self.attribute(node, &name) else {
            return;
        };
        self.document
            .as_mut()
            .mutate()
            .clear_attribute(node, QualName::new(None, ns!(), name.clone()));
        self.media_attribute_changed(node, &name);
        self.attribute_changed(&name, Some(&previous), None);
    }

    pub(crate) fn focus(&mut self, node: NodeId) -> bool {
        let document = self.document.as_mut();
        let connected = document
            .get_node(node)
            .is_some_and(|node| node.flags.is_in_document());
        if !connected || !document.set_focus_to(node) {
            return false;
        }
        self.mark_changed();
        true
    }

    pub(crate) fn scroll(&mut self, node: NodeId, command: ScrollCommand) {
        let immediate = matches!(
            command,
            ScrollCommand::To { behavior, .. } | ScrollCommand::By { behavior, .. }
                if !matches!(behavior, ScrollBehavior::Smooth)
        ) && self
            .document
            .as_ref()
            .get_node(node)
            .is_some_and(|node| node.has_boxes());
        if immediate {
            self.scroll_animating |= command.animates();
            Scroller::apply(self.document.as_mut(), node, command);
        } else {
            self.pending_scrolls.push((node, command));
        }
        self.mark_changed();
    }

    pub(super) fn apply_pending_scrolls(&mut self) {
        for (node, command) in std::mem::take(&mut self.pending_scrolls) {
            self.scroll_animating |= command.animates();
            self.needs_geometry_sync = true;
            Scroller::apply(self.document.as_mut(), node, command);
        }
    }
}

/// Returns whether an inline-style edit can alter layout geometry. CSS
/// transforms and opacity affect paint/compositing only; all other changed
/// declarations remain conservative because custom properties and uncommon
/// properties may feed layout.
pub(super) fn style_change_requires_geometry(
    previous: Option<&str>,
    current: Option<&str>,
) -> bool {
    fn declarations(style: Option<&str>) -> HashMap<String, String> {
        CssParser::inline_declarations(style.unwrap_or_default())
            .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
            .collect()
    }

    let previous = declarations(previous);
    let current = declarations(current);
    previous
        .keys()
        .chain(current.keys())
        .filter(|name| !matches!(name.as_str(), "transform" | "transform-origin" | "opacity"))
        .any(|name| previous.get(name) != current.get(name))
}

fn hoisted_layout_containers(document: &blitz_dom::BaseDocument, root: NodeId) -> Vec<NodeId> {
    let mut subtree = std::collections::HashSet::new();
    let mut containers = Vec::new();
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        subtree.insert(id);
        if let Some(node) = document.get_node(id) {
            pending.extend(node.children.iter().copied());
        }
    }
    for id in &subtree {
        let container = document.layout_ancestors(*id).skip(1).find(|&id| {
            !matches!(
                document.get_node(id).map(|node| &node.data),
                Some(blitz_dom::node::NodeData::AnonymousBlock(_))
            )
        });
        if let Some(container) = container
            .filter(|container| !subtree.contains(container) && !containers.contains(container))
        {
            containers.push(container);
        }
    }
    containers
}
