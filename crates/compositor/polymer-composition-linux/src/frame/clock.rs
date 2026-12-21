use crate::gpu::Vulkan;
use ash::vk;
use parking_lot::{Mutex, MutexGuard};
use polymer_composition::{Wake, WindowCommand};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const WAIT_TIMEOUT: Duration = Duration::from_millis(8);

/// The swapchain a clock waits on, the id of its newest present and the
/// newest one seen on screen. The swapchain is replaced only while its lock
/// is held, so a wait never outlives it.
#[derive(Default)]
pub(crate) struct ClockTarget {
    pub swapchain: Mutex<vk::SwapchainKHR>,
    pub presented: AtomicU64,
    landed: AtomicU64,
}

#[derive(Default)]
struct ClockState {
    active: AtomicBool,
    healthy: AtomicBool,
    tick_pending: AtomicBool,
    stopping: AtomicBool,
}

enum Wait {
    Presented,
    Idle,
    Retry,
    Failed,
}

/// Wakes the event loop each time the window's newest present reaches the
/// screen while captured frames wait to be shown, or once a refresh
/// interval when nothing was presented since the last tick.
pub(crate) struct PresentClock {
    state: Arc<ClockState>,
    target: Arc<ClockTarget>,
    worker: Option<JoinHandle<()>>,
}

struct Ticker {
    loader: ash::khr::present_wait::Device,
    target: Arc<ClockTarget>,
    state: Arc<ClockState>,
    period: Duration,
    wake: Wake,
    waited: u64,
}

impl PresentClock {
    pub fn spawn(
        vulkan: &Vulkan,
        target: Arc<ClockTarget>,
        period: Duration,
        wake: Wake,
    ) -> std::io::Result<Self> {
        let state = Arc::new(ClockState::default());
        state.healthy.store(true, Ordering::Release);
        let ticker = Ticker {
            loader: ash::khr::present_wait::Device::new(&vulkan.instance, &vulkan.device),
            target: target.clone(),
            state: state.clone(),
            period,
            wake,
            waited: 0,
        };
        let worker = thread::Builder::new()
            .name("polymer-compositor-clock".to_owned())
            .spawn(move || {
                let mut ticker = ticker;
                while ticker.next() {}
            })?;
        Ok(Self {
            state,
            target,
            worker: Some(worker),
        })
    }

    pub fn set_active(&self, active: bool) {
        if self.state.active.swap(active, Ordering::AcqRel) != active
            && active
            && let Some(worker) = &self.worker
        {
            worker.thread().unpark();
        }
    }

    pub fn is_pacing(&self) -> bool {
        self.state.healthy.load(Ordering::Acquire) && self.state.active.load(Ordering::Acquire)
    }

    pub fn clear_tick(&self) {
        self.state.tick_pending.store(false, Ordering::Release);
    }

    /// Whether the newest present has reached the screen, or the clock can
    /// no longer tell.
    pub fn landed(&self) -> bool {
        !self.state.healthy.load(Ordering::Acquire)
            || self.target.landed.load(Ordering::Acquire)
                >= self.target.presented.load(Ordering::Acquire)
    }
}

impl Drop for PresentClock {
    fn drop(&mut self) {
        self.state.stopping.store(true, Ordering::Release);
        self.state.active.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

impl Ticker {
    /// Waits for the next tick and posts it, returning whether to keep going.
    fn next(&mut self) -> bool {
        while !self.state.active.load(Ordering::Acquire) {
            if self.state.stopping.load(Ordering::Acquire) {
                return false;
            }
            thread::park();
        }
        if self.state.stopping.load(Ordering::Acquire) {
            return false;
        }
        match self.wait() {
            Wait::Presented => self.tick(),
            Wait::Idle => {
                thread::sleep(self.period);
                self.tick()
            }
            Wait::Retry => true,
            Wait::Failed => {
                self.state.healthy.store(false, Ordering::Release);
                false
            }
        }
    }

    fn wait(&mut self) -> Wait {
        let swapchain = self.target.swapchain.lock();
        let presented = self.target.presented.load(Ordering::Acquire);
        if *swapchain == vk::SwapchainKHR::null() || presented <= self.waited {
            return Wait::Idle;
        }
        let timeout = WAIT_TIMEOUT.as_nanos() as u64;
        let result = unsafe { self.loader.wait_for_present(*swapchain, presented, timeout) };
        MutexGuard::unlock_fair(swapchain);
        match result {
            Ok(()) => {
                self.land(presented);
                Wait::Presented
            }
            Err(vk::Result::TIMEOUT) => Wait::Retry,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR | vk::Result::SUBOPTIMAL_KHR) => {
                self.land(presented);
                Wait::Idle
            }
            Err(error) => {
                tracing::warn!(%error, "polymer: waiting on a present failed; pacing stops");
                Wait::Failed
            }
        }
    }

    fn land(&mut self, presented: u64) {
        self.waited = presented;
        self.target.landed.store(presented, Ordering::Release);
    }

    fn tick(&self) -> bool {
        self.state.tick_pending.swap(true, Ordering::AcqRel)
            || (self.wake)(WindowCommand::CompositorTick)
    }
}
