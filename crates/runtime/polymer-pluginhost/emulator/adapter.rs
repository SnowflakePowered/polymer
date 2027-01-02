//! Invocation-scoped Deno adapter used only by pluginhost-owned workers.

use crate::{
    configuration::{
        ConfigurationAccessError, ConfigurationCheckpoint, ConfigurationId, ConfigurationInstances,
    },
    emulator::{
        EmulatorHostError, EmulatorLaunchArguments, EmulatorLaunchInvocation, SaveStateConfig,
    },
    runtime::js::ExtensionFunction,
};
use deno_core::{JsRuntime, serde_v8, v8};
use polymer_config::ast::ConfigurationInstance;
use serde_bytes::ByteBuf;
use thiserror::Error;

pub(crate) struct EmulatorWorker<'runtime> {
    runtime: &'runtime mut JsRuntime,
}

impl<'runtime> EmulatorWorker<'runtime> {
    pub(crate) fn new(runtime: &'runtime mut JsRuntime) -> Self {
        Self { runtime }
    }

    pub(crate) async fn execute_retained(
        &mut self,
        invocation: EmulatorLaunchInvocation,
    ) -> Result<RetainedEmulator, EmulatorHostError> {
        let save_states = invocation.plugin.save_states().cloned();
        let paid = invocation.plugin.paid();
        async {
            let pending = self.launch(invocation).await?;
            let mut retained = self.finish(pending, save_states)?;
            retained.launch.paid = paid;
            Ok::<_, DenoPluginError>(retained)
        }
        .await
        .map_err(|error| EmulatorHostError::Runtime(error.to_string()))
    }

    async fn launch(
        &mut self,
        invocation: EmulatorLaunchInvocation,
    ) -> Result<PendingDenoLaunch, DenoPluginError> {
        let EmulatorLaunchInvocation {
            plugin,
            mut arguments,
            configuration,
            storage: _,
            quick_resume: _,
            topology,
            explicit_default,
        } = invocation;
        if !arguments.is_object() {
            return Err(DenoPluginError::Adapter(
                "onLaunch arguments must be an object".to_owned(),
            ));
        }
        self.runtime
            .op_state()
            .borrow_mut()
            .borrow_mut::<crate::digest::DigestState>()
            .launch(&mut arguments);
        for field in ["addons", "mods"] {
            let Some(addons) = arguments
                .get_mut(field)
                .and_then(serde_json::Value::as_array_mut)
            else {
                continue;
            };
            let state = self.runtime.op_state();
            for addon in addons {
                let Some(source) = addon.as_object_mut().and_then(|o| o.remove("source")) else {
                    continue;
                };
                let path = serde_json::from_value::<std::path::PathBuf>(source)
                    .map_err(|e| DenoPluginError::Adapter(e.to_string()))?;
                let name = path
                    .file_name()
                    .ok_or_else(|| DenoPluginError::Adapter("missing add-on filename".into()))?
                    .to_string_lossy()
                    .into_owned();
                let resource = crate::filesystem::JsResource::readonly_file(
                    &mut state.borrow_mut(),
                    name,
                    std::sync::Arc::new(polymer_vfs::HostFileFactory::new(path, false)),
                    field,
                );
                addon["file"] = serde_json::to_value(resource)
                    .map_err(|e| DenoPluginError::Adapter(e.to_string()))?;
            }
        }
        let configuration_id = self
            .runtime
            .op_state()
            .borrow_mut()
            .borrow_mut::<ConfigurationInstances>()
            .insert(configuration, &topology);
        let result = async {
            let launch = ExtensionFunction::get(self.runtime, "__polymerEmulator", "launch")
                .map_err(|error| DenoPluginError::Adapter(error.to_string()))?;
            let values = [
                ExtensionFunction::argument(self.runtime, plugin.entrypoint().as_str())
                    .map_err(|error| DenoPluginError::Adapter(error.to_string()))?,
                ExtensionFunction::argument(self.runtime, arguments)
                    .map_err(|error| DenoPluginError::Adapter(error.to_string()))?,
                ExtensionFunction::argument(self.runtime, configuration_id)
                    .map_err(|error| DenoPluginError::Adapter(error.to_string()))?,
                ExtensionFunction::argument(self.runtime, explicit_default)
                    .map_err(|error| DenoPluginError::Adapter(error.to_string()))?,
            ];
            let value = launch
                .call(self.runtime, &values)
                .await
                .map_err(|error| DenoPluginError::Adapter(error.to_string()))?;
            Ok(PendingDenoLaunch {
                value,
                configuration_id,
            })
        }
        .await;
        if result.is_err() {
            self.discard_configuration(configuration_id);
        }
        result
    }

    fn finish(
        &mut self,
        pending: PendingDenoLaunch,
        save_states: Option<SaveStateConfig>,
    ) -> Result<RetainedEmulator, DenoPluginError> {
        self.runtime
            .op_state()
            .borrow_mut()
            .borrow::<ConfigurationInstances>()
            .get(pending.configuration_id, "")?;
        let (mut launch, retained) = {
            deno_core::scope!(scope, self.runtime);
            let value = v8::Local::new(scope, &pending.value);
            let wrapper: LaunchWrapper = serde_v8::from_v8(scope, value)?;
            let result = wrapper
                .result
                .as_ref()
                .and_then(|result| v8::Local::<v8::Object>::try_from(result.v8_value).ok())
                .ok_or_else(|| {
                    DenoPluginError::Adapter("plugin onLaunch result must be an object".to_owned())
                })?;
            wrapper.validate_save_states(save_states.as_ref())?;
            let mut launch: EmulatorLaunchArguments = serde_v8::from_v8(scope, result.into())?;
            let retained = wrapper.retained();
            launch.can_change_disc = wrapper.disc_changes;
            launch.quick_resume_accepted = wrapper.quick_resume_accepted;
            launch.initial_disc_index = wrapper.initial_disc_index;
            launch.quick_resume_screenshot = wrapper.quick_resume_screenshot.map(ByteBuf::into_vec);
            (launch, retained)
        };
        launch
            .validate_render_configuration()
            .map_err(DenoPluginError::Adapter)?;
        let filesystem = crate::filesystem::take_prepared(self.runtime)
            .map_err(|error| DenoPluginError::Adapter(error.to_string()))?;
        if let Some(filesystem) = &filesystem {
            filesystem
                .validate_command(&launch.command)
                .map_err(|error| DenoPluginError::Adapter(error.to_string()))?;
        }
        launch.filesystem = filesystem;
        launch.save_states = save_states;
        Ok(RetainedEmulator {
            launch,
            configuration_id: pending.configuration_id,
            retained,
        })
    }

    pub(crate) fn rematerialize_configuration(
        &mut self,
        id: ConfigurationId,
        replacement: ConfigurationInstance,
        topology: &polymer_controllers::ControllerTopology,
    ) -> Result<(), EmulatorHostError> {
        self.runtime
            .op_state()
            .borrow_mut()
            .borrow_mut::<ConfigurationInstances>()
            .rematerialize(id, replacement, topology)?;
        Ok(())
    }

    pub(crate) fn checkpoint_configuration(
        &mut self,
        id: ConfigurationId,
    ) -> Result<ConfigurationCheckpoint, EmulatorHostError> {
        Ok(self
            .runtime
            .op_state()
            .borrow()
            .borrow::<ConfigurationInstances>()
            .checkpoint(id)?)
    }

    pub(crate) fn restore_configuration(
        &mut self,
        id: ConfigurationId,
        checkpoint: ConfigurationCheckpoint,
    ) {
        self.runtime
            .op_state()
            .borrow_mut()
            .borrow_mut::<ConfigurationInstances>()
            .restore(id, checkpoint);
    }

    pub(crate) fn refresh_configuration_mounts(&mut self) -> Result<(), EmulatorHostError> {
        ExtensionFunction::get(self.runtime, "__polymerEmulator", "refreshConfigurations")
            .and_then(|callback| callback.call_sync(self.runtime, &[]))
            .map(|_| ())
            .map_err(|error| EmulatorHostError::Runtime(error.to_string()))
    }

    pub(crate) fn discard_configuration(&mut self, id: ConfigurationId) {
        self.runtime
            .op_state()
            .borrow_mut()
            .borrow_mut::<ConfigurationInstances>()
            .discard(id);
    }
}

pub(crate) struct RetainedEmulator {
    pub launch: EmulatorLaunchArguments,
    pub configuration_id: ConfigurationId,
    pub retained: bool,
}

struct PendingDenoLaunch {
    value: v8::Global<v8::Value>,
    configuration_id: ConfigurationId,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct LaunchWrapper<'scope> {
    result: Option<serde_v8::Value<'scope>>,
    controller_changes: bool,
    pause_resume: bool,
    state_save: bool,
    state_resume: bool,
    quit: bool,
    disc_changes: bool,
    channels: bool,
    dynamic_resolution: bool,
    initial_disc_index: u32,
    quick_resume_accepted: bool,
    quick_resume_screenshot: Option<ByteBuf>,
}

impl LaunchWrapper<'_> {
    fn retained(&self) -> bool {
        self.controller_changes
            || self.pause_resume
            || self.state_save
            || self.state_resume
            || self.quit
            || self.disc_changes
            || self.dynamic_resolution
            || self.channels
    }

    fn validate_save_states(
        &self,
        save_states: Option<&SaveStateConfig>,
    ) -> Result<(), DenoPluginError> {
        let Some(save_states) = save_states else {
            return Ok(());
        };
        if save_states.max.is_some() && (!self.state_save || !self.state_resume) {
            return Err(DenoPluginError::Contract(
                "emulator.savestates.max requires onStateSave and onStateResume",
            ));
        }
        if save_states.revision.is_some() && !self.quit {
            return Err(DenoPluginError::Contract(
                "emulator.savestates.revision requires onQuit",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Error)]
pub enum DenoPluginError {
    #[error(transparent)]
    JavaScript(#[from] Box<deno_core::error::JsError>),
    #[error(transparent)]
    Core(#[from] deno_core::error::CoreError),
    #[error(transparent)]
    SerdeV8(#[from] serde_v8::Error),
    #[error("Deno plugin adapter: {0}")]
    Adapter(String),
    #[error("{0}")]
    Contract(&'static str),
    #[error(transparent)]
    Configuration(#[from] ConfigurationAccessError),
}
