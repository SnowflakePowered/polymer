//! The Android transport: one Unix stream per guest thread, length-prefixed
//! frames, and the opened file's descriptor attached to an `Open` reply.
use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags,
};
use std::{
    io::{self, IoSlice, IoSliceMut, Read, Write},
    mem::MaybeUninit,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::Path,
};
#[cfg(feature = "server")]
use {
    crate::{
        Session,
        wire::{Frame, Request, Response},
    },
    dashmap::DashMap,
    polymer_vfs::{OpenFile, PreparedFilesystem},
    std::{
        os::{fd::AsRawFd, unix::net::UnixListener},
        path::PathBuf,
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicU64, Ordering},
        },
        thread::{self, JoinHandle},
    },
};

/// Serves files that have no host descriptor through a descriptor the host
/// creates, such as an Android proxy file descriptor.
#[cfg(feature = "server")]
pub trait FileProxy: Send + Sync + 'static {
    fn open(&self, file: Arc<dyn OpenFile>, write: bool) -> io::Result<OwnedFd>;
}

#[cfg(feature = "server")]
pub struct UnixServer {
    path: PathBuf,
    listener: Arc<UnixListener>,
    stopping: Arc<AtomicBool>,
    /// The connected clients, which stopping disconnects.
    clients: Arc<DashMap<u64, UnixStream>>,
    worker: Option<JoinHandle<()>>,
}

#[cfg(feature = "server")]
impl UnixServer {
    pub fn start(
        path: PathBuf,
        filesystem: Arc<PreparedFilesystem>,
        proxy: Arc<dyn FileProxy>,
    ) -> io::Result<Self> {
        let _ = std::fs::remove_file(&path);
        let listener = Arc::new(UnixListener::bind(&path)?);
        let stopping = Arc::new(AtomicBool::new(false));
        let clients = Arc::new(DashMap::new());
        let session = Arc::new(Session::new(filesystem));
        let (acceptor, stop, peers) = (listener.clone(), stopping.clone(), clients.clone());
        let worker = thread::Builder::new()
            .name("polymer-vfs".into())
            .spawn(move || {
                let next = AtomicU64::new(0);
                let mut serving: Vec<JoinHandle<()>> = Vec::new();
                while let Ok((stream, _)) = acceptor.accept() {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    serving.retain(|thread| !thread.is_finished());
                    let client = next.fetch_add(1, Ordering::Relaxed);
                    if let Ok(peer) = stream.try_clone() {
                        peers.insert(client, peer);
                    }
                    let (session, proxy, connected) =
                        (session.clone(), proxy.clone(), peers.clone());
                    let spawned = thread::Builder::new()
                        .name("polymer-vfs-client".into())
                        .spawn(move || {
                            let _ = Self::serve(stream, &session, proxy.as_ref());
                            connected.remove(&client);
                        });
                    match spawned {
                        Ok(thread) => serving.push(thread),
                        Err(_) => {
                            peers.remove(&client);
                        }
                    }
                }
                for thread in serving {
                    let _ = thread.join();
                }
            })?;
        Ok(Self {
            path,
            listener,
            stopping,
            clients,
            worker: Some(worker),
        })
    }

    fn serve(mut stream: UnixStream, session: &Session, proxy: &dyn FileProxy) -> io::Result<()> {
        loop {
            let request = Frames::receive(&mut stream)?;
            let (reply, file) = Self::answer(&request, session, proxy)?;
            Frames::send(&mut stream, &reply, file.as_ref())?;
        }
    }

    fn answer(
        request: &[u8],
        session: &Session,
        proxy: &dyn FileProxy,
    ) -> io::Result<(Vec<u8>, Option<OwnedFd>)> {
        let request = Frame::decode::<Request>(request)?;
        let opened = match request {
            Request::Open { write, .. } => Some(write),
            _ => None,
        };
        let (reply, file) = session.respond(request)?;
        let Some(write) = opened else {
            return Ok((reply, file.map(OwnedFd::from)));
        };
        if let Some(file) = file {
            return match Self::reopen(&file, write) {
                Ok(descriptor) => Ok((reply, Some(descriptor))),
                Err(error) => Ok((Self::error(error)?, None)),
            };
        }
        let Ok(Response::Handle(handle)) = Frame::decode_reply(&reply) else {
            return Ok((reply, None));
        };
        let opened = session
            .take(handle)
            .ok_or_else(|| io::Error::from_raw_os_error(libc::ESTALE))
            .and_then(|file| proxy.open(file, write));
        match opened {
            Ok(descriptor) => Ok((Frame::encode_reply(&Response::Direct)?, Some(descriptor))),
            Err(error) => Ok((Self::error(error)?, None)),
        }
    }

    fn error(error: io::Error) -> io::Result<Vec<u8>> {
        Frame::encode_reply(&Response::Error(error.raw_os_error().unwrap_or(libc::EIO)))
    }

    /// A clone of the binding's host file would share its offset with every
    /// other open of the binding, so each guest open gets its own description.
    fn reopen(file: &std::fs::File, write: bool) -> io::Result<OwnedFd> {
        std::fs::OpenOptions::new()
            .read(true)
            .write(write)
            .open(format!("/proc/self/fd/{}", file.as_raw_fd()))
            .map(OwnedFd::from)
    }
}

#[cfg(feature = "server")]
impl Drop for UnixServer {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        let _ = rustix::net::shutdown(&*self.listener, rustix::net::Shutdown::Both);
        let _ = UnixStream::connect(&self.path);
        for client in self.clients.iter() {
            let _ = client.shutdown(std::net::Shutdown::Both);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A guest thread's connection to the server.
pub struct UnixClient(UnixStream);

impl UnixClient {
    pub fn connect(path: &Path) -> io::Result<Self> {
        UnixStream::connect(path).map(Self)
    }

    pub fn call(&mut self, request: &[u8]) -> io::Result<(Vec<u8>, Option<OwnedFd>)> {
        Frames::send(&mut self.0, request, None)?;
        Frames::receive_with_descriptor(&mut self.0)
    }
}

struct Frames;

impl Frames {
    /// The length a frame's prefix gives, refused past what any request or reply takes.
    fn length(prefix: [u8; 4]) -> io::Result<usize> {
        let length = u32::from_le_bytes(prefix) as usize;
        if length > crate::wire::MAX_FRAME {
            return Err(io::Error::from_raw_os_error(libc::EMSGSIZE));
        }
        Ok(length)
    }

    fn send(stream: &mut UnixStream, data: &[u8], descriptor: Option<&OwnedFd>) -> io::Result<()> {
        if data.len() > crate::wire::MAX_FRAME {
            return Err(io::Error::from_raw_os_error(libc::EMSGSIZE));
        }
        let prefix = (data.len() as u32).to_le_bytes();
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        let descriptors = descriptor.map(|descriptor| [descriptor.as_fd()]);
        if let Some(descriptors) = &descriptors {
            control.push(SendAncillaryMessage::ScmRights(descriptors));
        }
        let sent = rustix::net::sendmsg(
            &*stream,
            &[IoSlice::new(&prefix), IoSlice::new(data)],
            &mut control,
            SendFlags::NOSIGNAL,
        )?;
        if sent < prefix.len() {
            stream.write_all(&prefix[sent..])?;
        }
        stream.write_all(&data[sent.saturating_sub(prefix.len())..])
    }

    #[cfg(feature = "server")]
    fn receive(stream: &mut UnixStream) -> io::Result<Vec<u8>> {
        let mut length = [0; 4];
        stream.read_exact(&mut length)?;
        let mut data = vec![0; Self::length(length)?];
        stream.read_exact(&mut data)?;
        Ok(data)
    }

    fn receive_with_descriptor(stream: &mut UnixStream) -> io::Result<(Vec<u8>, Option<OwnedFd>)> {
        let mut length = [0; 4];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let received = rustix::net::recvmsg(
            &*stream,
            &mut [IoSliceMut::new(&mut length)],
            &mut control,
            RecvFlags::CMSG_CLOEXEC,
        )?;
        let descriptor = control.drain().find_map(|message| match message {
            RecvAncillaryMessage::ScmRights(mut descriptors) => descriptors.next(),
            _ => None,
        });
        if received.bytes == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        stream.read_exact(&mut length[received.bytes..])?;
        let mut data = vec![0; Self::length(length)?];
        stream.read_exact(&mut data)?;
        Ok((data, descriptor))
    }
}
