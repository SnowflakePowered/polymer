use std::cell::RefCell;

use objc2::{
    AllocAnyThread, DefinedClass, define_class, msg_send, rc::Retained, runtime::NSObject,
};
use objc2_io_bluetooth::{BluetoothPINCode, IOBluetoothDeviceInquiry, IOBluetoothDevicePair};

use super::Worker;
use crate::{Error, Inquired, Reply};

const DEFAULT_PIN: &[u8] = b"0000";

pub(super) struct InquiryState {
    reply: RefCell<Option<Reply<Vec<Inquired>>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "PolymerInquiryDelegate"]
    #[ivars = InquiryState]
    pub(super) struct InquiryDelegate;

    impl InquiryDelegate {
        #[unsafe(method(deviceInquiryComplete:error:aborted:))]
        fn inquiry_complete(&self, sender: &IOBluetoothDeviceInquiry, _error: i32, _aborted: bool) {
            self.complete(sender);
        }
    }
);

impl InquiryDelegate {
    pub(super) fn new(reply: Reply<Vec<Inquired>>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(InquiryState {
            reply: RefCell::new(Some(reply)),
        });
        unsafe { msg_send![super(this), init] }
    }

    pub(super) fn finished(&self) -> bool {
        self.ivars().reply.borrow().is_none()
    }

    pub(super) fn finish(&self, result: Result<Vec<Inquired>, Error>) {
        if let Some(reply) = self.ivars().reply.take() {
            let _ = reply.send(result);
            Worker::prune_later();
        }
    }

    pub(super) fn complete(&self, inquiry: &IOBluetoothDeviceInquiry) {
        self.finish(Ok(Worker::inquired(inquiry)));
    }
}

pub(super) struct PairState {
    pin: Option<Vec<u8>>,
    reply: RefCell<Option<Reply<()>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "PolymerPairDelegate"]
    #[ivars = PairState]
    pub(super) struct PairDelegate;

    impl PairDelegate {
        #[unsafe(method(devicePairingPINCodeRequest:))]
        fn pin_requested(&self, sender: &IOBluetoothDevicePair) {
            let pin = self.ivars().pin.as_deref().unwrap_or(DEFAULT_PIN);
            let mut code = BluetoothPINCode { data: [0; 16] };
            code.data[..pin.len()].copy_from_slice(pin);
            unsafe { sender.replyPINCode_PINCode(pin.len() as u64, &mut code) };
        }

        #[unsafe(method(devicePairingUserConfirmationRequest:numericValue:))]
        fn confirmation_requested(&self, sender: &IOBluetoothDevicePair, _value: u32) {
            unsafe { sender.replyUserConfirmation(true) };
        }

        #[unsafe(method(devicePairingFinished:error:))]
        fn pairing_finished(&self, _sender: &IOBluetoothDevicePair, error: i32) {
            self.finish(match error {
                0 => Ok(()),
                status => Err(Error::IoReturn(status)),
            });
        }
    }
);

impl PairDelegate {
    pub(super) fn new(pin: Option<Vec<u8>>, reply: Reply<()>) -> Retained<Self> {
        let pin = pin.filter(|pin| pin.len() <= 16);
        let this = Self::alloc().set_ivars(PairState {
            pin,
            reply: RefCell::new(Some(reply)),
        });
        unsafe { msg_send![super(this), init] }
    }

    pub(super) fn finished(&self) -> bool {
        self.ivars().reply.borrow().is_none()
    }

    pub(super) fn finish(&self, result: Result<(), Error>) {
        if let Some(reply) = self.ivars().reply.take() {
            let _ = reply.send(result);
            Worker::prune_later();
        }
    }
}
