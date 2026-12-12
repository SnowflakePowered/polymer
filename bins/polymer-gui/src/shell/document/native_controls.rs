use super::{ShellDocument, scaled_rect};
use blitz_dom::{LocalName, Node, NodeId};
use crate::shell::protocol::{ShellEvent, ShellOutbox};
use polymer_composition::NativeControl;
use std::sync::{Arc, Mutex};

const MARKER: &str = "data-native-liquid-glass";

impl ShellDocument {
    /// `node`'s border box in viewport CSS pixels, as `getBoundingClientRect`
    /// reports it.
    pub(crate) fn client_rect(&self, node: &Node) -> kurbo::Rect {
        let document = self.document.as_ref();
        if !node.has_boxes() {
            return kurbo::Rect::ZERO;
        }
        let size = node.final_layout().size;
        let mut rect = kurbo::Rect::new(0.0, 0.0, f64::from(size.width), f64::from(size.height));
        let mut current = node;
        loop {
            let location = current.final_layout().location;
            let transform = current.transform().as_deref().copied().unwrap_or(kurbo::Affine::IDENTITY);
            rect = (kurbo::Affine::translate((f64::from(location.x), f64::from(location.y))) * transform)
                .transform_rect_bbox(rect);
            let Some(parent) = current.layout_parent.get().and_then(|parent| document.get_node(parent)) else {
                break;
            };
            current = parent;
            let offset = current.scroll_offset();
            rect = rect - kurbo::Vec2::new(offset.x, offset.y);
        }
        let scroll = document.viewport_scroll();
        rect - kurbo::Vec2::new(scroll.x, scroll.y)
    }

    /// Opens the menu a press on `node` asks for, when it lies in an enabled
    /// `<select>` marked for a native control, once its option icons arrive.
    pub(crate) fn open_native_menu(&self, node: NodeId) {
        let document = self.document.as_ref();
        let marker = LocalName::from(MARKER);
        let Some(select) = std::iter::successors(document.get_node(node), |node| {
            node.parent.and_then(|parent| document.get_node(parent))
        })
        .find(|node| {
            node.element_data().is_some_and(|element| {
                &*element.name.local == "select" && element.attr(marker.clone()).is_some()
            })
        }) else {
            return;
        };
        let Some(element) = select.element_data() else {
            return;
        };
        if element.attr(LocalName::from("disabled")).is_some() {
            return;
        }
        let options = self.options(select);
        let current = element
            .attr(LocalName::from("data-value"))
            .or_else(|| element.attr(LocalName::from("value")));
        let selected = options
            .iter()
            .position(|option| Some(option.value.as_str()) == current)
            .or_else(|| options.iter().position(|option| option.selected));
        let icons: Vec<_> = options.iter().map(|option| option.icon.clone()).collect();
        let menu = Arc::new(Mutex::new(PendingMenu {
            control: Some(NativeControl {
                window: self.slot,
                node: self.script_id(select.id),
                bounds: scaled_rect(self.client_rect(select), f64::from(self.scale_factor)),
                icons: vec![None; options.len()],
                items: options.into_iter().map(|option| option.label).collect(),
                selected,
            }),
            outbox: self.outbox.clone(),
        }));
        for (index, icon) in icons.into_iter().enumerate() {
            let Some(icon) = icon else {
                continue;
            };
            let arrival = IconArrival { menu: menu.clone(), index };
            self.image_loader
                .request(&icon, move |bytes| arrival.deliver(bytes.as_ref().into()));
        }
    }

    fn options(&self, select: &Node) -> Vec<MenuOption> {
        let document = self.document.as_ref();
        select
            .children
            .iter()
            .filter_map(|child| document.get_node(*child))
            .filter_map(|child| {
                let element = child.element_data()?;
                (&*element.name.local == "option").then(|| {
                    let label = child.text_content().trim().to_owned();
                    MenuOption {
                        value: element.attr(LocalName::from("value")).map_or_else(|| label.clone(), str::to_owned),
                        icon: element.attr(LocalName::from("data-icon")).filter(|icon| !icon.is_empty()).map(str::to_owned),
                        selected: element.attr(LocalName::from("selected")).is_some(),
                        label,
                    }
                })
            })
            .collect()
    }

    /// The value of option `index` of the `<select>` a native control stands for.
    pub(crate) fn native_option_value(&self, node: NodeId, index: usize) -> Option<String> {
        let select = self.document.as_ref().get_node(node)?;
        self.options(select).into_iter().nth(index).map(|option| option.value)
    }
}

struct MenuOption {
    value: String,
    label: String,
    icon: Option<String>,
    selected: bool,
}

struct PendingMenu {
    control: Option<NativeControl>,
    outbox: ShellOutbox,
}

/// A menu opens when the last of its icon fetches has delivered or failed.
impl Drop for PendingMenu {
    fn drop(&mut self) {
        if let Some(control) = self.control.take() {
            self.outbox.send(ShellEvent::NativeMenu(control));
        }
    }
}

struct IconArrival {
    menu: Arc<Mutex<PendingMenu>>,
    index: usize,
}

impl IconArrival {
    fn deliver(self, icon: Arc<[u8]>) {
        let mut menu = self.menu.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(control) = menu.control.as_mut() {
            control.icons[self.index] = Some(icon);
        }
    }
}
