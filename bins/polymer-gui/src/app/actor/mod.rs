//! Main-thread command actor sharing the coordinator with native callbacks.

mod credentials;
mod emulator;
mod input;
mod plugins;
mod state;
mod themes;

use super::{ControllerChange, ShellCoordinator, UserEvent};
use actix::{Actor, ActorContext, Addr, Context, Handler, Message};
use polymer_runtime::{FrontendCommands, frontend};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

#[derive(Clone)]
struct GuiState(Weak<RefCell<Option<ShellCoordinator>>>);

impl GuiState {
    fn with<R>(
        &self,
        operation: impl FnOnce(&mut ShellCoordinator) -> Result<R, String>,
    ) -> Result<R, String> {
        let state = self
            .0
            .upgrade()
            .ok_or_else(|| "GUI host is unavailable".to_owned())?;
        let mut state = state.borrow_mut();
        let state = state
            .as_mut()
            .ok_or_else(|| "GUI host is unavailable".to_owned())?;
        let result = operation(state);
        state.input.request_publication();
        result
    }

    fn with_active<R>(
        &self,
        token: crate::shell::runtime::InstanceToken,
        operation: impl FnOnce(&mut ShellCoordinator) -> Result<R, String>,
    ) -> Result<R, String> {
        self.with(|state| {
            if !state.game_host.is_active(token) {
                return Err("emulator is no longer active".to_owned());
            }
            operation(state)
        })
    }

    pub(super) async fn await_reply<T, E>(
        response: impl std::future::Future<Output = Result<Result<T, String>, E>>,
        context: &str,
    ) -> Result<T, String> {
        response
            .await
            .map_err(|_| format!("{context} closed"))
            .and_then(|result| result)
    }

    async fn finish_controller_change(
        &self,
        change: ControllerChange,
    ) -> Result<serde_json::Value, String> {
        match change {
            ControllerChange::Ready(value) => Ok(value),
            ControllerChange::Pending {
                transaction,
                completion,
                response,
            } => {
                let callback =
                    Self::await_reply(response, "controller plugin session during topology change")
                        .await;
                self.with(move |state| {
                    let result = state
                        .input
                        .finish_controller_transaction(*transaction, callback);
                    state.complete_controller_transaction(completion, result)
                })
            }
        }
    }
}

pub(super) struct Control;
pub(super) struct Input;
pub(super) struct State;

pub(super) struct Mailbox<Tag> {
    state: GuiState,
    _tag: std::marker::PhantomData<Tag>,
}

impl<Tag> Mailbox<Tag> {
    fn new(state: GuiState) -> Self {
        Self {
            state,
            _tag: std::marker::PhantomData,
        }
    }
}

pub(super) type GuiActor = Mailbox<Control>;
pub(super) type InputActor = Mailbox<Input>;
pub(super) type StateActor = Mailbox<State>;

pub(super) struct GuiActors {
    control: Addr<GuiActor>,
    input: Addr<InputActor>,
    state: Addr<StateActor>,
}

impl GuiActors {
    pub(super) fn start_for(state: &Rc<RefCell<Option<ShellCoordinator>>>) -> Self {
        let state = GuiState(Rc::downgrade(state));
        Self {
            control: GuiActor::new(state.clone()).start(),
            input: InputActor::new(state.clone()).start(),
            state: StateActor::new(state).start(),
        }
    }

    pub(super) fn adopt_assignments(&self) {
        self.input.do_send(input::AdoptAssignments);
    }

    pub(super) fn close(&self, token: crate::shell::runtime::InstanceToken) {
        self.state.do_send(frontend::emulator::Close {
            token,
            resumable: false,
        });
    }

    pub(super) fn shutdown(&self) {
        self.control.do_send(Shutdown);
        self.input.do_send(Shutdown);
        self.state.do_send(Shutdown);
    }

    pub(super) fn commands(
        &self,
        proxy: crate::window_manager::EventLoopProxy<UserEvent>,
    ) -> FrontendCommands {
        FrontendCommands::new(
            frontend::FrontendRecipients {
                emulator: frontend::EmulatorRecipients {
                    close_active: self.control.clone().recipient(),
                    launch: self.control.clone().recipient(),
                    close: self.state.clone().recipient(),
                    set_volume: self.control.clone().recipient(),
                    set_muted: self.control.clone().recipient(),
                    message: self.control.clone().recipient(),
                    text_input: self.control.clone().recipient(),
                    input: self.control.clone().recipient(),
                    pause_state: self.control.clone().recipient(),
                    surface_resolution: self.state.clone().recipient(),
                    change_disc: self.state.clone().recipient(),
                    state_action: self.state.clone().recipient(),
                },
                input: frontend::InputRecipients {
                    configure: self.input.clone().recipient(),
                    controller_api: self.input.clone().recipient(),
                },
                credentials: frontend::CredentialRecipients {
                    login: self.control.clone().recipient(),
                },
                themes: frontend::ThemeRecipients {
                    pick: self.control.clone().recipient(),
                    manage: self.control.clone().recipient(),
                    style: self.control.clone().recipient(),
                    window: self.control.clone().recipient(),
                },
            },
            move || {
                let _ = proxy.send_event(UserEvent::WakeActors);
            },
        )
    }
}

impl<Tag: Unpin + 'static> Actor for Mailbox<Tag> {
    type Context = Context<Self>;
}

#[derive(Message)]
#[rtype(result = "()")]
pub(super) struct Shutdown;

impl<Tag: Unpin + 'static> Handler<Shutdown> for Mailbox<Tag> {
    type Result = ();
    fn handle(&mut self, _: Shutdown, ctx: &mut Context<Self>) {
        ctx.stop();
    }
}
