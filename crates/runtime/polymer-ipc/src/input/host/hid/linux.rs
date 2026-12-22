use crate::control::LocalSocketListener;
use rustix::net::{
    AddressFamily, RecvFlags, SendFlags, SocketAddrUnix, SocketFlags, SocketType, accept_with,
    bind, listen, recv, send, socket_with,
};
use std::{io, os::fd::OwnedFd, path::PathBuf, sync::Arc};
use tokio::io::{Interest, unix::AsyncFd};

pub(super) struct Server {
    listener: AsyncFd<OwnedFd>,
    path: PathBuf,
}

impl Server {
    const FLAGS: SocketFlags = SocketFlags::CLOEXEC.union(SocketFlags::NONBLOCK);

    pub fn bind(name: &str) -> io::Result<Self> {
        let path = LocalSocketListener::path(name)?;
        let _ = std::fs::remove_file(&path);
        let listener = socket_with(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            Self::FLAGS,
            None,
        )?;
        bind(&listener, &SocketAddrUnix::new(&path)?)?;
        listen(&listener, 1)?;
        Ok(Self {
            listener: unsafe { AsyncFd::register(listener) }?,
            path,
        })
    }

    pub async fn connect(self) -> io::Result<(Packets, Packets)> {
        let socket = self
            .listener
            .async_io(Interest::READABLE, |listener| {
                Ok(accept_with(listener, Self::FLAGS)?)
            })
            .await?;
        let socket = Arc::new(unsafe { AsyncFd::register(socket) }?);
        Ok((Packets(socket.clone()), Packets(socket)))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub(super) struct Packets(Arc<AsyncFd<OwnedFd>>);

impl Packets {
    pub async fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        self.0
            .async_io(Interest::READABLE, |socket| {
                Ok(recv(socket, &mut *output, RecvFlags::empty())?.0)
            })
            .await
    }

    pub async fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0
            .async_io(Interest::WRITABLE, |socket| {
                send(socket, bytes, SendFlags::empty())?;
                Ok(())
            })
            .await
    }
}
