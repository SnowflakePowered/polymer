use crate::{
    controls::{ControlEvents, NativeControls},
    raster::RasterLayer,
    surfaces::Surfaces,
};
use objc2::{
    ClassType, MainThreadMarker, define_class, msg_send, rc::Retained, runtime::AnyObject,
};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSColor, NSGlassEffectView,
    NSGlassEffectViewStyle, NSView, NSVisualEffectView, NSWindowOrderingMode,
};
use objc2_core_foundation::CGAffineTransform;
use objc2_core_image::CIFilter;
use objc2_foundation::{
    NSArray, NSNumber, NSObjectNSKeyValueCoding, NSObjectProtocol, NSPoint as CGPoint,
    NSRect as CGRect, NSSize as CGSize, ns_string,
};
use objc2_quartz_core::{CALayer, CATransaction, CATransform3D};
use polymer_composition::overlay::OverlayBackdrop;
use polymer_composition::{
    CompositionScene, GlassStyle, NativeControl, NativeControlEvent, NativeGlass, NativeWidget,
    RasterChunkId, ShellCompositionGroup, SurfaceLayer, root_window, window_of,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    collections::{HashMap, HashSet},
    error::Error,
};

define_class!(
    #[unsafe(super(CALayer))]
    struct GlassHolderLayer;

    impl GlassHolderLayer {
        #[unsafe(method(addSublayer:))]
        fn add_sublayer(&self, _layer: &CALayer) {}

        #[unsafe(method(insertSublayer:atIndex:))]
        fn insert_sublayer_at(&self, _layer: &CALayer, _index: u32) {}

        #[unsafe(method(insertSublayer:below:))]
        fn insert_sublayer_below(&self, _layer: &CALayer, _sibling: Option<&CALayer>) {}

        #[unsafe(method(insertSublayer:above:))]
        fn insert_sublayer_above(&self, _layer: &CALayer, _sibling: Option<&CALayer>) {}

        #[unsafe(method(replaceSublayer:with:))]
        fn replace_sublayer(&self, _old: &CALayer, _new: &CALayer) {}

        #[unsafe(method(setSublayers:))]
        fn set_sublayers(&self, _sublayers: Option<&NSArray<CALayer>>) {}
    }
);

struct Group {
    animations: crate::animations::Playing,
    outer: Retained<CALayer>,
    content: Retained<CALayer>,
    glass: Option<Retained<NSGlassEffectView>>,
}
impl Group {
    fn new() -> Self {
        let outer = CALayer::new();
        let content = CALayer::new();
        content.setMasksToBounds(true);
        outer.addSublayer(&content);
        Self {
            animations: Default::default(),
            outer,
            content,
            glass: None,
        }
    }
    fn remove_glass(&mut self) {
        if let Some(glass) = self.glass.take() {
            if let Some(layer) = glass.layer() {
                layer.removeFromSuperlayer();
            }
            glass.removeFromSuperview();
        }
    }
    fn update_glass(&self, native: NativeGlass, radius: f32, size: CGSize) {
        let Some(glass) = &self.glass else {
            return;
        };
        let frame = CGRect::new(CGPoint::new(0., 0.), size);
        Host::style_glass(glass, native, f64::from(radius), frame);
        if let Some(layer) = glass.layer() {
            self.outer.insertSublayer_atIndex(&layer, 0);
            layer.setFrame(frame);
        }
    }
    fn update(&self, group: &ShellCompositionGroup, scale: f64) {
        self.outer.setOpacity(group.opacity.clamp(0., 1.));
        let blend =
            (group.blend == vello::peniko::Mix::Screen).then(|| ns_string!("screenBlendMode"));
        // SAFETY: Core Animation takes a blend filter's name as a layer's compositing filter.
        unsafe {
            self.outer
                .setCompositingFilter(blend.map(|name| -> &AnyObject { name }))
        };
        LayerTree::place(
            &self.content,
            &self.outer,
            [0., 0., group.bounds.width(), group.bounds.height()],
            0,
            scale,
        );
        if let Some(shadow) = group.shadow {
            let [r, g, b, a] = shadow.color.map(|v| v as f64 / 255.);
            let color = objc2_core_graphics::CGColor::new_generic_rgb(r, g, b, a);
            self.outer.setShadowColor(Some(&color));
            self.outer.setShadowOpacity(1.);
            self.outer
                .setShadowRadius(shadow.blur_radius.max(0.) as f64 / scale);
            self.outer.setShadowOffset(CGSize::new(
                shadow.offset[0] as f64 / scale,
                shadow.offset[1] as f64 / scale,
            ));
        } else {
            self.outer.setShadowOpacity(0.);
        }
        if let Some(blur) = group.backdrop_blur
            && let Some(native) = blur.glass
        {
            let size = CGSize::new(group.bounds.width() / scale, group.bounds.height() / scale);
            self.update_glass(native, (f64::from(blur.radius) / scale) as f32, size);
            // SAFETY: an empty filter list is always valid.
            unsafe { self.outer.setBackgroundFilters(None) };
            return;
        }
        let filters = group.backdrop_blur.and_then(|blur| {
            let radius = NSNumber::new_f64(f64::from(blur.deviation) / scale);
            let radius: &AnyObject = &radius;
            // SAFETY: CIGaussianBlur is a built-in filter whose `inputRadius`
            // takes an NSNumber; macOS leaves inputs undefined until defaulted.
            let filter = unsafe {
                let filter = CIFilter::filterWithName(ns_string!("CIGaussianBlur"))?;
                filter.setDefaults();
                filter.setValue_forKey(Some(radius), ns_string!("inputRadius"));
                filter
            };
            let object: &AnyObject = &filter;
            Some(NSArray::from_slice(&[object]))
        });
        // SAFETY: the array holds only CIFilter instances.
        unsafe { self.outer.setBackgroundFilters(filters.as_deref()) };
        self.outer.setMasksToBounds(filters.is_some());
        self.outer.setCornerRadius(
            group
                .backdrop_blur
                .map_or(0., |blur| f64::from(blur.radius) / scale),
        );
    }
}
impl Drop for Group {
    fn drop(&mut self) {
        self.remove_glass();
        self.outer.removeFromSuperlayer();
    }
}

pub(crate) struct Host {
    pub root: Retained<CALayer>,
    glass_holder: Retained<NSView>,
    spare_glass: Vec<Retained<NSGlassEffectView>>,
    controls: NativeControls,
    overlay_scrim: Option<Retained<CALayer>>,
    overlay_glass: Vec<Retained<NSGlassEffectView>>,
}
impl Host {
    fn attach(
        window: &winit::window::Window,
        events: &ControlEvents,
        mtm: MainThreadMarker,
    ) -> Result<Self, Box<dyn Error>> {
        let RawWindowHandle::AppKit(handle) = window.window_handle()?.as_raw() else {
            return Err("composition requires an AppKit view".into());
        };
        // winit owns this NSView for the lifetime of the attached Window.
        let view = unsafe { &*handle.ns_view.as_ptr().cast::<NSView>() };
        let root = CALayer::new();
        root.setGeometryFlipped(true);
        view.setWantsLayer(true);
        view.setLayer(Some(&root));
        view.setLayerUsesCoreImageFilters(true);
        if let Some(frame) = unsafe { view.superview() } {
            for subview in view.subviews() {
                if subview.isKindOfClass(NSVisualEffectView::class()) {
                    subview.setAppearance(
                        NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua })
                            .as_deref(),
                    );
                    frame.addSubview_positioned_relativeTo(
                        &subview,
                        NSWindowOrderingMode::Below,
                        Some(view),
                    );
                }
            }
        }
        let glass_holder = NSView::initWithFrame(mtm.alloc(), CGRect::ZERO);
        glass_holder.setWantsLayer(true);
        let holder: Retained<GlassHolderLayer> =
            unsafe { msg_send![GlassHolderLayer::class(), new] };
        glass_holder.setLayer(Some(&holder));
        view.addSubview(&glass_holder);
        let controls = NativeControls::attach(view, events.clone(), mtm);
        Ok(Self {
            root,
            glass_holder,
            spare_glass: Vec::new(),
            controls,
            overlay_scrim: None,
            overlay_glass: Vec::new(),
        })
    }
    fn style_glass(glass: &NSGlassEffectView, native: NativeGlass, radius: f64, frame: CGRect) {
        let tint = native.tint.map(|[r, g, b, a]| {
            NSColor::colorWithSRGBRed_green_blue_alpha(r.into(), g.into(), b.into(), a.into())
        });
        glass.setTintColor(tint.as_deref());
        glass.setStyle(match native.style {
            GlassStyle::Regular => NSGlassEffectViewStyle::Regular,
            GlassStyle::Clear => NSGlassEffectViewStyle::Clear,
        });
        glass.setCornerRadius(
            radius
                .min(frame.size.width / 2.)
                .min(frame.size.height / 2.),
        );
        glass.setFrame(frame);
    }
    /// Draws the scrim and glass panes of `backdrop`, in physical pixels,
    /// just under the prompt overlay at the top of the root.
    fn show_overlay_backdrop(&mut self, backdrop: Option<&OverlayBackdrop>, mtm: MainThreadMarker) {
        let backdrop =
            backdrop.filter(|backdrop| !backdrop.panes.is_empty() || backdrop.scrim.a() > 0);
        if backdrop.is_none() && self.overlay_glass.is_empty() && self.overlay_scrim.is_none() {
            return;
        }
        let panes = backdrop.map_or(&[][..], |backdrop| &backdrop.panes);
        while self.overlay_glass.len() > panes.len() {
            if let Some(glass) = self.overlay_glass.pop() {
                if let Some(layer) = glass.layer() {
                    layer.removeFromSuperlayer();
                }
                self.keep_glass(glass);
            }
        }
        let mut created = false;
        while self.overlay_glass.len() < panes.len() {
            let (glass, new) = self.take_glass(mtm);
            created |= new;
            self.overlay_glass.push(glass);
        }
        if created {
            CATransaction::flush();
        }
        let scale = self.scale(1.);
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        match backdrop
            .map(|backdrop| backdrop.scrim)
            .filter(|scrim| scrim.a() > 0)
        {
            Some(scrim) => {
                let layer = self.overlay_scrim.get_or_insert_with(CALayer::new);
                let [r, g, b, a] = scrim.to_srgba_unmultiplied().map(|v| f64::from(v) / 255.);
                let color = objc2_core_graphics::CGColor::new_generic_rgb(r, g, b, a);
                layer.setBackgroundColor(Some(&color));
                layer.setFrame(self.root.bounds());
                layer.setZPosition(f64::from(i32::MAX) - 2.);
                self.root.addSublayer(layer);
            }
            None => {
                if let Some(layer) = self.overlay_scrim.take() {
                    layer.removeFromSuperlayer();
                }
            }
        }
        for (glass, pane) in self.overlay_glass.iter().zip(panes) {
            let frame = CGRect::new(
                CGPoint::new(
                    f64::from(pane.rect.min.x) / scale,
                    f64::from(pane.rect.min.y) / scale,
                ),
                CGSize::new(
                    f64::from(pane.rect.width()) / scale,
                    f64::from(pane.rect.height()) / scale,
                ),
            );
            Self::style_glass(glass, pane.glass, f64::from(pane.radius) / scale, frame);
            if let Some(layer) = glass.layer() {
                self.root.addSublayer(&layer);
                layer.setFrame(frame);
                layer.setZPosition(f64::from(i32::MAX) - 1.);
            }
        }
        CATransaction::commit();
    }
    fn take_glass(&mut self, mtm: MainThreadMarker) -> (Retained<NSGlassEffectView>, bool) {
        if let Some(glass) = self.spare_glass.pop() {
            glass.setHidden(false);
            return (glass, false);
        }
        let glass = NSGlassEffectView::new(mtm);
        glass.setWantsLayer(true);
        self.glass_holder.addSubview(&glass);
        (glass, true)
    }
    fn keep_glass(&mut self, glass: Retained<NSGlassEffectView>) {
        glass.setHidden(true);
        self.spare_glass.push(glass);
    }
    fn scale(&self, fallback: f64) -> f64 {
        self.glass_holder
            .window()
            .map_or(fallback, |window| window.backingScaleFactor())
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.glass_holder.removeFromSuperview();
    }
}

pub(crate) struct LayerTree {
    pub main: Host,
    windows: HashMap<u8, Host>,
    groups: HashMap<u64, Group>,
    events: ControlEvents,
    mtm: MainThreadMarker,
}
impl LayerTree {
    pub fn new(window: &winit::window::Window) -> Result<Self, Box<dyn Error>> {
        let mtm = MainThreadMarker::new()
            .ok_or("composition must be constructed on the AppKit thread")?;
        let events = ControlEvents::default();
        Ok(Self {
            main: Host::attach(window, &events, mtm)?,
            windows: HashMap::new(),
            groups: HashMap::new(),
            events,
            mtm,
        })
    }
    pub fn attach_window(
        &mut self,
        root: u64,
        window: &winit::window::Window,
    ) -> Result<(), Box<dyn Error>> {
        let slot = root_window(root).ok_or("not a window root group")?;
        self.windows
            .insert(slot, Host::attach(window, &self.events, self.mtm)?);
        Ok(())
    }
    pub fn show_native_menu(&mut self, control: &NativeControl) {
        let fallback = self.main.scale(1.0);
        let host = match control.window {
            0 => Some(&mut self.main),
            window => self.windows.get_mut(&window),
        };
        if let Some(host) = host {
            let scale = host.scale(fallback);
            host.controls.show_menu(control, scale);
        }
    }
    pub fn show_native_widgets(&mut self, window: u8, widgets: &[NativeWidget]) {
        let fallback = self.main.scale(1.0);
        if let Some(host) = self.host_mut(window) {
            let scale = host.scale(fallback);
            host.controls.show_widgets(window, widgets, scale);
        }
    }

    pub fn take_native_control_events(&mut self) -> Vec<NativeControlEvent> {
        for group in self.groups.values() {
            if let Some(layer) = group.glass.as_ref().and_then(|glass| glass.layer())
                && !layer
                    .superlayer()
                    .is_some_and(|parent| std::ptr::eq(&*parent, &*group.outer))
            {
                let frame = layer.frame();
                group.outer.insertSublayer_atIndex(&layer, 0);
                layer.setFrame(frame);
            }
        }
        std::mem::take(&mut *self.events.borrow_mut())
    }

    pub fn detach_window(&mut self, root: u64) {
        if let Some(slot) = root_window(root) {
            self.groups.retain(|id, _| window_of(*id) != slot);
            self.windows.remove(&slot);
        }
    }
    /// Draws `backdrop` under the prompt overlay of `window`; `None` clears it.
    pub fn show_overlay_backdrop(&mut self, window: u8, backdrop: Option<&OverlayBackdrop>) {
        let mtm = self.mtm;
        if let Some(host) = self.host_mut(window) {
            host.show_overlay_backdrop(backdrop, mtm);
        }
    }
    pub fn window_root(&self, window: u8) -> Option<&Retained<CALayer>> {
        self.windows.get(&window).map(|host| &host.root)
    }
    fn host(&self, window: u8) -> Option<&Host> {
        match window {
            0 => Some(&self.main),
            window => self.windows.get(&window),
        }
    }
    fn host_mut(&mut self, window: u8) -> Option<&mut Host> {
        match window {
            0 => Some(&mut self.main),
            window => self.windows.get_mut(&window),
        }
    }
    fn scale(&self, window: u8, fallback: f64) -> f64 {
        self.host(window)
            .map_or(fallback, |host| host.scale(fallback))
    }
    pub fn validate(scene: &CompositionScene) -> Result<(), Box<dyn Error>> {
        let parents = scene
            .composition_groups
            .iter()
            .map(|g| (g.id, g.parent))
            .collect::<HashMap<_, _>>();
        if parents.len() != scene.composition_groups.len() {
            return Err("duplicate composition group".into());
        }
        for &id in parents.keys() {
            let mut seen = HashSet::new();
            let mut next = Some(id);
            while let Some(id) = next {
                if !seen.insert(id) {
                    return Err("cyclic composition group".into());
                }
                next = *parents.get(&id).ok_or("missing composition parent")?;
            }
        }
        Ok(())
    }
    pub fn reconcile(
        &mut self,
        scene: Option<&CompositionScene>,
        rasters: &HashMap<RasterChunkId, RasterLayer>,
        retired: &mut Vec<RasterLayer>,
        surfaces: &[SurfaceLayer],
        streams: &Surfaces,
        scale: f64,
    ) {
        let groups = scene.map_or(&[][..], |scene| scene.composition_groups.as_slice());
        self.ensure_glass(groups);
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.update_groups(groups, scale);
        if let Some(scene) = scene {
            self.update_rasters(scene, rasters, scale);
        }
        self.update_surfaces(groups, surfaces, streams, scale);
        for layer in retired.drain(..) {
            layer.renderer.layer().removeFromSuperlayer();
        }
        CATransaction::commit();
    }
    fn parent<'a>(
        &'a self,
        id: Option<u64>,
        window: u8,
        groups: &[ShellCompositionGroup],
    ) -> Option<(&'a CALayer, [f64; 2])> {
        let layer = match id {
            Some(id) => &*self.groups.get(&id)?.content,
            None => &*self.host(window)?.root,
        };
        let origin = id
            .and_then(|id| groups.iter().find(|g| g.id == id))
            .map_or([0., 0.], |g| [g.bounds.x0, g.bounds.y0]);
        Some((layer, origin))
    }
    fn ensure_glass(&mut self, groups: &[ShellCompositionGroup]) {
        let mut created = false;
        let mtm = self.mtm;
        for group in groups {
            let wanted = group.backdrop_blur.is_some_and(|blur| blur.glass.is_some());
            let window = window_of(group.id);
            let current = self
                .groups
                .entry(group.id)
                .or_insert_with(Group::new)
                .glass
                .take();
            let glass = match (current, wanted) {
                (None, true) => self.host_mut(window).map(|host| {
                    let (glass, new) = host.take_glass(mtm);
                    created |= new;
                    glass
                }),
                (Some(glass), false) => {
                    if let Some(host) = self.host_mut(window) {
                        host.keep_glass(glass);
                    }
                    None
                }
                (current, _) => current,
            };
            if let Some(retained) = self.groups.get_mut(&group.id) {
                retained.glass = glass;
            }
        }
        if created {
            CATransaction::flush();
        }
    }
    fn update_groups(&mut self, groups: &[ShellCompositionGroup], scale: f64) {
        for group in groups {
            self.groups.entry(group.id).or_insert_with(Group::new);
        }
        // Detach moving groups first so reparenting a previously nested group cannot
        // temporarily create a cycle while applying a valid new hierarchy.
        for group in groups {
            let target = self
                .parent(group.parent, window_of(group.id), groups)
                .map(|(parent, _)| parent as *const CALayer);
            let outer = &self.groups[&group.id].outer;
            if outer
                .superlayer()
                .as_deref()
                .map(|parent| parent as *const CALayer)
                != target
            {
                outer.removeFromSuperlayer();
            }
        }
        let dropped: Vec<u64> = self
            .groups
            .keys()
            .copied()
            .filter(|id| !groups.iter().any(|g| g.id == *id))
            .collect();
        for id in dropped {
            let glass = self
                .groups
                .remove(&id)
                .and_then(|mut group| group.glass.take());
            if let (Some(glass), Some(host)) = (glass, self.host_mut(window_of(id))) {
                host.keep_glass(glass);
            }
        }
        for group in groups {
            let retained = &self.groups[&group.id];
            let window = window_of(group.id);
            let Some((parent, origin)) = self.parent(group.parent, window, groups) else {
                continue;
            };
            let scale = self.scale(window, scale);
            let at = group.transform * group.bounds.origin();
            Self::place(
                &retained.outer,
                parent,
                [
                    at.x - origin[0],
                    at.y - origin[1],
                    group.bounds.width(),
                    group.bounds.height(),
                ],
                group.z_order,
                scale,
            );
            let [a, b, c, d, ..] = group.transform.as_coeffs();
            retained.outer.setAffineTransform(CGAffineTransform {
                a,
                b,
                c,
                d,
                tx: 0.,
                ty: 0.,
            });
            retained.update(group, scale);
            retained.animations.apply(&retained.outer, group, scale);
        }
    }
    fn update_rasters(
        &self,
        scene: &CompositionScene,
        rasters: &HashMap<RasterChunkId, RasterLayer>,
        scale: f64,
    ) {
        for chunk in &scene.raster_chunks {
            let Some(raster) = rasters.get(&chunk.id) else {
                continue;
            };
            let window = chunk.id.window();
            let Some((parent, origin)) =
                self.parent(chunk.group, window, &scene.composition_groups)
            else {
                raster.renderer.layer().removeFromSuperlayer();
                continue;
            };
            let scale = self.scale(window, scale);
            Self::place(
                raster.renderer.layer(),
                parent,
                [
                    chunk.bounds.x0 - origin[0],
                    chunk.bounds.y0 - origin[1],
                    chunk.bounds.width(),
                    chunk.bounds.height(),
                ],
                chunk.z_order,
                scale,
            );
            if let Some(projection) = chunk.projection {
                let [[a, c, e], [b, d, f], [g, h, w]] = projection.0;
                raster.renderer.layer().setTransform(CATransform3D {
                    m11: a,
                    m12: b,
                    m13: 0.,
                    m14: g * scale,
                    m21: c,
                    m22: d,
                    m23: 0.,
                    m24: h * scale,
                    m31: 0.,
                    m32: 0.,
                    m33: 1.,
                    m34: 0.,
                    m41: e / scale,
                    m42: f / scale,
                    m43: 0.,
                    m44: w,
                });
            }
        }
    }
    fn update_surfaces(
        &self,
        groups: &[ShellCompositionGroup],
        surfaces: &[SurfaceLayer],
        streams: &Surfaces,
        scale: f64,
    ) {
        for (connection, layer) in streams.layers() {
            let Some(surface) = surfaces.iter().find(|s| s.connection == connection) else {
                layer.removeFromSuperlayer();
                continue;
            };
            let window = surface.parent.map_or(0, window_of);
            let Some((parent, origin)) = self.parent(surface.parent, window, groups) else {
                layer.removeFromSuperlayer();
                continue;
            };
            let scale = self.scale(window, scale);
            let [x, y, right, bottom] = surface.placement.destination.map(f64::from);
            Self::place(
                layer,
                parent,
                [x - origin[0], y - origin[1], right - x, bottom - y],
                surface.z_order,
                scale,
            );
            layer.setOpacity(surface.placement.opacity.clamp(0., 1.));
            let [u, v, r, b] = surface.placement.source.map(f64::from);
            layer.setContentsRect(CGRect::new(CGPoint::new(u, v), CGSize::new(r - u, b - v)));
        }
    }
    pub fn place(layer: &CALayer, parent: &CALayer, rect: [f64; 4], z: i32, scale: f64) {
        if !layer
            .superlayer()
            .is_some_and(|current| std::ptr::eq(&*current, parent))
        {
            parent.addSublayer(layer);
        }
        layer.setAnchorPoint(CGPoint::new(0., 0.));
        layer.setPosition(CGPoint::new(rect[0] / scale, rect[1] / scale));
        layer.setBounds(CGRect::new(
            CGPoint::new(0., 0.),
            CGSize::new(rect[2].max(0.) / scale, rect[3].max(0.) / scale),
        ));
        layer.setContentsScale(scale);
        layer.setZPosition(z as f64);
    }
    pub fn commit(&self) {
        CATransaction::flush();
    }
}
