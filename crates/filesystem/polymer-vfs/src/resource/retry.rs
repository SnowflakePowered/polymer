use std::{
    sync::{
        OnceLock,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::Duration,
};

use super::{FinalizationReason, ResourceLease};
use crate::VfsResult;

static WORKER: OnceLock<Sender<Box<dyn ResourceLease>>> = OnceLock::new();

pub(super) struct FinalizationRetry;

impl FinalizationRetry {
    pub(super) fn ensure() -> VfsResult<()> {
        if WORKER.get().is_some() {
            return Ok(());
        }
        let (sender, receiver) = mpsc::channel::<Box<dyn ResourceLease>>();
        std::thread::Builder::new()
            .name("polymer-storage-finalization".to_owned())
            .spawn(move || Self::worker_loop(receiver))?;
        let _ = WORKER.set(sender);
        Ok(())
    }

    pub(super) fn retain(lease: impl ResourceLease + 'static) {
        let boxed: Box<dyn ResourceLease> = Box::new(lease);
        let Some(sender) = WORKER.get() else {
            tracing::error!("storage finalization worker uninitialized; resources remain retained");
            std::mem::forget(boxed);
            return;
        };
        if let Err(error) = sender.send(boxed) {
            tracing::error!("storage finalization worker stopped; resources remain retained");
            std::mem::forget(error.0);
        }
    }

    fn worker_loop(receiver: Receiver<Box<dyn ResourceLease>>) {
        let mut pending: Vec<Box<dyn ResourceLease>> = Vec::new();
        loop {
            if pending.is_empty() {
                match receiver.recv() {
                    Ok(lease) => pending.push(lease),
                    Err(_) => return,
                }
            } else {
                match receiver.recv_timeout(Duration::from_secs(2)) {
                    Ok(lease) => pending.push(lease),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) if pending.is_empty() => return,
                    Err(RecvTimeoutError::Disconnected) => {}
                }
            }
            while let Ok(lease) = receiver.try_recv() {
                pending.push(lease);
            }
            let mut remaining = Vec::with_capacity(pending.len());
            for lease in pending.drain(..) {
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    lease.finalize(FinalizationReason::Cancelled)
                })) {
                    Ok(Ok(())) => {}
                    Ok(Err(_)) => remaining.push(lease),
                    Err(_) => {
                        tracing::error!(
                            "storage finalization panicked; resources remain retained"
                        );
                        std::mem::forget(lease);
                    }
                }
            }
            pending = remaining;
        }
    }
}
