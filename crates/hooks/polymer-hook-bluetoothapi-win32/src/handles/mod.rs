use dashmap::DashMap;
use windows_sys::Win32::Foundation::HANDLE;

#[derive(Default)]
pub(crate) struct SyntheticHandles(DashMap<usize, u16>);

impl SyntheticHandles {
    pub(crate) fn insert(&self, handle: HANDLE, product_id: u16) {
        self.0.insert(handle as usize, product_id);
    }

    pub(crate) fn product_id(&self, handle: HANDLE) -> Option<u16> {
        self.0.get(&(handle as usize)).map(|entry| *entry)
    }

    pub(crate) fn remove(&self, handle: HANDLE) {
        self.0.remove(&(handle as usize));
    }
}
