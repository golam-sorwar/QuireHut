//! Frees held caches that are old enough, if the person chose that. It runs only in the background and
//! doesn't depend on the other checks. Opening Recovery never frees anything.
use super::monitor::{steady_now, STEADY_MS};
use crate::Broker;
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const EVERY: Duration = Duration::from_secs(5 * 60);
/// Clocks are corrected by small steps all the time.
const TOLERANCE_MS: u128 = 60_000;

/// The clock and the steady time since when both ran at the same pace.
#[derive(Default)]
pub(super) struct EvenClock(Option<(u64, u64)>);

impl EvenClock {
    /// Ages follow from the clock, so after a jump it first has to run evenly for a while. Sleep looks like
    /// a jump and only delays the next release.
    fn runs(&mut self, at: u64, steady: u64) -> bool {
        let (from, begun) = *self.0.get_or_insert((at, steady));
        let clock = i128::from(at) - i128::from(from);
        let passed = i128::from(steady) - i128::from(begun);
        if (clock - passed).unsigned_abs() > TOLERANCE_MS {
            self.0 = Some((at, steady));
            return false;
        }
        passed >= i128::from(STEADY_MS)
    }

    pub(super) fn release(&mut self, broker: &Broker, at: u64, steady: u64) {
        if self.runs(at, steady) && broker.busy() == 0 {
            broker.release_held_caches(at);
        }
    }
}

#[derive(Default)]
struct State {
    owner: Weak<Broker>,
    on: bool,
    worker: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
pub(crate) struct Release(Arc<Shared>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run(&self) {
        let mut clock = EvenClock::default();
        loop {
            // Never keep the broker alive during a wait.
            let owner = self.lock().owner.upgrade();
            if let Some(broker) = owner {
                let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
                clock.release(&broker, at.as_millis() as u64, steady_now());
            }
            let state = self.lock();
            let (mut state, _) = self
                .wake
                .wait_timeout_while(state, EVERY, |state| state.on)
                .unwrap_or_else(|e| e.into_inner());
            if !state.on {
                state.worker = false;
                return;
            }
        }
    }
}

impl Release {
    pub(crate) fn start(&self, broker: &Arc<Broker>, on: bool) {
        self.0.lock().owner = Arc::downgrade(broker);
        self.set(on);
    }

    pub(crate) fn on(&self) -> bool {
        self.0.lock().on
    }

    pub(crate) fn set(&self, on: bool) {
        let mut state = self.0.lock();
        state.on = on;
        if on && !state.worker {
            let shared = self.0.clone();
            state.worker = std::thread::Builder::new()
                .name("cache-release".into())
                .spawn(move || shared.run())
                .is_ok();
        }
        self.0.wake.notify_all();
    }
}

impl Drop for Release {
    fn drop(&mut self) {
        self.set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 60_000;
    const DAY: u64 = 24 * 60 * MIN;
    const START: u64 = 20_000 * DAY;

    /// The first minute at which held caches may go, on a clock that shows `at` in each minute.
    fn first(minutes: u64, at: impl Fn(u64) -> u64) -> Option<u64> {
        let mut clock = EvenClock::default();
        (0..minutes)
            .step_by(5)
            .find(|minute| clock.runs(at(*minute), minute * MIN))
    }

    #[test]
    fn held_caches_go_only_after_the_clock_ran_evenly_for_fifteen_minutes() {
        assert_eq!(first(60, |minute| START + minute * MIN), Some(15));
        // Small corrections are usual.
        assert_eq!(first(60, |minute| START + minute * MIN + minute % 2 * 900), Some(15));
        // A jump by years or by a day, ahead or back, starts the wait again.
        for (from, to) in [
            (START, START + 900 * DAY),
            (START, START + DAY),
            (START + 900 * DAY, START),
        ] {
            let at = |minute: u64| if minute < 10 { from } else { to } + minute * MIN;
            assert_eq!(first(60, at), Some(25));
        }
        // A clock that jumps again and again is never believed.
        assert_eq!(first(600, |minute| START + minute / 10 * DAY + minute * MIN), None);
    }

    #[test]
    fn a_jump_after_a_long_even_time_stops_the_next_release() {
        let mut clock = EvenClock::default();
        assert!(!clock.runs(START, 0));
        assert!(clock.runs(START + 60 * MIN, 60 * MIN));
        assert!(!clock.runs(START + 40 * DAY, 65 * MIN));
        assert!(!clock.runs(START + 40 * DAY + 10 * MIN, 75 * MIN));
        assert!(clock.runs(START + 40 * DAY + 15 * MIN, 80 * MIN));
    }
}
