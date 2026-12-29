//! Presents the shell on Android: Vello rasterizes the scene into one wgpu
//! surface, and guest screens are surface-control children of its window.
//! While a session runs, that window is the one embedded in the guest's.
#![cfg(target_os = "android")]
mod animation;
mod backdrop;
mod batch;
mod damage;
mod layers;
mod overlay;
mod raster;
mod shading;
mod surfaces;
mod video;
use animation::Frame;
use jni::{JNIEnv, objects::JObject};
use ndk::native_window::NativeWindow;
use overlay::Overlay;
use polymer_composition::overlay::{OverlayPrompt, OverlayState, OverlayStyle};
use polymer_composition::*;
use polymer_renderer::ReceivedSurface;
use polymer_statistics::RecorderHandle;
use polymer_surface::{RgbaScreenshot, SurfaceFrameReceiver, SurfaceOffer};
use raster::{Device, Presenter};
pub use shading::ShaderStage;
use std::{
    cell::RefCell,
    error::Error,
    rc::Rc,
    sync::{Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use surfaces::Surfaces;
use winit::{
    event::WindowEvent,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window, WindowId},
};

static SESSION: SessionWindow = SessionWindow {
    state: Mutex::new(SessionState {
        window: None,
        size: winit::dpi::PhysicalSize::new(0, 0),
        shown: None,
    }),
    released: Condvar::new(),
};

/// The window embedded in the running session's activity, and the one the
/// compositor shows into, by address.
struct SessionWindow {
    state: Mutex<SessionState>,
    released: Condvar,
}

struct SessionState {
    window: Option<NativeWindow>,
    size: winit::dpi::PhysicalSize<u32>,
    shown: Option<usize>,
}

impl SessionWindow {
    fn lock(&self) -> MutexGuard<'_, SessionState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn show(&self, output: Option<&NativeWindow>) {
        self.lock().shown = output.map(|window| window.ptr().as_ptr() as usize);
        self.released.notify_all();
    }
}

/// A session window that was replaced, which Android destroys once its
/// callback returns.
pub struct SessionRelease(Option<usize>);

impl SessionRelease {
    /// Blocks until no compositor shows into the replaced window, or `timeout` passes. Returns whether none does.
    pub fn wait(self, timeout: Duration) -> bool {
        let Some(window) = self.0 else {
            return true;
        };
        let state = SESSION.lock();
        let (state, _) = SESSION
            .released
            .wait_timeout_while(state, timeout, |state| state.shown == Some(window))
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.shown != Some(window)
    }
}

pub struct AndroidCompositor {
    presenter: Presenter,
    surfaces: Surfaces,
    output: Option<NativeWindow>,
    shell_shown: bool,
    window: Window,
    pending: Option<Frame>,
    shown: Option<Frame>,
    overlay: Option<Overlay>,
    overlay_style: OverlayStyle,
    recorder: RecorderHandle,
}

impl AndroidCompositor {
    pub async fn prepare() -> Result<CompositorFactory, Box<dyn Error>> {
        let gpu = Device::new().await?;
        Ok(Box::new(move |window, recorder, wake, _debug| {
            let output =
                Self::shell_window(&window).ok_or("the shell window has no native window")?;
            // SAFETY: the compositor drops its presenter before its output.
            let presenter = unsafe { Presenter::new(gpu, &output)? };
            let redraw = std::sync::Arc::new(move || {
                wake(WindowCommand::ShellRasterReady);
            });
            Ok(Rc::new(RefCell::new(Self {
                presenter,
                surfaces: Surfaces::new(output.clone(), redraw),
                output: Some(output),
                shell_shown: true,
                window,
                pending: None,
                shown: None,
                overlay: None,
                overlay_style: OverlayStyle::default(),
                recorder,
            })))
        }))
    }

    /// Records the window embedded in the running session's activity, or its
    /// loss when `surface` is null; the shell moves there on its next retarget.
    ///
    /// # Safety
    /// `surface` must be null or an `android.view.Surface`.
    pub unsafe fn set_session_surface(env: &JNIEnv, surface: &JObject) -> SessionRelease {
        let window = (!surface.is_null())
            .then(|| unsafe { NativeWindow::from_surface(env.get_raw(), surface.as_raw()) })
            .flatten();
        let mut session = SESSION.lock();
        session.size = window
            .as_ref()
            .map_or(winit::dpi::PhysicalSize::new(0, 0), |window| {
                winit::dpi::PhysicalSize::new(
                    window.width().max(0) as u32,
                    window.height().max(0) as u32,
                )
            });
        let replaced = std::mem::replace(&mut session.window, window);
        SessionRelease(replaced.map(|window| window.ptr().as_ptr() as usize))
    }

    pub fn set_session_size(width: u32, height: u32) {
        let mut session = SESSION.lock();
        if session.window.is_some() && width != 0 && height != 0 {
            session.size = winit::dpi::PhysicalSize::new(width, height);
        }
    }

    fn shell_window(window: &Window) -> Option<NativeWindow> {
        let RawWindowHandle::AndroidNdk(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: winit's handle is a live window until it suspends.
        Some(unsafe { NativeWindow::clone_from_ptr(handle.a_native_window.cast()) })
    }

    fn ensure_overlay(&mut self) -> &mut Overlay {
        self.overlay.get_or_insert_with(|| {
            let mut overlay = Overlay::new(&self.window, self.recorder.clone());
            overlay.set_style(self.overlay_style.clone());
            overlay
        })
    }

    /// Moves the shell to the session's window while one exists, else to its
    /// own window while that is shown.
    fn show_in_output(&mut self) -> Result<(), Box<dyn Error>> {
        let session = SESSION.lock().window.clone();
        let output = session.or_else(|| {
            self.shell_shown
                .then(|| Self::shell_window(&self.window))
                .flatten()
        });
        if output.as_ref().map(NativeWindow::ptr) == self.output.as_ref().map(NativeWindow::ptr) {
            return Ok(());
        }
        self.surfaces.suspend();
        self.presenter.suspend();
        self.output = output;
        SESSION.show(self.output.as_ref());
        let Some(output) = &self.output else {
            return Ok(());
        };
        // SAFETY: the presenter is suspended before its output is replaced.
        unsafe { self.presenter.resume(output)? };
        self.surfaces.resume(output)?;
        if let Some(frame) = &self.shown {
            self.presenter
                .present(&frame.scene, self.surfaces.layers(), self.overlay.as_ref())?;
        }
        self.window.request_redraw();
        Ok(())
    }
}

impl Drop for AndroidCompositor {
    fn drop(&mut self) {
        self.surfaces.suspend();
        self.presenter.suspend();
        SESSION.show(None);
    }
}

impl Compositor for AndroidCompositor {
    fn consumer_preference(&self) -> polymer_surface::ConsumerPreference {
        polymer_surface::ConsumerPreference::Vulkan
    }
    fn id(&self) -> WindowId {
        self.window.id()
    }
    fn size(&self) -> winit::dpi::PhysicalSize<u32> {
        let session = SESSION.lock();
        if session.window.is_some() && session.size.width != 0 && session.size.height != 0 {
            session.size
        } else {
            self.window.inner_size()
        }
    }
    fn scale_factor(&self) -> f32 {
        self.window.scale_factor() as f32
    }
    fn request_redraw(&self) {
        self.window.request_redraw();
    }
    fn set_cursor(&self, _icon: Option<cursor_icon::CursorIcon>) {}
    fn set_title(&self, _title: &str) {}
    fn minimize(&self) {}
    fn toggle_maximized(&self) {}
    fn drag_window(&self) {}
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
    fn focus_host(&self) {}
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
    fn suspend(&mut self) {
        self.shell_shown = false;
        if let Err(error) = self.show_in_output() {
            tracing::error!(%error, "polymer: could not move the shell to the session window");
        }
    }
    fn resume(&mut self) -> Result<(), Box<dyn Error>> {
        self.shell_shown = true;
        self.show_in_output()
    }
    fn retarget(&mut self) -> Result<(), Box<dyn Error>> {
        self.show_in_output()
    }
    fn overlay_state(&self) -> Option<&OverlayState> {
        self.overlay.as_deref()
    }
    fn overlay_state_mut(&mut self) -> Option<&mut OverlayState> {
        self.overlay.as_deref_mut()
    }
    fn resize_overlay(&mut self) -> Result<(), Box<dyn Error>> {
        Ok(())
    }
    /// Presents the shown scene again when the overlay's appearance changed.
    fn draw_overlay(&mut self) -> Result<bool, Box<dyn Error>> {
        let Some(overlay) = self.overlay.as_mut() else {
            return Ok(false);
        };
        if !self.presenter.update_overlay(overlay, &self.window) {
            return Ok(false);
        }
        if overlay.idle() {
            self.overlay = None;
        }
        if let Some(frame) = &self.shown {
            self.presenter
                .present(&frame.scene, self.surfaces.layers(), self.overlay.as_ref())?;
        }
        Ok(true)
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
    fn set_overlay_style(&mut self, style: OverlayStyle) {
        if let Some(overlay) = self.overlay.as_mut() {
            overlay.set_style(style.clone());
        }
        self.window.request_redraw();
        self.overlay_style = style;
    }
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
        self.pending
            .replace(scene.into())
            .map(|frame| frame.scene.revision)
    }
    fn publish_scene(&mut self) -> Result<Option<u64>, String> {
        if !self.scene_pending() {
            return Ok(None);
        }
        let Some(frame) = self.pending.as_mut().or(self.shown.as_mut()) else {
            return Ok(None);
        };
        frame.sample();
        if !self
            .presenter
            .present(&frame.scene, self.surfaces.layers(), self.overlay.as_ref())
            .map_err(|error| error.to_string())?
        {
            frame.next = Some(Instant::now() + Duration::from_millis(16));
            return Ok(None);
        }
        let Some(frame) = self.pending.take() else {
            return Ok(None);
        };
        let revision = frame.scene.revision;
        self.shown = Some(frame);
        Ok(Some(revision))
    }
    fn next_scene_frame(&self) -> Option<Instant> {
        self.output.as_ref()?;
        self.shown.as_ref()?.next
    }
    fn scene_pending(&self) -> bool {
        self.pending.is_some()
            || self
                .next_scene_frame()
                .is_some_and(|due| due <= Instant::now())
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
        if let Some(frame) = &self.shown {
            self.presenter
                .present(&frame.scene, self.surfaces.layers(), self.overlay.as_ref())?;
        }
        Ok(true)
    }
    fn commit(&self) -> Result<(), Box<dyn Error>> {
        Ok(())
    }
    fn matches_device(&self, offer: &SurfaceOffer) -> bool {
        Surfaces::matches(offer)
    }
    fn replace_device(&mut self, offer: &SurfaceOffer) -> Result<(), Box<dyn Error>> {
        if !Surfaces::matches(offer) {
            return Err("the stream has no image reader".into());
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
        self.surfaces.import(offer, quarter_turns, group)?;
        Ok(group)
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
        Err("Android composition receives frames through its streams".into())
    }
    fn remove_surface(&mut self, connection: u64) {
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
        _corners: &[(u64, f32)],
        _permit_wait: Duration,
    ) -> Result<Option<bool>, String> {
        if !self.surfaces.pending() {
            return Ok(None);
        }
        self.surfaces
            .present()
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
        self.presenter.gpu.videos.open(id, source, sink)
    }
    fn control_video(&mut self, id: u64, control: VideoControl) {
        self.presenter.gpu.videos.control(id, control);
    }
    fn close_video(&mut self, id: u64) {
        self.presenter.gpu.videos.close(id);
    }
    fn control_shader(&mut self, target: u64, control: ShaderControl) -> bool {
        self.surfaces.control_shader(target, control)
    }
    fn try_shader_content(&mut self) -> Option<ShaderContent> {
        self.surfaces.try_shader_content()
    }
}
