use crate::runtime::{Next, Runtime};
use dashmap::DashMap;
use polymer_controllers::topology::RawHidBinding;
use polymer_ipc::LocalSocketListener;
use rustix::{
    event::{PollFd, PollFlags, poll},
    net::{
        AddressFamily, RecvFlags, SendFlags, Shutdown, SocketAddrUnix, SocketFlags, SocketType,
        recv, send, shutdown, socket_with, socketpair,
    },
};
use std::{
    ffi::c_int,
    os::fd::{AsFd, IntoRawFd, OwnedFd, RawFd},
    sync::LazyLock,
};
use zerocopy::{
    FromBytes, Immutable, KnownLayout, Unaligned,
    byteorder::{LittleEndian, NativeEndian, U16},
};

#[repr(C)]
#[derive(FromBytes, KnownLayout, Immutable, Unaligned)]
struct L2capAddress {
    family: U16<NativeEndian>,
    psm: U16<LittleEndian>,
    address: [u8; 6],
}

type Socket = unsafe extern "C" fn(c_int, c_int, c_int) -> c_int;
type Connect = unsafe extern "C" fn(c_int, *const libc::sockaddr, libc::socklen_t) -> c_int;

static PENDING: LazyLock<DashMap<RawFd, OwnedFd>> = LazyLock::new(DashMap::new);

struct Bridge {
    guest: OwnedFd,
    host: Option<OwnedFd>,
}

impl Bridge {
    const CONTROL: u16 = 0x11;
    const INTERRUPT: u16 = 0x13;
    const INPUT: u8 = 0xa1;
    const OUTPUT: u8 = 0xa2;

    fn open(guest: OwnedFd, psm: u16, binding: &RawHidBinding) -> rustix::io::Result<Self> {
        let host = match psm {
            Self::CONTROL => None,
            Self::INTERRUPT => {
                let path = LocalSocketListener::path(&binding.pipe)
                    .map_err(|_| rustix::io::Errno::INVAL)?;
                let host = socket_with(
                    AddressFamily::UNIX,
                    SocketType::SEQPACKET,
                    SocketFlags::CLOEXEC,
                    None,
                )?;
                rustix::net::connect(&host, &SocketAddrUnix::new(path)?)?;
                Some(host)
            }
            _ => return Err(rustix::io::Errno::CONNREFUSED),
        };
        Ok(Self { guest, host })
    }

    fn spawn(self, port: u8) {
        let _ = std::thread::Builder::new()
            .name("polymer-bluez-l2cap".into())
            .spawn(move || {
                let result = self.run();
                tracing::info!(port, ?result, "Polymer Wii Remote L2CAP channel closed");
            });
    }

    fn run(mut self) -> rustix::io::Result<()> {
        let mut output = [0u8; 128];
        let mut input = [0u8; 128];
        input[0] = Self::INPUT;
        loop {
            let mut fds = [
                Some(self.guest.as_fd()),
                self.host.as_ref().map(AsFd::as_fd),
            ]
            .into_iter()
            .flatten()
            .map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::IN))
            .collect::<Vec<_>>();
            poll(&mut fds, None)?;
            let ready = fds
                .iter()
                .map(|fd| !fd.revents().is_empty())
                .collect::<Vec<_>>();
            if ready[0] {
                let (length, _) = recv(&self.guest, &mut output, RecvFlags::empty())?;
                if length == 0 {
                    return Ok(());
                }
                let report = output[..length]
                    .strip_prefix(&[Self::OUTPUT])
                    .unwrap_or(&output[..length]);
                if let Some(host) = &self.host
                    && send(host, report, SendFlags::NOSIGNAL).is_err()
                {
                    self.release()?;
                }
            }
            if let Some(host) = self.host.as_ref().filter(|_| ready.get(1) == Some(&true)) {
                match recv(host, &mut input[1..], RecvFlags::empty()) {
                    Ok((0, _)) | Err(_) => self.release()?,
                    Ok((length, _)) => {
                        send(&self.guest, &input[..=length], SendFlags::NOSIGNAL)?;
                    }
                }
            }
        }
    }

    fn release(&mut self) -> rustix::io::Result<()> {
        self.host = None;
        shutdown(&self.guest, Shutdown::Write)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int {
    static NEXT: Next<Socket> = Next::new();
    if domain == libc::AF_BLUETOOTH
        && protocol == 0
        && kind & 0xf == libc::SOCK_SEQPACKET
        && Runtime::get().is_some()
    {
        let flags = SocketFlags::from_bits_truncate((kind & !0xf) as u32);
        return match socketpair(AddressFamily::UNIX, SocketType::SEQPACKET, flags, None) {
            Ok((guest, peer)) => {
                let guest = guest.into_raw_fd();
                PENDING.insert(guest, peer);
                guest
            }
            Err(errno) => Runtime::fail(errno.raw_os_error(), -1),
        };
    }
    NEXT.get(c"socket")
        .map_or(-1, |next| unsafe { next(domain, kind, protocol) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn connect(
    fd: c_int,
    address: *const libc::sockaddr,
    length: libc::socklen_t,
) -> c_int {
    static NEXT: Next<Connect> = Next::new();
    let target = (!address.is_null())
        .then(|| unsafe { std::slice::from_raw_parts(address.cast::<u8>(), length as usize) })
        .and_then(|bytes| L2capAddress::ref_from_prefix(bytes).ok())
        .map(|(target, _)| target)
        .filter(|target| c_int::from(target.family.get()) == libc::AF_BLUETOOTH);
    let Some((target, (_, peer))) =
        target.and_then(|target| PENDING.remove(&fd).map(|peer| (target, peer)))
    else {
        return NEXT
            .get(c"connect")
            .map_or(-1, |next| unsafe { next(fd, address, length) });
    };
    let Some(binding) = Runtime::get().and_then(|runtime| runtime.wiimote(&target.address)) else {
        return Runtime::fail(libc::EHOSTDOWN, -1);
    };
    match Bridge::open(peer, target.psm.get(), &binding) {
        Ok(bridge) => {
            tracing::info!(
                port = binding.port,
                psm = target.psm.get(),
                "connected a Polymer Wii Remote L2CAP channel"
            );
            bridge.spawn(binding.port);
            0
        }
        Err(errno) => Runtime::fail(errno.raw_os_error(), -1),
    }
}
