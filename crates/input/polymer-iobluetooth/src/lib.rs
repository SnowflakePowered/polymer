//! Classic Bluetooth discovery and pairing through the macOS system stack.
//!
//! macOS keeps HID L2CAP channels private to its own HID driver, so this crate
//! only discovers and pairs devices. Once paired, input arrives through the
//! system HID stack.

use tokio::sync::oneshot;

#[cfg(target_os = "macos")]
mod worker;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("system Bluetooth pairing is not supported on this platform")]
    Unsupported,
    #[error("the system Bluetooth controller is unavailable")]
    Unavailable,
    #[error("IOBluetooth returned {0:#010x}")]
    IoReturn(i32),
    #[error("the system Bluetooth worker stopped")]
    Closed,
}

#[derive(Clone, Debug)]
pub struct Inquired {
    pub address: [u8; 6],
    pub name: Option<String>,
    pub class_of_device: u32,
    pub rssi: i8,
}

type Reply<T> = oneshot::Sender<Result<T, Error>>;

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
enum Command {
    Inquiry {
        seconds: u8,
        reply: Reply<Vec<Inquired>>,
    },
    StopInquiry,
    Pair {
        address: [u8; 6],
        pin: Option<Vec<u8>>,
        reply: Reply<()>,
    },
}

/// Handle to the system Bluetooth stack. Operations run on the main dispatch
/// queue, so the process must service the main run loop.
pub struct SystemBluetooth {
    submit: fn(Command),
    address: [u8; 6],
    name: String,
}

impl SystemBluetooth {
    pub fn start() -> Result<Self, Error> {
        #[cfg(target_os = "macos")]
        return worker::Worker::spawn();
        #[cfg(not(target_os = "macos"))]
        Err(Error::Unsupported)
    }

    /// The host controller address, most significant byte first.
    pub fn address(&self) -> [u8; 6] {
        self.address
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub async fn inquiry(&self, seconds: u8) -> Result<Vec<Inquired>, Error> {
        let (reply, response) = oneshot::channel();
        (self.submit)(Command::Inquiry { seconds, reply });
        response.await.map_err(|_| Error::Closed)?
    }

    pub fn stop_inquiry(&self) {
        (self.submit)(Command::StopInquiry);
    }

    /// Pairs with a device. Legacy PIN requests are answered with `pin`, or
    /// `0000` when none is given; numeric comparisons are accepted.
    pub async fn pair(&self, address: [u8; 6], pin: Option<Vec<u8>>) -> Result<(), Error> {
        let (reply, response) = oneshot::channel();
        (self.submit)(Command::Pair {
            address,
            pin,
            reply,
        });
        response.await.map_err(|_| Error::Closed)?
    }
}
