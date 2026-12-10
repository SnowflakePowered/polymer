use dashmap::DashMap;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

pub(super) struct TokenStore<T> {
    next: Arc<AtomicU64>,
    entries: Arc<DashMap<u64, T>>,
}

impl<T> Clone for TokenStore<T> {
    fn clone(&self) -> Self {
        Self {
            next: self.next.clone(),
            entries: self.entries.clone(),
        }
    }
}

impl<T> Default for TokenStore<T> {
    fn default() -> Self {
        Self {
            next: Arc::default(),
            entries: Arc::default(),
        }
    }
}

impl<T> TokenStore<T> {
    pub(super) fn insert(&self, value: T) -> String {
        let token = self.next.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        self.entries.insert(token, value);
        format!("{token:016x}")
    }

    pub(super) fn take(&self, token: &str) -> Option<T> {
        let token = u64::from_str_radix(token, 16).ok()?;
        self.entries.remove(&token).map(|(_, value)| value)
    }
}
