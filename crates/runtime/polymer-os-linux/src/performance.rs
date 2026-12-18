use rustix::time::{ClockId, clock_gettime};
use std::io;

/// The monotonic clock, in nanoseconds.
pub struct PerformanceCounter;

impl PerformanceCounter {
    pub const FREQUENCY: u64 = 1_000_000_000;

    pub fn now() -> io::Result<u64> {
        let now = clock_gettime(ClockId::Monotonic);
        Ok(now.tv_sec as u64 * Self::FREQUENCY + now.tv_nsec as u64)
    }
}
