//! Presents the shell on Android: Vello rasterizes the scene into one wgpu
//! surface, and guest screens are surface-control children of its window.
#![cfg(target_os = "android")]
mod raster;
mod surfaces;
use polymer_composition::overlay::{OverlayPrompt, OverlayStyle};
use polymer_composition::*;
use polymer_renderer::ReceivedSurface;
use polymer_surface::{RgbaScreenshot, SurfaceFrameReceiver, SurfaceOffer};
use raster::{Device, Presenter};
use std::{cell::RefCell, error::Error, rc::Rc, time::Duration};
use surfaces::Surfaces;
use winit::{
    event::WindowEvent,
    window::{Window, WindowId},
};

pub struct AndroidCompositor {
    presenter: Presenter,
    surfaces: Surfaces,
    window: Window,
    pending: Option<CompositionScene>,
    shown: Option<CompositionScene>,
}

impl AndroidCompositor {
    pub async fn prepare() -> Result<CompositorFactory, Box<dyn Error>> {
        let gpu = Device::new().await?;
        Ok(Box::new(move |window, _recorder, _wake, _debug| {
            // SAFETY: the compositor drops its presenter before its window.
            let presenter = unsafe { Presenter::new(gpu, &window)? };
            Ok(Rc::new(RefCell::new(Self {
                presenter,
                surfaces: Surfaces::new(),
                window,
                pending: None,
                shown: None,
            })))
        }))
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
        self.window.inner_size()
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
    fn handle_window_event(&mut self, _event: &WindowEvent) -> bool {
        false
    }
    fn suspend(&mut self) {
        self.surfaces.suspend();
        self.presenter.suspend();
    }
    fn resume(&mut self) -> Result<(), Box<dyn Error>> {
        // SAFETY: the compositor drops its presenter before its window.
        unsafe { self.presenter.resume(&self.window)? };
        self.surfaces.resume(&self.window)?;
        if let Some(scene) = &self.shown {
            self.presenter.present(scene)?;
        }
        self.window.request_redraw();
        Ok(())
    }
    fn overlay_state(&self) -> Option<&overlay::OverlayState> {
        None
    }
    fn overlay_state_mut(&mut self) -> Option<&mut overlay::OverlayState> {
        None
    }
    fn resize_overlay(&mut self) -> Result<(), Box<dyn Error>> {
        Ok(())
    }
    fn draw_overlay(&mut self) -> Result<bool, Box<dyn Error>> {
        Ok(false)
    }
    fn show_prompt(&mut self, _prompt: OverlayPrompt) -> Result<(), Box<dyn Error>> {
        Err("prompts are not available on Android".into())
    }
    fn set_loading(&mut self, _message: Option<String>) -> Result<(), Box<dyn Error>> {
        Ok(())
    }
    fn set_overlay_style(&mut self, _style: OverlayStyle) {}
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
        self.pending.replace(scene).map(|scene| scene.revision)
    }
    fn publish_scene(&mut self) -> Result<Option<u64>, String> {
        let Some(scene) = self.pending.take() else {
            return Ok(None);
        };
        self.presenter
            .present(&scene)
            .map_err(|error| error.to_string())?;
        let revision = scene.revision;
        self.shown = Some(scene);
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
        _group: Option<u64>,
    ) -> Result<Option<u64>, Box<dyn Error>> {
        self.surfaces.import(&self.window, offer, quarter_turns)?;
        Ok(None)
    }
    fn arrange_surface_group(&mut self, _group: u64, _layout: SurfaceGroupLayout) {}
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
    fn snapshot(&mut self, _connection: u64) -> Result<Option<RgbaScreenshot>, String> {
        Ok(None)
    }
    fn open_video(
        &mut self,
        _id: u64,
        _source: VideoSource,
        _sink: VideoSink,
    ) -> Result<(), Box<dyn Error>> {
        Err("video is not available on Android yet".into())
    }
    fn control_video(&mut self, _id: u64, _control: VideoControl) {}
    fn close_video(&mut self, _id: u64) {}
    fn control_shader(&mut self, _target: u64, _control: ShaderControl) -> bool {
        false
    }
    fn try_shader_content(&mut self) -> Option<ShaderContent> {
        None
    }
}
