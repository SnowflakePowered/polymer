use super::super::{PluginInvocationError, PluginRuntimeHandle, worker::invoke_export};
use polymer_library::jobs::JobHandle;
use polymer_library::{StorageInspection, StorageManager};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};
use uuid::Uuid;

impl PluginRuntimeHandle {
    pub async fn bootstrap(
        &self,
        manager: Arc<StorageManager>,
        platform: &str,
        id: Uuid,
        settings: Value,
        cancellation: super::super::PluginCancellationToken,
        job: Option<Arc<JobHandle>>,
    ) -> Result<StorageInspection, PluginInvocationError> {
        let provider = self
            .registry()
            .platform(platform)
            .ok_or_else(|| PluginInvocationError::worker("Platform provider unavailable"))?;
        let mut worker = self
            .worker_options(provider.as_ref(), BTreeMap::new(), None)
            .await?;
        worker.platform.target = Some((manager.clone(), platform.to_owned(), id));
        worker.firmware.platform = Some(platform.to_owned());
        worker.keys.root = manager.root().join("keys");
        worker.keys.platform = Some(platform.to_owned());
        worker.keys.allow_write = true;
        let bootstrap = self.lifecycle(provider.clone()).bootstrap.clone();
        let _bootstrap = tokio::select! {
            guard = bootstrap.lock() => guard,
            () = cancellation.control.cancelled_notification() => return Err(PluginInvocationError::cancelled()),
        };
        let inspection = manager
            .inspect(platform, id)
            .await
            .map_err(PluginInvocationError::worker)?;
        self.run_plugin_worker(
            provider.clone(),
            worker,
            cancellation,
            async move |runtime, entrypoint| {
                invoke_export(
                    runtime,
                    entrypoint,
                    &["onBootstrap".into()],
                    vec![json!(inspection), json!({"settings": settings})],
                    job,
                )
                .await
            },
        )
        .await?;
        let inspection = manager
            .inspect(platform, id)
            .await
            .map_err(PluginInvocationError::worker)?;
        Ok(inspection)
    }
}
