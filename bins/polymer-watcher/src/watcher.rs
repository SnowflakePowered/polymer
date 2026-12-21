use std::{
    ffi::OsString,
    io::{self, Write},
};

use crate::lifecycle::LifecycleAdjustments;

#[cfg(target_os = "linux")]
use rustix::{
    event::{PollFd, PollFlags, poll},
    process::{Pid, PidfdFlags, pidfd_open},
};
#[cfg(target_os = "linux")]
use std::os::fd::OwnedFd;
#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
#[cfg(windows)]
use windows::Win32::{
    Foundation::{HANDLE, WAIT_FAILED, WAIT_OBJECT_0},
    System::Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

pub(crate) fn run() -> io::Result<()> {
    let arguments = Arguments::parse(std::env::args_os().skip(1))?;
    let parent = Parent::open(arguments.parent_id)?;
    let _adjustments = LifecycleAdjustments::new(&arguments)?;

    println!("READY");
    io::stdout().flush()?;

    let (finished, done) = std::sync::mpsc::channel();
    let closed = finished.clone();
    std::thread::spawn(move || {
        let _ = io::copy(&mut io::stdin(), &mut io::sink());
        let _ = closed.send(Ok(()));
    });
    std::thread::spawn(move || {
        let _ = finished.send(parent.wait());
    });
    done.recv().unwrap_or(Ok(()))
}

pub(crate) struct Arguments {
    parent_id: u32,
    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) bluetooth_adapter: Option<String>,
}

impl Arguments {
    fn parse(mut arguments: impl Iterator<Item = OsString>) -> io::Result<Self> {
        let usage = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "usage: polymer-watcher --parent-pid <process-id> [--bluetooth-adapter <address>]",
            )
        };
        let mut parent_id = None;
        let mut bluetooth_adapter = None;
        while let Some(flag) = arguments.next() {
            let value = arguments
                .next()
                .ok_or_else(usage)?
                .to_string_lossy()
                .into_owned();
            match flag.to_str() {
                Some("--parent-pid") => {
                    parent_id = Some(value.parse::<u32>().map_err(|_| {
                        io::Error::new(io::ErrorKind::InvalidInput, "invalid parent process id")
                    })?);
                }
                Some("--bluetooth-adapter") => bluetooth_adapter = Some(value),
                _ => return Err(usage()),
            }
        }
        Ok(Self {
            parent_id: parent_id.ok_or_else(usage)?,
            bluetooth_adapter,
        })
    }
}

#[cfg(windows)]
struct Parent(OwnedHandle);

#[cfg(windows)]
impl Parent {
    fn open(process_id: u32) -> io::Result<Self> {
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process_id) }
            .map_err(|error| io::Error::from_raw_os_error(error.code().0))?;
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle.0) }))
    }

    fn wait(&self) -> io::Result<()> {
        let handle = HANDLE(self.0.as_raw_handle());
        match unsafe { WaitForSingleObject(handle, INFINITE) } {
            WAIT_OBJECT_0 => Ok(()),
            WAIT_FAILED => Err(io::Error::last_os_error()),
            result => Err(io::Error::other(format!(
                "unexpected parent wait result {result:?}"
            ))),
        }
    }
}

#[cfg(target_os = "linux")]
struct Parent(OwnedFd);

#[cfg(target_os = "linux")]
impl Parent {
    fn open(process_id: u32) -> io::Result<Self> {
        let pid = i32::try_from(process_id)
            .ok()
            .and_then(Pid::from_raw)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "invalid parent process id")
            })?;
        Ok(Self(pidfd_open(pid, PidfdFlags::empty())?))
    }

    fn wait(&self) -> io::Result<()> {
        loop {
            match poll(&mut [PollFd::new(&self.0, PollFlags::IN)], None) {
                Ok(_) => return Ok(()),
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            }
        }
    }
}
