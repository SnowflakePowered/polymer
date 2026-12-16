use crate::shell::document::DomTreeExt;
use blitz_dom::{BaseDocument, Node};
use serde_json::{Value, json};

pub(super) struct NodeGeometry<'a> {
    document: &'a BaseDocument,
    node: &'a Node,
}

impl<'a> NodeGeometry<'a> {
    pub(super) fn new(document: &'a BaseDocument, node: &'a Node) -> Self {
        Self { document, node }
    }

    pub(super) fn box_model(&self) -> Value {
        let layout = self.node.final_layout();
        let position = self.absolute_position();
        let rect = [
            position.x,
            position.y,
            layout.size.width,
            layout.size.height,
        ];
        json!({
            "content": Self::inset_quad(rect, [
                layout.border.left + layout.padding.left,
                layout.border.top + layout.padding.top,
                layout.border.right + layout.padding.right,
                layout.border.bottom + layout.padding.bottom,
            ]),
            "padding": Self::inset_quad(rect, [
                layout.border.left,
                layout.border.top,
                layout.border.right,
                layout.border.bottom,
            ]),
            "border": Self::inset_quad(rect, [0.0; 4]),
            "margin": Self::inset_quad(rect, [
                -layout.margin.left,
                -layout.margin.top,
                -layout.margin.right,
                -layout.margin.bottom,
            ]),
            "width": layout.size.width.round() as i64,
            "height": layout.size.height.round() as i64,
        })
    }

    pub(super) fn content_quad(&self) -> Vec<f32> {
        let layout = self.node.final_layout();
        let position = self.absolute_position();
        Self::inset_quad(
            [
                position.x,
                position.y,
                layout.size.width,
                layout.size.height,
            ],
            [
                layout.border.left + layout.padding.left,
                layout.border.top + layout.padding.top,
                layout.border.right + layout.padding.right,
                layout.border.bottom + layout.padding.bottom,
            ],
        )
    }

    fn inset_quad(rect: [f32; 4], inset: [f32; 4]) -> Vec<f32> {
        let x = rect[0] + inset[0];
        let y = rect[1] + inset[1];
        let width = rect[2] - inset[0] - inset[2];
        let height = rect[3] - inset[1] - inset[3];
        vec![x, y, x + width, y, x + width, y + height, x, y + height]
    }

    fn absolute_position(&self) -> blitz_dom::util::Point<f32> {
        let (mut x, mut y) = (0.0, 0.0);
        for id in self.document.layout_ancestors(self.node.id) {
            let Some(current) = self.document.get_node(id) else {
                break;
            };
            let layout = current.final_layout();
            x += layout.location.x - current.scroll_offset().x as f32;
            y += layout.location.y - current.scroll_offset().y as f32;
        }
        blitz_dom::util::Point { x, y }
    }
}
