use jiff::Timestamp;
use parking_lot::Mutex;
use std::time::Duration;

pub use web_time::Instant;

/// Wall-clock and monotonic time as a scheduler sees it.
pub trait Clock {
    /// The current wall-clock instant, in UTC.
    fn utc_now(&self) -> Timestamp;
    /// The current monotonic instant, used for timers.
    fn now(&self) -> Instant;
}

pub struct TestClock(Mutex<TestClockState>);

struct TestClockState {
    now: Instant,
    utc_now: Timestamp,
}

impl TestClock {
    /// Create a test clock whose wall clock starts at a fixed instant, two seconds before a UTC
    /// day boundary, so date rollovers are reachable by advancing it.
    pub fn new() -> Self {
        const START_TIME: &str = "2025-07-01T23:59:58Z";
        let utc_now = START_TIME.parse().unwrap();
        Self(Mutex::new(TestClockState {
            now: Instant::now(),
            utc_now,
        }))
    }

    /// Replace the wall-clock instant without moving the monotonic clock.
    pub fn set_utc_now(&self, now: Timestamp) {
        let mut state = self.0.lock();
        state.utc_now = now;
    }

    /// Move both the monotonic and the wall clock forward by `duration`.
    ///
    /// Panics if the wall clock would pass jiff's maximum timestamp.
    pub fn advance(&self, duration: Duration) {
        let mut state = self.0.lock();
        state.now += duration;
        state.utc_now += duration;
    }
}

impl Clock for TestClock {
    /// The test wall clock's current instant.
    fn utc_now(&self) -> Timestamp {
        self.0.lock().utc_now
    }

    fn now(&self) -> Instant {
        self.0.lock().now
    }
}
