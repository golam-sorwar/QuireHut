//! Optional checks while the application is open. Only thresholds and scheduling choices persist.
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
const HISTORY: usize = 20;
const GIB: u64 = 1 << 30;
const WEEK_MS: u64 = 7 * 86_400_000;
const FORECAST_MIN_READINGS: usize = 4;
const FORECAST_MIN_SPAN_MS: u64 = 14 * 86_400_000;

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

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CareSpaceForecast {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub days_until_full: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub bytes_per_day: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub grew_note: Option<String>,
    pub estimate_label: String,
}

/// Compute a "drive full in" estimate strictly from saved readings.
/// Only produces a day estimate after at least 4 readings spanning at least 14 days,
/// and always labels the result clearly as an estimate.
pub(crate) fn forecast_drive_full(readings: &[(u64, u64)], current_free: u64) -> CareSpaceForecast {
    if readings.len() < FORECAST_MIN_READINGS {
        return CareSpaceForecast {
            days_until_full: None,
            bytes_per_day: None,
            grew_note: None,
            estimate_label: "Estimate unavailable: need at least 4 readings over 14 days.".into(),
        };
    }
    let mut sorted = readings.to_vec();
    sorted.sort_by_key(|(at, _)| *at);
    let first = sorted[0];
    let last = *sorted.last().unwrap();
    let span_ms = last.0.saturating_sub(first.0);
    if span_ms < FORECAST_MIN_SPAN_MS {
        return CareSpaceForecast {
            days_until_full: None,
            bytes_per_day: None,
            grew_note: None,
            estimate_label: "Estimate unavailable: need at least 4 readings spanning 14 days.".into(),
        };
    }
    let days_elapsed = (span_ms as f64) / 86_400_000.0;
    let delta = (last.1 as i128) - (first.1 as i128);
    let per_day = ((delta as f64) / days_elapsed).round() as i64;
    if per_day <= 0 {
        return CareSpaceForecast {
            days_until_full: None,
            bytes_per_day: Some(per_day),
            grew_note: Some("Measured usage stayed steady or decreased over the last two weeks.".into()),
            estimate_label: "Estimate: drive usage is not currently growing.".into(),
        };
    }
    let days = ((current_free as f64) / (per_day as f64)).floor().clamp(0.0, 9999.0) as u32;
    CareSpaceForecast {
        days_until_full: Some(days),
        bytes_per_day: Some(per_day),
        grew_note: Some(format!(
            "Measured storage grew by about {} MiB/day over {:.0} days.",
            (per_day / (1 << 20)).max(1),
            days_elapsed.round()
        )),
        estimate_label: format!("Estimate: drive may fill in about {days} days at recent growth."),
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
    owner: Weak<Broker>,
    closed: bool,
    worker: bool,
    next: Option<Instant>,
    ticks: Option<(u64, u64)>,
    previous_low: Option<bool>,
    previous_home_low: Option<bool>,
    previous_high: Option<bool>,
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
            let sample = observe(&broker, config);
            let (status, notify_msg, run_auto_release) = {
                let mut state = self.lock();
                // An in-flight system call may complete after a stop or a new configuration.
                if state.status.revision != revision || state.closed {
                    continue;
                }
                let notify_msg = state.record(sample);
                let run_auto_release = notify_msg.is_some();
                if let Some(free) = state.status.history.first().and_then(|r| r.home_free.or(r.free)) {
                    let saved = broker.saved_care_readings();
                    state.status.forecast = Some(forecast_drive_full(&saved, free));
                }
                state.next = Instant::now().checked_add(config.interval());
                (state.status.clone(), notify_msg, run_auto_release)
            };
            if run_auto_release {
                broker.maybe_auto_release_caches();
            }
            if let Some(summary) = notify_msg {
                broker.shell.care_notify(summary);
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
        self.0.schedule(&mut state);
    }

    pub(crate) fn status(&self) -> CareMonitorStatus {
        self.0.lock().status.clone()
    }

    pub(crate) fn check_now(&self, broker: &Broker) -> CareMonitorStatus {
        let config = self.0.lock().status.settings;
        let sample = observe(broker, config);
        let status = {
            let mut state = self.0.lock();
            let _ = state.record(sample);
            if let Some(free) = state.status.history.first().and_then(|r| r.home_free.or(r.free)) {
                let saved = broker.saved_care_readings();
                state.status.forecast = Some(forecast_drive_full(&saved, free));
            }
            state.status.clone()
        };
        broker.shell.emit(Event::CareMonitor(Box::new(status.clone())));
        status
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
            state.status.error = failed;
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
    home_free: Option<u64>,
    ticks: Option<(u64, u64)>,
    free_memory_mib: Option<u64>,
    on_battery: Option<bool>,
    reason: &'static str,
}

fn observe(broker: &Broker, config: CareMonitorSettings) -> Sample {
    let mut sample = Sample {
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        free: None,
        home_free: None,
        ticks: None,
        free_memory_mib: None,
        on_battery: None,
        reason: "checked",
    };
    if config.quiet && !matches!(hour(), Some(7..=21)) {
        sample.reason = "quiet";
    } else if broker.busy() != 0 {
        sample.reason = "work";
    } else {
        // The tray reuses this scheduled observation. It never requests its own sample.
        let computer = ff_jobs::profile::Computer::now();
        sample.on_battery = super::power(&computer);
        if config.mains_only && sample.on_battery != Some(false) {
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
                sample.home_free = ff_export::disk::free(&home).filter(|n| *n <= super::MAX_BYTES);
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
    /// Record one sample and return an optional generic notification message
    /// (at most one per weekly check, never containing personal names or paths).
    fn record(&mut self, sample: Sample) -> Option<&'static str> {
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
        let cpu = self.ticks.zip(sample.ticks).and_then(|(a, b)| load(a, b));
        self.ticks = sample.ticks;
        let threshold = u64::from(config.minimum_gib) * GIB;
        let low = (config.minimum_gib > 0)
            .then(|| sample.free.map(|n| n < threshold))
            .flatten();
        let home_low = (config.minimum_gib > 0)
            .then(|| sample.home_free.map(|n| n < threshold))
            .flatten();
        let high = (config.cpu_percent > 0)
            .then(|| cpu.map(|n| n >= config.cpu_percent))
            .flatten();
        self.status.low_space = sustained(self.status.low_space, &mut self.previous_low, low) || sample.free == Some(0);
        let next_home_low = sustained(
            self.status.home_low_space == Some(true),
            &mut self.previous_home_low,
            home_low,
        ) || sample.home_free == Some(0);
        self.status.home_low_space = next_home_low.then_some(true);
        self.status.high_cpu = sustained(self.status.high_cpu, &mut self.previous_high, high);
        self.status.history.truncate(HISTORY - 1);
        self.status.history.insert(
            0,
            CareMonitorReading {
                at: sample.at,
                free: sample.free,
                home_free: sample.home_free,
                cpu,
                free_memory_mib: sample.free_memory_mib,
                on_battery: sample.on_battery,
                reason: sample.reason.into(),
            },
        );
        self.status.revision += 1;

        // Weekly check notification: at most one generic message per 7-day period when not deferred.
        if config.weekly_on() && sample.reason == "checked" {
            let due = self
                .status
                .last_weekly_at
                .is_none_or(|prev| sample.at.saturating_sub(prev) >= WEEK_MS);
            if due {
                self.status.last_weekly_at = Some(sample.at);
                if self.status.low_space || self.status.home_low_space == Some(true) {
                    return Some("Computer Care noticed low drive space. Open QuireHut to review.");
                }
                return Some("Computer Care finished its weekly check. Open QuireHut to review.");
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(at: u64, free: Option<u64>, ticks: Option<(u64, u64)>) -> Sample {
        Sample {
            at,
            free,
            home_free: None,
            ticks,
            free_memory_mib: None,
            on_battery: None,
            reason: "checked",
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

    #[test]
    fn weekly_checks_send_at_most_one_generic_notification_per_week_and_monitor_home_drive() {
        let mut state = State::default();
        state.status.settings.enabled = true;
        state.status.settings.weekly = Some(true);
        state.status.settings.minimum_gib = 5;

        // Deferred during work/quiet/power sends NO notification.
        let mut deferred = sample(WEEK_MS, None, None);
        deferred.reason = "work";
        assert!(state.record(deferred).is_none());

        // First real check in week 1 sends exactly one generic notification.
        let mut s1 = sample(WEEK_MS + 60_000, Some(10 * GIB), None);
        s1.home_free = Some(2 * GIB);
        let msg1 = state.record(s1);
        assert!(msg1.is_some());
        let text = msg1.unwrap();
        assert!(!text.contains('/') && !text.contains('\\'));

        // Subsequent checks within the same week send NO second notification,
        // and consecutive low home-drive readings raise home_low_space.
        let mut s2 = sample(WEEK_MS + 120_000, Some(10 * GIB), None);
        s2.home_free = Some(2 * GIB);
        assert!(state.record(s2).is_none());
        assert_eq!(state.status.home_low_space, Some(true));

        // Next week (7+ days later) sends one new notification.
        let mut s3 = sample(WEEK_MS * 2 + 120_000, Some(10 * GIB), None);
        s3.home_free = Some(2 * GIB);
        assert!(state.record(s3).is_some());
    }

    #[test]
    fn drive_full_estimate_requires_four_readings_over_fourteen_days_and_labels_as_estimate() {
        let day = 86_400_000u64;
        // Fewer than 4 readings -> no estimate.
        let few = forecast_drive_full(&[(0, 10 * GIB), (7 * day, 15 * GIB), (15 * day, 20 * GIB)], 50 * GIB);
        assert!(few.days_until_full.is_none());

        // 4 readings over less than 14 days -> no estimate.
        let short = forecast_drive_full(
            &[
                (0, 10 * GIB),
                (3 * day, 12 * GIB),
                (6 * day, 14 * GIB),
                (10 * day, 16 * GIB),
            ],
            50 * GIB,
        );
        assert!(short.days_until_full.is_none());

        // 4 readings over 15 days growing 1 GiB/day with 30 GiB free -> ~30 days estimate.
        let ok = forecast_drive_full(
            &[
                (0, 10 * GIB),
                (5 * day, 15 * GIB),
                (10 * day, 20 * GIB),
                (15 * day, 25 * GIB),
            ],
            30 * GIB,
        );
        assert_eq!(ok.days_until_full, Some(30));
        assert!(ok.estimate_label.to_ascii_lowercase().contains("estimate"));
        assert!(ok.grew_note.is_some());
    }
}
