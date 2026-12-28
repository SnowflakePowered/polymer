use super::*;

impl GameHost {
    pub fn prepare_launch(
        &mut self,
        token: crate::shell::runtime::InstanceToken,
        options: &AttachedLaunchPlan,
        filesystem: polymer_vfs::PreparedFilesystemLaunch,
        permit: polymer_runtime::frontend::emulator::LaunchPermit,
        session: String,
        wake_window: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Result<polymer_runtime::SessionStart, String> {
        let artifact_root = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
            .ok_or_else(|| "shell executable has no parent directory".to_owned())?;
        let config = polymer_runtime::EmulatorLaunchConfig {
            session,
            command: options.command.clone(),
            working_directory: options.working_directory.as_ref().map(Into::into),
            env: options.env.clone(),
            arguments: options.arguments.clone(),
            artifact_root,
            hooks: options.hooks.clone(),
            consumer: self.compositor.borrow().consumer_preference(),
            isolate: options.isolated,
            tracked_surfaces: options
                .surfaces
                .iter()
                .map(|surface| polymer_runtime::TrackedSurfaceConfig {
                    id: polymer_runtime::TrackedSurfaceId(surface.index),
                    render_target_index: surface.index,
                    window_pattern: surface.selector.clone(),
                    rotation: surface.rotation,
                })
                .collect(),
            tracking_enabled: !options.surfaces.is_empty(),
            skip_surfaces: 0,
            intent: options.intent.clone(),
            paid: options.paid,
        };
        let dirty = self.dirty.clone();
        let wake_pending = self.wake_pending.clone();
        self.launching = Some(PendingLaunch {
            permit,
            token,
            cancelled: false,
        });
        Ok(polymer_runtime::SessionStart {
            config,
            filesystem,
            wake: Box::new(move || {
                dirty.store(true, std::sync::atomic::Ordering::Release);
                if !wake_pending.swap(true, std::sync::atomic::Ordering::AcqRel) && !wake_window() {
                    wake_pending.store(false, std::sync::atomic::Ordering::Release);
                }
            }),
        })
    }

    /// Marks the launch of `token` cancelled while its emulator is still starting.
    pub fn cancel_launch(&mut self, token: crate::shell::runtime::InstanceToken) -> bool {
        let Some(pending) = self
            .launching
            .as_mut()
            .filter(|pending| pending.token == token)
        else {
            return false;
        };
        pending.cancelled = true;
        true
    }

    pub fn adopt_launch(
        &mut self,
        token: crate::shell::runtime::InstanceToken,
        started: Result<polymer_runtime::StartedSession, String>,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Option<AttachActions>, String> {
        let pending = self
            .launching
            .take_if(|pending| pending.token == token)
            .ok_or_else(|| "the launch is no longer pending".to_owned())?;
        self.session.adopt(token.0, started?)?;
        self.permit = Some(pending.permit);
        if pending.cancelled {
            self.retire(
                token,
                polymer_vfs::FinalizationReason::Cancelled,
                None,
                wake,
            );
            return Ok(None);
        }
        let endpoint = self
            .session
            .instance()
            .expect("an adopted session owns an emulator instance")
            .action_endpoint();
        Ok(Some(AttachActions(std::sync::Arc::new(
            move |hotkey| match hotkey {
                polymer_pluginhost::actions::ParsedHotkey::Keyboard { code, modifiers } => {
                    endpoint.activate_keyboard(code, modifiers)
                }
                polymer_pluginhost::actions::ParsedHotkey::Binding { player, keys } => {
                    endpoint.activate_bindings(*player, keys)
                }
            },
        ))))
    }

    pub fn fail_adopted_launch(
        &mut self,
        token: crate::shell::runtime::InstanceToken,
        wake: impl Fn() + Send + 'static,
    ) {
        self.retire(
            token,
            polymer_vfs::FinalizationReason::LaunchFailed,
            None,
            wake,
        );
    }

    pub fn activate_launch(
        &mut self,
        token: crate::shell::runtime::InstanceToken,
        options: AttachedLaunchPlan,
        controller_session: Option<polymer_pluginhost::controller::ControllerSession>,
    ) -> bool {
        if !self.session.is_active(token.0) {
            return false;
        }
        let Some(instance) = self.session.instance() else {
            return false;
        };
        self.capture.attach(instance);
        self.active = Some(ActivePresentation {
            token,
            current_disc_index: options.initial_disc_index,
            options,
            controller_session,
            closing: false,
        });
        true
    }

    pub fn on_guest_change(&self, wake: impl Fn() + Send + Sync + 'static) {
        if let Some(instance) = self.session.instance() {
            instance.on_guest_change(std::sync::Arc::new(wake));
        }
    }

    pub fn input_endpoint(&self) -> Option<polymer_ipc::input::host::InputIpcListener> {
        self.session.instance().map(|instance| instance.input())
    }

    /// Closes the session's emulator and finalizes its filesystem off the calling thread, then
    /// calls `wake`. [`GameHost::reap_closed_game`] reports it once it has finished.
    pub(super) fn retire(
        &mut self,
        token: crate::shell::runtime::InstanceToken,
        reason: polymer_vfs::FinalizationReason,
        controller: Option<polymer_pluginhost::controller::ControllerSession>,
        wake: impl Fn() + Send + 'static,
    ) {
        let Some(session) = self.session.take() else {
            return;
        };
        let thread = std::thread::Builder::new()
            .name("polymer-session-finish".to_owned())
            .spawn(move || {
                let finished = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if let Some(controller) = controller
                        && let Err(error) = controller.shutdown_blocking()
                    {
                        tracing::warn!(%error, "could not stop the emulator plugin");
                    }
                    session.finish(reason)
                }));
                wake();
                finished.unwrap_or_else(|err| std::panic::resume_unwind(err))
            })
            .expect("session finalization thread spawns");
        self.closing = Some(ClosingGame {
            token,
            thread: Some(thread),
        });
    }

    /// Returns the token of a session that finished closing, with its finalization error.
    pub fn reap_closed_game(
        &mut self,
    ) -> Option<(crate::shell::runtime::InstanceToken, Option<String>)> {
        let mut closing = self.closing.take()?;
        let error = closing.join();
        self.permit = None;
        Some((closing.token, error))
    }

    pub fn launch_token(&self) -> Option<crate::shell::runtime::InstanceToken> {
        self.launching
            .as_ref()
            .map(|pending| pending.token)
            .or_else(|| self.active_token())
    }

    pub fn owns_launch(&self, owner: &tokio::sync::watch::Receiver<String>) -> bool {
        self.launching
            .as_ref()
            .map(|pending| &pending.permit)
            .or(self.permit.as_ref())
            .is_some_and(|permit| permit.owns(owner))
    }

    pub fn request_close(&mut self, token: crate::shell::runtime::InstanceToken) -> bool {
        if !self.session.is_active(token.0) {
            return false;
        }
        self.capture.detach();
        true
    }

    pub fn set_volume(&self, token: crate::shell::runtime::InstanceToken, volume: f64) -> bool {
        self.session.set_volume(token.0, volume)
    }

    pub fn set_muted(&self, token: crate::shell::runtime::InstanceToken, muted: bool) -> bool {
        self.session.set_muted(token.0, muted)
    }

    pub fn next_resend(&self) -> Option<std::time::Instant> {
        self.session.instance()?;
        polymer_pluginhost::channel::ChannelRequests::next_resend()
    }

    pub fn exchange_guest_messages(
        &self,
    ) -> Option<(crate::shell::runtime::InstanceToken, Vec<Vec<u8>>)> {
        self.session
            .exchange_guest_messages()
            .map(|(token, requests)| (crate::shell::runtime::InstanceToken(token), requests))
    }

    pub fn reply_text_input(
        &self,
        token: crate::shell::runtime::InstanceToken,
        reply: &serde_json::Value,
    ) -> bool {
        self.session.reply_text_input(token.0, reply)
    }

    pub fn audio_change(
        &mut self,
        force: bool,
    ) -> Option<(
        crate::shell::runtime::InstanceToken,
        polymer_runtime::AudioState,
    )> {
        self.session
            .audio_change(force)
            .map(|(token, audio)| (crate::shell::runtime::InstanceToken(token), audio))
    }

    pub fn has_exited(&self) -> bool {
        self.session.has_exited()
    }
}
