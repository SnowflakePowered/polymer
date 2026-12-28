use super::*;

impl ShellCoordinator {
    pub(in crate::app) fn begin_launch(
        &mut self,
        token: InstanceToken,
        options: serde_json::Value,
        prepared_filesystem: polymer_vfs::PreparedFilesystemLaunch,
        permit: polymer_runtime::frontend::emulator::LaunchPermit,
        surface_groups: Result<LaunchSurfaceGroups, u32>,
    ) -> Result<(AttachedLaunchPlan, polymer_runtime::SessionStart), String> {
        let mut options = serde_json::from_value::<AttachedLaunchPlan>(options)
            .map_err(|error| format!("invalid emulator launch options: {error}"))?;
        options.validate()?;
        if self.game_host.has_active_game() {
            let error = "another emulator instance is active".to_owned();
            return Err(self.abort_launch(token, error));
        }
        let surface_groups = surface_groups.map_err(|index| {
            let error = format!("surface {index} does not attach to its shell tracked-surface");
            self.abort_launch(token, error)
        })?;
        for surface in &mut options.surfaces {
            surface.group = surface_groups.get(&surface.index).copied();
        }
        self.emit_instance_event(token, "start", &serde_json::Value::Null);
        let configured = self
            .input
            .configure_launch(
                &options.machine,
                &options.controller_topology,
                options.launchable.clone(),
            )
            .and_then(|()| {
                self.input
                    .configure_input_hooks(&options.hooks.input, &self.session)
            });
        if let Err(error) = configured {
            self.input.clear_input_hooks();
            return Err(self.abort_launch(token, error));
        }
        self.publish_input_configuration();
        let wake_proxy = self.proxy.clone();
        let start = self.game_host.prepare_launch(
            token,
            &options,
            prepared_filesystem,
            permit,
            self.session.clone(),
            move || {
                wake_proxy
                    .send_event(UserEvent::Window(WindowCommand::WakeCapture))
                    .is_ok()
            },
        );
        match start {
            Ok(start) => Ok((options, start)),
            Err(error) => {
                self.input.clear_input_hooks();
                Err(self.abort_launch(token, error))
            }
        }
    }

    pub(in crate::app) fn adopt_launch(
        &mut self,
        token: InstanceToken,
        started: Result<polymer_runtime::StartedSession, String>,
    ) -> Result<Option<polymer_pluginhost::controller::AttachActions>, String> {
        let wake = self.session_wake();
        match self.game_host.adopt_launch(token, started, wake) {
            Ok(Some(actions)) => {
                let proxy = self.proxy.clone();
                self.game_host.on_guest_change(move || {
                    let _ = proxy.send_event(UserEvent::GuestChanged);
                });
                Ok(Some(actions))
            }
            Ok(None) => {
                self.input.clear_input_hooks();
                Ok(None)
            }
            Err(error) => {
                self.input.clear_input_hooks();
                Err(self.abort_launch(token, error))
            }
        }
    }

    pub(in crate::app) fn finish_launch(
        &mut self,
        token: InstanceToken,
        options: AttachedLaunchPlan,
        attached: Result<(), String>,
        controller_session: Option<polymer_pluginhost::controller::ControllerSession>,
        relay: Option<polymer_retroachievements::RelayLaunch>,
    ) -> Result<(), String> {
        if !self.game_host.is_active(token) {
            return Ok(());
        }
        if let Err(error) = attached {
            self.game_host
                .fail_adopted_launch(token, self.session_wake());
            self.input.clear_input_hooks();
            self.emit_instance_event(token, "error", &instance_events::error(&error));
            return Err(error);
        }
        if !self
            .game_host
            .activate_launch(token, options, controller_session)
        {
            self.input.clear_input_hooks();
            return Ok(());
        }
        self.input.attach(
            self.game_host
                .input_endpoint()
                .expect("the launched game host exposes input capabilities"),
        );
        self.set_input_priority(InputPriority::Game);
        self.emit_instance_event(token, "ready", &serde_json::Value::Null);
        self.publish_audio_state(true);
        self.relay = relay;
        Ok(())
    }

    fn abort_launch(&mut self, token: InstanceToken, error: String) -> String {
        self.emit_instance_event(token, "error", &instance_events::error(&error));
        self.emit_instance_event(token, "closed", &serde_json::Value::Null);
        error
    }

    pub(in crate::app) fn close_game(&mut self, token: InstanceToken) {
        if !self.game_host.request_close(token) {
            return;
        }
        self.input.detach();
        self.finish_active_game();
    }

    pub(in crate::app) fn finish_active_game(&mut self) {
        self.next_resend = None;
        self.quitting = false;
        self.input.clear_input_hooks();
        self.input.clear_guest_input_state();
        let wake = self.session_wake();
        let Some(finished) = self.game_host.finish_active_game(wake) else {
            return;
        };
        self.relay = None;
        for connection in finished.connections {
            self.cancel_pointer_connection(connection);
            self.compositor.borrow_mut().remove_target(connection);
        }
        let _ = self.compositor.borrow_mut().commit();
        self.set_input_priority(InputPriority::Ui);
        self.publish_targets_for(finished.token);
    }

    pub(in crate::app) fn reap_closed_game(&mut self) {
        let Some((token, error)) = self.game_host.reap_closed_game() else {
            return;
        };
        if let Some(error) = error {
            self.emit_instance_event(token, "error", &instance_events::error(error));
        }
        self.emit_instance_event(token, "closed", &serde_json::Value::Null);
    }

    fn session_wake(&self) -> impl Fn() + Send + 'static {
        let proxy = self.proxy.clone();
        move || {
            let _ = proxy.send_event(UserEvent::SessionClosed);
        }
    }

    pub(in crate::app) fn publish_text_input(&mut self) {
        let messages = self.game_host.exchange_guest_messages();
        self.next_resend = self.game_host.next_resend();
        let Some((token, requests)) = messages else {
            return;
        };
        for request in requests {
            match serde_json::from_slice::<serde_json::Value>(&request) {
                Ok(request) => self.emit_instance_event(token, "textinput", &request),
                Err(error) => tracing::warn!("ignoring malformed text input request: {error}"),
            }
        }
    }

    pub(in crate::app) fn publish_audio_state(&mut self, force: bool) {
        let Some((token, audio)) = self.game_host.audio_change(force) else {
            return;
        };
        self.emit_instance_event(token, "audioChanged", &instance_events::audio(audio));
    }

    pub(in crate::app) fn emit_instance_event(
        &mut self,
        token: InstanceToken,
        event_name: &str,
        payload: &serde_json::Value,
    ) {
        let event = instance_events::envelope(token, event_name, payload);
        self.notify_polymer(PolymerNotification::EmulatorInstance(event));
    }
}
