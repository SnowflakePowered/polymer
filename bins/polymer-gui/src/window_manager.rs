//! Application event dispatch; native window/composition resources live in the backend.
pub(crate) use polymer_composition::{
    LoopDirective, ShellDeviceEvent, ShellImeEvent, ShellWindowEvent, WindowCommand,
    translate_device_event, translate_window_event,
};
use std::error::Error;
#[cfg(any(windows, target_os = "linux"))]
use std::time::Instant;
pub(crate) use winit::event_loop::{EventLoop, EventLoopProxy};
#[cfg(windows)]
pub(crate) use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{DeviceEvent, DeviceId, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow},
    window::{Window, WindowAttributes, WindowId},
};
/// Raw winit integration. The coordinated application receives only neutral
/// shell/device events and an abstract loop directive.
#[allow(clippy::type_complexity)]
pub(crate) struct EventLoopApplication<'a> {
    native_turn: Option<Box<dyn FnMut(&mut crate::app::ShellApplication) + 'a>>,
    inner: crate::app::ShellApplication,
    creating_window: bool,
    #[cfg(windows)]
    next_wake: Option<Instant>,
    #[cfg(windows)]
    wait: fn(Option<Instant>) -> Result<(), Box<dyn Error>>,
}

impl<'a> EventLoopApplication<'a> {
    #[cfg_attr(windows, allow(clippy::type_complexity))]
    pub fn new(
        inner: crate::app::ShellApplication,
        #[cfg(windows)] wait: fn(Option<Instant>) -> Result<(), Box<dyn Error>>,
    ) -> Self {
        Self {
            native_turn: None,
            inner,
            #[cfg(windows)]
            wait,
            creating_window: false,
            #[cfg(windows)]
            next_wake: Some(Instant::now()),
        }
    }

    #[cfg(not(windows))]
    pub fn set_native_turn(&mut self, turn: impl FnMut(&mut crate::app::ShellApplication) + 'a) {
        self.native_turn = Some(Box::new(turn));
    }
    #[cfg(windows)]
    pub async fn run_async_tasks(&mut self) {
        self.inner.run_async_tasks().await;
    }

    #[cfg(windows)]
    pub fn wait_for_events(&self) -> Result<(), Box<dyn Error>> {
        (self.wait)(self.next_wake)
    }

    pub async fn into_result(self) -> Result<(), Box<dyn Error>> {
        self.inner.into_result().await
    }

    #[cfg_attr(any(windows, target_os = "android"), allow(unused_variables))]
    fn chrome(attributes: WindowAttributes, titlebar: bool) -> WindowAttributes {
        #[cfg(target_os = "macos")]
        let attributes = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            attributes
                .with_titlebar_transparent(!titlebar)
                .with_title_hidden(!titlebar)
                .with_fullsize_content_view(!titlebar)
        };
        #[cfg(target_os = "linux")]
        let attributes = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            attributes
                .with_decorations(titlebar)
                .with_name("polymer", "polymer")
        };
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
            let icon = winit::window::Icon::from_resource(1, None).ok();
            attributes
                .with_window_icon(icon.clone())
                .with_taskbar_icon(icon)
        };
        attributes
    }

    #[cfg_attr(not(windows), allow(unused_variables))]
    fn extend_title_bar(window: &Window, titlebar: bool, buttons: bool) {
        #[cfg(windows)]
        if !titlebar {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let extended = match window.window_handle().map(|handle| handle.as_raw()) {
                Ok(RawWindowHandle::Win32(handle)) => {
                    polymer_os_windows::ExtendedTitleBar::install(
                        polymer_os_windows::NativeWindow(handle.hwnd.get()),
                        buttons,
                    )
                }
                _ => Err(std::io::Error::other(
                    "the shell window has no Win32 handle",
                )),
            };
            if let Err(error) = extended {
                tracing::warn!(%error, "polymer: could not extend the shell into the title bar");
            }
        }
    }

    fn create_owned_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        title: &str,
        size: LogicalSize<f64>,
    ) -> Result<Window, winit::error::OsError> {
        let attributes = Window::default_attributes()
            .with_title(title)
            .with_inner_size(size)
            .with_visible(false);
        let attributes = self
            .inner
            .compositor_handle()
            .map_or(attributes.clone(), |host| {
                host.borrow().owned_window_attributes(attributes)
            });
        event_loop.create_window(Self::chrome(attributes, true))
    }
}

impl ApplicationHandler<crate::app::UserEvent> for EventLoopApplication<'_> {
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(compositor) = self.inner.compositor_handle() {
            compositor.borrow_mut().suspend();
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(compositor) = self.inner.compositor_handle() {
            if let Err(error) = compositor.borrow_mut().resume() {
                tracing::error!(%error, "polymer: could not restore the window surface");
            }
            #[cfg(target_os = "android")]
            self.inner
                .handle_user_event(crate::app::UserEvent::SessionWindowChanged);
            return;
        }
        // Keep native-window creation in the resume callback. The coordinator
        // consumes it after this event-pump turn returns and starts the UI.
        if self.creating_window || !self.inner.wants_native_window() {
            return;
        }
        self.creating_window = true;
        let titlebar = self.inner.titlebar();
        let attributes = Window::default_attributes()
            .with_title("Polymer")
            .with_transparent(true)
            .with_inner_size(LogicalSize::new(1280.0, 720.0));
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes.with_no_redirection_bitmap(true)
        };
        let attributes = Self::chrome(attributes, titlebar);
        match event_loop.create_window(attributes) {
            Ok(window) => {
                #[cfg(windows)]
                if let Err(error) = window_vibrancy::apply_mica(&window, Some(true)) {
                    tracing::warn!(%error, "polymer: could not apply the Mica backdrop");
                }
                Self::extend_title_bar(&window, titlebar, self.inner.caption_buttons());
                #[cfg(target_os = "macos")]
                if let Err(error) = window_vibrancy::apply_vibrancy(
                    &window,
                    window_vibrancy::NSVisualEffectMaterial::Sidebar,
                    Some(window_vibrancy::NSVisualEffectState::Active),
                    None,
                ) {
                    tracing::warn!(%error, "polymer: could not apply the window vibrancy");
                }
                self.inner.accept_native_window(window)
            }
            Err(error) => {
                self.inner.fail(error);
                event_loop.exit();
            }
        }
        self.creating_window = false;
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: crate::app::UserEvent) {
        #[cfg(not(target_os = "android"))]
        if let crate::app::UserEvent::LoginWindowRequested(request) = event {
            match self.create_owned_window(event_loop, "Sign in", LogicalSize::new(520.0, 760.0)) {
                Ok(window) => self.inner.accept_login_window(window, request),
                Err(error) => {
                    let _ = request.reply.send(Err(error.to_string()));
                }
            }
            return;
        }
        if let crate::app::UserEvent::ShellWindowRequested {
            slot,
            title,
            width,
            height,
            titlebar,
            buttons,
        } = event
        {
            let attributes = Window::default_attributes()
                .with_title(title)
                .with_inner_size(winit::dpi::PhysicalSize::new(width.max(1), height.max(1)))
                .with_visible(false);
            match event_loop.create_window(Self::chrome(attributes, titlebar)) {
                Ok(window) => {
                    Self::extend_title_bar(&window, titlebar, buttons);
                    self.inner.accept_shell_window(slot, window)
                }
                Err(error) => {
                    tracing::error!(%error, "polymer: creating shell window {slot} failed")
                }
            }
            return;
        }
        if let crate::app::UserEvent::InspectorWindowRequested { address } = event {
            if self.inner.inspector_window_id().is_some() {
                return;
            }
            match self.create_owned_window(
                event_loop,
                "Polymer Inspector",
                LogicalSize::new(1280.0, 800.0),
            ) {
                Ok(window) => self.inner.accept_inspector_window(window, address),
                Err(error) => {
                    tracing::error!(%error, "polymer: creating inspector window failed")
                }
            }
            return;
        }
        self.inner.handle_user_event(event);
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: DeviceId,
        event: DeviceEvent,
    ) {
        self.inner
            .handle_device_event(translate_device_event(event));
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if self.inner.inspector_window_id() == Some(window_id) {
            self.inner.handle_inspector_window_event(&event);
            return;
        }
        if self.inner.handle_login_window_event(window_id, &event) {
            return;
        }
        if let Some(slot) = self.inner.shell_window_slot(window_id) {
            let prompted = self.inner.compositor_handle().is_some_and(|compositor| {
                compositor
                    .borrow_mut()
                    .handle_attached_window_event(polymer_composition::window_root(slot), &event)
            });
            self.inner
                .handle_shell_window_event(slot, translate_window_event(event), prompted);
            return;
        }
        let Some(manager_handle) = self.inner.compositor_handle() else {
            return;
        };
        let mut manager = manager_handle.borrow_mut();
        if window_id != manager.id() {
            return;
        }
        let overlay_consumed = manager.handle_window_event(&event);
        drop(manager);
        let event = translate_window_event(event);
        if self.inner.handle_window_event(event, overlay_consumed) {
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(turn) = &mut self.native_turn {
            turn(&mut self.inner);
        }
        #[cfg(target_os = "linux")]
        let webviews = crate::webview::HostedWebView::pump();
        match self.inner.about_to_wait() {
            LoopDirective::Exit => event_loop.exit(),
            LoopDirective::Wait(deadline) => {
                #[cfg(target_os = "linux")]
                let deadline = match webviews {
                    true => {
                        let pump = Instant::now() + crate::webview::HostedWebView::PUMP_INTERVAL;
                        Some(deadline.map_or(pump, |d| d.min(pump)))
                    }
                    false => deadline,
                };
                #[cfg(windows)]
                {
                    self.next_wake = deadline;
                }
                event_loop
                    .set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
            }
        }
    }
}
