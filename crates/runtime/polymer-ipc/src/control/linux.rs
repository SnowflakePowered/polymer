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
    collections::VecDeque,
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
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Instant,
};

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
        std::env::var_os(Self::DIRECTORY_ENV)
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
    }

    pub fn bind(name: &str) -> io::Result<Self> {
        let path = socket_path(name)?;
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

pub struct LocalSocket {
    stream: UnixStream,
    incoming: Vec<u8>,
    descriptors: VecDeque<OwnedFd>,
}

impl LocalSocket {
    fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            incoming: Vec::new(),
            descriptors: VecDeque::new(),
        }
    }

    pub fn connect(name: &str) -> io::Result<Self> {
        Self::connect_timeout(name, CONNECT_TIMEOUT)
    }

    /// A zero timeout attempts once; hook callers schedule their own retries.
    pub fn connect_timeout(name: &str, timeout: Duration) -> io::Result<Self> {
        let path = socket_path(name)?;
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

    pub fn send(&mut self, mut message: Message) -> io::Result<()> {
        let descriptor = match &mut message {
            Message::MapOffer(offer) => {
                let descriptor = i32::try_from(mem::take(&mut offer.handle))
                    .map_err(|_| invalid_data("invalid mapping descriptor"))?;
                // SAFETY: map offers carry a descriptor owned by this process that
                // stays open until sendmsg has duplicated it into the message.
                Some(unsafe { BorrowedFd::borrow_raw(descriptor) })
            }
            _ => None,
        };
        let mut bytes = encode(&message)?.as_bytes().to_vec();
        if let Message::Blob { data, .. } = &message {
            bytes.extend_from_slice(data);
        }
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        if let Some(descriptor) = &descriptor {
            control.push(SendAncillaryMessage::ScmRights(std::slice::from_ref(
                descriptor,
            )));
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
        let header_len = mem::size_of::<WireMessage>();
        self.read_control_until(header_len)?;
        let wire = WireMessage::ref_from_bytes(&self.incoming[..header_len])
            .map_err(|_| invalid_data("invalid wire message layout"))?;
        self.read_control_until(header_len + wire.data_len()?)?;
        let bytes = mem::take(&mut self.incoming);
        let (wire, data) = WireMessage::ref_from_prefix(&bytes)
            .map_err(|_| invalid_data("invalid wire message layout"))?;
        let mut message = decode(wire, data.to_vec())?;
        let descriptor = self.descriptors.pop_front();
        if !self.descriptors.is_empty() {
            return Err(invalid_data("unexpected descriptors in control message"));
        }
        match (&mut message, descriptor) {
            (Message::MapOffer(offer), Some(file)) => offer.handle = i64::from(file.into_raw_fd()),
            (Message::MapOffer(_), None) | (_, Some(_)) => {
                return Err(invalid_data("unexpected mapping attachment"));
            }
            _ => {}
        }
        Ok(message)
    }

    // Preserve partial reads across timeouts and polling calls, including blobs
    // larger than the socket receive buffer. Reads never cross into the next
    // message, so descriptors queued here belong to the message being read.
    fn read_control_until(&mut self, length: usize) -> io::Result<()> {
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
                RecvFlags::CMSG_CLOEXEC,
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

fn socket_path(name: &str) -> io::Result<PathBuf> {
    if name.is_empty() || name.contains('/') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "local socket name must be a non-empty file name",
        ));
    }
    Ok(LocalSocketListener::directory().join(format!("{name}.sock")))
}
