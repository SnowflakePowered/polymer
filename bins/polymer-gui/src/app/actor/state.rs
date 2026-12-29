use super::{GuiState, StateActor};
use actix::{AtomicResponse, Context, Handler, WrapFuture};
use polymer_runtime::frontend::emulator::{ChangeDisc, Close, StateAction, SurfaceResolution};

impl Handler<SurfaceResolution> for StateActor {
    type Result = actix::ResponseFuture<Result<Option<[u32; 2]>, String>>;
    fn handle(&mut self, message: SurfaceResolution, _: &mut Context<Self>) -> Self::Result {
        let response = self.state.with_active(message.token, |state| {
            state.game_host.surface_resolution(message.index)
        });
        Box::pin(async move {
            GuiState::await_reply(response?, "emulator plugin session during resolution query")
                .await
        })
    }
}

impl Handler<ChangeDisc> for StateActor {
    type Result = AtomicResponse<Self, Result<(), String>>;
    fn handle(&mut self, message: ChangeDisc, _: &mut Context<Self>) -> Self::Result {
        let state = self.state.clone();
        AtomicResponse::new(Box::pin(
            async move {
                let response = state.with_active(message.token, |state| {
                    state.game_host.change_disc(message.index)
                })?;
                GuiState::await_reply(response, "emulator plugin session during disc change")
                    .await?;
                state.with_active(message.token, |state| {
                    state.game_host.commit_disc_change(message.index)?;
                    state.emit_instance_event(
                        message.token,
                        "discchange",
                        &serde_json::json!({ "index": message.index }),
                    );
                    Ok(())
                })
            }
            .into_actor(self),
        ))
    }
}

impl Handler<StateAction> for StateActor {
    type Result = AtomicResponse<Self, Result<(), String>>;
    fn handle(&mut self, message: StateAction, _: &mut Context<Self>) -> Self::Result {
        let state = self.state.clone();
        AtomicResponse::new(Box::pin(
            async move {
                let response = state.with_active(message.token, |state| {
                    state
                        .game_host
                        .state_action(message.slot, message.save, message.timeout)
                })?;
                GuiState::await_reply(response, "emulator plugin session during save-state action")
                    .await
            }
            .into_actor(self),
        ))
    }
}

impl Handler<Close> for StateActor {
    type Result = AtomicResponse<Self, ()>;
    fn handle(&mut self, message: Close, _: &mut Context<Self>) -> Self::Result {
        let state = self.state.clone();
        AtomicResponse::new(Box::pin(
            async move {
                if let Ok(Some((pending, response))) =
                    state.with(|state| Ok(state.begin_quit(message.token, message.resumable)))
                {
                    let callback =
                        GuiState::await_reply(response, "emulator plugin session during onQuit")
                            .await;
                    let _ = state.with(|state| {
                        state.finish_quit(pending, callback);
                        Ok(())
                    });
                }
            }
            .into_actor(self),
        ))
    }
}
