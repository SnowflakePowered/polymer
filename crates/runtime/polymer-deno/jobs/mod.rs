mod messages;
pub use messages::*;

use super::{ServiceCall, ServiceError};
use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use std::{cell::RefCell, rc::Rc};

impl ServiceError for JobsError {
    fn unavailable(error: actix::MailboxError) -> JsErrorBox {
        JsErrorBox::generic(format!("jobs actor unavailable: {error}"))
    }
}

service_ops! {
    Jobs::jobs;
    #[serde]
    fn op_jobs_list() -> [Vec<Job>] = list(JobsList);
    #[serde]
    fn op_jobs_get(#[string] id: String) -> [Option<Job>] = get(JobsGet { id });
    #[serde]
    fn op_jobs_wait(#[string] id: String) -> [Job] = wait(JobsWait { id });
    #[serde]
    fn op_jobs_cancel(#[string] id: String) -> [Job] = cancel(JobsCancel { id });
    #[serde]
    fn op_jobs_retry(#[string] id: String) -> [Job] = retry(JobsRetry { id });
    fn op_jobs_dismiss(#[string] id: String) -> [()] = dismiss(JobsDismiss { id });
    #[serde]
    fn op_jobs_import(#[string] path: String, #[string] storage: Option<String>) -> [Job] =
        import(JobsImport { path, storage });
    #[serde]
    fn op_jobs_check_updates(#[string] launchable: String) -> [Job] =
        check_updates(JobsCheckUpdates { launchable });
    #[serde]
    fn op_jobs_fetch_update(#[string] launchable: String, #[serde] candidate: serde_json::Value)
        -> [Job] = fetch_update(JobsFetchUpdate { launchable, candidate });
}
