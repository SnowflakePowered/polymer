use super::GuiActor;
use actix::{Context, Handler, ResponseFuture};
use polymer_runtime::frontend::themes::PickTheme;

impl Handler<PickTheme> for GuiActor {
    type Result = ResponseFuture<Result<Option<String>, String>>;
    fn handle(&mut self, _: PickTheme, _: &mut Context<Self>) -> Self::Result {
        let state = self.state.clone();
        let started = state.with(|state| Ok((state.themes.clone(), state.theme.id().to_owned())));
        Box::pin(async move {
            let (themes, current) = started?;
            let Some((theme, source)) = themes.pick(&current).await? else {
                return Ok(None);
            };
            let id = theme.id().to_owned();
            state.with(|state| {
                state.pending_theme = Some((theme, source));
                let _ = state.proxy.send_event(super::UserEvent::WakeActors);
                Ok(())
            })?;
            Ok(Some(id))
        })
    }
}
