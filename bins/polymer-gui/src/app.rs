use crate::cli::ShellOptions;
use crate::commands::ShellDocumentSource;
use crate::game_host::{GameHost, GameHostCaptureEvent};
use crate::input::{InputPriority, InputRouter};
use crate::inspector::InspectorWindow;
use crate::instance_events;
use crate::launch::AttachedLaunchPlan;
use crate::metrics::{TurnPhase, TurnProfile};
use crate::shell::protocol::{
    InputOutcome, LaunchSurfaceGroups, PointerKind, PointerSample, ShellCommand, ShellEvent,
    ShellInput,
};
use crate::shell::runtime::{InstanceToken, PolymerNotification, PolymerNotificationSender};
use crate::shell::{ShellSession, ShellSessionFactory, ShellSource};
use crate::window_manager::{
    EventLoopProxy, LoopDirective, ShellDeviceEvent, ShellImeEvent, ShellWindowEvent, WindowCommand,
};
use polymer_composition::{CompositionScene, CompositorFactory, CompositorHandle};
use polymer_config::input::InputTransaction;
use polymer_pluginhost::controller::{ControllerChanged, PendingReply, Quit};
use polymer_protocol::input::PointerPhase;
use polymer_renderer::{CompositingPlan, Extent};
use polymer_runtime::FrontendCommands;
use polymer_statistics::RecorderHandle;
use std::{
    error::Error,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use winit::window::Window;

mod actor;
mod application;
mod coordinator;
mod held_input;

pub(crate) use application::ShellApplication;

pub(crate) use crate::commands::UserEvent;
use held_input::{HeldInput, InputHold};

// Capture can produce events much faster than the window message queue when
// several streams are active. Keep each dispatch small so native window input
// and egui repaint messages get a turn between capture batches.
const MAX_CAPTURE_EVENTS_PER_TURN: usize = 32;
/// Composition-tree key for the single visual every stream shares when the
/// shell composites them together. Not a real connection.
const PENDING_SURFACE_RETRY: Duration = Duration::from_millis(1);

/// How long a compositor-clock tick waits for DXGI to return a present slot.
///
/// The clock ticks when DWM begins a composition pass; the slot for the frame
/// that pass retires is released a moment later. Polling at the tick therefore
/// misses it by a hair and defers the present a whole interval, which is the
/// judder this budget exists to close. Expected waits are a fraction of a
/// millisecond — the bound is only here so a stalled swapchain cannot hold the
/// event loop.
const PRESENT_PERMIT_WAIT: Duration = Duration::from_millis(3);

struct ShellCoordinator {
    shell: ShellSession,
    compositor: CompositorHandle,
    pending_layouts:
        std::collections::BTreeMap<u64, Vec<crate::shell::protocol::TrackedSurfaceLayout>>,
    next_scene_revision: u64,
    profile: TurnProfile,
    session: String,
    proxy: EventLoopProxy<UserEvent>,
    game_host: GameHost,
    next_resend: Option<Instant>,
    input: InputRouter,
    held: InputHold,
    inspector: Option<InspectorWindow>,
    /// Windows script opened, newest last.
    windows: Vec<coordinator::ShellWindow>,
    /// Slots script opened whose native windows are still being created.
    requested_windows: Vec<u8>,
    /// The shell window the input being handled arrived through.
    input_window: u8,
    fingers: std::collections::BTreeMap<(u8, u64), coordinator::Finger>,
    logins: Vec<crate::login::LoginWindowHost>,
    relay: Option<polymer_retroachievements::RelayLaunch>,
    prompt_input: Option<polymer_input::ListenerHandle>,
    notifications: Option<PolymerNotificationSender>,
    theme: crate::theme::SelectedTheme,
    themes: crate::theme::ThemeCatalog,
    pending_theme: Option<(crate::theme::SelectedTheme, ShellDocumentSource)>,
    quitting: bool,
}

enum InputChangeCompletion {
    Configuration { request_id: u64 },
    ConnectionSession { session_id: String },
    ControllerApi { value: serde_json::Value },
}

enum ControllerChange {
    Ready(serde_json::Value),
    Pending {
        transaction: Box<polymer_runtime::ControllerTopologyTransaction>,
        completion: InputChangeCompletion,
        response: PendingReply<ControllerChanged>,
    },
}

struct PendingQuit {
    token: InstanceToken,
    cache: crate::launch::QuickResumeCache,
    screenshot: Option<Vec<u8>>,
}

impl ShellCoordinator {
    async fn new(
        window: Window,
        proxy: EventLoopProxy<UserEvent>,
        options: ShellOptions,
        statistics_recorder: RecorderHandle,
        shell_factory: ShellSessionFactory,
        compositor_factory: CompositorFactory,
    ) -> Result<Self, Box<dyn Error>> {
        let ShellOptions {
            debug,
            theme,
            plugins,
            directories,
            local_storage,
            library: _,
            jobs: _,
            credentials: _,
        } = options;

        let compositor_proxy = proxy.clone();
        let compositor = compositor_factory(
            window,
            statistics_recorder,
            std::sync::Arc::new(move |command| {
                compositor_proxy
                    .send_event(UserEvent::Window(command))
                    .is_ok()
            }),
            debug,
        )?;
        let game_host = GameHost::new(compositor.clone())?;
        let session = unique_session();
        let input_sources = shell_factory.input_sources();
        let controller_api = shell_factory.controller_api();
        let shell = ShellSession::new(shell_factory);

        let input_proxy = proxy.clone();
        let input = InputRouter::runtime(input_sources, controller_api, move || {
            let _ = input_proxy.send_event(UserEvent::WakeActors);
        })
        .await
        .map_err(std::io::Error::other)?;

        compositor.borrow_mut().set_frame(theme.corner_radius());
        compositor
            .borrow_mut()
            .set_debug_bar_bottom(theme.debugbar_bottom());
        let state = Self {
            shell,
            compositor,
            pending_layouts: Default::default(),
            next_scene_revision: 0,
            profile: TurnProfile::default(),
            session,
            proxy,
            game_host,
            next_resend: None,
            input,
            held: InputHold::default(),
            inspector: None,
            windows: Vec::new(),
            requested_windows: Vec::new(),
            input_window: 0,
            fingers: Default::default(),
            logins: Vec::new(),
            relay: None,
            prompt_input: None,
            notifications: None,
            theme,
            themes: crate::theme::ThemeCatalog::new(plugins, directories, local_storage, debug),
            pending_theme: None,
            quitting: false,
        };
        Ok(state)
    }

    async fn activate_shell(
        &mut self,
        source: Option<ShellDocumentSource>,
        source_error: Option<String>,
        commands: FrontendCommands,
    ) -> Result<(), Box<dyn Error>> {
        if let Some(error) = source_error {
            tracing::error!("polymer: loading the shell document failed: {error}");
        }
        if let Some(shell_source) = source {
            let size = self.compositor.borrow_mut().size();
            let scale_factor = self.compositor.borrow_mut().scale_factor();
            let source = ShellSource {
                html: shell_source.html.clone(),
                base_url: shell_source.base_url.clone(),
                theme: shell_source.theme.clone(),
                width: size.width,
                height: size.height,
                scale_factor,
            };
            let notifications = match self.shell.activate(source, commands).await {
                Ok(notifications) => notifications,
                Err(error) => {
                    self.shell.disable();
                    return Err(error);
                }
            };
            let Some(notifications) = notifications else {
                tracing::error!(
                    "polymer: ignoring a second shell document at {}",
                    shell_source.base_url
                );
                return Ok(());
            };
            self.notifications = Some(notifications);
            tracing::error!("polymer: using shell document at {}", shell_source.base_url);
        } else {
            // Failed/absent documents do not retain an inactive DOM slot.
            self.shell.disable();
        }
        self.publish_input_configuration();
        Ok(())
    }

    async fn reload_shell(&mut self, commands: FrontendCommands) {
        let pending = self.pending_theme.take();
        if !self.shell.take_reload(pending.is_some()) {
            return;
        }
        if let Some(token) = self.game_host.active_token() {
            self.close_game(token);
        }
        self.game_host.clear_shaders();
        self.close_shell_windows();
        self.inspector = None;
        self.logins.clear();
        let reloaded = match pending {
            Some((theme, source)) => {
                self.switch_theme(theme);
                Ok(source)
            }
            None => self.theme.reload_document().await,
        };
        let (source, error) = match reloaded {
            Ok(source) => (Some(source), None),
            Err(error) => (None, Some(error.to_string())),
        };
        if let Err(error) = self.activate_shell(source, error, commands).await {
            tracing::error!("polymer: reloading the shell document failed: {error}");
        }
        if let Err(error) = self.set_loading(None) {
            tracing::warn!(%error, "polymer: clearing the loading card failed");
        }
    }
}

impl ShellCoordinator {
    fn switch_theme(&mut self, theme: crate::theme::SelectedTheme) {
        self.compositor
            .borrow_mut()
            .set_overlay_style(polymer_composition::overlay::OverlayStyle::default());
        #[cfg(windows)]
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        #[cfg(windows)]
        if (theme.titlebar(), theme.caption_buttons())
            != (self.theme.titlebar(), self.theme.caption_buttons())
            && let Some(parent) = self.compositor.borrow().dialog_parent()
            && let Ok(RawWindowHandle::Win32(handle)) =
                parent.window_handle().map(|handle| handle.as_raw())
        {
            use polymer_os_windows::ExtendedTitleBar;
            let window = polymer_os_windows::NativeWindow(handle.hwnd.get());
            let removed = match self.theme.titlebar() {
                true => Ok(()),
                false => ExtendedTitleBar::remove(window),
            };
            let changed = removed.and_then(|()| match theme.titlebar() {
                true => Ok(()),
                false => ExtendedTitleBar::install(window, theme.caption_buttons()),
            });
            if let Err(error) = changed {
                tracing::warn!(%error, "polymer: could not change the shell title bar");
            }
        }
        #[cfg(target_os = "linux")]
        if theme.titlebar() != self.theme.titlebar() {
            self.compositor.borrow().set_titlebar(theme.titlebar());
        }
        if theme.debugbar_bottom() != self.theme.debugbar_bottom() {
            self.compositor
                .borrow_mut()
                .set_debug_bar_bottom(theme.debugbar_bottom());
        }
        if theme.corner_radius() != self.theme.corner_radius() {
            self.compositor
                .borrow_mut()
                .set_frame(theme.corner_radius());
        }
        self.theme = theme;
    }
}

fn unique_session() -> String {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("polymer-{}-{nonce:x}", std::process::id())
}
