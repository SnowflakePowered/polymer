use polymer_controllers::topology::RawHidBinding;
use polymer_hook_input::HookInput;
use std::{
    ffi::{CStr, c_int},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

pub(crate) struct Next<F>(OnceLock<Option<F>>);

impl<F: Copy> Next<F> {
    pub(crate) const fn new() -> Self {
        Self(OnceLock::new())
    }

    pub(crate) fn get(&self, name: &CStr) -> Option<F> {
        *self.0.get_or_init(|| {
            let symbol = unsafe { libc::dlsym(libc::RTLD_NEXT, name.as_ptr()) };
            (!symbol.is_null()).then(|| unsafe { std::mem::transmute_copy(&symbol) })
        })
    }
}

pub(crate) struct Runtime {
    input: Arc<HookInput>,
}

impl Runtime {
    const NINTENDO: u16 = 0x057e;
    const ADDRESS_PREFIX: [u8; 5] = [0x4c, 0x50, 0xab, 0x17, 0x00];

    pub(crate) fn get() -> Option<&'static Self> {
        static RUNTIME: OnceLock<Option<Runtime>> = OnceLock::new();
        RUNTIME
            .get_or_init(|| {
                polymer_hook::telemetry::init_file_tracing(polymer_hook::config::log_file(
                    polymer_hook::config::BLUETOOTH_API_LOG_FILE,
                ));
                let session = polymer_hook::config::session().ok()?;
                tracing::info!("redirecting BlueZ Wii Remote discovery to Polymer");
                Some(Self {
                    input: HookInput::start(&session),
                })
            })
            .as_ref()
    }

    pub(crate) fn wiimotes(&self) -> Vec<RawHidBinding> {
        let deadline = Instant::now() + Duration::from_secs(1);
        while !self.input.topology().received() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.input
            .topology()
            .document()
            .raw_hid
            .iter()
            .filter(|binding| binding.vendor_id == Self::NINTENDO)
            .cloned()
            .collect()
    }

    pub(crate) fn wiimote(&self, address: &[u8; 6]) -> Option<RawHidBinding> {
        (address[1..] == Self::ADDRESS_PREFIX)
            .then(|| {
                self.wiimotes()
                    .into_iter()
                    .find(|binding| binding.port == address[0])
            })
            .flatten()
    }

    pub(crate) fn address(binding: &RawHidBinding) -> [u8; 6] {
        let [a, b, c, d, e] = Self::ADDRESS_PREFIX;
        [binding.port, a, b, c, d, e]
    }

    pub(crate) fn fail<T>(errno: c_int, value: T) -> T {
        unsafe { *libc::__errno_location() = errno };
        value
    }
}
