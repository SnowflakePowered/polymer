use super::*;
use memmap2::{MmapMut, MmapOptions};
use std::{
    fs::File,
    sync::atomic::{AtomicU32, Ordering},
};

unsafe extern "C" {
    fn os_sync_wait_on_address(addr: *mut u32, value: u64, size: usize, flags: u32) -> i32;
    fn os_sync_wake_by_address_all(addr: *mut u32, size: usize, flags: u32) -> i32;
}

const SHARED: u32 = 1;

pub struct InputWake(MmapMut);

impl InputWake {
    fn map(file: &File) -> io::Result<Arc<Self>> {
        let map = unsafe {
            MmapOptions::new()
                .offset(shared::RING_LEN as u64)
                .len(size_of::<u32>())
                .map_mut(file)?
        };
        Ok(Arc::new(Self(map)))
    }

    fn generation(&self) -> &AtomicU32 {
        unsafe { &*self.0.as_ptr().cast() }
    }

    pub(in crate::input) fn duplicate_for(&self, _: u32) -> io::Result<i64> {
        Ok(0)
    }

    pub fn notify(&self) -> io::Result<()> {
        let generation = self.generation();
        generation.fetch_add(1, Ordering::Release);
        if unsafe { os_sync_wake_by_address_all(generation.as_ptr(), size_of::<u32>(), SHARED) } < 0
        {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ENOENT) {
                return Err(error);
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(in crate::input) struct Subscribers(Weak<InputWake>);
impl Subscribers {
    pub fn subscribe(&mut self, publisher: &shared::Publisher) -> io::Result<Arc<InputWake>> {
        if let Some(wake) = self.0.upgrade() {
            return Ok(wake);
        }
        let wake = InputWake::map(publisher.file.as_file())?;
        self.0 = Arc::downgrade(&wake);
        Ok(wake)
    }

    pub fn notify(&mut self) -> io::Result<()> {
        self.0.upgrade().map_or(Ok(()), |wake| wake.notify())
    }
}

pub(in crate::input) struct Waiter {
    pub(in crate::input) wake: Arc<InputWake>,
    seen: u32,
}
impl Waiter {
    pub(in crate::input) fn new(
        control: &LocalSocket,
        shared: &shared::Subscriber,
    ) -> io::Result<Self> {
        let wake = InputWake::map(&shared._file)?;
        let seen = wake.generation().load(Ordering::Acquire);
        let notify = wake.clone();
        control.connection.on_packet(move || {
            let _ = notify.notify();
        });
        Ok(Self { wake, seen })
    }

    pub(in crate::input) fn wait(
        &mut self,
        control: &mut LocalSocket,
    ) -> io::Result<Option<Message>> {
        if let Some(message) = control.try_receive()? {
            return Ok(Some(message));
        }
        let generation = self.wake.generation();
        if generation.load(Ordering::Acquire) == self.seen
            && unsafe {
                os_sync_wait_on_address(
                    generation.as_ptr(),
                    self.seen.into(),
                    size_of::<u32>(),
                    SHARED,
                )
            } < 0
        {
            let error = io::Error::last_os_error();
            if !matches!(
                error.raw_os_error(),
                Some(libc::EINTR | libc::EFAULT | libc::EAGAIN)
            ) {
                return Err(error);
            }
        }
        self.seen = generation.load(Ordering::Acquire);
        control.try_receive()
    }
}
