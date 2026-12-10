//! Durable, resumable background jobs shared by every job source.

mod handle;
mod model;
mod runner;
mod store;

pub use handle::JobHandle;
pub use model::{Job, JobKind, JobProgress, JobSpec, JobState, JobStep, JobSubject};
pub use runner::{JobOutcome, JobRunner};
pub use store::JobStore;

use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum JobError {
    #[error("could not open the jobs database: {0}")]
    Open(#[from] crate::VersionedDatabaseError),
    #[error("jobs database error: {0}")]
    Database(#[from] turso::Error),
    #[error("jobs I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid job data: {0}")]
    InvalidData(String),
    #[error("job {} was not found", .0.simple())]
    NotFound(Uuid),
    #[error("job {} is {}", .0.simple(), .1.as_str())]
    InvalidState(Uuid, JobState),
    #[error("{} jobs cannot be run or retried here", .0.as_str())]
    Unsupported(JobKind),
}
