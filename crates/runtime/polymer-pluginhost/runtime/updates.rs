use super::{PluginCancellationToken, PluginInvocationError, PluginRuntimeHandle, RuntimeState};
use crate::emulator::EmulatorPluginInstance;
use polymer_deno::SystemInfo;
use polymer_library::jobs::{
    Job, JobError, JobKind, JobOutcome, JobRunner, JobSpec, JobStore, JobSubject,
};
use std::sync::{Arc, Weak, atomic::Ordering};
use uuid::Uuid;

struct UpdateRunner(Weak<RuntimeState>);

impl JobRunner for UpdateRunner {
    fn run(&self, jobs: &Arc<JobStore>, ids: Vec<Uuid>, _: bool) {
        let Some(state) = self.0.upgrade() else {
            return;
        };
        for id in ids {
            let runtime = PluginRuntimeHandle {
                state: state.clone(),
            };
            let jobs = jobs.clone();
            tokio::spawn(async move {
                if let Err(error) = runtime.run_refresh(jobs, id).await {
                    tracing::warn!(%error, %id, "could not run update job");
                }
            });
        }
    }
}

impl PluginRuntimeHandle {
    pub async fn require_emulator_ready(&self, id: &str) -> Result<(), PluginInvocationError> {
        let plugin = self.instance(id)?;
        let lifecycle = self.lifecycle(plugin.clone());
        if lifecycle.loaded.get().is_none() {
            self.exports(id).await?;
        }
        if lifecycle.ready.load(Ordering::Acquire) {
            return Ok(());
        }
        let mut notification = self
            .refresh_contents(id)
            .await
            .map_err(PluginInvocationError::worker)?;
        let refresh = notification.id.simple().to_string();
        if let Some(jobs) = self.jobs() {
            while let Some(child) = jobs
                .active_child(notification.id)
                .await
                .map_err(PluginInvocationError::worker)?
            {
                notification = child;
            }
        }
        notification.icon = self.icon(id).await.unwrap_or_default();
        if lifecycle.ready.load(Ordering::Acquire) {
            return Ok(());
        }
        let name = plugin.meta().name.as_deref().unwrap_or(id);
        let mut error = PluginInvocationError::new(
            "emulatornotready",
            "EMULATOR_NOT_READY",
            format!("{name} is downloading"),
        );
        error.details = Some(Box::new(serde_json::json!({
            "refresh": refresh, "name": name, "notification": notification,
        })));
        Err(error)
    }

    pub async fn supports_updates(&self, plugin_id: &str) -> Result<bool, PluginInvocationError> {
        let exports = self.exports(plugin_id).await?;
        Ok(exports.contains("onCheckUpdates") && exports.contains("onFetchUpdate"))
    }

    pub fn register_updates(&self) {
        if let Some(jobs) = self.jobs() {
            jobs.register(
                &[JobKind::Refresh],
                Arc::new(UpdateRunner(Arc::downgrade(&self.state))),
            );
        }
    }

    pub async fn resume_updates(&self) -> Result<(), JobError> {
        if SystemInfo::require_internet().is_ok() {
            return self.start_updates().await;
        }
        let state = Arc::downgrade(&self.state);
        tokio::spawn(async move {
            SystemInfo::wait_for_internet().await;
            if let Some(state) = state.upgrade()
                && !state.shutdown.load(Ordering::Acquire)
                && let Err(error) = (Self { state }).start_updates().await
            {
                tracing::warn!(%error, "could not resume emulator updates");
            }
        });
        Ok(())
    }

    async fn start_updates(&self) -> Result<(), JobError> {
        let Some(jobs) = self.jobs() else {
            return Ok(());
        };
        jobs.resume(&[JobKind::Refresh]).await?;
        for plugin in self.registry().plugins::<dyn EmulatorPluginInstance>() {
            let runtime = self.clone();
            tokio::spawn(async move {
                let id = plugin.id();
                if runtime.supports_updates(id).await.unwrap_or(false)
                    && let Err(error) = runtime.refresh_contents(id).await
                {
                    tracing::warn!(plugin = id, %error, "could not refresh emulator");
                }
            });
        }
        Ok(())
    }

    pub async fn refresh_contents(&self, plugin_id: &str) -> Result<Job, JobError> {
        SystemInfo::require_internet()?;
        self.instance(plugin_id)
            .map_err(|e| JobError::InvalidData(e.to_string()))?;
        let jobs = self
            .jobs()
            .ok_or_else(|| JobError::InvalidData("missing job store".into()))?;
        let spec = JobSpec {
            kind: JobKind::Refresh,
            parent: None,
            title: format!("Updating {plugin_id}"),
            subject: JobSubject {
                plugin_id: Some(plugin_id.to_owned()),
                ..Default::default()
            },
            params: serde_json::Value::Null,
            dedupe: Some(plugin_id.to_owned()),
            steps: Vec::new(),
            persistent: false,
        };
        jobs.submit(spec).await
    }

    async fn run_refresh(&self, jobs: Arc<JobStore>, id: Uuid) -> Result<(), JobError> {
        let Some(handle) = jobs.claim(id).await? else {
            return Ok(());
        };
        let handle = Arc::new(handle);
        let plugin = handle.job().await?.subject.plugin_id.unwrap_or_default();
        let result = self
            .update_contents(&plugin, Some(handle.clone()), self.cancellation_token())
            .await;
        handle
            .settle(result.map(|_| JobOutcome::completed(None)))
            .await?;
        Ok(())
    }

    /// Checks and fetches plugin contents with `job` as the parent of the jobs it starts.
    pub async fn update_contents(
        &self,
        plugin_id: &str,
        job: Option<Arc<polymer_library::jobs::JobHandle>>,
        cancellation: PluginCancellationToken,
    ) -> Result<(), PluginInvocationError> {
        SystemInfo::require_internet().map_err(PluginInvocationError::worker)?;
        let plugin = self.instance(plugin_id)?;
        let candidates = self
            .invoke_generic(
                plugin.clone(),
                &["onCheckUpdates".into()],
                vec![serde_json::json!({"kind":"contents"})],
                cancellation.clone(),
                job.clone(),
            )
            .await?
            .value;
        for candidate in candidates.as_array().into_iter().flatten() {
            SystemInfo::require_internet().map_err(PluginInvocationError::worker)?;
            if candidate["kind"] != "contents" {
                return Err(PluginInvocationError::worker("expected a contents update"));
            }
            self.invoke_generic(
                plugin.clone(),
                &["onFetchUpdate".into()],
                vec![candidate.clone()],
                cancellation.clone(),
                job.clone(),
            )
            .await?;
        }
        self.lifecycle(plugin).ready.store(true, Ordering::Release);
        Ok(())
    }
}
