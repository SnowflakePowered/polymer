use super::GuiActor;
use crate::login::LoginRequest;
use actix::{Context, Handler, ResponseFuture};
use polymer_runtime::frontend::credentials::{Login, LoginWindow};

impl Handler<Login> for GuiActor {
    type Result = ResponseFuture<Result<LoginWindow, String>>;
    fn handle(&mut self, message: Login, _: &mut Context<Self>) -> Self::Result {
        let (reply, window) = tokio::sync::oneshot::channel();
        let requested = self.state.with(|state| {
            state.request_login_window(LoginRequest {
                page: message.page,
                reply,
            });
            Ok(())
        });
        Box::pin(async move {
            requested?;
            window
                .await
                .map_err(|_| "the login window could not be opened".to_owned())?
        })
    }
}
