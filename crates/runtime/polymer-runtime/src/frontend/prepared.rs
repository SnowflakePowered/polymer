use super::{achievements::PreparedAchievements, emulator::LaunchPermit};
use polymer_pluginhost::controller::ControllerSession;
use polymer_vfs::{FinalizationReason, PreparedFilesystemLaunch};
use serde_json::Value;

pub(super) struct PreparedLaunch {
    pub token: String,
    pub filesystem: PreparedFilesystemLaunch,
    pub controller: Option<ControllerSession>,
    pub achievements: Option<PreparedAchievements>,
    pub permit: LaunchPermit,
}

impl PreparedLaunch {
    pub fn register(
        &self,
        object: &mut serde_json::Map<String, Value>,
        checkpoints: &crate::CheckpointSession,
        cache: Option<Value>,
    ) {
        let token = Value::String(self.token.clone());
        object.insert("preparedFilesystem".into(), token.clone());
        if let Some(session) = &self.controller {
            checkpoints.attach(session.client());
            object.insert("controllerSession".into(), token.clone());
        }
        if let Some(cache) = cache {
            object.insert("quickResumeCache".into(), cache);
        }
        if let Some(achievements) = &self.achievements {
            if achievements.hardcore() {
                object.insert("saveStates".into(), Value::Null);
            }
            object.insert("achievements".into(), token);
        }
    }

    pub fn discard(self) {
        if let Some(controller) = self.controller
            && let Err(error) = controller.shutdown_blocking()
        {
            tracing::warn!(%error, "could not stop the emulator plugin");
        }
        if let Err(error) = self
            .filesystem
            .filesystem()
            .finalize(FinalizationReason::Cancelled)
        {
            tracing::warn!(%error, "could not release discarded launch filesystem");
        }
    }
}
