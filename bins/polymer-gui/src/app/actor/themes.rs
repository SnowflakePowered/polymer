use super::GuiActor;
use actix::{Context, Handler, ResponseFuture};
use polymer_runtime::frontend::themes::PickTheme;

impl Handler<PickTheme> for GuiActor {
    type Result = ResponseFuture<Result<Option<String>, String>>;
    fn handle(&mut self, _: PickTheme, _: &mut Context<Self>) -> Self::Result {
        let state = self.state.clone();
        let (reply, chosen) = tokio::sync::oneshot::channel();
        let started = state.with(|state| {
            let prompt = state.themes.prompt(state.theme.id(), reply);
            state.show_prompt(prompt);
            Ok(state.themes.clone())
        });
        Box::pin(async move {
            let themes = started?;
            let Some(id) = chosen.await.ok().flatten() else {
                return Ok(None);
            };
            let (theme, source) = themes.load(&id).await?;
            state.with(|state| {
                state.pending_theme = Some((theme, source));
                let _ = state.proxy.send_event(super::UserEvent::WakeActors);
                Ok(())
            })?;
            Ok(Some(id))
        })
    }
}
