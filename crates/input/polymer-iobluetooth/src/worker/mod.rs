use std::{cell::RefCell, time::Duration};

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::{msg_send, rc::Retained};
use objc2_foundation::NSString;
use objc2_io_bluetooth::{
    BluetoothDeviceAddress, IOBluetoothDevice, IOBluetoothDeviceInquiry, IOBluetoothDevicePair,
    IOBluetoothHostController,
};

use crate::{Command, Error, Inquired, SystemBluetooth};

mod delegates;

use delegates::{InquiryDelegate, PairDelegate};

const INQUIRY_GRACE: Duration = Duration::from_secs(2);

thread_local! {
    static WORKER: RefCell<Worker> = RefCell::default();
}

/// IOBluetooth only delivers delegate callbacks on the main run loop, so every
/// object is created and driven from the main dispatch queue.
#[derive(Default)]
pub(crate) struct Worker {
    inquiry: Option<(
        Retained<IOBluetoothDeviceInquiry>,
        Retained<InquiryDelegate>,
    )>,
    inquiry_generation: u64,
    pairs: Vec<(Retained<IOBluetoothDevicePair>, Retained<PairDelegate>)>,
}

impl Worker {
    pub(crate) fn spawn() -> Result<SystemBluetooth, Error> {
        let host =
            unsafe { IOBluetoothHostController::defaultController() }.ok_or(Error::Unavailable)?;
        let address = unsafe { host.addressAsString() }
            .and_then(|address| Self::parse_address(&address.to_string()))
            .ok_or(Error::Unavailable)?;
        let name = unsafe { host.nameAsString() }
            .map(|name| name.to_string())
            .unwrap_or_default();
        Ok(SystemBluetooth {
            submit: Self::submit,
            address,
            name,
        })
    }

    fn submit(command: Command) {
        DispatchQueue::main()
            .exec_async(move || WORKER.with_borrow_mut(|worker| worker.handle(command)));
    }

    pub(super) fn prune_later() {
        DispatchQueue::main().exec_async(|| WORKER.with_borrow_mut(Self::prune));
    }

    fn prune(&mut self) {
        if self
            .inquiry
            .as_ref()
            .is_some_and(|(_, delegate)| delegate.finished())
        {
            self.inquiry = None;
        }
        self.pairs.retain(|(_, delegate)| !delegate.finished());
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Inquiry { seconds, reply } => {
                self.start_inquiry(seconds, InquiryDelegate::new(reply));
            }
            Command::StopInquiry => self.stop_inquiry(),
            Command::Pair {
                address,
                pin,
                reply,
            } => self.start_pair(address, PairDelegate::new(pin, reply)),
        }
    }

    fn start_inquiry(&mut self, seconds: u8, delegate: Retained<InquiryDelegate>) {
        self.stop_inquiry();
        let Some(inquiry) =
            (unsafe { IOBluetoothDeviceInquiry::inquiryWithDelegate(Some(&delegate)) })
        else {
            delegate.finish(Err(Error::Unavailable));
            return;
        };
        unsafe {
            inquiry.setInquiryLength(seconds);
            inquiry.setUpdateNewDeviceNames(false);
        }
        let status = unsafe { inquiry.start() };
        if status != 0 {
            delegate.finish(Err(Error::IoReturn(status)));
            return;
        }
        self.inquiry = Some((inquiry, delegate));
        self.inquiry_generation += 1;
        let generation = self.inquiry_generation;
        let deadline = Duration::from_secs(seconds.into()) + INQUIRY_GRACE;
        if let Ok(when) = DispatchTime::try_from(deadline) {
            let _ = DispatchQueue::main().after(when, move || {
                WORKER.with_borrow_mut(|worker| {
                    if worker.inquiry_generation == generation {
                        worker.stop_inquiry();
                    }
                });
            });
        }
    }

    fn stop_inquiry(&mut self) {
        if let Some((inquiry, delegate)) = self.inquiry.take() {
            delegate.complete(&inquiry);
            unsafe {
                inquiry.stop();
                inquiry.setDelegate(None);
            }
        }
    }

    fn start_pair(&mut self, address: [u8; 6], delegate: Retained<PairDelegate>) {
        let address = BluetoothDeviceAddress { data: address };
        let pair = unsafe { IOBluetoothDevice::deviceWithAddress(&address) }
            .and_then(|device| unsafe { IOBluetoothDevicePair::pairWithDevice(Some(&device)) });
        let Some(pair) = pair else {
            delegate.finish(Err(Error::Unavailable));
            return;
        };
        unsafe { pair.setDelegate(Some(&delegate)) };
        match unsafe { pair.start() } {
            0 => self.pairs.push((pair, delegate)),
            status => delegate.finish(Err(Error::IoReturn(status))),
        }
    }

    fn inquired(inquiry: &IOBluetoothDeviceInquiry) -> Vec<Inquired> {
        let Some(devices) = (unsafe { inquiry.foundDevices() }) else {
            return Vec::new();
        };
        devices
            .iter()
            .filter_map(|device| device.downcast::<IOBluetoothDevice>().ok())
            .filter_map(|device| unsafe {
                let address = device.getAddress().as_ref()?.data;
                let name: Option<Retained<NSString>> = msg_send![&*device, name];
                Some(Inquired {
                    address,
                    name: name.map(|name| name.to_string()),
                    class_of_device: device.classOfDevice(),
                    rssi: device.rawRSSI(),
                })
            })
            .collect()
    }

    fn parse_address(text: &str) -> Option<[u8; 6]> {
        let mut address = [0; 6];
        let mut parts = text.split([':', '-']);
        for byte in &mut address {
            *byte = u8::from_str_radix(parts.next()?, 16).ok()?;
        }
        parts.next().is_none().then_some(address)
    }
}
