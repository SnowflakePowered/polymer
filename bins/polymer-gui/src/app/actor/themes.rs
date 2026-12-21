use super::GuiActor;
use actix::{Context, Handler, ResponseFuture};
use polymer_composition::WindowCommand;
use polymer_deno::polymer::overlay::WindowControl;
use polymer_runtime::frontend::themes::{ControlWindow, PickTheme, SetOverlayStyle};

impl Handler<PickTheme> for GuiActor {
    type Result = ResponseFuture<Result<Option<String>, String>>;
    /// Android has no overlay prompts; its theme picker is an activity, which
    /// saves the choice and restarts the shell in it. The shell exits first.
    #[cfg(target_os = "android")]
    fn handle(&mut self, _: PickTheme, _: &mut Context<Self>) -> Self::Result {
        crate::android::Activity::pick_theme_on_exit();
        let closed = self.state.with(|state| {
            state
                .proxy
                .send_event(super::UserEvent::Window(WindowCommand::Close))
                .map_err(|error| error.to_string())
        });
        Box::pin(async move { closed.map(|()| None) })
    }

    #[cfg(not(target_os = "android"))]
    fn handle(&mut self, PickTheme { window }: PickTheme, _: &mut Context<Self>) -> Self::Result {
        let state = self.state.clone();
        let (reply, chosen) = tokio::sync::oneshot::channel();
        let started = state.with(|state| {
            let prompt = state.themes.prompt(state.theme.id(), reply);
            state.show_prompt(window, prompt);
            Ok(state.themes.clone())
        });
        Box::pin(async move {
            let themes = started?;
            let Some(id) = chosen.await.ok().flatten() else {
                return Ok(None);
            };
            state.with(|state| state.set_loading(Some("Switching theme\u{2026}".to_owned())))?;
            let loaded = themes.load(&id).await;
            let (theme, source) = loaded.inspect_err(|_| {
                let _ = state.with(|state| state.set_loading(None));
            })?;
            state.with(|state| {
                state.pending_theme = Some((theme, source));
                let _ = state.proxy.send_event(super::UserEvent::WakeActors);
                Ok(())
            })?;
            Ok(Some(id))
        })
    }
}

impl Handler<SetOverlayStyle> for GuiActor {
    type Result = Result<(), String>;
    fn handle(
        &mut self,
        SetOverlayStyle(style): SetOverlayStyle,
        _: &mut Context<Self>,
    ) -> Self::Result {
        self.state.with(|state| state.set_overlay_style(style))
    }
}

impl Handler<ControlWindow> for GuiActor {
    type Result = Result<(), String>;
    fn handle(
        &mut self,
        ControlWindow(control): ControlWindow,
        _: &mut Context<Self>,
    ) -> Self::Result {
        let command = match control {
            WindowControl::Minimize => WindowCommand::Minimize,
            WindowControl::ToggleMaximize => WindowCommand::ToggleMaximize,
            WindowControl::Close => WindowCommand::Close,
            WindowControl::Drag => WindowCommand::Drag,
        };
        self.state.with(|state| {
            state
                .proxy
                .send_event(super::UserEvent::Window(command))
                .map_err(|_| "the shell window is closed".to_owned())
        })
    }
}
