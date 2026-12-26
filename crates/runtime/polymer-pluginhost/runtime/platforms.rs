use super::{PluginInvocationError, PluginRuntimeHandle};
use crate::emulator::EmulatorPluginInstance;
use std::sync::Arc;

impl PluginRuntimeHandle {
    pub async fn list_platforms(&self, id: &str) -> Result<Vec<String>, PluginInvocationError> {
        let emulator = self
            .registry()
            .plugin::<dyn EmulatorPluginInstance>(id)
            .ok_or_else(|| PluginInvocationError::worker("unknown emulator"))?;
        if !self.exports(id).await?.contains("onListPlatforms") {
            return Ok(emulator.platforms().to_vec());
        }
        let result = self
            .invoke_generic(
                emulator,
                &["onListPlatforms".into()],
                Vec::new(),
                self.cancellation_token(),
                None,
            )
            .await?;
        serde_json::from_value(result.value).map_err(PluginInvocationError::worker)
    }

    pub async fn emulators_for(&self, platform: &str) -> Vec<Arc<dyn EmulatorPluginInstance>> {
        let mut supported = Vec::new();
        for plugin in self.registry().plugins::<dyn EmulatorPluginInstance>() {
            match self.list_platforms(plugin.id()).await {
                Ok(ids) if ids.iter().any(|id| id == platform) => supported.push(plugin),
                Err(error) => {
                    tracing::warn!(plugin = plugin.id(), %error, "could not list emulator platforms")
                }
                _ => {}
            }
        }
        supported
    }
}
