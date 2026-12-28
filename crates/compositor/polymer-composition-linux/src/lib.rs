//! wgpu composition for Linux: Vello rasterizes shell chunks, and one pass
//! composites them and the egui overlay into the window's swapchain.
#![cfg(target_os = "linux")]
mod frame;
mod gpu;
mod overlay;
mod raster;
mod scene;
mod shader;
mod surfaces;
mod video;
use frame::{FrameRenderer, PresentClock};
use gpu::Gpu;
use overlay::EguiOverlay;
use polymer_composition::overlay::{OverlayPrompt, OverlayState, OverlayStyle};
use polymer_composition::*;
use polymer_renderer::ReceivedSurface;
use polymer_surface::{RgbaScreenshot, SurfaceFrameReceiver, SurfaceOffer};
use raster::{RasterLayer, Rasterizer};
use scene::SceneBatches;
pub use shader::ShaderStage;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    error::Error,
    rc::Rc,
    sync::Arc,
    time::Duration,
};
use surfaces::Surfaces;
use winit::{
    event::WindowEvent,
    window::{Window, WindowId},
};

pub struct LinuxCompositor {
    clock: Option<PresentClock>,
    frame: FrameRenderer,
    windows: HashMap<u8, FrameRenderer>,
    rasterizer: Rasterizer,
    rasters: HashMap<RasterChunkId, RasterLayer>,
    overlay: Option<EguiOverlay>,
    overlay_style: OverlayStyle,
    radius: Option<f32>,
    pending: Option<CompositionScene>,
    published: Option<CompositionScene>,
    surfaces: Surfaces,
    gpu: Gpu,
    window: Arc<Window>,
    recorder: polymer_statistics::RecorderHandle,
    debug: bool,
    cursor: Cell<Option<cursor_icon::CursorIcon>>,
    dirty: Cell<bool>,
    animating: bool,
}

impl LinuxCompositor {
    pub async fn prepare() -> Result<CompositorFactory, Box<dyn Error>> {
        let gpu = Gpu::new().await?;
        let rasterizer = Rasterizer::new(&gpu)?;
        Ok(Box::new(move |window, recorder, wake, debug| {
            let window = Arc::new(window);
            let redraw = window.clone();
            let size = window.inner_size();
            let frame =
                FrameRenderer::new(&gpu, gpu.instance.create_surface(window.clone())?, size)?;
            let overlay = debug.then(|| EguiOverlay::new(&window, recorder.clone(), true));
            let period = window
                .current_monitor()
                .and_then(|monitor| monitor.refresh_rate_millihertz())
                .map_or(Duration::from_micros(16_667), |millihertz| {
                    Duration::from_secs_f64(1000.0 / f64::from(millihertz))
                });
            let clock = frame
                .clock()
                .zip(gpu.vulkan())
                .and_then(|(target, vulkan)| {
                    PresentClock::spawn(&vulkan, target, period, wake)
                        .inspect_err(|error| {
                            tracing::warn!(%error, "polymer: starting the compositor clock failed");
                        })
                        .ok()
                });
            Ok(Rc::new(RefCell::new(Self {
                clock,
                frame,
                windows: HashMap::new(),
                rasterizer,
                rasters: HashMap::new(),
                overlay,
                overlay_style: OverlayStyle::default(),
                radius: None,
                pending: None,
                published: None,
                surfaces: Surfaces::new(&gpu, Arc::new(move || redraw.request_redraw()))?,
                gpu,
                window,
                recorder,
                debug,
                cursor: Cell::new(Some(cursor_icon::CursorIcon::Default)),
                dirty: Cell::new(true),
                animating: false,
            })))
        }))
    }

    fn invalidate(&self) {
        self.dirty.set(true);
        self.window.request_redraw();
    }

    fn ensure_overlay(&mut self) -> &mut EguiOverlay {
        self.overlay.get_or_insert_with(|| {
            let mut overlay = EguiOverlay::new(&self.window, self.recorder.clone(), false);
            overlay.set_style(self.overlay_style.clone());
            overlay.set_shell_cursor(&self.window, self.cursor.get());
            overlay
        })
    }
}

impl Compositor for LinuxCompositor {
    fn consumer_preference(&self) -> polymer_surface::ConsumerPreference {
        polymer_surface::ConsumerPreference::Vulkan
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
    fn dialog_parent(&self) -> Option<DialogParent> {
        DialogParent::of(&self.window)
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
    fn overlay_state(&self) -> Option<&OverlayState> {
        self.overlay.as_deref()
    }
    fn overlay_state_mut(&mut self) -> Option<&mut OverlayState> {
        self.overlay.as_deref_mut()
    }
    fn resize_overlay(&mut self) -> Result<(), Box<dyn Error>> {
        self.frame.resize(self.window.inner_size());
        self.invalidate();
        Ok(())
    }
    /// Presents the whole window: the published scene, then the overlay.
    fn draw_overlay(&mut self) -> Result<bool, Box<dyn Error>> {
        self.frame.resize(self.window.inner_size());
        let overlay_changed = self
            .overlay
            .as_mut()
            .is_some_and(|overlay| overlay.update(&self.gpu, &self.window));
        if !self.dirty.get() && !overlay_changed && !self.surfaces.pending() {
            return Ok(false);
        }
        self.surfaces.latch()?;
        self.surfaces.shade(&self.gpu);
        let size = self.frame.size();
        let scene = self.published.as_ref();
        let now = std::time::Instant::now();
        self.animating = scene.is_some_and(|scene| {
            scene
                .composition_groups
                .iter()
                .flat_map(|group| &group.animations)
                .any(|track| track.progress_at(now) < 1.)
        });
        let mut batches = SceneBatches::collect(scene, &self.rasters, &self.surfaces, size, 0, now);
        if let Some(overlay) = &self.overlay {
            batches.extend(overlay.batches(size));
        }
        let radius = self
            .radius
            .map_or(0.0, |radius| radius * self.window.scale_factor() as f32);
        self.frame.set_radius(radius);
        let mut presented = self.frame.present(&self.gpu, &batches, radius);
        for (slot, frame) in &mut self.windows {
            let batches = SceneBatches::collect(
                scene,
                &self.rasters,
                &self.surfaces,
                frame.size(),
                *slot,
                now,
            );
            presented &= frame.present(&self.gpu, &batches, 0.0);
        }
        self.dirty.set(!presented);
        if !self.debug && self.overlay.as_ref().is_some_and(|overlay| overlay.idle()) {
            self.overlay = None;
            self.set_cursor(self.cursor.get());
        }
        Ok(presented)
    }
    fn show_prompt(&mut self, prompt: OverlayPrompt) -> Result<(), Box<dyn Error>> {
        self.ensure_overlay().push_prompt(prompt);
        self.window.request_redraw();
        Ok(())
    }
    fn set_loading(&mut self, message: Option<String>) -> Result<(), Box<dyn Error>> {
        if message.is_none() && self.overlay.is_none() {
            return Ok(());
        }
        self.ensure_overlay().set_loading(message);
        self.window.request_redraw();
        Ok(())
    }
    fn handle_attached_window_event(&mut self, root: u64, event: &WindowEvent) -> bool {
        let frame = root_window(root).and_then(|slot| self.windows.get_mut(&slot));
        match (frame, event) {
            (Some(frame), WindowEvent::Resized(size)) => {
                frame.resize(*size);
                self.invalidate();
            }
            (Some(_), WindowEvent::RedrawRequested) => self.invalidate(),
            _ => {}
        }
        false
    }
    fn attach_window(&mut self, root: u64, window: &Window) -> Result<(), Box<dyn Error>> {
        let slot = root_window(root).ok_or("not a window root group")?;
        // SAFETY: the caller keeps the native window alive until `detach_window`,
        // which drops this surface first.
        let surface = unsafe {
            self.gpu.instance.create_surface_unsafe(
                vello::wgpu::SurfaceTargetUnsafe::from_display_and_window(window, window)?,
            )?
        };
        let frame = FrameRenderer::new(&self.gpu, surface, window.inner_size())?;
        self.windows.insert(slot, frame);
        self.invalidate();
        Ok(())
    }
    fn detach_window(&mut self, root: u64) {
        if let Some(slot) = root_window(root) {
            self.windows.remove(&slot);
        }
        self.invalidate();
    }
    fn set_frame(&mut self, radius: Option<f32>) {
        self.radius = radius;
        self.invalidate();
    }
    fn set_titlebar(&self, titlebar: bool) {
        self.window.set_decorations(titlebar);
    }
    fn set_overlay_style(&mut self, style: OverlayStyle) {
        if let Some(overlay) = self.overlay.as_mut() {
            overlay.set_style(style.clone());
        }
        self.window.request_redraw();
        self.overlay_style = style;
    }
    fn set_clock_active(&self, active: bool) {
        if let Some(clock) = &self.clock {
            clock.set_active(active || self.animating);
            if clock.is_pacing() {
                return;
            }
        }
        if self.animating {
            self.invalidate();
        } else if active {
            self.window.request_redraw();
        }
    }
    fn is_pacing(&self) -> bool {
        self.clock.as_ref().is_some_and(PresentClock::is_pacing)
    }
    fn clear_clock_tick(&self) {
        if let Some(clock) = &self.clock {
            clock.clear_tick();
        }
        if self.animating {
            self.invalidate();
        }
    }
    fn owned_window_attributes(
        &self,
        attributes: winit::window::WindowAttributes,
    ) -> winit::window::WindowAttributes {
        attributes
    }
    fn submit_scene(&mut self, scene: CompositionScene) -> Option<u64> {
        self.window.request_redraw();
        self.pending.replace(scene).map(|scene| scene.revision)
    }
    fn publish_scene(&mut self) -> Result<Option<u64>, String> {
        let Some(scene) = self.pending.take() else {
            return Ok(None);
        };
        self.rasterizer
            .render(&self.gpu, &scene, &mut self.rasters)
            .map_err(|error| error.to_string())?;
        let revision = scene.revision;
        self.published = Some(scene);
        self.invalidate();
        Ok(Some(revision))
    }
    fn scene_pending(&self) -> bool {
        self.pending.is_some()
    }
    fn reconcile(
        &mut self,
        surfaces: &[SurfaceLayer],
        _revision: u64,
    ) -> Result<bool, Box<dyn Error>> {
        if self.surfaces.layers() == surfaces {
            return Ok(false);
        }
        self.surfaces.place(surfaces);
        self.invalidate();
        Ok(true)
    }
    fn commit(&self) -> Result<(), Box<dyn Error>> {
        self.invalidate();
        Ok(())
    }
    fn matches_device(&self, offer: &SurfaceOffer) -> bool {
        self.surfaces.matches(offer)
    }
    fn replace_device(&mut self, offer: &SurfaceOffer) -> Result<(), Box<dyn Error>> {
        if !self.matches_device(offer) {
            return Err("the stream was exported from another GPU".into());
        }
        self.surfaces.clear();
        Ok(())
    }
    fn import_surface(
        &mut self,
        offer: &SurfaceOffer,
        quarter_turns: u8,
        group: Option<u64>,
    ) -> Result<Option<u64>, Box<dyn Error>> {
        let group = self
            .surfaces
            .import(&self.gpu, offer, quarter_turns, group)?;
        self.invalidate();
        Ok(group)
    }
    fn arrange_surface_group(&mut self, group: u64, layout: SurfaceGroupLayout) {
        self.surfaces.arrange(group, layout);
        self.invalidate();
    }
    fn accepts_detached_frames(&self) -> bool {
        false
    }
    fn attach_surface_frames(
        &mut self,
        _connection: u64,
        _frames: SurfaceFrameReceiver,
    ) -> Result<(), Box<dyn Error>> {
        Err("wgpu composition receives frames through the frontend capture dispatcher".into())
    }
    fn remove_surface(&mut self, connection: u64) {
        self.surfaces.remove(connection);
        self.invalidate();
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
        _corners: &[(u64, f32)],
        _permit_wait: Duration,
    ) -> Result<Option<bool>, String> {
        if !self.surfaces.pending() || self.clock.as_ref().is_some_and(|clock| !clock.landed()) {
            return Ok(None);
        }
        self.dirty.set(true);
        self.draw_overlay()
            .map(|presented| presented.then_some(true))
            .map_err(|error| error.to_string())
    }
    fn snapshot(&mut self, connection: u64) -> Result<Option<RgbaScreenshot>, String> {
        self.surfaces
            .snapshot(connection)
            .map_err(|error| error.to_string())
    }
    fn open_video(
        &mut self,
        id: u64,
        source: VideoSource,
        sink: VideoSink,
    ) -> Result<(), Box<dyn Error>> {
        self.surfaces.open_video(id, source, sink)?;
        self.invalidate();
        Ok(())
    }
    fn control_video(&mut self, id: u64, control: VideoControl) {
        self.surfaces.control_video(id, control);
    }
    fn close_video(&mut self, id: u64) {
        self.surfaces.close_video(id);
        self.invalidate();
    }
    fn control_shader(&mut self, target: u64, control: ShaderControl) -> bool {
        let controlled = self.surfaces.control_shader(target, control);
        self.invalidate();
        controlled
    }
    fn try_shader_content(&mut self) -> Option<ShaderContent> {
        self.surfaces.try_shader_content()
    }
}
