use parking_lot::Mutex;
use std::{
    io,
    sync::{
        LazyLock,
        atomic::{AtomicU64, Ordering},
    },
};
use x11rb::{
    protocol::xproto::{Atom, AtomEnum, ConnectionExt, PropMode, Window},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

/// An X11 window on the display named by `DISPLAY`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct NativeWindow(pub isize);

static DISPLAY: LazyLock<Option<RustConnection>> =
    LazyLock::new(|| x11rb::connect(None).ok().map(|(connection, _)| connection));

impl NativeWindow {
    fn connection() -> io::Result<&'static RustConnection> {
        DISPLAY
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "no X11 display"))
    }

    fn id(self) -> io::Result<Window> {
        Window::try_from(self.0)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid X11 window"))
    }

    fn atom(name: &[u8]) -> io::Result<Atom> {
        Ok(Self::connection()?
            .intern_atom(false, name)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?
            .atom)
    }

    pub fn client_size(self) -> Option<(u32, u32)> {
        let geometry = Self::connection()
            .ok()?
            .get_geometry(self.id().ok()?)
            .ok()?
            .reply()
            .ok()?;
        Some((u32::from(geometry.width), u32::from(geometry.height)))
    }

    /// The name of the top-level window containing this one, or of this window.
    pub fn title(self) -> Option<String> {
        let connection = Self::connection().ok()?;
        let mut window = self.id().ok()?;
        loop {
            let tree = connection.query_tree(window).ok()?.reply().ok()?;
            if tree.parent == tree.root || tree.parent == x11rb::NONE {
                break;
            }
            window = tree.parent;
        }
        [
            (
                Self::atom(b"_NET_WM_NAME").ok()?,
                Self::atom(b"UTF8_STRING").ok()?,
            ),
            (AtomEnum::WM_NAME.into(), AtomEnum::STRING.into()),
        ]
        .into_iter()
        .find_map(|(property, kind)| {
            let reply = connection
                .get_property(false, window, property, kind, 0, u32::MAX / 4)
                .ok()?
                .reply()
                .ok()?;
            (!reply.value.is_empty()).then(|| String::from_utf8_lossy(&reply.value).into_owned())
        })
    }
}

/// A serial stored on the window itself, so a recycled window id reads as a
/// different window.
pub struct WindowLifetime;

static LIFETIMES: Mutex<()> = Mutex::new(());
static NEXT: AtomicU64 = AtomicU64::new(1);

impl WindowLifetime {
    const PROPERTY: &[u8] = b"_POLYMER_WINDOW_LIFETIME";

    pub fn identify(window: NativeWindow) -> io::Result<u64> {
        let connection = NativeWindow::connection()?;
        let id = window.id()?;
        let property = NativeWindow::atom(Self::PROPERTY)?;
        let _serialized = LIFETIMES.lock();
        let existing = connection
            .get_property(false, id, property, AtomEnum::CARDINAL, 0, 2)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?;
        if let Some([low, high]) = existing
            .value32()
            .and_then(|values| <[u32; 2]>::try_from(values.collect::<Vec<_>>()).ok())
        {
            return Ok(u64::from(low) | (u64::from(high) << 32));
        }
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        connection
            .change_property32(
                PropMode::REPLACE,
                id,
                property,
                AtomEnum::CARDINAL,
                &[serial as u32, (serial >> 32) as u32],
            )
            .map_err(io::Error::other)?
            .check()
            .map_err(io::Error::other)?;
        Ok(serial)
    }
}
