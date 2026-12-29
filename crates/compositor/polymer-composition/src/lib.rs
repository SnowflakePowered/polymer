//! Native window and retained composition boundary for Polymer frontends.
//! Scene descriptions carry no native graphics resources or DOM objects.
mod dialog;
mod events;
pub mod overlay;
mod scene;
mod shader;
mod video;
pub use dialog::DialogParent;
pub use events::*;
use polymer_renderer::ReceivedSurface;
use polymer_renderer::egui::InputDiagnostics;
use polymer_statistics::RecorderHandle;
use polymer_surface::{RgbaScreenshot, SurfaceFrameReceiver, SurfaceOffer};
pub use scene::*;
pub use shader::*;
use std::{
    cell::RefCell,
    error::Error,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
pub use video::*;
use winit::{
    event::WindowEvent,
    window::{Window, WindowId},
};

/// Confined to the event-loop thread; backend workers own their own GPU state.
pub type CompositorHandle = Rc<RefCell<dyn Compositor>>;
pub type Wake = Arc<dyn Fn(WindowCommand) -> bool + Send + Sync>;
pub type CompositorFactory =
    Box<dyn FnOnce(Window, RecorderHandle, Wake, bool) -> Result<CompositorHandle, Box<dyn Error>>>;
pub struct SurfaceFrameEvent {
    pub connection: u64,
    pub update: polymer_surface::SurfaceFrameUpdate,
    pub observed_qpc: u64,
}
/// Owns the window's device domain, imported surfaces, raster publications and pacing.
/// Surface registration follows successful capture acceptance; removing a surface
/// retires its worker and native content before its capture lease is revoked.
pub trait Compositor {
    fn consumer_preference(&self) -> polymer_surface::ConsumerPreference;
    fn id(&self) -> WindowId;
    fn size(&self) -> winit::dpi::PhysicalSize<u32>;
    fn scale_factor(&self) -> f32;
    fn request_redraw(&self);
    fn set_cursor(&self, icon: Option<cursor_icon::CursorIcon>);
    fn set_title(&self, title: &str);
    fn minimize(&self);
    fn toggle_maximized(&self);
    fn drag_window(&self);
    fn dialog_parent(&self) -> Option<DialogParent>;
    fn set_ime_enabled(&self, enabled: bool);
    fn set_ime_cursor_area(&self, x: f32, y: f32, width: f32, height: f32);
    fn focus_host(&self);
    fn handle_window_event(&mut self, event: &WindowEvent) -> bool;
    fn overlay_state(&self) -> Option<&overlay::OverlayState>;
    fn overlay_state_mut(&mut self) -> Option<&mut overlay::OverlayState>;
    /// The platform took the window's surface away, as Android does when the
    /// app leaves the foreground.
    fn suspend(&mut self) {}
    /// The platform gave the window a new surface.
    fn resume(&mut self) -> Result<(), Box<dyn Error>> {
        Ok(())
    }
    /// The platform gave or took a window outside the shell's own that the
    /// shell shows in, as Android does for a running session.
    fn retarget(&mut self) -> Result<(), Box<dyn Error>> {
        Ok(())
    }
    fn note_overlay_interaction(&mut self, now: Instant) {
        if let Some(overlay) = self.overlay_state_mut() {
            overlay.note_interaction(now);
        }
    }
    fn resize_overlay(&mut self) -> Result<(), Box<dyn Error>>;
    fn draw_overlay(&mut self) -> Result<bool, Box<dyn Error>>;
    fn overlay_repaint_due(&self, now: Instant) -> bool {
        self.overlay_state()
            .is_some_and(|overlay| overlay.repaint_due(now))
    }
    fn next_overlay_repaint(&self) -> Option<Instant> {
        self.overlay_state()
            .and_then(|overlay| overlay.next_repaint())
    }
    fn request_overlay_repaint(&mut self) {
        if let Some(overlay) = self.overlay_state_mut() {
            overlay.request_immediate_repaint();
        }
    }
    fn set_overlay_note(&mut self, note: &str) {
        if let Some(overlay) = self.overlay_state_mut() {
            overlay.set_note(note);
        }
    }
    /// Queues a modal prompt over the whole window, creating the overlay when needed.
    fn show_prompt(&mut self, prompt: overlay::OverlayPrompt) -> Result<(), Box<dyn Error>>;
    /// Queues a modal prompt over the attached window of root group `root`.
    /// Backends that draw prompts only in the main window show it there.
    fn show_window_prompt(
        &mut self,
        _root: u64,
        _window: Rc<Window>,
        prompt: overlay::OverlayPrompt,
    ) -> Result<(), Box<dyn Error>> {
        self.show_prompt(prompt)
    }
    /// Feeds an event of the attached window of root group `root` to the
    /// prompt shown there. Returns true when the prompt took it.
    fn handle_attached_window_event(&mut self, _root: u64, _event: &WindowEvent) -> bool {
        false
    }
    /// Shows or clears a progress card over the whole window.
    fn set_loading(&mut self, message: Option<String>) -> Result<(), Box<dyn Error>>;
    fn prompt_action(&mut self, action: overlay::PromptAction) {
        if let Some(overlay) = self.overlay_state_mut() {
            overlay.prompt_action(action);
            self.request_redraw();
        }
    }
    /// Restyles prompts and the loading card, including ones not shown yet.
    fn set_overlay_style(&mut self, style: overlay::OverlayStyle);
    /// Replaces the system window backdrop with a blurred view of what lies
    /// behind the window, clipped to `radius` logical pixels at the corners.
    fn set_frame(&mut self, _radius: Option<f32>) {}
    /// Shows or hides the window system's title bar and borders.
    fn set_titlebar(&self, _titlebar: bool) {}
    /// Draws the `--debug` statistics bar along the bottom edge instead of the top.
    fn set_debug_bar_bottom(&mut self, bottom: bool) {
        if let Some(overlay) = self.overlay_state_mut() {
            overlay.set_debug_bar_bottom(bottom);
        }
    }
    fn prompt_open(&self) -> bool {
        self.overlay_state()
            .is_some_and(|overlay| overlay.prompt_open())
    }
    fn set_input_diagnostics(&mut self, diagnostics: InputDiagnostics) {
        if let Some(overlay) = self.overlay_state_mut() {
            overlay.set_input_diagnostics(diagnostics);
        }
    }
    fn set_backend(&mut self, backend: String) {
        if let Some(overlay) = self.overlay_state_mut() {
            overlay.set_backend(backend);
        }
    }
    fn add_surface(
        &mut self,
        connection: u64,
        surface: u64,
        target: u32,
        extent: polymer_renderer::Extent,
    ) {
        if let Some(overlay) = self.overlay_state_mut() {
            overlay.add_surface(connection, surface, target, extent);
        }
    }
    fn observe_frame_at(
        &mut self,
        connection: u64,
        frame: polymer_protocol::FrameReady,
        observed_qpc: Option<u64>,
    ) {
        if let Some(overlay) = self.overlay_state_mut() {
            overlay.observe_frame_at(connection, frame, observed_qpc);
        }
    }
    fn remove_target(&mut self, connection: u64) {
        if let Some(overlay) = self.overlay_state_mut() {
            overlay.remove_target(connection);
        }
    }
    fn record_present(&mut self, carried_new_frame: bool) {
        if let Some(overlay) = self.overlay_state_mut() {
            overlay.record_present(carried_new_frame);
        }
    }
    fn record_clock(&mut self) {
        if let Some(overlay) = self.overlay_state_mut() {
            overlay.record_clock();
        }
    }
    fn set_clock_active(&self, active: bool);
    fn is_pacing(&self) -> bool;
    fn clear_clock_tick(&self);
    fn owned_window_attributes(
        &self,
        attributes: winit::window::WindowAttributes,
    ) -> winit::window::WindowAttributes;
    /// Presents the content of the window root group `root` (see
    /// [`window_root`]) in `window`, which must outlive the attachment.
    fn attach_window(&mut self, _root: u64, _window: &Window) -> Result<(), Box<dyn Error>> {
        Err("this compositor presents a single window".into())
    }
    fn detach_window(&mut self, _root: u64) {}
    /// Places platform controls over the shell elements that ask for them.
    fn show_native_menu(&mut self, _control: &NativeControl) {}
    /// Shows `widgets` over the shell content of `window`, replacing the last set.
    fn show_native_widgets(&mut self, _window: u8, _widgets: &[NativeWidget]) {}
    fn take_native_control_events(&mut self) -> Vec<NativeControlEvent> {
        Vec::new()
    }
    /// Returns the revision of a queued scene superseded before rasterization.
    fn submit_scene(&mut self, scene: CompositionScene) -> Option<u64>;
    /// Returns a revision only once all raster layers for it have been published.
    fn publish_scene(&mut self) -> Result<Option<u64>, String>;
    fn scene_pending(&self) -> bool;
    fn next_scene_frame(&self) -> Option<Instant> {
        None
    }
    fn reconcile(
        &mut self,
        surfaces: &[SurfaceLayer],
        revision: u64,
    ) -> Result<bool, Box<dyn Error>>;
    fn commit(&self) -> Result<(), Box<dyn Error>>;
    fn matches_device(&self, offer: &SurfaceOffer) -> bool;
    fn replace_device(&mut self, offer: &SurfaceOffer) -> Result<(), Box<dyn Error>>;
    /// Returns the surface group the stream joined, which is `None` whenever
    /// the backend presents it on its own swapchain instead.
    fn import_surface(
        &mut self,
        offer: &SurfaceOffer,
        quarter_turns: u8,
        group: Option<u64>,
    ) -> Result<Option<u64>, Box<dyn Error>>;
    fn arrange_surface_group(&mut self, group: u64, layout: SurfaceGroupLayout);
    fn accepts_detached_frames(&self) -> bool;
    fn attach_surface_frames(
        &mut self,
        connection: u64,
        frames: SurfaceFrameReceiver,
    ) -> Result<(), Box<dyn Error>>;
    fn remove_surface(&mut self, connection: u64);
    fn set_latest(&mut self, connection: u64, frame: polymer_protocol::FrameReady);
    fn received_surfaces(&self, connection: u64) -> Vec<ReceivedSurface>;
    fn try_surface_event(&mut self) -> Option<SurfaceFrameEvent>;
    fn has_pending_frame(&self) -> bool;
    fn present_surfaces(
        &mut self,
        corners: &[(u64, f32)],
        permit_wait: Duration,
    ) -> Result<Option<bool>, String>;
    fn snapshot(&mut self, connection: u64) -> Result<Option<RgbaScreenshot>, String>;
    fn open_video(
        &mut self,
        id: u64,
        source: VideoSource,
        sink: VideoSink,
    ) -> Result<(), Box<dyn Error>>;
    fn control_video(&mut self, id: u64, control: VideoControl);
    fn close_video(&mut self, id: u64);
    /// Controls the shader of a surface group, or of a captured stream presented
    /// on its own. Returns whether a presenter for `target` received it.
    fn control_shader(&mut self, target: u64, control: ShaderControl) -> bool;
    fn try_shader_content(&mut self) -> Option<ShaderContent>;
}
