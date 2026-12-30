//! Optional checks while the application is open. The choices persist, and for the weekly check its times and
//! the free space it saw.
use crate::{settings, Broker, Event};
use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::Path,
    sync::{Arc, Condvar, Mutex, MutexGuard, Weak},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const FILE: &str = "system-care-monitor.json";
const CHECKS: &str = "system-care-checks.json";
const HISTORY: usize = 20;
const GIB: u64 = 1 << 30;
const DAY_MS: u64 = 86_400_000;
const WEEK_MS: u64 = 7 * DAY_MS;
/// Half a year of weekly readings.
const POINTS: usize = 26;
/// The weekly check looks at space even when no limit was chosen.
const USUAL_MINIMUM_GIB: u16 = 2;
const LOW: &str = "Space is getting low. Open QuireHut to review it.";
const FINISHED: &str = "Your weekly check is done. Open QuireHut to see it.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CareMonitorSettings {
    pub enabled: bool,
    pub interval_minutes: u8,
    #[serde(rename = "minimumGiB")]
    pub minimum_gib: u16,
    pub cpu_percent: u8,
    pub mains_only: bool,
    pub quiet: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub weekly: Option<bool>,
}

impl Default for CareMonitorSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_minutes: 5,
            minimum_gib: 2,
            cpu_percent: 90,
            mains_only: false,
            quiet: false,
            weekly: None,
        }
    }
}

impl CareMonitorSettings {
    fn weekly_on(&self) -> bool {
        self.weekly == Some(true)
    }
    fn valid(&self) -> bool {
        matches!(self.interval_minutes, 1 | 5 | 15 | 30 | 60)
            && self.minimum_gib <= 16_384
            && matches!(self.cpu_percent, 0 | 10..=100)
            && (!self.enabled || self.minimum_gib > 0 || self.cpu_percent > 0 || self.weekly_on())
    }
    fn interval(self) -> Duration {
        Duration::from_secs(u64::from(self.interval_minutes) * 60)
    }
}

/// How the free space of the home drive developed. The page says that it is an estimate.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CareSpaceForecast {
    /// Readings that can be compared.
    pub readings: u32,
    /// Free space lost each day. Absent until the readings suffice, and 0 when it doesn't shrink.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub daily_bytes: Option<u64>,
    /// Absent when nothing suggests that the drive fills within two years.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub days: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpacePoint {
    at: u64,
    free: u64,
    total: u64,
}

/// What a restart must not forget. It holds times and sizes, and no names.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Checks {
    last_weekly_at: Option<u64>,
    last_message_at: Option<u64>,
    /// The person was told about low space, and it has been low since.
    low_told: bool,
    space: Vec<SpacePoint>,
}

/// Whether enough time went by. A time from the future means that the clock was wrong then.
fn due(last: Option<u64>, at: u64, every: u64) -> bool {
    last.is_none_or(|last| at >= last.saturating_add(every) || last > at.saturating_add(DAY_MS))
}

impl Checks {
    fn read(path: &Path) -> Self {
        settings::read_up_to::<Self>(path, 8192)
            .filter(|c| {
                c.space.len() <= POINTS
                    && c.space.windows(2).all(|w| w[0].at < w[1].at)
                    && c.space.iter().all(|p| p.free <= p.total && p.total <= super::MAX_BYTES)
            })
            .unwrap_or_default()
    }

    /// One reading a day is enough, so checks by hand can't crowd out the weeks before.
    fn keep(&mut self, at: u64, home: Option<(u64, u64)>) {
        let Some((free, total)) = home else { return };
        self.space.retain(|p| p.at < at);
        if self.space.last().is_some_and(|p| at - p.at < DAY_MS * 5 / 6) {
            return;
        }
        self.space.push(SpacePoint { at, free, total });
        let extra = self.space.len().saturating_sub(POINTS);
        self.space.drain(..extra);
    }

    /// Only readings of the same drive count, and at least four over two weeks.
    fn forecast(&self) -> CareSpaceForecast {
        let Some(last) = self.space.last() else {
            return CareSpaceForecast::default();
        };
        let rows: Vec<_> = self
            .space
            .iter()
            .filter(|p| p.total == last.total && last.at - p.at <= 12 * WEEK_MS)
            .collect();
        let mut found = CareSpaceForecast {
            readings: rows.len() as u32,
            ..Default::default()
        };
        if rows.len() < 4 || last.at - rows[0].at < 2 * WEEK_MS {
            return found;
        }
        // The middle of all slopes, so one large clean-up or download doesn't decide the answer.
        let mut slopes = vec![];
        for (i, a) in rows.iter().enumerate() {
            for b in &rows[i + 1..] {
                slopes.push((a.free as f64 - b.free as f64) / ((b.at - a.at) as f64 / DAY_MS as f64));
            }
        }
        slopes.sort_by(f64::total_cmp);
        let daily = slopes[slopes.len() / 2].max(0.0);
        found.daily_bytes = Some(daily as u64);
        if daily >= 1.0 {
            let days = last.free as f64 / daily;
            found.days = (days <= 730.0).then_some(days as u32);
        }
        found
    }
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CareMonitorReading {
    pub at: u64,
    pub free: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub home_free: Option<u64>,
    pub cpu: Option<u8>,
    #[serde(rename = "freeMemoryMiB", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub free_memory_mib: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub on_battery: Option<bool>,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CareMonitorStatus {
    pub settings: CareMonitorSettings,
    pub revision: u64,
    pub running: bool,
    pub error: bool,
    pub low_space: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub home_low_space: Option<bool>,
    pub high_cpu: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_weekly_at: Option<u64>,
    /// What a weekly check that is due waits for: "work", "quiet", "power" or "space".
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub weekly_wait: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub forecast: Option<CareSpaceForecast>,
    pub history: Vec<CareMonitorReading>,
}

fn read_config(path: &Path) -> CareMonitorStatus {
    let mut status = CareMonitorStatus::default();
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return status,
        Ok(m) if m.is_file() && super::ordinary(&m) => {
            if let Some(config) =
                settings::read_up_to::<CareMonitorSettings>(path, 4096).filter(CareMonitorSettings::valid)
            {
                status.settings = config;
                return status;
            }
        }
        _ => {}
    }
    status.error = true;
    status
}

#[derive(Default)]
struct State {
    status: CareMonitorStatus,
    checks: Checks,
    owner: Weak<Broker>,
    closed: bool,
    worker: bool,
    next: Option<Instant>,
    ticks: Option<(u64, u64)>,
    previous_low: Option<bool>,
    previous_home_low: Option<bool>,
    previous_high: Option<bool>,
}

/// What follows from one reading. At most one message.
#[derive(Default)]
struct Outcome {
    message: Option<&'static str>,
    weekly: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
pub(crate) struct Monitor(Arc<Shared>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn schedule(self: &Arc<Self>, state: &mut State) {
        state.status.revision += 1;
        state.previous_low = None;
        state.previous_home_low = None;
        state.previous_high = None;
        state.ticks = None;
        state.status.low_space = false;
        state.status.home_low_space = None;
        state.status.weekly_wait = None;
        state.status.high_cpu = false;
        state.status.history.clear();
        state.status.running = state.status.settings.enabled && !state.closed;
        if state.status.running && !state.worker {
            let shared = self.clone();
            state.worker = std::thread::Builder::new()
                .name("system-care".into())
                .spawn(move || shared.run())
                .is_ok();
            if !state.worker {
                state.status.running = false;
                state.status.error = true;
            }
        }
        state.next = state.status.running.then(Instant::now);
        self.wake.notify_all();
    }

    fn run(&self) {
        loop {
            let (owner, config, revision) = {
                let mut state = self.lock();
                loop {
                    let Some(next) = state.next else {
                        state.worker = false;
                        return;
                    };
                    let wait = next.saturating_duration_since(Instant::now());
                    if wait.is_zero() {
                        break (state.owner.clone(), state.status.settings, state.status.revision);
                    }
                    state = self.wake.wait_timeout(state, wait).unwrap_or_else(|e| e.into_inner()).0;
                }
            };
            // Never keep the broker alive during a wait or hold its locks during event delivery.
            let Some(broker) = owner.upgrade() else { return };
            let sample = observe(&broker, config, false);
            let (status, outcome) = {
                let mut state = self.lock();
                // An in-flight system call may complete after a stop or a new configuration.
                if state.status.revision != revision || state.closed {
                    continue;
                }
                let outcome = state.finish(sample, &broker.config().join(CHECKS));
                state.next = Instant::now().checked_add(config.interval());
                (state.status.clone(), outcome)
            };
            if outcome.weekly {
                broker.maybe_auto_release_caches();
            }
            if let Some(words) = outcome.message {
                broker.shell.care_notify(words);
            }
            broker.shell.emit(Event::CareMonitor(Box::new(status)));
        }
    }
}

impl Monitor {
    pub(crate) fn start(&self, broker: &Arc<Broker>) {
        let mut state = self.0.lock();
        state.owner = Arc::downgrade(broker);
        state.status = read_config(&broker.config().join(FILE));
        state.checks = Checks::read(&broker.config().join(CHECKS));
        state.show_checks();
        self.0.schedule(&mut state);
    }

    pub(crate) fn status(&self) -> CareMonitorStatus {
        self.0.lock().status.clone()
    }

    /// One reading because the person asked. It neither waits, notifies nor counts as the weekly check.
    /// It takes half a second, because the processor needs two values.
    pub(crate) fn check_now(&self, broker: &Broker) {
        let config = self.0.lock().status.settings;
        let before = (config.cpu_percent > 0).then(super::cpu::counters).flatten();
        std::thread::sleep(Duration::from_millis(500));
        let mut sample = observe(broker, config, true);
        sample.before = before;
        let status = {
            let mut state = self.0.lock();
            if state.closed {
                return;
            }
            state.finish(sample, &broker.config().join(CHECKS));
            state.status.clone()
        };
        broker.shell.emit(Event::CareMonitor(Box::new(status)));
    }

    pub(crate) fn configure(&self, broker: &Broker, settings: CareMonitorSettings) -> Result<CareMonitorStatus> {
        let status = {
            let mut state = self.0.lock();
            if state.closed || !settings.valid() {
                return Err(FfError::invalid("check the monitoring options"));
            }
            let saved = settings::write(&broker.config().join(FILE), &settings);
            let failed = saved.is_err();
            if settings.enabled {
                saved?;
            }
            // Even on a read-only profile, Stop takes effect for the rest of this session.
            state.status.settings = settings;
            // Without the weekly check there is no reason to keep its times and readings.
            let mut kept = false;
            if !settings.weekly_on() {
                state.checks = Checks::default();
                kept = fs::remove_file(broker.config().join(CHECKS))
                    .is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound);
            }
            state.show_checks();
            state.status.error = failed || kept;
            self.0.schedule(&mut state);
            state.status.clone()
        };
        broker.shell.emit(Event::CareMonitor(Box::new(status.clone())));
        Ok(status)
    }

    pub(crate) fn close(&self) {
        let mut state = self.0.lock();
        state.closed = true;
        self.0.schedule(&mut state);
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.close();
    }
}

struct Sample {
    at: u64,
    free: Option<u64>,
    /// Free and total space of the drive with the person's files.
    home: Option<(u64, u64)>,
    /// An earlier processor value taken for this reading only.
    before: Option<(u64, u64)>,
    ticks: Option<(u64, u64)>,
    free_memory_mib: Option<u64>,
    on_battery: Option<bool>,
    reason: &'static str,
    /// What the weekly check waits for, although this reading could be taken.
    hold: Option<&'static str>,
    by_hand: bool,
}

/// The weekly check always waits for the day and for a charger, whatever was chosen for the warnings.
fn hold(hour: Option<u8>, on_battery: Option<bool>) -> Option<&'static str> {
    if !matches!(hour, Some(7..=21)) {
        Some("quiet")
    } else {
        (on_battery == Some(true)).then_some("power")
    }
}

fn observe(broker: &Broker, config: CareMonitorSettings, by_hand: bool) -> Sample {
    let mut sample = Sample {
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        free: None,
        home: None,
        before: None,
        ticks: None,
        free_memory_mib: None,
        on_battery: None,
        reason: "checked",
        hold: None,
        by_hand,
    };
    let hour = hour();
    if !by_hand && config.quiet && !matches!(hour, Some(7..=21)) {
        sample.reason = "quiet";
    } else if !by_hand && broker.busy() != 0 {
        sample.reason = "work";
    } else {
        // The tray reuses this scheduled observation. It never requests its own sample.
        let computer = ff_jobs::profile::Computer::now();
        sample.on_battery = super::power(&computer);
        sample.hold = hold(hour, sample.on_battery);
        if !by_hand && config.mains_only && sample.on_battery != Some(false) {
            sample.reason = "power";
            return sample;
        }
        sample.free_memory_mib = super::memory(&computer).filter(|n| *n <= super::MAX_BYTES);
        if config.minimum_gib > 0 || config.weekly_on() {
            let scratch = broker.scratch_place();
            if !scratch.missing {
                sample.free = scratch.free.filter(|n| *n <= super::MAX_BYTES);
            }
            if let Some(home) = std::env::home_dir() {
                sample.home =
                    ff_export::disk::space(&home).filter(|(free, total)| free <= total && *total <= super::MAX_BYTES);
            }
        }
        if config.cpu_percent > 0 {
            sample.ticks = super::cpu::counters();
        }
    }
    sample
}

#[cfg(unix)]
fn hour() -> Option<u8> {
    let mut local = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: time needs no output pointer. localtime_r initialises the supplied tm only on success.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        if now == -1 || libc::localtime_r(&now, local.as_mut_ptr()).is_null() {
            return None;
        }
        u8::try_from(local.assume_init().tm_hour).ok()
    }
}

#[cfg(windows)]
fn hour() -> Option<u8> {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(out: *mut SYSTEMTIME);
    }
    let mut local = SYSTEMTIME::default();
    // SAFETY: the OS writes one SYSTEMTIME into the supplied storage.
    unsafe { GetLocalTime(&mut local) };
    u8::try_from(local.wHour).ok()
}

pub(super) fn load(previous: (u64, u64), current: (u64, u64)) -> Option<u8> {
    let busy = current.0.checked_sub(previous.0)?;
    let total = current.1.checked_sub(previous.1)?;
    if total == 0 || busy > total {
        return None;
    }
    Some(((u128::from(busy) * 100) / u128::from(total)) as u8)
}

fn sustained(open: bool, previous: &mut Option<bool>, signal: Option<bool>) -> bool {
    let same = *previous == signal;
    *previous = signal;
    if same {
        signal.unwrap_or(open)
    } else {
        open
    }
}

impl State {
    fn show_checks(&mut self) {
        self.status.last_weekly_at = self.checks.last_weekly_at;
        self.status.forecast = self.status.settings.weekly_on().then(|| self.checks.forecast());
    }

    /// Records a reading and saves what a restart must know before anyone is told, so a message can't repeat.
    fn finish(&mut self, sample: Sample, file: &Path) -> Outcome {
        let before = self.checks.clone();
        let outcome = self.record(sample);
        if self.checks != before {
            // A full drive can refuse the file. The warning matters more then, and this session remembers it.
            let _ = settings::write(file, &self.checks);
        }
        self.show_checks();
        outcome
    }

    fn record(&mut self, sample: Sample) -> Outcome {
        let config = self.status.settings;
        let gap =
            self.status.history.first().is_some_and(|last| {
                sample.at <= last.at || sample.at - last.at > 2 * config.interval().as_millis() as u64
            });
        if gap {
            self.previous_low = None;
            self.previous_home_low = None;
            self.previous_high = None;
            self.ticks = None;
        }
        let home_free = sample.home.map(|(free, _)| free);
        let cpu = sample
            .before
            .or(self.ticks)
            .zip(sample.ticks)
            .and_then(|(a, b)| load(a, b));
        self.ticks = sample.ticks;
        let threshold = u64::from(config.minimum_gib) * GIB;
        let low = (config.minimum_gib > 0)
            .then(|| sample.free.map(|n| n < threshold))
            .flatten();
        let home_low = (config.minimum_gib > 0)
            .then(|| home_free.map(|n| n < threshold))
            .flatten();
        let high = (config.cpu_percent > 0)
            .then(|| cpu.map(|n| n >= config.cpu_percent))
            .flatten();
        self.status.low_space = sustained(self.status.low_space, &mut self.previous_low, low) || sample.free == Some(0);
        let next_home_low = sustained(
            self.status.home_low_space == Some(true),
            &mut self.previous_home_low,
            home_low,
        ) || home_free == Some(0);
        self.status.home_low_space = next_home_low.then_some(true);
        self.status.high_cpu = sustained(self.status.high_cpu, &mut self.previous_high, high);
        self.status.history.truncate(HISTORY - 1);
        self.status.history.insert(
            0,
            CareMonitorReading {
                at: sample.at,
                free: sample.free,
                home_free,
                cpu,
                free_memory_mib: sample.free_memory_mib,
                on_battery: sample.on_battery,
                reason: sample.reason.into(),
            },
        );
        self.status.revision += 1;

        self.weekly(&sample)
    }

    /// The weekly check, and low space that began since. Only the weekly check may release caches.
    fn weekly(&mut self, sample: &Sample) -> Outcome {
        let config = self.status.settings;
        self.status.weekly_wait = None;
        if !config.weekly_on() {
            return Outcome::default();
        }
        if sample.by_hand {
            self.checks.keep(sample.at, sample.home);
            return Outcome::default();
        }
        let gib = if config.minimum_gib == 0 {
            USUAL_MINIMUM_GIB
        } else {
            config.minimum_gib
        };
        let readings = [sample.free, sample.home.map(|(free, _)| free)];
        let low = readings.iter().flatten().any(|n| *n < u64::from(gib) * GIB);
        let lasting = self.status.low_space || self.status.home_low_space == Some(true);
        let read = readings.iter().any(Option::is_some);
        let wait = if sample.reason != "checked" {
            Some(sample.reason)
        } else {
            sample.hold.or((!read).then_some("space"))
        };
        let due_now = self.status.settings.enabled && due(self.checks.last_weekly_at, sample.at, WEEK_MS);
        if let Some(wait) = wait {
            self.status.weekly_wait = due_now.then(|| wait.into());
            return Outcome::default();
        }
        let message = if due_now {
            self.checks.last_weekly_at = Some(sample.at);
            self.checks.keep(sample.at, sample.home);
            self.checks.low_told = low;
            Some(if low { LOW } else { FINISHED })
        } else if lasting && low && !self.checks.low_told && due(self.checks.last_message_at, sample.at, DAY_MS) {
            self.checks.low_told = true;
            Some(LOW)
        } else {
            self.checks.low_told &= low || lasting;
            None
        };
        if message.is_some() {
            self.checks.last_message_at = Some(sample.at);
        }
        Outcome {
            message,
            weekly: due_now,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(at: u64, free: Option<u64>, ticks: Option<(u64, u64)>) -> Sample {
        Sample {
            at,
            free,
            home: None,
            before: None,
            ticks,
            free_memory_mib: None,
            on_battery: None,
            reason: "checked",
            hold: None,
            by_hand: false,
        }
    }

    #[test]
    fn deferred_checks_do_not_repeat_earlier_tray_facts() {
        let mut state = State::default();
        let mut current = sample(10_000, Some(GIB), None);
        current.free_memory_mib = Some(1700);
        current.on_battery = Some(false);
        state.record(current);
        let mut deferred = sample(70_000, None, None);
        deferred.reason = "work";
        state.record(deferred);
        let readings = serde_json::to_value(&state.status.history).unwrap();
        assert_eq!(readings[1]["freeMemoryMiB"], 1700);
        assert_eq!(readings[1]["onBattery"], false);
        assert!(readings[0].get("freeMemoryMiB").is_none());
        assert!(readings[0].get("onBattery").is_none());
        assert_eq!(readings[0]["reason"], "work");
    }

    #[test]
    fn only_valid_explicit_choices_resume_after_restart() {
        let profile = tempfile::tempdir().unwrap();
        let file = profile.path().join(FILE);
        assert!(!read_config(&file).settings.enabled);
        let mut cfg = CareMonitorSettings {
            enabled: true,
            ..Default::default()
        };
        settings::write(&file, &cfg).unwrap();
        assert_eq!(read_config(&file).settings, cfg);
        cfg.interval_minutes = 0;
        settings::write(&file, &cfg).unwrap();
        let failed = read_config(&file);
        assert!(failed.error && !failed.settings.enabled);
        cfg.interval_minutes = 1;
        cfg.cpu_percent = 0;
        cfg.minimum_gib = 0;
        assert!(!cfg.valid());
        cfg.enabled = false;
        assert!(cfg.valid());
        cfg.cpu_percent = 101;
        assert!(!cfg.valid());
    }

    #[test]
    fn readings_do_not_bridge_sleep_missing_data_or_counter_resets() {
        let mut state = State::default();
        for i in 1..=3 {
            state.record(sample(i * 60_000, Some(GIB), Some((90 * i, 100 * i))));
            assert_eq!(state.status.low_space, i >= 2);
            assert_eq!(state.status.high_cpu, i >= 3);
        }
        state.record(sample(4 * 60_000, None, None));
        state.record(sample(5 * 60_000, Some(3 * GIB), Some((10, 20))));
        assert!(state.status.low_space && state.status.high_cpu);
        state.record(sample(6 * 60_000, Some(3 * GIB), Some((15, 40))));
        assert!(!state.status.low_space && state.status.high_cpu);
        state.record(sample(7 * 60_000, Some(3 * GIB), Some((16, 60))));
        assert!(!state.status.high_cpu);
        state.record(sample(8 * 60_000, Some(GIB), Some((20, 90))));
        state.record(sample(30 * 60_000, Some(GIB), Some((200, 290))));
        assert!(!state.status.low_space);
        assert_eq!(state.status.history[0].cpu, None);
        assert_eq!(load((15, 20), (5, 30)), None);
        assert_eq!(load((15, 20), (26, 30)), None);
        assert_eq!(load((15, 20), (15, 20)), None);
    }

    #[test]
    fn a_full_drive_warns_immediately_and_stopping_forgets_all_observations() {
        let monitor = Monitor::default();
        {
            let mut state = monitor.0.lock();
            for n in 0..=HISTORY as u64 {
                state.record(sample(n, Some(0), None));
            }
            assert!(state.status.low_space);
            assert_eq!(state.status.history.len(), HISTORY);
        }
        monitor.close();
        assert!(monitor.status().history.is_empty());
        assert!(!monitor.status().low_space && !monitor.status().running);
    }

    fn weekly(profile: &Path) -> State {
        let mut state = State::default();
        state.status.settings = CareMonitorSettings {
            enabled: true,
            weekly: Some(true),
            minimum_gib: 5,
            ..Default::default()
        };
        state.checks = Checks::read(&profile.join(CHECKS));
        state.show_checks();
        state
    }

    /// Reads every five minutes for four weeks, with nights, battery, work and a restart each morning.
    #[test]
    fn simulated_weeks_send_one_message_for_each_check_and_delete_nothing() {
        let profile = tempfile::tempdir().unwrap();
        let file = profile.path().join(CHECKS);
        fs::write(profile.path().join("held"), b"kept").unwrap();
        let start = 20_000 * DAY_MS;
        let mut state = weekly(profile.path());
        let (mut told, mut releases) = (vec![], 0);
        for step in 0..28 * 288_u64 {
            let at = start + step * 300_000;
            let (day, hour) = (step / 288, (step / 12 % 24) as u8);
            if hour == 9 && step % 12 == 0 {
                state = weekly(profile.path());
            }
            // The drive is low from day 10 to day 16 and stays above the limit otherwise.
            let free = if (10..17).contains(&day) {
                3 * GIB
            } else {
                (60 - day) * GIB
            };
            let mut now = sample(at, Some(50 * GIB), None);
            now.home = Some((free, 100 * GIB));
            now.on_battery = Some(hour < 12);
            now.hold = hold(Some(hour), now.on_battery);
            if hour == 12 {
                now.reason = "work";
            }
            let outcome = state.finish(now, &file);
            releases += u32::from(outcome.weekly);
            if let Some(words) = outcome.message {
                assert!((13..=21).contains(&hour), "told at {hour}");
                assert!(!words.contains(['/', '\\', '0']));
                told.push((day, words));
            }
        }
        // Low space is told when it begins and again by the weekly check while it lasts.
        assert_eq!(
            told,
            [(0, FINISHED), (7, FINISHED), (10, LOW), (14, LOW), (21, FINISHED)]
        );
        assert_eq!(releases, 4, "caches may be released once for each weekly check");
        let mut names: Vec<_> = fs::read_dir(profile.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["held", CHECKS]);
        assert_eq!(fs::read(profile.path().join("held")).unwrap(), b"kept");
    }

    #[test]
    fn opening_the_app_again_neither_checks_nor_tells_twice() {
        let profile = tempfile::tempdir().unwrap();
        let file = profile.path().join(CHECKS);
        let mut first = sample(WEEK_MS, Some(GIB), None);
        first.home = Some((GIB, 100 * GIB));
        let outcome = weekly(profile.path()).finish(first, &file);
        // The first low reading already counts for the weekly check.
        assert_eq!(outcome.message, Some(LOW));
        for launch in 1..20 {
            let mut state = weekly(profile.path());
            assert_eq!(state.status.last_weekly_at, Some(WEEK_MS));
            for n in 0..3 {
                let mut again = sample(WEEK_MS + (launch * 10 + n) * 60_000, Some(GIB), None);
                again.home = Some((GIB, 100 * GIB));
                let outcome = state.finish(again, &file);
                assert!(outcome.message.is_none() && !outcome.weekly);
            }
        }
        fs::write(&file, b"{\"space\":[{\"at\":2,\"free\":9,\"total\":1}]}").unwrap();
        assert_eq!(Checks::read(&file), Checks::default());
    }

    #[test]
    fn a_reading_by_hand_keeps_the_weekly_check_for_later() {
        let profile = tempfile::tempdir().unwrap();
        let file = profile.path().join(CHECKS);
        let mut state = weekly(profile.path());
        let mut asked = sample(WEEK_MS, Some(GIB), Some((60, 200)));
        asked.home = Some((GIB, 100 * GIB));
        asked.before = Some((10, 100));
        asked.by_hand = true;
        let outcome = state.finish(asked, &file);
        assert!(outcome.message.is_none() && !outcome.weekly);
        assert_eq!(state.status.last_weekly_at, None);
        assert_eq!(state.status.history[0].cpu, Some(50));
        assert_eq!(state.status.forecast.as_ref().unwrap().readings, 1);
        let outcome = state.finish(sample(WEEK_MS + 60_000, Some(50 * GIB), None), &file);
        assert!(outcome.weekly);
    }

    #[test]
    fn the_weekly_check_waits_for_the_day_a_charger_and_work_whatever_the_warnings_do() {
        assert_eq!(hold(Some(12), Some(false)), None);
        assert_eq!(hold(Some(12), None), None, "a computer without a battery");
        assert_eq!(hold(Some(12), Some(true)), Some("power"));
        assert_eq!(hold(Some(6), Some(false)), Some("quiet"));
        assert_eq!(hold(Some(22), Some(false)), Some("quiet"));
        assert_eq!(hold(None, Some(false)), Some("quiet"));
        let profile = tempfile::tempdir().unwrap();
        let file = profile.path().join(CHECKS);
        let mut state = weekly(profile.path());
        assert!(!state.status.settings.quiet && !state.status.settings.mains_only);
        for (n, wait) in ["power", "quiet", "work", "space"].into_iter().enumerate() {
            let mut now = sample(WEEK_MS + n as u64 * 60_000, (wait != "space").then_some(50 * GIB), None);
            match wait {
                "work" => now.reason = wait,
                "space" => {}
                _ => now.hold = Some(wait),
            }
            assert!(!state.finish(now, &file).weekly);
            assert_eq!(state.status.weekly_wait.as_deref(), Some(wait));
        }
        assert!(!file.exists());
        assert!(
            state
                .finish(sample(WEEK_MS + 900_000, Some(50 * GIB), None), &file)
                .weekly
        );
        assert_eq!(state.status.weekly_wait, None);
        // A clock that was once far ahead must not stop the check for years.
        assert!(due(Some(50 * WEEK_MS), WEEK_MS, WEEK_MS));
        assert!(!due(Some(WEEK_MS + 1000), WEEK_MS, WEEK_MS));
    }

    #[test]
    fn the_home_drive_warns_like_the_drive_for_work() {
        let mut state = State::default();
        for n in 1..=2 {
            let mut now = sample(n * 60_000, Some(50 * GIB), None);
            now.home = Some((GIB, 100 * GIB));
            assert!(state.record(now).message.is_none(), "the weekly check is off");
        }
        assert!(!state.status.low_space);
        assert_eq!(state.status.home_low_space, Some(true));
    }

    #[test]
    fn an_estimate_needs_four_readings_of_the_same_drive_over_two_weeks() {
        let mut checks = Checks::default();
        for week in 0..3 {
            checks.keep((week + 1) * WEEK_MS, Some(((90 - week * 7) * GIB, 100 * GIB)));
        }
        assert_eq!(
            checks.forecast(),
            CareSpaceForecast {
                readings: 3,
                ..Default::default()
            }
        );
        checks.keep(4 * WEEK_MS, Some((69 * GIB, 100 * GIB)));
        let found = checks.forecast();
        assert_eq!(found.readings, 4);
        assert_eq!(found.daily_bytes, Some(GIB));
        assert_eq!(found.days, Some(69));
        // A second check on the same day replaces nothing and adds nothing.
        checks.keep(4 * WEEK_MS + 60_000, Some((GIB, 100 * GIB)));
        assert_eq!(checks.forecast(), found);
        // Another drive starts again.
        checks.keep(5 * WEEK_MS, Some((500 * GIB, 900 * GIB)));
        assert_eq!(checks.forecast().readings, 1);

        let mut quick = Checks::default();
        for day in 1..=6 {
            quick.keep(day * DAY_MS, Some(((50 - day) * GIB, 100 * GIB)));
        }
        assert_eq!(quick.forecast().readings, 6);
        assert_eq!(quick.forecast().days, None);

        let mut steady = Checks::default();
        for week in 1..=40 {
            steady.keep(week * WEEK_MS, Some(((20 + week) * GIB, 100 * GIB)));
        }
        assert_eq!(steady.space.len(), POINTS);
        assert_eq!(steady.forecast().daily_bytes, Some(0));
        assert_eq!(steady.forecast().days, None);
    }
}
