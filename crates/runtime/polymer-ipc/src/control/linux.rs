use super::*;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    net::{
        RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, SendAncillaryBuffer,
        SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
    },
};
use std::{
    fs,
    io::{IoSlice, IoSliceMut},
    mem::MaybeUninit,
    net::Shutdown,
    os::{
        fd::{BorrowedFd, IntoRawFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Instant,
};

/// The directory [`LocalSocketListener::set_directory`] gave.
static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();

const MAX_RECEIVED_DESCRIPTORS: usize = 8;

#[derive(Clone)]
pub struct LocalSocketListener {
    inner: Arc<ListenerInner>,
}

struct ListenerInner {
    listener: UnixListener,
    path: PathBuf,
    closed: AtomicBool,
}

impl LocalSocketListener {
    pub const DIRECTORY_ENV: &str = "POLYMER_IPC_DIRECTORY";

    pub fn directory() -> PathBuf {
        if let Some(directory) = DIRECTORY.get() {
            return directory.clone();
        }
        std::env::var_os(Self::DIRECTORY_ENV)
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
    }

    /// Sets this process's socket directory in place of `POLYMER_IPC_DIRECTORY`, which a process
    /// cannot safely set once threads it does not control are running. Returns false once set.
    pub fn set_directory(directory: PathBuf) -> bool {
        DIRECTORY.set(directory).is_ok()
    }

    pub fn path(name: &str) -> io::Result<PathBuf> {
        if name.is_empty() || name.contains('/') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "local socket name must be a non-empty file name",
            ));
        }
        Ok(Self::directory().join(format!("{name}.sock")))
    }

    pub fn bind(name: &str) -> io::Result<Self> {
        let path = Self::path(name)?;
        let listener = UnixListener::bind(&path)?;
        Ok(Self {
            inner: Arc::new(ListenerInner {
                listener,
                path,
                closed: AtomicBool::new(false),
            }),
        })
    }

    pub fn accept(&self) -> io::Result<LocalSocket> {
        if self.inner.closed.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "local socket listener is closed",
            ));
        }
        let (stream, _) = self.inner.listener.accept()?;
        Ok(LocalSocket::new(stream))
    }

    /// Stops this listener and wakes a thread blocked in [`Self::accept`].
    pub fn close(&self) {
        if !self.inner.closed.swap(true, Ordering::AcqRel) {
            let _ = rustix::net::shutdown(&self.inner.listener, rustix::net::Shutdown::Both);
            let _ = fs::remove_file(&self.inner.path);
        }
    }
}

impl Drop for ListenerInner {
    fn drop(&mut self) {
        if !*self.closed.get_mut() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Descriptors received with a dma-buf `StreamReady`: images in slot order, then the ready and release syncobjs.
#[derive(Debug)]
pub struct FdResources {
    pub images: Vec<OwnedFd>,
    pub ready: OwnedFd,
    pub released: OwnedFd,
}

impl FdResources {
    fn take(ready: &StreamReady, mut descriptors: Vec<OwnedFd>) -> io::Result<Self> {
        let slots = ready.slot_count as usize;
        if ready.image_kind != ExternalImageKind::DmaBuf
            || !(1..=MAX_IMAGE_SLOTS).contains(&slots)
            || descriptors.len() != slots + 2
        {
            return Err(invalid_data("invalid dma-buf stream resources"));
        }
        let released = descriptors.pop().expect("descriptor count checked");
        let ready = descriptors.pop().expect("descriptor count checked");
        Ok(Self {
            images: descriptors,
            ready,
            released,
        })
    }

    /// Imports consume their descriptor, so each import takes a copy.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            images: self
                .images
                .iter()
                .map(OwnedFd::try_clone)
                .collect::<io::Result<_>>()?,
            ready: self.ready.try_clone()?,
            released: self.released.try_clone()?,
        })
    }
}

pub struct LocalSocket {
    pub(crate) stream: UnixStream,
    incoming: Vec<u8>,
    descriptors: Vec<OwnedFd>,
    resources: Option<FdResources>,
}

impl LocalSocket {
    fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            incoming: Vec::new(),
            descriptors: Vec::new(),
            resources: None,
        }
    }

    pub fn connect(name: &str) -> io::Result<Self> {
        Self::connect_timeout(name, CONNECT_TIMEOUT)
    }

    /// A zero timeout attempts once; hook callers schedule their own retries.
    pub fn connect_timeout(name: &str, timeout: Duration) -> io::Result<Self> {
        let path = LocalSocketListener::path(name)?;
        let deadline = Instant::now() + timeout;
        loop {
            match UnixStream::connect(&path) {
                Ok(stream) => return Ok(Self::new(stream)),
                Err(error) if Instant::now() >= deadline => return Err(error),
                Err(_) => thread::sleep(CONNECT_RETRY_DELAY),
            }
        }
    }

    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self::new(self.stream.try_clone()?))
    }

    pub fn shutdown(&self) -> io::Result<()> {
        self.stream.shutdown(Shutdown::Both)
    }

    /// Polls connection termination without consuming control messages or
    /// changing the socket's blocking mode and read/write timeouts.
    pub fn peer_disconnected(&self) -> io::Result<bool> {
        let mut poll_fd = [PollFd::new(&self.stream, PollFlags::IN)];
        poll(&mut poll_fd, Some(&Timespec::default()))?;
        Ok(poll_fd[0]
            .revents()
            .intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL))
    }

    /// Map offers and stream announcements carry descriptors owned by this
    /// process in their handle fields. They go out as `SCM_RIGHTS` and the
    /// fields are zeroed on the wire.
    pub fn send(&mut self, mut message: Message) -> io::Result<()> {
        let attached: Vec<i64> = match &mut message {
            Message::MapOffer(offer) => {
                vec![mem::take(&mut offer.handle), mem::take(&mut offer.wake)]
            }
            Message::StreamReady(ready) if ready.image_kind == ExternalImageKind::ImageReader => {
                Vec::new()
            }
            Message::StreamReady(ready) => ready
                .image_handles
                .get_mut(..ready.slot_count as usize)
                .ok_or_else(|| invalid_data("invalid capture slot count"))?
                .iter_mut()
                .chain([
                    &mut ready.timeline_semaphore_handle,
                    &mut ready.consumer_semaphore_handle,
                ])
                .map(mem::take)
                .collect(),
            _ => Vec::new(),
        };
        let descriptors = attached
            .into_iter()
            .map(|descriptor| {
                let descriptor = i32::try_from(descriptor)
                    .ok()
                    .filter(|descriptor| *descriptor >= 0)
                    .ok_or_else(|| invalid_data("invalid attached descriptor"))?;
                // SAFETY: attached descriptors are owned by this process and stay
                // open until sendmsg has duplicated them into the message.
                Ok(unsafe { BorrowedFd::borrow_raw(descriptor) })
            })
            .collect::<io::Result<Vec<_>>>()?;
        let mut bytes = encode(&message)?.as_bytes().to_vec();
        if let Message::Blob { data, .. } = &message {
            bytes.extend_from_slice(data);
        }
        let mut space =
            [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_RECEIVED_DESCRIPTORS))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        if !descriptors.is_empty() && !control.push(SendAncillaryMessage::ScmRights(&descriptors)) {
            return Err(invalid_data("too many attached descriptors"));
        }
        let mut sent = 0;
        while sent < bytes.len() {
            match sendmsg(
                &self.stream,
                &[IoSlice::new(&bytes[sent..])],
                &mut control,
                SendFlags::NOSIGNAL,
            ) {
                Ok(count) => {
                    sent += count;
                    control.clear();
                }
                Err(Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    pub fn receive(&mut self) -> io::Result<Message> {
        self.receive_with(RecvFlags::CMSG_CLOEXEC)
    }

    pub(crate) fn try_receive(&mut self) -> io::Result<Option<Message>> {
        match self.receive_with(RecvFlags::CMSG_CLOEXEC | RecvFlags::DONTWAIT) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            message => message.map(Some),
        }
    }

    fn receive_with(&mut self, flags: RecvFlags) -> io::Result<Message> {
        let header_len = mem::size_of::<WireMessage>();
        self.read_control_until(header_len, flags)?;
        let wire = WireMessage::ref_from_bytes(&self.incoming[..header_len])
            .map_err(|_| invalid_data("invalid wire message layout"))?;
        self.read_control_until(header_len + wire.data_len()?, flags)?;
        let bytes = mem::take(&mut self.incoming);
        let (wire, data) = WireMessage::ref_from_prefix(&bytes)
            .map_err(|_| invalid_data("invalid wire message layout"))?;
        let mut message = decode(wire, data.to_vec())?;
        let descriptors = mem::take(&mut self.descriptors);
        match &mut message {
            Message::MapOffer(offer) => {
                let [file, wake] = <[OwnedFd; 2]>::try_from(descriptors)
                    .map_err(|_| invalid_data("unexpected mapping attachment"))?;
                offer.handle = i64::from(file.into_raw_fd());
                offer.wake = i64::from(wake.into_raw_fd());
            }
            Message::StreamReady(ready) if ready.image_kind == ExternalImageKind::ImageReader => {
                if !descriptors.is_empty() {
                    return Err(invalid_data(
                        "unexpected descriptors in an image reader stream",
                    ));
                }
            }
            Message::StreamReady(ready) => {
                self.resources = Some(FdResources::take(ready, descriptors)?);
            }
            _ if !descriptors.is_empty() => {
                return Err(invalid_data("unexpected descriptors in control message"));
            }
            _ => {}
        }
        Ok(message)
    }

    pub fn take_stream_resources(&mut self) -> Option<FdResources> {
        self.resources.take()
    }

    // Preserve partial reads across timeouts and polling calls, including blobs
    // larger than the socket receive buffer. Reads never cross into the next
    // message, so descriptors queued here belong to the message being read.
    fn read_control_until(&mut self, length: usize, flags: RecvFlags) -> io::Result<()> {
        let mut buffer = [0; 8192];
        let mut space =
            [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_RECEIVED_DESCRIPTORS))];
        while self.incoming.len() < length {
            let count = buffer.len().min(length - self.incoming.len());
            let mut control = RecvAncillaryBuffer::new(&mut space);
            let received = match recvmsg(
                &self.stream,
                &mut [IoSliceMut::new(&mut buffer[..count])],
                &mut control,
                flags,
            ) {
                Ok(received) => received,
                Err(Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            };
            for message in control.drain() {
                if let RecvAncillaryMessage::ScmRights(descriptors) = message {
                    self.descriptors.extend(descriptors);
                }
            }
            if received.flags.contains(ReturnFlags::CTRUNC) {
                return Err(invalid_data("control message descriptors were truncated"));
            }
            if received.bytes == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
            }
            self.incoming.extend_from_slice(&buffer[..received.bytes]);
        }
        Ok(())
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.stream.set_read_timeout(timeout)
    }

    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.stream.set_write_timeout(timeout)
    }
}
