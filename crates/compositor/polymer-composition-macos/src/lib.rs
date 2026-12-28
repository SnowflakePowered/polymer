//! AppKit/Core Animation retained composition, with the shared Metal renderer.
#![cfg(target_os = "macos")]
mod animations;
mod controls;
mod overlay;
mod raster;
mod surfaces;
mod tree;
mod video;
use objc2_quartz_core::CATransaction;
use overlay::EguiOverlay;
use polymer_composition::overlay::{OverlayPrompt, OverlayStyle};
use polymer_composition::*;
use polymer_renderer::ReceivedSurface;
pub use polymer_renderer_metal::ShaderStage;
use polymer_surface::{RgbaScreenshot, SurfaceFrameReceiver, SurfaceOffer};
use raster::{RasterLayer, Rasterizer};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    error::Error,
    rc::Rc,
    time::Duration,
};
use surfaces::Surfaces;
use tree::LayerTree;
use winit::{
    event::WindowEvent,
    window::{Window, WindowId},
};

pub struct MacosCompositor {
    surfaces: Surfaces,
    rasters: HashMap<RasterChunkId, RasterLayer>,
    rasterizer: Rasterizer,
    overlay: Option<EguiOverlay>,
    window_overlays: HashMap<u8, (Rc<Window>, EguiOverlay)>,
    overlay_style: OverlayStyle,
    tree: LayerTree,
    pending: Option<CompositionScene>,
    published: Option<CompositionScene>,
    queued_widgets: HashMap<u8, Vec<polymer_composition::NativeWidget>>,
    pending_widgets: HashMap<u8, Vec<polymer_composition::NativeWidget>>,
    next: Option<(
        CompositionScene,
        HashMap<u8, Vec<polymer_composition::NativeWidget>>,
    )>,
    window: Window,
    reconciled: Option<(u64, u64, u64)>,
    recorder: polymer_statistics::RecorderHandle,
    debug: bool,
    cursor: Cell<Option<cursor_icon::CursorIcon>>,
}
impl MacosCompositor {
    fn ensure_overlay(&mut self) -> Result<(), Box<dyn Error>> {
        if self.overlay.is_some() {
            return Ok(());
        }
        let wake = self
            .rasterizer
            .wake
            .clone()
            .ok_or("the compositor has no wake handle")?;
        let mut overlay = EguiOverlay::new(
            &self.window,
            self.recorder.clone(),
            self.rasterizer.native.clone(),
            wake,
            false,
        )?;
        overlay.set_style(self.overlay_style.clone());
        overlay.set_shell_cursor(&self.window, self.cursor.get());
        self.overlay = Some(overlay);
        self.resize_overlay()
    }

    fn place_window_overlay(&self, slot: u8) {
        let (Some(root), Some((window, overlay))) =
            (self.tree.window_root(slot), self.window_overlays.get(&slot))
        else {
            return;
        };
        let size = window.inner_size();
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        LayerTree::place(
            overlay.layer(),
            root,
            [0., 0., size.width as f64, size.height as f64],
            i32::MAX,
            window.scale_factor(),
        );
        CATransaction::commit();
    }

    pub async fn prepare() -> Result<CompositorFactory, Box<dyn Error>> {
        let mut rasterizer = Rasterizer::new().await?;
        Ok(Box::new(move |window, recorder, wake, debug| {
            let redraw: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(move || {
                wake(WindowCommand::ShellRasterReady);
            });
            rasterizer.wake = Some(redraw.clone());
            let tree = LayerTree::new(&window)?;
            let surfaces = Surfaces::new(rasterizer.native.clone(), redraw.clone());
            let overlay = if debug {
                Some(EguiOverlay::new(
                    &window,
                    recorder.clone(),
                    rasterizer.native.clone(),
                    redraw.clone(),
                    true,
                )?)
            } else {
                None
            };
            let mut value = Self {
                surfaces,
                rasters: HashMap::new(),
                rasterizer,
                overlay,
                window_overlays: HashMap::new(),
                tree,
                pending: None,
                published: None,
                queued_widgets: HashMap::new(),
                pending_widgets: HashMap::new(),
                next: None,
                window,
                reconciled: None,
                recorder,
                debug,
                cursor: Cell::new(Some(cursor_icon::CursorIcon::Default)),
                overlay_style: OverlayStyle::default(),
            };
            value.resize_overlay()?;
            Ok(Rc::new(RefCell::new(value)))
        }))
    }
}
impl Compositor for MacosCompositor {
    fn consumer_preference(&self) -> polymer_surface::ConsumerPreference {
        polymer_surface::ConsumerPreference::Metal
    }
    fn id(&self) -> WindowId {
        self.window.id()
    }
    fn size(&self) -> winit::dpi::PhysicalSize<u32> {
        self.window.inner_size()
    }
    fn scale_factor(&self) -> f32 {
        self.window.scale_factor() as f32
    }
    fn request_redraw(&self) {
        self.window.request_redraw();
    }
    fn set_cursor(&self, icon: Option<cursor_icon::CursorIcon>) {
        self.cursor.set(icon);
        if let Some(overlay) = &self.overlay {
            overlay.set_shell_cursor(&self.window, icon);
            if !overlay.idle() {
                return;
            }
        }
        self.window.set_cursor_visible(icon.is_some());
        if let Some(icon) = icon {
            self.window.set_cursor(icon);
        }
    }
    fn set_title(&self, title: &str) {
        self.window.set_title(title);
    }
    fn minimize(&self) {
        self.window.set_minimized(true);
    }
    fn toggle_maximized(&self) {
        self.window.set_maximized(!self.window.is_maximized());
    }
    fn drag_window(&self) {
        if let Err(error) = self.window.drag_window() {
            tracing::warn!(%error, "polymer: could not drag the shell window");
        }
    }
    fn dialog_parent(&self) -> Option<polymer_composition::DialogParent> {
        polymer_composition::DialogParent::of(&self.window)
    }
    fn set_ime_enabled(&self, enabled: bool) {
        self.window.set_ime_allowed(enabled);
    }
    fn set_ime_cursor_area(&self, x: f32, y: f32, width: f32, height: f32) {
        self.window.set_ime_cursor_area(
            winit::dpi::LogicalPosition::new(x, y),
            winit::dpi::LogicalSize::new(width, height),
        );
    }
    fn focus_host(&self) {
        self.window.focus_window();
    }
    fn overlay_state(&self) -> Option<&polymer_composition::overlay::OverlayState> {
        self.overlay.as_deref()
    }
    fn overlay_state_mut(&mut self) -> Option<&mut polymer_composition::overlay::OverlayState> {
        self.overlay.as_deref_mut()
    }
    fn handle_window_event(&mut self, event: &WindowEvent) -> bool {
        let Some(overlay) = self.overlay.as_mut() else {
            return false;
        };
        let response = overlay.on_window_event(&self.window, event);
        if response.repaint && !matches!(event, WindowEvent::RedrawRequested) {
            self.window.request_redraw();
        }
        response.consumed || overlay.prompt_open()
    }
    fn resize_overlay(&mut self) -> Result<(), Box<dyn Error>> {
        if let Some(o) = &mut self.overlay {
            o.resize(&self.window)?;
            let size = self.window.inner_size();
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            LayerTree::place(
                o.layer(),
                &self.tree.main.root,
                [0., 0., size.width as f64, size.height as f64],
                i32::MAX,
                self.window.scale_factor(),
            );
            CATransaction::commit();
        }
        Ok(())
    }
    fn draw_overlay(&mut self) -> Result<bool, Box<dyn Error>> {
        let mut presented = false;
        if let Some(overlay) = self.overlay.as_mut() {
            presented = overlay.draw(&self.window)?;
            if let Some(backdrop) = overlay.take_backdrop() {
                self.tree.show_overlay_backdrop(0, backdrop.as_ref());
            }
        }
        for (slot, (window, overlay)) in &mut self.window_overlays {
            presented |= overlay.draw(window)?;
            if let Some(backdrop) = overlay.take_backdrop() {
                self.tree.show_overlay_backdrop(*slot, backdrop.as_ref());
            }
        }
        let tree = &mut self.tree;
        self.window_overlays.retain(|slot, (_, overlay)| {
            let idle = overlay.idle();
            if idle {
                overlay.layer().removeFromSuperlayer();
                tree.show_overlay_backdrop(*slot, None);
            }
            !idle
        });
        if !self.debug
            && let Some(overlay) = self.overlay.take_if(|o| o.idle())
        {
            overlay.layer().removeFromSuperlayer();
            self.tree.show_overlay_backdrop(0, None);
            self.set_cursor(self.cursor.get());
        }
        Ok(presented)
    }
    fn show_prompt(&mut self, prompt: OverlayPrompt) -> Result<(), Box<dyn Error>> {
        self.ensure_overlay()?;
        if let Some(overlay) = self.overlay.as_mut() {
            overlay.push_prompt(prompt);
        }
        self.window.request_redraw();
        Ok(())
    }
    fn show_window_prompt(
        &mut self,
        root: u64,
        window: Rc<Window>,
        prompt: OverlayPrompt,
    ) -> Result<(), Box<dyn Error>> {
        let Some(slot) = root_window(root).filter(|slot| self.tree.window_root(*slot).is_some())
        else {
            return self.show_prompt(prompt);
        };
        if !self.window_overlays.contains_key(&slot) {
            let wake = self
                .rasterizer
                .wake
                .clone()
                .ok_or("the compositor has no wake handle")?;
            let mut overlay = EguiOverlay::new(
                &window,
                self.recorder.clone(),
                self.rasterizer.native.clone(),
                wake,
                false,
            )?;
            overlay.set_style(self.overlay_style.clone());
            self.window_overlays.insert(slot, (window, overlay));
            self.place_window_overlay(slot);
        }
        if let Some((window, overlay)) = self.window_overlays.get_mut(&slot) {
            overlay.push_prompt(prompt);
            window.request_redraw();
        }
        self.window.request_redraw();
        Ok(())
    }
    fn handle_attached_window_event(&mut self, root: u64, event: &WindowEvent) -> bool {
        let Some(slot) = root_window(root) else {
            return false;
        };
        if matches!(
            event,
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
        ) && let Some((window, overlay)) = self.window_overlays.get_mut(&slot)
        {
            if let Err(error) = overlay.resize(window) {
                tracing::warn!(%error, "polymer: resizing the prompt of window {slot} failed");
            }
            self.place_window_overlay(slot);
        }
        let Some((window, overlay)) = self.window_overlays.get_mut(&slot) else {
            return false;
        };
        let response = overlay.on_window_event(window, event);
        if response.repaint && !matches!(event, WindowEvent::RedrawRequested) {
            window.request_redraw();
        }
        response.consumed || overlay.prompt_open()
    }
    fn prompt_action(&mut self, action: polymer_composition::overlay::PromptAction) {
        let overlay = self
            .overlay
            .iter_mut()
            .chain(
                self.window_overlays
                    .values_mut()
                    .map(|(_, overlay)| overlay),
            )
            .find(|overlay| overlay.prompt_open());
        if let Some(overlay) = overlay {
            overlay.prompt_action(action);
            self.window.request_redraw();
        }
    }
    fn prompt_open(&self) -> bool {
        self.overlay.as_ref().is_some_and(|o| o.prompt_open())
            || self.window_overlays.values().any(|(_, o)| o.prompt_open())
    }
    fn overlay_repaint_due(&self, now: std::time::Instant) -> bool {
        self.overlay.as_ref().is_some_and(|o| o.repaint_due(now))
            || self
                .window_overlays
                .values()
                .any(|(_, o)| o.repaint_due(now))
    }
    fn next_overlay_repaint(&self) -> Option<std::time::Instant> {
        self.overlay
            .iter()
            .chain(self.window_overlays.values().map(|(_, o)| o))
            .filter_map(|o| o.next_repaint())
            .min()
    }
    fn set_loading(&mut self, message: Option<String>) -> Result<(), Box<dyn Error>> {
        if message.is_none() && self.overlay.is_none() {
            return Ok(());
        }
        self.ensure_overlay()?;
        if let Some(overlay) = self.overlay.as_mut() {
            overlay.set_loading(message);
        }
        self.window.request_redraw();
        Ok(())
    }
    fn set_overlay_style(&mut self, style: OverlayStyle) {
        for (_, overlay) in self.window_overlays.values_mut() {
            overlay.set_style(style.clone());
        }
        if let Some(overlay) = self.overlay.as_mut() {
            overlay.set_style(style.clone());
        }
        self.window.request_redraw();
        self.overlay_style = style;
    }
    // CAMetalLayer throttles submissions to display refresh. There is no separate
    // compositor tick source, so the frontend uses its unpaced submission branch.
    fn set_clock_active(&self, active: bool) {
        if active {
            self.window.request_redraw();
        }
    }
    fn is_pacing(&self) -> bool {
        false
    }
    fn clear_clock_tick(&self) {}
    fn owned_window_attributes(
        &self,
        attributes: winit::window::WindowAttributes,
    ) -> winit::window::WindowAttributes {
        attributes
    }
    fn submit_scene(&mut self, scene: CompositionScene) -> Option<u64> {
        self.window.request_redraw();
        let widgets = std::mem::take(&mut self.queued_widgets);
        let rendering = self.rasterizer.rendering();
        if rendering.is_some() && self.pending.as_ref().map(|s| s.revision) == rendering {
            let (superseded, mut queued) = self
                .next
                .take()
                .map_or((None, HashMap::new()), |(old, queued)| {
                    (Some(old.revision), queued)
                });
            queued.extend(widgets);
            self.next = Some((scene, queued));
            return superseded;
        }
        self.pending_widgets.extend(widgets);
        self.pending.replace(scene).map(|s| s.revision)
    }
    fn publish_scene(&mut self) -> Result<Option<u64>, String> {
        let Some(scene) = self.pending.as_ref() else {
            return Ok(None);
        };
        LayerTree::validate(scene).map_err(|e| e.to_string())?;
        if !self
            .rasterizer
            .render(scene, &mut self.rasters)
            .map_err(|e| e.to_string())?
        {
            return Ok(None);
        }
        let revision = scene.revision;
        self.published = self.pending.take();
        for (window, widgets) in self.pending_widgets.drain() {
            self.tree.show_native_widgets(window, &widgets);
        }
        if let Some((scene, widgets)) = self.next.take() {
            self.pending = Some(scene);
            self.pending_widgets = widgets;
        }
        Ok(Some(revision))
    }
    fn scene_pending(&self) -> bool {
        self.pending.is_some() && !self.rasterizer.waiting()
    }
    fn reconcile(
        &mut self,
        surfaces: &[SurfaceLayer],
        revision: u64,
    ) -> Result<bool, Box<dyn Error>> {
        let key = (
            revision,
            self.published.as_ref().map_or(0, |s| s.revision),
            self.window.scale_factor().to_bits(),
        );
        if self.reconciled == Some(key) {
            return Ok(false);
        }
        self.tree.reconcile(
            self.published.as_ref(),
            &self.rasters,
            &mut self.rasterizer.retired,
            surfaces,
            &self.surfaces,
            self.window.scale_factor(),
        );
        self.reconciled = Some(key);
        Ok(true)
    }
    fn attach_window(&mut self, root: u64, window: &Window) -> Result<(), Box<dyn Error>> {
        self.tree.attach_window(root, window)?;
        self.reconciled = None;
        Ok(())
    }
    fn detach_window(&mut self, root: u64) {
        if let Some((_, overlay)) =
            root_window(root).and_then(|slot| self.window_overlays.remove(&slot))
        {
            overlay.layer().removeFromSuperlayer();
        }
        self.tree.detach_window(root);
        self.reconciled = None;
    }
    fn show_native_menu(&mut self, control: &polymer_composition::NativeControl) {
        self.tree.show_native_menu(control);
    }
    fn show_native_widgets(&mut self, window: u8, widgets: &[polymer_composition::NativeWidget]) {
        self.queued_widgets.insert(window, widgets.to_vec());
    }
    fn take_native_control_events(&mut self) -> Vec<polymer_composition::NativeControlEvent> {
        self.tree.take_native_control_events()
    }
    fn commit(&self) -> Result<(), Box<dyn Error>> {
        self.tree.commit();
        Ok(())
    }
    fn matches_device(&self, offer: &SurfaceOffer) -> bool {
        offer.metal_resources().is_some()
    }
    fn replace_device(&mut self, offer: &SurfaceOffer) -> Result<(), Box<dyn Error>> {
        if !self.matches_device(offer) {
            return Err("macOS composition requires IOSurface/Metal shared-event resources".into());
        }
        self.surfaces.clear();
        self.reconciled = None;
        Ok(())
    }
    fn import_surface(
        &mut self,
        offer: &SurfaceOffer,
        quarter_turns: u8,
        group: Option<u64>,
    ) -> Result<Option<u64>, Box<dyn Error>> {
        self.reconciled = None;
        self.surfaces.import(offer, quarter_turns, group)
    }
    fn arrange_surface_group(&mut self, group: u64, layout: SurfaceGroupLayout) {
        self.surfaces.arrange(group, layout);
    }
    fn accepts_detached_frames(&self) -> bool {
        false
    }
    fn attach_surface_frames(
        &mut self,
        _connection: u64,
        _frames: SurfaceFrameReceiver,
    ) -> Result<(), Box<dyn Error>> {
        Err("Metal composition receives frames through the frontend capture dispatcher".into())
    }
    fn remove_surface(&mut self, connection: u64) {
        self.reconciled = None;
        self.surfaces.remove(connection);
    }
    fn set_latest(&mut self, connection: u64, frame: polymer_protocol::FrameReady) {
        self.surfaces.set_latest(connection, frame);
    }
    fn received_surfaces(&self, connection: u64) -> Vec<ReceivedSurface> {
        self.surfaces.received(connection)
    }
    fn try_surface_event(&mut self) -> Option<SurfaceFrameEvent> {
        None
    }
    fn has_pending_frame(&self) -> bool {
        self.surfaces.pending()
    }
    fn present_surfaces(
        &mut self,
        corners: &[(u64, f32)],
        _permit_wait: Duration,
    ) -> Result<Option<bool>, String> {
        self.surfaces.present(corners, self.window.scale_factor())
    }
    fn snapshot(&mut self, connection: u64) -> Result<Option<RgbaScreenshot>, String> {
        self.surfaces.snapshot(connection)
    }
    fn open_video(
        &mut self,
        id: u64,
        source: VideoSource,
        sink: VideoSink,
    ) -> Result<(), Box<dyn Error>> {
        self.reconciled = None;
        self.surfaces.open_video(id, source, sink)
    }
    fn control_video(&mut self, id: u64, control: VideoControl) {
        self.surfaces.control_video(id, control);
    }
    fn close_video(&mut self, id: u64) {
        self.reconciled = None;
        self.surfaces.close_video(id);
    }
    fn control_shader(&mut self, target: u64, control: ShaderControl) -> bool {
        self.surfaces.control_shader(target, control)
    }
    fn try_shader_content(&mut self) -> Option<ShaderContent> {
        self.surfaces.try_shader_content()
    }
}
