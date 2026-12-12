use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol},
    sel,
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSControlStateValueOn, NSImage, NSMenu, NSMenuItem, NSView, NSWindowOrderingMode,
};
use objc2_foundation::{NSData, NSPoint, NSSize, NSString};
use polymer_composition::{NativeControl, NativeControlEvent};
use std::{cell::RefCell, rc::Rc};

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
                selected,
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

/// Pops up platform menus for one window's shell document.
pub(crate) struct NativeControls {
    layer: Retained<ControlLayer>,
    shown: Option<Retained<MenuTarget>>,
    events: ControlEvents,
    mtm: MainThreadMarker,
}

impl NativeControls {
    pub(crate) fn attach(content: &NSView, events: ControlEvents, mtm: MainThreadMarker) -> Self {
        let layer: Retained<ControlLayer> =
            unsafe { msg_send![ControlLayer::alloc(mtm), initWithFrame: content.frame()] };
        layer.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        if let Some(superview) = unsafe { content.superview() } {
            superview.addSubview_positioned_relativeTo(&layer, NSWindowOrderingMode::Above, Some(content));
        }
        Self {
            layer,
            shown: None,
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
            let image = control.icons.get(index).cloned().flatten().and_then(|bytes| {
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

impl Drop for NativeControls {
    fn drop(&mut self) {
        self.layer.removeFromSuperview();
    }
}
