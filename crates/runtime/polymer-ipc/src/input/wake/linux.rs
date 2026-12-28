use super::*;
use rustix::{
    event::{EventfdFlags, PollFd, PollFlags, eventfd, poll},
    io::{Errno, read, retry_on_intr, write},
};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

pub struct InputWake(OwnedFd);
impl InputWake {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self(eventfd(
            0,
            EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK,
        )?))
    }
    pub(in crate::input) fn duplicate_for(&self, _: u32) -> io::Result<i64> {
        Ok(self.0.as_raw_fd().into())
    }
    pub fn notify(&self) -> io::Result<()> {
        match retry_on_intr(|| write(&self.0, &1_u64.to_ne_bytes())) {
            Ok(_) | Err(Errno::AGAIN) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

pub(in crate::input) struct Waiter {
    pub(in crate::input) wake: Arc<InputWake>,
}
impl Waiter {
    pub(in crate::input) fn new(raw: i64) -> io::Result<Self> {
        let fd = i32::try_from(raw)
            .ok()
            .filter(|fd| *fd >= 0)
            .ok_or(io::ErrorKind::InvalidData)?;
        Ok(Self {
            wake: Arc::new(InputWake(unsafe { OwnedFd::from_raw_fd(fd) })),
        })
    }

    pub(in crate::input) fn wait(
        &mut self,
        control: &mut LocalSocket,
    ) -> io::Result<Option<Message>> {
        let mut fds = [
            PollFd::new(&self.wake.0, PollFlags::IN),
            PollFd::new(&control.stream, PollFlags::IN),
        ];
        retry_on_intr(|| poll(&mut fds, None))?;
        if !fds[0].revents().is_empty() {
            match retry_on_intr(|| read(&self.wake.0, &mut [0u8; 8])) {
                Ok(_) | Err(Errno::AGAIN) => {}
                Err(e) => return Err(e.into()),
            }
        }
        if fds[1].revents().is_empty() {
            return Ok(None);
        }
        control.try_receive()
    }
}
