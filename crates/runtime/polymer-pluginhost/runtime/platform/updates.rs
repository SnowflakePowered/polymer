use super::super::{
    PluginCancellationToken, PluginInvocationError, PluginRuntimeHandle, worker::invoke_export,
};
use polymer_library::jobs::JobHandle;
use polymer_library::{StorageInspection, StorageManager};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};
use uuid::Uuid;

/// The NAND an update check sees installed updates in. Without one, nothing counts as
/// installed.
pub struct UpdateTarget {
    pub manager: Arc<StorageManager>,
    pub platform: String,
    pub storage: Option<Uuid>,
}

impl PluginRuntimeHandle {
    /// Run the platform plugin's `onCheckUpdates` for one title, returning its candidates.
    /// The plugin can neither install nor download while checking.
    pub async fn check_updates(
        &self,
        target: UpdateTarget,
        mut title: Value,
        cancellation: PluginCancellationToken,
        job: Option<Arc<JobHandle>>,
    ) -> Result<Value, PluginInvocationError> {
        let UpdateTarget {
            manager,
            platform,
            storage,
        } = target;
        let inspection = match storage {
            Some(storage) => manager
                .inspect(&platform, storage)
                .await
                .map_err(PluginInvocationError::worker)?,
            None => StorageInspection {
                id: String::new(),
                platform: platform.clone(),
                minimal: false,
                dirty: false,
                artifacts: Vec::new(),
            },
        };
        let query = title
            .as_object_mut()
            .ok_or_else(|| PluginInvocationError::worker("expected a title"))?;
        query.insert("kind".into(), json!("title"));
        let arguments = vec![title, json!(inspection)];
        self.update(
            &manager,
            &platform,
            "onCheckUpdates",
            arguments,
            cancellation,
            job,
        )
        .await
    }

    /// Run the platform plugin's `onFetchUpdate` for one candidate, which downloads the
    /// update into the plugin's cache, returning the depot to install: a file, or a
    /// directory holding every file of the depot.
    pub async fn fetch_update(
        &self,
        manager: &StorageManager,
        platform: &str,
        mut candidate: Value,
        cancellation: PluginCancellationToken,
        job: Option<Arc<JobHandle>>,
    ) -> Result<PathBuf, PluginInvocationError> {
        let title_id = candidate["titleId"].clone();
        let update = candidate
            .as_object_mut()
            .ok_or_else(|| PluginInvocationError::worker("expected a title update"))?;
        update.insert("kind".into(), json!("title"));
        update.insert("id".into(), title_id);
        let arguments = vec![candidate];
        let depot = self
            .update(
                manager,
                platform,
                "onFetchUpdate",
                arguments,
                cancellation,
                job,
            )
            .await?;
        depot
            .as_str()
            .map(PathBuf::from)
            .ok_or_else(|| PluginInvocationError::worker("onFetchUpdate returned no depot"))
    }

    async fn update(
        &self,
        manager: &StorageManager,
        platform: &str,
        export: &'static str,
        arguments: Vec<Value>,
        cancellation: PluginCancellationToken,
        job: Option<Arc<JobHandle>>,
    ) -> Result<Value, PluginInvocationError> {
        let provider = self
            .registry()
            .platform(platform)
            .ok_or_else(|| PluginInvocationError::worker("No platform plugin provides updates"))?;
        if !self.supports_updates(provider.id()).await? {
            return Err(PluginInvocationError::worker(format!(
                "{} does not provide updates",
                provider.id()
            )));
        }
        let mut worker = self
            .worker_options(provider.as_ref(), BTreeMap::new(), None)
            .await?;
        worker.firmware.platform = Some(platform.to_owned());
        worker.keys.root = manager.root().join("keys");
        worker.keys.platform = Some(platform.to_owned());
        worker.keys.allow_write = export == "onFetchUpdate";
        self.run_plugin_worker(
            provider.clone(),
            worker,
            cancellation,
            async move |runtime, entrypoint| {
                invoke_export(runtime, entrypoint, &[export.into()], arguments, job).await
            },
        )
        .await
    }
}
