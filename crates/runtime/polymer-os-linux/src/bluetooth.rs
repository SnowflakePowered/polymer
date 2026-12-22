use std::{
    fs::File,
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
};
use tokio::io::unix::AsyncFd;

const BTPROTO_HCI: i32 = 1;
const HCI_CHANNEL_USER: u16 = 1;
const HCIGETDEVINFO: libc::Ioctl = 0x800448d3 as libc::Ioctl;
const HCI_UP: u32 = 1;

#[repr(C)]
struct SockaddrHci {
    family: libc::sa_family_t,
    device: u16,
    channel: u16,
}

#[repr(C)]
struct HciDevInfo {
    device: u16,
    _name: [u8; 8],
    address: [u8; 6],
    flags: u32,
    _rest: [u8; 72],
}

pub struct HciControllerInfo {
    pub address: [u8; 6],
    pub up: bool,
}

pub struct HciController(pub u16);

impl HciController {
    fn socket() -> io::Result<OwnedFd> {
        let fd = unsafe {
            libc::socket(
                libc::AF_BLUETOOTH,
                libc::SOCK_RAW | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
                BTPROTO_HCI,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    pub fn info(&self) -> io::Result<HciControllerInfo> {
        let socket = Self::socket()?;
        let mut info = HciDevInfo {
            device: self.0,
            _name: [0; 8],
            address: [0; 6],
            flags: 0,
            _rest: [0; 72],
        };
        if unsafe { libc::ioctl(socket.as_raw_fd(), HCIGETDEVINFO, &raw mut info) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(HciControllerInfo {
            address: info.address,
            up: info.flags & HCI_UP != 0,
        })
    }

    pub fn open_user_channel(&self) -> io::Result<AsyncFd<File>> {
        let socket = Self::socket()?;
        let address = SockaddrHci {
            family: libc::AF_BLUETOOTH as libc::sa_family_t,
            device: self.0,
            channel: HCI_CHANNEL_USER,
        };
        let result = unsafe {
            libc::bind(
                socket.as_raw_fd(),
                (&raw const address).cast(),
                size_of::<SockaddrHci>() as libc::socklen_t,
            )
        };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { AsyncFd::register(File::from(socket)) }?)
    }
}
