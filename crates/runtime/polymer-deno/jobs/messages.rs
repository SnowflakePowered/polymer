pub use polymer_library::jobs::Job;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct JobsError(pub String);

impl JobsError {
    pub fn from_display(error: impl std::fmt::Display) -> Self {
        Self(error.to_string())
    }
}

service_messages! {
    /// Typed job endpoints exposed to Deno without depending on the backend.
    pub struct Jobs(JobsError) {
        list: JobsList -> Vec<Job>,
        get: JobsGet { id: String } -> Option<Job>,
        wait: JobsWait { id: String } -> Job,
        cancel: JobsCancel { id: String } -> Job,
        retry: JobsRetry { id: String } -> Job,
        dismiss: JobsDismiss { id: String } -> (),
        /// Imports a dropped path as a job. `storage` names the NAND that installable
        /// packages install into; without it the first NAND for their platform is used.
        import: JobsImport { path: String, storage: Option<String> } -> Job,
        /// Starts an in-memory job that checks one library title for updates.
        check_updates: JobsCheckUpdates { launchable: String } -> Job,
        /// Starts a persistent job that downloads one update candidate for a library title as a
        /// depot, then queues the depot's install.
        fetch_update: JobsFetchUpdate { launchable: String, candidate: serde_json::Value } -> Job,
    }
}
