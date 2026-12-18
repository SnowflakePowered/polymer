mod keys;

use crate::process::{Process, Watchdog};
use polymer_protocol::input::{HostInputEvent, HostPointerInput};
use rustix::event::{PollFd, PollFlags, Timespec};
use std::{
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, BorrowedFd, OwnedFd},
        unix::{net::UnixStream, process::CommandExt},
    },
    path::Path,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        xproto::{self, ConnectionExt as _},
        xtest::ConnectionExt as _,
    },
    rust_connection::{DefaultStream, RustConnection},
};

/// A private Xvfb server that a guest's windows open on, so they stay off
/// the user's desktop and receive input only from Polymer.
pub(crate) struct PrivateDisplay {
    server: Process,
    number: u32,
    authority: tempfile::NamedTempFile,
    connection: RustConnection,
    root: xproto::Window,
    buttons: AtomicU32,
}

impl PrivateDisplay {
    const SCREEN: &str = "1920x1080x24";
    const COOKIE_NAME: &[u8] = b"MIT-MAGIC-COOKIE-1";
    const START_TIMEOUT: Duration = Duration::from_secs(10);
    const FAMILY_WILD: u16 = 0xffff;

    pub fn start(watchdog: &Arc<Watchdog>) -> io::Result<Self> {
        let mut cookie = [0u8; 16];
        rustix::rand::getrandom(&mut cookie, rustix::rand::GetRandomFlags::empty())?;
        let mut authority = tempfile::Builder::new()
            .prefix("polymer-xauthority-")
            .tempfile()?;
        authority.write_all(&Self::authority_entry(&cookie))?;
        authority.flush()?;
        let (read, write) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC)?;
        let server = Self::spawn(&write, authority.path(), watchdog)?;
        drop(write);
        let number = Self::read_display(read)?;
        let stream = UnixStream::connect(format!("/tmp/.X11-unix/X{number}"))?;
        let (stream, _) = DefaultStream::from_unix_stream(stream)?;
        let connection = RustConnection::connect_to_stream_with_auth_info(
            stream,
            0,
            Self::COOKIE_NAME.to_vec(),
            cookie.to_vec(),
        )
        .map_err(io::Error::other)?;
        let root = connection.setup().roots[0].root;
        Ok(Self {
            server,
            number,
            authority,
            connection,
            root,
            buttons: AtomicU32::new(0),
        })
    }

    fn spawn(
        display_fd: &OwnedFd,
        authority: &Path,
        watchdog: &Arc<Watchdog>,
    ) -> io::Result<Process> {
        let raw = display_fd.as_raw_fd();
        Process::spawn("Xvfb", watchdog, |command| {
            command
                .arg("-displayfd")
                .arg(raw.to_string())
                .args(["-nolisten", "tcp", "-noreset", "-screen", "0", Self::SCREEN])
                .arg("-auth")
                .arg(authority)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            // SAFETY: fcntl is async-signal-safe, and `raw` stays open in the
            // parent until spawn returns.
            unsafe {
                command.pre_exec(move || {
                    rustix::io::fcntl_setfd(
                        BorrowedFd::borrow_raw(raw),
                        rustix::io::FdFlags::empty(),
                    )
                    .map_err(io::Error::from)
                });
            }
        })
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => io::Error::new(
                io::ErrorKind::NotFound,
                "Xvfb is required to isolate Linux guests",
            ),
            _ => error,
        })
    }

    /// An Xauthority entry for any host and display number.
    fn authority_entry(cookie: &[u8]) -> Vec<u8> {
        let mut entry = Self::FAMILY_WILD.to_be_bytes().to_vec();
        for field in [&[][..], &[][..], Self::COOKIE_NAME, cookie] {
            entry.extend_from_slice(&(field.len() as u16).to_be_bytes());
            entry.extend_from_slice(field);
        }
        entry
    }

    /// Reads the display number Xvfb writes to `-displayfd` once it accepts
    /// connections.
    fn read_display(read: OwnedFd) -> io::Result<u32> {
        let deadline = Instant::now() + Self::START_TIMEOUT;
        let mut file = std::fs::File::from(read);
        let mut text = Vec::new();
        while !text.ends_with(b"\n") {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let timeout = Timespec::try_from(remaining).map_err(io::Error::other)?;
            let mut fds = [PollFd::new(&file, PollFlags::IN)];
            if rustix::event::poll(&mut fds, Some(&timeout))? == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Xvfb did not report its display",
                ));
            }
            let mut byte = [0u8];
            if file.read(&mut byte)? == 0 {
                return Err(io::Error::other("Xvfb exited before opening a display"));
            }
            text.push(byte[0]);
        }
        String::from_utf8_lossy(&text)
            .trim()
            .parse()
            .map_err(io::Error::other)
    }

    /// The environment that points X11 clients, and toolkits that prefer
    /// Wayland, at this display.
    pub fn environment(&self) -> [(&'static str, String); 5] {
        [
            ("DISPLAY", format!(":{}", self.number)),
            (
                "XAUTHORITY",
                self.authority.path().to_string_lossy().into_owned(),
            ),
            ("SDL_VIDEODRIVER", "x11".into()),
            ("QT_QPA_PLATFORM", "xcb".into()),
            ("GDK_BACKEND", "x11".into()),
        ]
    }

    pub fn send(&self, event: &HostInputEvent) -> io::Result<()> {
        match *event {
            HostInputEvent::Key { code, pressed, .. } => self.key(code.as_str(), pressed),
            HostInputEvent::Pointer(pointer) => self.pointer(&pointer),
            HostInputEvent::MouseMotion { dx, dy } => {
                self.fake(xproto::MOTION_NOTIFY_EVENT, 1, dx as i16, dy as i16)
            }
            HostInputEvent::Wheel {
                horizontal,
                vertical,
            } => self.wheel(horizontal, vertical),
            HostInputEvent::MouseButton { .. } | HostInputEvent::FocusLost => Ok(()),
        }?;
        self.connection.flush().map_err(io::Error::other)
    }

    pub fn key(&self, code: &str, pressed: bool) -> io::Result<()> {
        let Some(&(_, key)) = keys::EVDEV_CODES.iter().find(|(name, _)| *name == code) else {
            return Ok(());
        };
        let kind = match pressed {
            true => xproto::KEY_PRESS_EVENT,
            false => xproto::KEY_RELEASE_EVENT,
        };
        self.fake(kind, key + 8, 0, 0)?;
        self.connection.flush().map_err(io::Error::other)
    }

    fn pointer(&self, pointer: &HostPointerInput) -> io::Result<()> {
        if pointer.coordinate_width == 0 || pointer.coordinate_height == 0 {
            return Ok(());
        }
        let (x, y) = self.root_position(pointer)?;
        self.fake(xproto::MOTION_NOTIFY_EVENT, 0, x, y)?;
        let buttons = u32::from(pointer.buttons as u8);
        let changed = self.buttons.swap(buttons, Ordering::Relaxed) ^ buttons;
        for (bit, button) in [(1, 1), (2, 3), (4, 2), (8, 8), (16, 9)] {
            if changed & bit == 0 {
                continue;
            }
            let kind = match buttons & bit != 0 {
                true => xproto::BUTTON_PRESS_EVENT,
                false => xproto::BUTTON_RELEASE_EVENT,
            };
            self.fake(kind, button, 0, 0)?;
        }
        Ok(())
    }

    /// Maps a pointer position in its coordinate space onto the target
    /// window, or onto the whole screen when no window is targeted.
    fn root_position(&self, pointer: &HostPointerInput) -> io::Result<(i16, i16)> {
        let window = match pointer.target_window {
            0 => self.root,
            window => window as xproto::Window,
        };
        let geometry = self
            .connection
            .get_geometry(window)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?;
        let x =
            i64::from(pointer.x) * i64::from(geometry.width) / i64::from(pointer.coordinate_width);
        let y = i64::from(pointer.y) * i64::from(geometry.height)
            / i64::from(pointer.coordinate_height);
        let origin = self
            .connection
            .translate_coordinates(window, self.root, x as i16, y as i16)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?;
        Ok((origin.dst_x, origin.dst_y))
    }

    /// Scrolls one wheel click per 120 units, X's wheel buttons being 4 to 7.
    fn wheel(&self, horizontal: i32, vertical: i32) -> io::Result<()> {
        for (amount, forward, backward) in [(vertical, 4, 5), (horizontal, 7, 6)] {
            let button = if amount > 0 { forward } else { backward };
            for _ in 0..(amount.unsigned_abs() / 120).max(u32::from(amount != 0)) {
                self.fake(xproto::BUTTON_PRESS_EVENT, button, 0, 0)?;
                self.fake(xproto::BUTTON_RELEASE_EVENT, button, 0, 0)?;
            }
        }
        Ok(())
    }

    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) -> io::Result<()> {
        self.connection
            .xtest_fake_input(kind, detail, 0, self.root, x, y, 0)
            .map_err(io::Error::other)?;
        Ok(())
    }
}

impl Drop for PrivateDisplay {
    fn drop(&mut self) {
        if self.server.terminate().is_ok() {
            let _ = std::fs::remove_file(format!("/tmp/.X11-unix/X{}", self.number));
        }
    }
}
