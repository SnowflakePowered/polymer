//! Windows window, native composition target, overlay and pacing ownership.
#![allow(unsafe_code)]
mod clock;
mod overlay;
use clock::CompositorClock;
use overlay::EguiOverlay;
use polymer_composition::overlay::{OverlayPrompt, OverlayStyle};
use polymer_renderer::Extent;
use polymer_statistics::RecorderHandle;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, error::Error, ffi::c_void, sync::Arc};
use windows::{
    UI::Composition::{
        CompositionRoundedRectangleGeometry, CompositionStretch, Compositor, ContainerVisual,
        Core::CompositorController, Desktop::DesktopWindowTarget, SpriteVisual,
    },
    Win32::{
        Foundation::HWND,
        System::WinRT::Composition::{ICompositorDesktopInterop, ICompositorInterop},
    },
    core::{IUnknown, Interface},
};
use windows_numerics::Vector2;

use polymer_composition::WindowCommand;
use winit::{
    event::WindowEvent,
    window::{Window, WindowId},
};
/// Sole owner of the native shell window and all window-attached composition,
/// overlay, and pacing resources.
pub(crate) struct WindowManager {
    window: Window,
    composition: CompositionTree,
    overlay: Option<EguiOverlay>,
    overlay_style: OverlayStyle,
    clock: CompositorClock,
    recorder: RecorderHandle,
    debug: bool,
    cursor: Cell<Option<cursor_icon::CursorIcon>>,
}

impl WindowManager {
    pub fn new(
        window: Window,
        recorder: RecorderHandle,
        wake: Arc<dyn Fn(WindowCommand) -> bool + Send + Sync>,
        debug: bool,
    ) -> Result<Self, Box<dyn Error>> {
        let composition = CompositionTree::new(&window)?;
        let overlay = if debug {
            let mut overlay = EguiOverlay::new(&window, recorder.clone(), true)?;
            composition.set_egui_overlay_content(&overlay.content()?)?;
            overlay.draw(&window)?;
            Some(overlay)
        } else {
            None
        };
        composition.commit()?;
        Ok(Self {
            window,
            composition,
            overlay,
            clock: CompositorClock::spawn(wake)?,
            recorder,
            debug,
            cursor: Cell::new(Some(cursor_icon::CursorIcon::Default)),
            overlay_style: OverlayStyle::default(),
        })
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub(crate) fn native_handle(&self) -> Result<HWND, Box<dyn Error>> {
        Ok(WindowTarget::new(&self.window)?.0)
    }

    pub fn size(&self) -> winit::dpi::PhysicalSize<u32> {
        self.window.inner_size()
    }

    pub fn scale_factor(&self) -> f32 {
        self.window.scale_factor() as f32
    }

    pub fn surface(&self, width: u32, height: u32) -> SurfaceWindow<'_> {
        SurfaceWindow::new(&self.window, width, height)
    }

    pub fn compositor(&self) -> Compositor {
        self.composition.compositor.clone()
    }

    pub fn request_redraw(&self) {
        self.window.request_redraw();
    }

    pub fn set_cursor(&self, icon: Option<cursor_icon::CursorIcon>) {
        self.cursor.set(icon);
        if let Some(overlay) = &self.overlay {
            overlay.set_shell_cursor(&self.window, icon);
            if !overlay.idle() {
                return;
            }
        }
        self.window.set_cursor(icon.unwrap_or_default());
        self.window.set_cursor_visible(icon.is_some());
    }

    pub fn dialog_parent(&self) -> Option<polymer_composition::DialogParent> {
        polymer_composition::DialogParent::of(&self.window)
    }

    pub fn set_title(&self, title: &str) {
        self.window.set_title(title);
    }

    pub fn minimize(&self) {
        self.window.set_minimized(true);
    }

    pub fn toggle_maximized(&self) {
        self.window.set_maximized(!self.window.is_maximized());
    }

    pub fn drag_window(&self) {
        if let Err(error) = self.window.drag_window() {
            tracing::warn!(%error, "polymer: could not drag the shell window");
        }
    }

    pub fn set_ime_enabled(&self, enabled: bool) {
        self.window.set_ime_allowed(enabled);
    }

    pub fn set_ime_cursor_area(&self, x: f32, y: f32, width: f32, height: f32) {
        self.window.set_ime_cursor_area(
            winit::dpi::LogicalPosition::new(x, y),
            winit::dpi::LogicalSize::new(width, height),
        );
    }

    pub fn set_shell_root(&self, root: &ContainerVisual) -> windows::core::Result<()> {
        self.composition.set_shell_root(root)
    }

    /// A composition target for another window, drawn by this window's
    /// compositor so visuals can move between the two. The target must not
    /// outlive `window`.
    pub fn window_target(&self, window: &Window) -> Result<DesktopWindowTarget, Box<dyn Error>> {
        let host = WindowTarget::new(window)?;
        let desktop: ICompositorDesktopInterop = self.composition.compositor.cast()?;
        // SAFETY: the caller drops the target before the window it was made for.
        Ok(unsafe { desktop.CreateDesktopWindowTarget(host.0, true)? })
    }

    pub fn commit(&self) -> windows::core::Result<()> {
        self.composition.commit()
    }

    pub fn set_frame(&mut self, radius: Option<f32>) -> windows::core::Result<()> {
        let radius = radius.map(|radius| radius * self.window.scale_factor() as f32);
        self.composition.set_frame(radius, self.window.inner_size())
    }

    pub fn focus_host(&self) {
        self.composition.focus_host();
    }

    pub fn overlay_state(&self) -> Option<&polymer_composition::overlay::OverlayState> {
        self.overlay.as_deref()
    }

    pub fn overlay_state_mut(&mut self) -> Option<&mut polymer_composition::overlay::OverlayState> {
        self.overlay.as_deref_mut()
    }

    pub fn handle_window_event(&mut self, event: &WindowEvent) -> bool {
        if let WindowEvent::Resized(size) = event {
            let _ = self.composition.resize_frame(*size);
        }
        let Some(overlay) = self.overlay.as_mut() else {
            return false;
        };
        let response = overlay.on_window_event(&self.window, event);
        if response.repaint && !matches!(event, WindowEvent::RedrawRequested) {
            self.window.request_redraw();
        }
        response.consumed || overlay.prompt_open()
    }

    pub fn resize_overlay(&mut self) -> Result<(), Box<dyn Error>> {
        self.overlay
            .as_mut()
            .map_or(Ok(()), |overlay| overlay.resize(&self.window))
    }

    pub fn draw_overlay(&mut self) -> Result<bool, Box<dyn Error>> {
        let presented = self
            .overlay
            .as_mut()
            .map_or(Ok(false), |overlay| overlay.draw(&self.window))?;
        if !self.debug && self.overlay.as_ref().is_some_and(|overlay| overlay.idle()) {
            self.composition.clear_egui_overlay_content()?;
            self.composition.commit()?;
            self.overlay = None;
            self.set_cursor(self.cursor.get());
        }
        Ok(presented)
    }

    fn ensure_overlay(&mut self) -> Result<&mut EguiOverlay, Box<dyn Error>> {
        if self.overlay.is_none() {
            let mut overlay = EguiOverlay::new(&self.window, self.recorder.clone(), false)?;
            overlay.set_style(self.overlay_style.clone());
            self.composition
                .set_egui_overlay_content(&overlay.content()?)?;
            self.composition.commit()?;
            overlay.set_shell_cursor(&self.window, self.cursor.get());
            self.overlay = Some(overlay);
        }
        self.overlay
            .as_mut()
            .ok_or_else(|| "the overlay could not be created".into())
    }

    pub fn show_prompt(&mut self, prompt: OverlayPrompt) -> Result<(), Box<dyn Error>> {
        self.ensure_overlay()?.push_prompt(prompt);
        self.window.request_redraw();
        Ok(())
    }

    pub fn set_loading(&mut self, message: Option<String>) -> Result<(), Box<dyn Error>> {
        if message.is_none() && self.overlay.is_none() {
            return Ok(());
        }
        self.ensure_overlay()?.set_loading(message);
        self.window.request_redraw();
        Ok(())
    }

    pub fn set_overlay_style(&mut self, style: OverlayStyle) {
        if let Some(overlay) = self.overlay.as_mut() {
            overlay.set_style(style.clone());
            self.window.request_redraw();
        }
        self.overlay_style = style;
    }

    pub fn set_clock_active(&self, active: bool) {
        self.clock.set_active(active);
    }

    pub fn is_pacing(&self) -> bool {
        self.clock.is_pacing()
    }

    pub fn clear_clock_tick(&self) {
        self.clock.clear_tick();
    }
}

struct CompositionTree {
    host: WindowTarget,
    controller: CompositorController,
    compositor: Compositor,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    backdrop: SpriteVisual,
    frame: Option<CompositionRoundedRectangleGeometry>,
    overlay: SpriteVisual,
}

/// Opaque native host-window target. Native handle extraction and operations
/// stay in this platform adapter instead of leaking into DOM/input code.
struct WindowTarget(HWND);

impl WindowTarget {
    fn new(window: &Window) -> Result<Self, Box<dyn Error>> {
        match window.window_handle()?.as_raw() {
            RawWindowHandle::Win32(handle) => Ok(Self(HWND(handle.hwnd.get() as *mut c_void))),
            _ => Err("Polymer composition requires a Win32 window".into()),
        }
    }

    fn focus(&self) {
        // SAFETY: CompositionTree cannot outlive the winit window used to
        // create it, and the target stores only that live host handle.
        let _ = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(self.0)) };
    }
}

impl CompositionTree {
    fn new(window: &Window) -> Result<Self, Box<dyn Error>> {
        let host = WindowTarget::new(window)?;

        let controller = CompositorController::new()?;
        let compositor = controller.Compositor()?;
        let desktop: ICompositorDesktopInterop = compositor.cast()?;
        // SAFETY: the desktop target retains the live HWND for the lifetime of
        // this tree, and WindowTarget cannot outlive its winit Window.
        let target = unsafe { desktop.CreateDesktopWindowTarget(host.0, true)? };
        let root = compositor.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        target.SetRoot(&root)?;

        let backdrop = compositor.CreateSpriteVisual()?;
        backdrop.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        root.Children()?.InsertAtTop(&backdrop)?;
        let overlay = compositor.CreateSpriteVisual()?;
        overlay.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        root.Children()?.InsertAtTop(&overlay)?;
        controller.Commit()?;

        Ok(Self {
            host,
            controller,
            compositor,
            _target: target,
            root,
            backdrop,
            frame: None,
            overlay,
        })
    }

    pub fn focus_host(&self) {
        self.host.focus();
    }

    pub fn set_egui_overlay_content(&self, content: &IUnknown) -> Result<(), windows::core::Error> {
        let brush = self.surface_brush(content)?;
        self.overlay.SetBrush(&brush)
    }

    pub fn clear_egui_overlay_content(&self) -> Result<(), windows::core::Error> {
        self.overlay.SetBrush(None)
    }

    pub fn set_shell_root(&self, shell: &ContainerVisual) -> windows::core::Result<()> {
        let children = self.root.Children()?;
        children.RemoveAll()?;
        children.InsertAtTop(&self.backdrop)?;
        children.InsertAtTop(shell)?;
        children.InsertAtTop(&self.overlay)
    }

    fn set_frame(
        &mut self,
        radius: Option<f32>,
        size: winit::dpi::PhysicalSize<u32>,
    ) -> windows::core::Result<()> {
        use windows::Win32::{
            Foundation::{FALSE, TRUE},
            Graphics::Dwm::{
                DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT,
                DWMWA_COLOR_NONE, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_HOSTBACKDROPBRUSH,
                DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_DONOTROUND,
                DwmSetWindowAttribute,
            },
        };
        let (host, corners, border, backdrop) = match radius {
            Some(_) => (TRUE, DWMWCP_DONOTROUND, DWMWA_COLOR_NONE, DWMSBT_NONE),
            None => (
                FALSE,
                DWMWCP_DEFAULT,
                DWMWA_COLOR_DEFAULT,
                DWMSBT_MAINWINDOW,
            ),
        };
        let window = self.host.0;
        // SAFETY: each attribute is written from a live value of the size DWM
        // expects for it, on the window this tree targets.
        unsafe {
            DwmSetWindowAttribute(
                window,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                (&raw const host).cast(),
                4,
            )?;
            DwmSetWindowAttribute(
                window,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corners).cast(),
                4,
            )?;
            DwmSetWindowAttribute(window, DWMWA_BORDER_COLOR, (&raw const border).cast(), 4)?;
            DwmSetWindowAttribute(
                window,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&raw const backdrop).cast(),
                4,
            )?;
        }
        let Some(radius) = radius else {
            self.frame = None;
            self.backdrop.SetBrush(None)?;
            return self.root.SetClip(None);
        };
        let frame = self.compositor.CreateRoundedRectangleGeometry()?;
        frame.SetCornerRadius(Vector2 {
            X: radius,
            Y: radius,
        })?;
        self.backdrop
            .SetBrush(&self.compositor.CreateHostBackdropBrush()?)?;
        self.root
            .SetClip(&self.compositor.CreateGeometricClipWithGeometry(&frame)?)?;
        self.frame = Some(frame);
        self.resize_frame(size)
    }

    fn resize_frame(&self, size: winit::dpi::PhysicalSize<u32>) -> windows::core::Result<()> {
        let Some(frame) = &self.frame else {
            return Ok(());
        };
        frame.SetSize(Vector2 {
            X: size.width as f32,
            Y: size.height as f32,
        })
    }

    fn surface_brush(
        &self,
        swapchain: &IUnknown,
    ) -> windows::core::Result<windows::UI::Composition::CompositionSurfaceBrush> {
        let interop: ICompositorInterop = self.compositor.cast()?;
        // SAFETY: the supplied object is an IDXGISwapChain created for
        // composition and retained by its renderer for at least as long as the
        // resulting surface brush remains installed.
        let surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(swapchain)? };
        let brush = self.compositor.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        Ok(brush)
    }

    pub fn commit(&self) -> windows::core::Result<()> {
        self.controller.Commit()
    }
}

pub struct SurfaceWindow<'a, W: ?Sized = Window> {
    window: &'a W,
    extent: Extent,
}

impl<'a, W: ?Sized> SurfaceWindow<'a, W> {
    pub const fn new(window: &'a W, width: u32, height: u32) -> Self {
        Self {
            window,
            extent: Extent::new(width, height),
        }
    }
}

impl<W: raw_window_handle::HasWindowHandle + ?Sized> raw_window_handle::HasWindowHandle
    for SurfaceWindow<'_, W>
{
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        self.window.window_handle()
    }
}

impl<W: raw_window_handle::HasDisplayHandle + ?Sized> raw_window_handle::HasDisplayHandle
    for SurfaceWindow<'_, W>
{
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        self.window.display_handle()
    }
}

impl<W: raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle + ?Sized>
    polymer_renderer::RenderWindow for SurfaceWindow<'_, W>
{
    fn render_extent(&self) -> Extent {
        self.extent
    }
}
