use super::*;
use std::{
    os::windows::io::{AsRawHandle, AsRawSocket, FromRawHandle, OwnedHandle},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{WAIT_FAILED, WAIT_OBJECT_0},
    Networking::WinSock::{
        FD_CLOSE, FD_READ, WSAEnumNetworkEvents, WSAEventSelect, WSAGetLastError, WSANETWORKEVENTS,
    },
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
};

pub struct InputWake(OwnedHandle);
impl InputWake {
    fn event(manual: bool) -> io::Result<OwnedHandle> {
        let raw = unsafe { CreateEventW(ptr::null(), manual.into(), 0, ptr::null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
    }
    pub(super) fn new() -> io::Result<Self> {
        Self::event(false).map(Self)
    }
    pub(in crate::input) fn duplicate_for(&self, pid: u32) -> io::Result<i64> {
        shared::Publisher::duplicate_handle(&self.0, pid)
    }
    pub fn notify(&self) -> io::Result<()> {
        if unsafe { SetEvent(self.0.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

pub(in crate::input) struct Waiter {
    pub(in crate::input) wake: Arc<InputWake>,
    socket_event: Option<OwnedHandle>,
    control_ready: bool,
}

impl Waiter {
    pub(in crate::input) fn new(raw: i64) -> io::Result<Self> {
        if raw == 0 || raw == -1 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(raw as isize as _) };
        Ok(Self {
            wake: Arc::new(InputWake(handle)),
            socket_event: None,
            control_ready: true,
        })
    }

    pub(in crate::input) fn wait(
        &mut self,
        control: &mut LocalSocket,
    ) -> io::Result<Option<Message>> {
        let socket = control.stream.as_raw_socket() as _;
        if self.socket_event.is_none() {
            let event = InputWake::event(true)?;
            if unsafe {
                WSAEventSelect(
                    socket,
                    event.as_raw_handle() as _,
                    (FD_READ | FD_CLOSE) as _,
                )
            } != 0
            {
                return Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() }));
            }
            self.socket_event = Some(event);
        }
        if self.control_ready
            && let Some(message) = self.read_control(control)?
        {
            return Ok(Some(message));
        }
        let handles = [
            self.socket_event.as_ref().unwrap().as_raw_handle(),
            self.wake.0.as_raw_handle(),
        ];
        match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) } {
            WAIT_OBJECT_0 => {
                let mut events = WSANETWORKEVENTS::default();
                if unsafe { WSAEnumNetworkEvents(socket, handles[0] as _, &mut events) } != 0 {
                    return Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() }));
                }
                self.read_control(control)
            }
            WAIT_FAILED => Err(io::Error::last_os_error()),
            _ => Ok(None),
        }
    }

    fn read_control(&mut self, control: &mut LocalSocket) -> io::Result<Option<Message>> {
        match control.receive() {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                self.control_ready = false;
                Ok(None)
            }
            result => {
                self.control_ready = true;
                result.map(Some)
            }
        }
    }
}
