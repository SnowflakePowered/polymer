use super::Runtime;
use parking_lot::Mutex;
use std::{
    ffi::c_void,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

const SDL_ADDEVENT: i32 = 0;
const SDL_PEEKEVENT: i32 = 1;
const SDL_LASTEVENT: u32 = 0xffff;

type Register = unsafe extern "C" fn(i32) -> u32;
type Peep = unsafe extern "C" fn(*mut c_void, i32, i32, u32, u32) -> i32;
type Flush = unsafe extern "C" fn(u32);

#[repr(C, align(8))]
#[derive(Default)]
struct Event {
    kind: u32,
    payload: [u32; 31],
}

#[derive(Default)]
struct Pending {
    armed: bool,
    queued: bool,
}

pub struct EventWait {
    register: Register,
    peep: Peep,
    flush: Flush,
    kind: OnceLock<u32>,
    pending: Mutex<Pending>,
}

impl EventWait {
    pub fn new(register: Register, peep: Peep, flush: Flush) -> Self {
        Self {
            register,
            peep,
            flush,
            kind: OnceLock::new(),
            pending: Mutex::default(),
        }
    }

    fn notify(&self) {
        let Some(&kind) = self.kind.get() else {
            return;
        };
        let mut pending = self.pending.lock();
        if !pending.armed || pending.queued {
            return;
        }
        let mut event = Event {
            kind,
            ..Default::default()
        };
        pending.queued =
            unsafe { (self.peep)((&raw mut event).cast(), 1, SDL_ADDEVENT, 0, 0) } == 1;
    }

    #[allow(clippy::missing_safety_doc)]
    pub unsafe fn run(
        self: &Arc<Self>,
        runtime: &Runtime,
        event: *mut c_void,
        timeout: i32,
        flush: impl Fn(),
        mut wait: impl FnMut(i32) -> bool,
    ) -> bool {
        if timeout == 0 {
            flush();
            return wait(0);
        }
        let kind = *self.kind.get_or_init(|| {
            let kind = unsafe { (self.register)(1) };
            if kind != 0 && kind != u32::MAX {
                runtime
                    .input
                    .watch_changes("polymer-sdl-wait", self, Self::notify);
            }
            kind
        });
        if kind == 0 || kind == u32::MAX {
            flush();
            return wait(timeout);
        }
        let start = Instant::now();
        let mut remaining = timeout;
        loop {
            self.pending.lock().armed = true;
            flush();
            let result = wait(remaining);
            let pending = std::mem::take(&mut *self.pending.lock());
            if !pending.queued {
                return result;
            }
            let marker = result && unsafe { self.is_marker(event, kind) };
            if !marker || event.is_null() {
                unsafe { (self.flush)(kind) };
            }
            if !marker {
                return result;
            }
            if timeout > 0 {
                let budget = Duration::from_millis(timeout as u64);
                let left = budget.saturating_sub(start.elapsed());
                if left.is_zero() {
                    flush();
                    return wait(0);
                }
                remaining = left.as_nanos().div_ceil(1_000_000) as i32;
            }
        }
    }

    unsafe fn is_marker(&self, event: *mut c_void, kind: u32) -> bool {
        if !event.is_null() {
            return unsafe { event.cast::<u32>().read_unaligned() } == kind;
        }
        let mut first = Event::default();
        unsafe {
            (self.peep)((&raw mut first).cast(), 1, SDL_PEEKEVENT, 0, SDL_LASTEVENT) == 1
                && first.kind == kind
        }
    }
}
