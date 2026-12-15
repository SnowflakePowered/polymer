use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol},
    sel,
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSControl, NSControlStateValueOff, NSControlStateValueOn, NSEvent,
    NSImage, NSMenu, NSMenuItem, NSSlider, NSSwitch, NSView, NSWindowOrderingMode,
};
use objc2_foundation::{NSData, NSPoint, NSRect, NSSize, NSString};
use polymer_composition::{
    NativeControl, NativeControlEvent, NativeControlValue, NativeWidget, NativeWidgetKind,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub(crate) type ControlEvents = Rc<RefCell<Vec<NativeControlEvent>>>;

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct ControlLayer;

    unsafe impl NSObjectProtocol for ControlLayer {}

    impl ControlLayer {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            hit.filter(|view| !std::ptr::eq(&**view, &**self))
        }
    }
);

struct Binding {
    window: u8,
    node: u64,
    events: ControlEvents,
    menu: Retained<NSMenu>,
    view: Retained<NSView>,
    location: NSPoint,
    selected: Option<usize>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Binding]
    struct MenuTarget;

    unsafe impl NSObjectProtocol for MenuTarget {}

    impl MenuTarget {
        #[unsafe(method(chose:))]
        fn chose(&self, sender: &NSMenuItem) {
            let Ok(selected) = usize::try_from(sender.tag()) else {
                return;
            };
            let binding = self.ivars();
            binding.events.borrow_mut().push(NativeControlEvent {
                window: binding.window,
                node: binding.node,
                value: NativeControlValue::Item(selected),
            });
        }

        #[unsafe(method(present))]
        fn present(&self) {
            let binding = self.ivars();
            let item = binding
                .selected
                .and_then(|selected| binding.menu.itemAtIndex(selected as isize));
            binding.menu.popUpMenuPositioningItem_atLocation_inView(
                item.as_deref(),
                binding.location,
                Some(&binding.view),
            );
        }
    }
);

struct WidgetBinding {
    window: u8,
    node: u64,
    events: ControlEvents,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = WidgetBinding]
    struct WidgetTarget;

    unsafe impl NSObjectProtocol for WidgetTarget {}

    impl WidgetTarget {
        #[unsafe(method(switched:))]
        fn switched(&self, sender: &NSSwitch) {
            self.send(if sender.state() == NSControlStateValueOn { 1.0 } else { 0.0 });
        }

        #[unsafe(method(slid:))]
        fn slid(&self, sender: &NSSlider) {
            self.send(sender.doubleValue());
        }
    }
);

impl WidgetTarget {
    fn new(window: u8, node: u64, events: ControlEvents, mtm: MainThreadMarker) -> Retained<Self> {
        let target = Self::alloc(mtm).set_ivars(WidgetBinding {
            window,
            node,
            events,
        });
        unsafe { msg_send![super(target), init] }
    }

    fn send(&self, value: f64) {
        let binding = self.ivars();
        binding.events.borrow_mut().push(NativeControlEvent {
            window: binding.window,
            node: binding.node,
            value: NativeControlValue::Number(value),
        });
    }
}

enum WidgetControl {
    Switch(Retained<NSSwitch>),
    Slider(Retained<NSSlider>),
}

struct Widget {
    clip: Retained<ControlLayer>,
    control: WidgetControl,
    _target: Retained<WidgetTarget>,
}

impl Widget {
    fn new(
        window: u8,
        node: u64,
        kind: NativeWidgetKind,
        events: ControlEvents,
        mtm: MainThreadMarker,
    ) -> Self {
        let target = WidgetTarget::new(window, node, events, mtm);
        let control = match kind {
            NativeWidgetKind::Switch { .. } => {
                let control = NSSwitch::new(mtm);
                unsafe {
                    control.setTarget(Some(&target));
                    control.setAction(Some(sel!(switched:)));
                }
                WidgetControl::Switch(control)
            }
            NativeWidgetKind::Slider { .. } => {
                let control = NSSlider::new(mtm);
                control.setContinuous(true);
                unsafe {
                    control.setTarget(Some(&target));
                    control.setAction(Some(sel!(slid:)));
                }
                WidgetControl::Slider(control)
            }
        };
        control.view().setRefusesFirstResponder(true);
        let clip: Retained<ControlLayer> =
            unsafe { msg_send![ControlLayer::alloc(mtm), initWithFrame: NSRect::ZERO] };
        clip.setClipsToBounds(true);
        clip.addSubview(control.view());
        Self {
            clip,
            control,
            _target: target,
        }
    }

    fn matches(&self, kind: NativeWidgetKind) -> bool {
        matches!(
            (&self.control, kind),
            (WidgetControl::Switch(_), NativeWidgetKind::Switch { .. })
                | (WidgetControl::Slider(_), NativeWidgetKind::Slider { .. })
        )
    }

    fn update(&self, widget: &NativeWidget, scale: f64) {
        let clip = widget.clip;
        self.clip.setFrame(NSRect::new(
            NSPoint::new(clip.x0 / scale, clip.y0 / scale),
            NSSize::new(clip.width() / scale, clip.height() / scale),
        ));
        let bounds = widget.bounds;
        let view = self.control.view();
        let natural = view.intrinsicContentSize();
        let width = match self.control {
            WidgetControl::Switch(_) => natural.width,
            WidgetControl::Slider(_) => bounds.width() / scale,
        };
        let center = bounds.center();
        view.setFrame(NSRect::new(
            NSPoint::new(
                (center.x - clip.x0) / scale - width / 2.,
                (center.y - clip.y0) / scale - natural.height / 2.,
            ),
            NSSize::new(width, natural.height),
        ));
        match (&self.control, widget.kind) {
            (WidgetControl::Switch(control), NativeWidgetKind::Switch { on }) => {
                let state = if on {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                };
                if control.state() != state {
                    control.setState(state);
                }
            }
            (WidgetControl::Slider(control), NativeWidgetKind::Slider { value, min, max }) => {
                control.setMinValue(min);
                control.setMaxValue(max);
                if NSEvent::pressedMouseButtons() & 1 == 0 && control.doubleValue() != value {
                    control.setDoubleValue(value);
                }
            }
            _ => {}
        }
    }
}

impl WidgetControl {
    fn view(&self) -> &NSControl {
        match self {
            Self::Switch(control) => control,
            Self::Slider(control) => control,
        }
    }
}

/// Pops up platform menus and keeps platform switches and sliders over one
/// window's shell document.
pub(crate) struct NativeControls {
    layer: Retained<ControlLayer>,
    shown: Option<Retained<MenuTarget>>,
    widgets: HashMap<u64, Widget>,
    events: ControlEvents,
    mtm: MainThreadMarker,
}

impl NativeControls {
    pub(crate) fn attach(content: &NSView, events: ControlEvents, mtm: MainThreadMarker) -> Self {
        let layer: Retained<ControlLayer> =
            unsafe { msg_send![ControlLayer::alloc(mtm), initWithFrame: content.frame()] };
        layer.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        if let Some(superview) = unsafe { content.superview() } {
            superview.addSubview_positioned_relativeTo(
                &layer,
                NSWindowOrderingMode::Above,
                Some(content),
            );
        }
        Self {
            layer,
            shown: None,
            widgets: HashMap::new(),
            events,
            mtm,
        }
    }

    /// Opens the menu for `control` once the run loop is back outside the
    /// event handler that asked for it.
    pub(crate) fn show_menu(&mut self, control: &NativeControl, scale: f64) {
        let menu = NSMenu::new(self.mtm);
        let bounds = control.bounds;
        menu.setMinimumWidth(bounds.width() / scale);
        let target = MenuTarget::alloc(self.mtm).set_ivars(Binding {
            window: control.window,
            node: control.node,
            events: self.events.clone(),
            menu: menu.clone(),
            view: Retained::into_super(self.layer.clone()),
            location: NSPoint::new(bounds.x0 / scale, bounds.y0 / scale),
            selected: control.selected,
        });
        let target: Retained<MenuTarget> = unsafe { msg_send![super(target), init] };
        for (index, title) in control.items.iter().enumerate() {
            let item = unsafe {
                menu.addItemWithTitle_action_keyEquivalent(
                    &NSString::from_str(title),
                    Some(sel!(chose:)),
                    &NSString::new(),
                )
            };
            unsafe { item.setTarget(Some(&target)) };
            item.setTag(index as isize);
            let image = control
                .icons
                .get(index)
                .cloned()
                .flatten()
                .and_then(|bytes| {
                    NSImage::initWithData(self.mtm.alloc(), &NSData::with_bytes(&bytes))
                });
            if let Some(image) = image {
                image.setSize(NSSize::new(16.0, 16.0));
                item.setImage(Some(&image));
                if item.respondsToSelector(sel!(setPreferredImageVisibility:)) {
                    let _: () = unsafe { msg_send![&*item, setPreferredImageVisibility: 1isize] };
                }
            }
            if control.selected == Some(index) {
                item.setState(NSControlStateValueOn);
            }
        }
        let _: () = unsafe {
            msg_send![&*target, performSelector: sel!(present), withObject: Option::<&NSObject>::None, afterDelay: 0.0f64]
        };
        self.shown = Some(target);
    }
}

impl NativeControls {
    pub(crate) fn show_widgets(&mut self, window: u8, widgets: &[NativeWidget], scale: f64) {
        self.widgets.retain(|node, shown| {
            let keep = widgets
                .iter()
                .any(|widget| widget.node == *node && shown.matches(widget.kind));
            if !keep {
                shown.clip.removeFromSuperview();
            }
            keep
        });
        for widget in widgets {
            let shown = self.widgets.entry(widget.node).or_insert_with(|| {
                let shown = Widget::new(
                    window,
                    widget.node,
                    widget.kind,
                    self.events.clone(),
                    self.mtm,
                );
                self.layer.addSubview(&shown.clip);
                shown
            });
            shown.update(widget, scale);
        }
    }
}

impl Drop for NativeControls {
    fn drop(&mut self) {
        self.layer.removeFromSuperview();
    }
}
