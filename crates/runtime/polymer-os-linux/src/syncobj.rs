//! DRM timeline syncobjs: kernel fences that processes share by file
//! descriptor, whichever driver signals or waits on them.
use std::{
    io,
    os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    sync::{Arc, OnceLock},
    time::Duration,
};

#[repr(C)]
struct Create {
    handle: u32,
    flags: u32,
}

#[repr(C)]
struct Destroy {
    handle: u32,
    pad: u32,
}

#[repr(C)]
struct Handle {
    handle: u32,
    flags: u32,
    fd: i32,
    pad: u32,
}

#[repr(C)]
struct Transfer {
    source: u32,
    destination: u32,
    source_point: u64,
    destination_point: u64,
    flags: u32,
    pad: u32,
}

#[repr(C)]
struct TimelineWait {
    handles: u64,
    points: u64,
    deadline: i64,
    count: u32,
    flags: u32,
    first_signaled: u32,
    pad: u32,
}

#[repr(C)]
struct TimelineArray {
    handles: u64,
    points: u64,
    count: u32,
    flags: u32,
}

const fn request<T>(number: u64) -> u64 {
    3 << 30 | (size_of::<T>() as u64) << 16 | (b'd' as u64) << 8 | number
}

const CREATE: u64 = request::<Create>(0xBF);
const DESTROY: u64 = request::<Destroy>(0xC0);
const HANDLE_TO_FD: u64 = request::<Handle>(0xC1);
const FD_TO_HANDLE: u64 = request::<Handle>(0xC2);
const WAIT: u64 = request::<TimelineWait>(0xCA);
const QUERY: u64 = request::<TimelineArray>(0xCB);
const TRANSFER: u64 = request::<Transfer>(0xCC);
const SIGNAL: u64 = request::<TimelineArray>(0xCD);
const SYNC_FILE: u32 = 1;
const WAIT_FOR_SUBMIT: u32 = 1 << 1;
const WAIT_AVAILABLE: u32 = 1 << 2;

/// A timeline syncobj, plus a binary one that carries sync files on and off
/// its points.
pub struct Syncobj {
    node: Arc<OwnedFd>,
    handle: u32,
    staging: u32,
}

impl Syncobj {
    pub fn create() -> io::Result<Self> {
        let node = Self::node()?;
        let handle = Self::new_handle(&node)?;
        Self::with_staging(node, handle)
    }

    /// Imports a syncobj another process exported.
    pub fn import(descriptor: BorrowedFd<'_>) -> io::Result<Self> {
        let node = Self::node()?;
        let mut import = Handle {
            handle: 0,
            flags: 0,
            fd: descriptor.as_raw_fd(),
            pad: 0,
        };
        Self::ioctl(&node, FD_TO_HANDLE, &mut import)?;
        Self::with_staging(node, import.handle)
    }

    pub fn export(&self) -> io::Result<OwnedFd> {
        self.descriptor(self.handle, 0)
    }

    /// Makes `fence` the payload of `point`.
    pub fn attach(&self, point: u64, fence: OwnedFd) -> io::Result<()> {
        let mut import = Handle {
            handle: self.staging,
            flags: SYNC_FILE,
            fd: fence.as_raw_fd(),
            pad: 0,
        };
        Self::ioctl(&self.node, FD_TO_HANDLE, &mut import)?;
        self.transfer(self.staging, 0, self.handle, point)
    }

    /// A sync file that signals with `point`, or `None` while no work for
    /// that point has been submitted.
    pub fn fence(&self, point: u64) -> io::Result<Option<OwnedFd>> {
        if !self.wait_flags(point, Duration::ZERO, WAIT_AVAILABLE)? {
            return Ok(None);
        }
        self.transfer(self.handle, point, self.staging, 0)?;
        self.descriptor(self.staging, SYNC_FILE).map(Some)
    }

    pub fn value(&self) -> io::Result<u64> {
        let mut value = 0u64;
        let mut query = TimelineArray {
            handles: (&raw const self.handle) as u64,
            points: (&raw mut value) as u64,
            count: 1,
            flags: 0,
        };
        Self::ioctl(&self.node, QUERY, &mut query)?;
        Ok(value)
    }

    pub fn signal(&self, point: u64) -> io::Result<()> {
        let mut signal = TimelineArray {
            handles: (&raw const self.handle) as u64,
            points: (&raw const point) as u64,
            count: 1,
            flags: 0,
        };
        Self::ioctl(&self.node, SIGNAL, &mut signal)
    }

    /// Waits for `point` to signal, returning `false` on timeout.
    pub fn wait(&self, point: u64, timeout: Duration) -> io::Result<bool> {
        self.wait_flags(point, timeout, WAIT_FOR_SUBMIT)
    }

    fn wait_flags(&self, point: u64, timeout: Duration, flags: u32) -> io::Result<bool> {
        let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
        let now = Duration::new(now.tv_sec as u64, now.tv_nsec as u32);
        let deadline = now.checked_add(timeout).map_or(i64::MAX, |deadline| {
            deadline.as_nanos().min(i64::MAX as u128) as i64
        });
        let mut wait = TimelineWait {
            handles: (&raw const self.handle) as u64,
            points: (&raw const point) as u64,
            deadline,
            count: 1,
            flags,
            first_signaled: 0,
            pad: 0,
        };
        match Self::ioctl(&self.node, WAIT, &mut wait) {
            Ok(()) => Ok(true),
            Err(error) if error.raw_os_error() == Some(libc::ETIME) => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn with_staging(node: Arc<OwnedFd>, handle: u32) -> io::Result<Self> {
        match Self::new_handle(&node) {
            Ok(staging) => Ok(Self {
                node,
                handle,
                staging,
            }),
            Err(error) => {
                Self::destroy(&node, handle);
                Err(error)
            }
        }
    }

    fn transfer(&self, source: u32, from: u64, destination: u32, to: u64) -> io::Result<()> {
        let mut transfer = Transfer {
            source,
            destination,
            source_point: from,
            destination_point: to,
            flags: 0,
            pad: 0,
        };
        Self::ioctl(&self.node, TRANSFER, &mut transfer)
    }

    fn descriptor(&self, handle: u32, flags: u32) -> io::Result<OwnedFd> {
        let mut export = Handle {
            handle,
            flags,
            fd: -1,
            pad: 0,
        };
        Self::ioctl(&self.node, HANDLE_TO_FD, &mut export)?;
        Ok(unsafe { OwnedFd::from_raw_fd(export.fd) })
    }

    fn new_handle(node: &OwnedFd) -> io::Result<u32> {
        let mut create = Create {
            handle: 0,
            flags: 0,
        };
        Self::ioctl(node, CREATE, &mut create)?;
        Ok(create.handle)
    }

    fn destroy(node: &OwnedFd, handle: u32) {
        let mut destroy = Destroy { handle, pad: 0 };
        let _ = Self::ioctl(node, DESTROY, &mut destroy);
    }

    fn ioctl<T>(node: &OwnedFd, request: u64, argument: &mut T) -> io::Result<()> {
        loop {
            let result = unsafe {
                libc::ioctl(node.as_raw_fd(), request as _, std::ptr::from_mut(argument))
            };
            match result {
                0 => return Ok(()),
                _ => match io::Error::last_os_error() {
                    error if matches!(error.raw_os_error(), Some(libc::EINTR | libc::EAGAIN)) => {}
                    error => return Err(error),
                },
            }
        }
    }

    /// The first render node this process can open. Syncobjs are not tied to
    /// the device that created them, so any node serves.
    fn node() -> io::Result<Arc<OwnedFd>> {
        static NODE: OnceLock<Option<Arc<OwnedFd>>> = OnceLock::new();
        NODE.get_or_init(|| {
            (128..192)
                .find_map(|minor| {
                    std::fs::OpenOptions::new()
                        .read(true)
                        .write(true)
                        .open(format!("/dev/dri/renderD{minor}"))
                        .ok()
                })
                .map(|file| Arc::new(OwnedFd::from(file)))
        })
        .clone()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no DRM render node is available"))
    }
}

impl Drop for Syncobj {
    fn drop(&mut self) {
        Self::destroy(&self.node, self.handle);
        Self::destroy(&self.node, self.staging);
    }
}
