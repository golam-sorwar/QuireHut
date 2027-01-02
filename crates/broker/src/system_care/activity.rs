//! Two explicit, bounded observations. Never inspect arguments, environment or open documents.
use super::cleanup::CareProgram;
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

mod memory;
mod quit;
pub(crate) use quit::quit_app;

// A ceiling on work for an untrusted, rapidly changing process table. Never a display limit.
const MAX_PROCESSES: usize = 16384;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareActivity {
    observed_at: u64,
    elapsed_ms: u64,
    partial: bool,
    entries: Vec<CareProcess>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    total_cpu_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    system_cpu_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    process_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    skipped: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    changed: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    memory_missing: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    limited: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    cores: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    memory_pressure: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    host: Option<CareProcess>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    thermal_pressure: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    io_stall_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    memory_stall_percent: Option<f64>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
struct CareProcess {
    name: String,
    instances: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    parent: Option<String>,
    memory_bytes: Option<u64>,
    cpu_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    quit_token: Option<String>,
    /// The app was asked to close normally and is still open.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    quit_asked: Option<bool>,
}

// The start marker prevents assigning CPU use to a process that reused a PID.
#[derive(Clone)]
struct Reading {
    pid: u32,
    parent: u32,
    start: u64,
    name: String,
    time: u64,
    memory: Option<u64>,
}

#[derive(Default)]
struct Snapshot {
    items: Vec<Reading>,
    partial: bool,
    skipped: usize,
    /// Even one missing name invalidates an action, not necessarily a CPU estimate.
    unidentified: bool,
    /// Names known to the system but not safe to display or lacking a measured start time.
    /// They can still veto cleanup. Never send them to the page.
    unmeasured: Vec<String>,
}

impl Snapshot {
    fn incomplete(&self) -> bool {
        self.partial || self.unidentified || self.items.is_empty()
    }

    fn record(&mut self, item: Option<Reading>) {
        if let Some(item) = item {
            if !super::apps::displayable(&item.name) {
                self.skip(Some(item.name));
                return;
            }
            self.items.push(item);
        } else {
            self.skip(None);
        }
    }

    fn skip(&mut self, name: Option<String>) {
        self.skipped += 1;
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            self.unmeasured.push(name);
        } else {
            self.unidentified = true;
        }
    }
}

/// A name that ends with `*` stands for all names with that start.
fn running_in(running: &Snapshot, names: &[&str]) -> bool {
    running.incomplete()
        || running
            .items
            .iter()
            .map(|r| &r.name)
            .chain(&running.unmeasured)
            .any(|name| {
                let name = name.to_ascii_lowercase();
                let name = name.strip_suffix(".exe").unwrap_or(&name);
                names.iter().any(|own| match own.strip_suffix('*') {
                    Some(start) => name.starts_with(start),
                    None => *own == name,
                })
            })
}

/// Process names can veto a cache move, never authorise one. Refuse when a
/// matching process is found or any live process could not be identified.
pub(super) fn may_be_running(names: &[&str]) -> bool {
    running_in(&listed(&[]), names)
}

/// Each process with its start, so a number that is used again counts as another process.
pub(super) type Processes = HashSet<(u32, u64)>;

/// What the process list says about a tool that installs packages or builds projects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ToolActivity {
    Closed,
    /// Only programs that can run the tool are open.
    /// The list can't say what such a process does, and its command line is not read.
    Shared(HashMap<CareProgram, Processes>),
    /// The tool itself runs, or the list could not be read.
    Open,
}

pub(super) fn tool_activity(own: &[&str], shared: &[CareProgram]) -> ToolActivity {
    let now = listed(shared);
    if now.incomplete() {
        return ToolActivity::Open;
    }
    let mut found = HashMap::<_, Processes>::new();
    let measured = now.items.iter().map(|p| (&p.name, Some((p.pid, p.start))));
    for (name, instance) in measured.chain(now.unmeasured.iter().map(|name| (name, None))) {
        let name = name.to_ascii_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        // Linux shows the title that a tool gives itself, such as `npm install`.
        if own.contains(&name.split(' ').next().unwrap_or(name)) {
            return ToolActivity::Open;
        }
        if let Some(program) = shared.iter().find(|program| program.names().contains(&name)) {
            let Some(instance) = instance else {
                return ToolActivity::Open;
            };
            found.entry(*program).or_default().insert(instance);
        }
    }
    if found.is_empty() {
        ToolActivity::Closed
    } else {
        ToolActivity::Shared(found)
    }
}

/// Made-up programs for tests in another process. The application never sets them.
static MADE_UP: std::sync::Mutex<Option<Vec<String>>> = std::sync::Mutex::new(None);

/// Let the checks before a cache moves see only these programs, whatever is open on the computer.
#[doc(hidden)]
pub fn pretend_programs(names: &[&str]) {
    let names = names.iter().map(|name| (*name).to_owned()).collect();
    *MADE_UP.lock().unwrap_or_else(|e| e.into_inner()) = Some(names);
}

#[cfg(test)]
thread_local! {
    static TEST_PROGRAMS: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

/// The same for one test, because tests of this crate run side by side.
#[cfg(test)]
pub(super) fn set_test_programs(names: &[&str]) {
    let list = names.iter().map(|name| (*name).to_owned()).collect();
    TEST_PROGRAMS.with(|slot| *slot.borrow_mut() = Some(list));
}

fn listed(shared: &[CareProgram]) -> Snapshot {
    #[cfg(test)]
    if let Some(names) = TEST_PROGRAMS.with(|list| list.borrow().clone()) {
        return made_up(&names);
    }
    let names = MADE_UP.lock().unwrap_or_else(|e| e.into_inner()).clone();
    #[cfg(windows)]
    let capture = || process_snapshot(Some(shared));
    #[cfg(not(windows))]
    let _ = shared;
    names.map_or_else(capture, |names| made_up(&names))
}

/// The place in the list stands for the process, so one more of a name is a new process.
fn made_up(names: &[String]) -> Snapshot {
    let mut all = Snapshot::default();
    for (name, pid) in names.iter().map(String::as_str).chain(["unrelated-program"]).zip(1..) {
        all.record(Some(Reading {
            pid,
            parent: 1,
            start: 1,
            name: name.into(),
            time: 0,
            memory: None,
        }));
    }
    all
}

fn combine(first: Snapshot, last: Snapshot, elapsed: Duration, capacity: Option<f64>) -> CareActivity {
    let limited = first.partial || last.partial;
    let mut changed = 0;
    let mut memory_missing = 0;
    let capacity = capacity.filter(|n| n.is_finite() && *n > 0. && elapsed < Duration::from_secs(3));
    let before: HashMap<_, _> = first.items.into_iter().map(|p| (p.pid, p)).collect();
    let mut groups = HashMap::new();
    let mut host = None;
    let after: HashMap<_, _> = last.items.iter().map(|p| (p.pid, (p.start, p.name.as_str()))).collect();
    let mut counts = HashMap::new();
    for item in &last.items {
        *counts.entry(item.name.as_str()).or_insert(0usize) += 1;
    }
    for p in &last.items {
        let ticks = before
            .get(&p.pid)
            .filter(|old| old.start == p.start && old.name == p.name)
            .and_then(|old| p.time.checked_sub(old.time));
        changed += usize::from(ticks.is_none());
        memory_missing += usize::from(p.memory.is_none());
        // A parent is a launch relationship only. Never assign a helper when the parent changed,
        // started after the child, or when same-name processes have different parents.
        let parent = before
            .get(&p.pid)
            .filter(|child| ticks.is_some() && child.parent == p.parent && p.parent > 1)
            .and_then(|_| before.get(&p.parent))
            .filter(|parent| {
                parent.start <= p.start
                    && parent.name != p.name
                    && counts.get(parent.name.as_str()) == Some(&1)
                    && after.get(&p.parent) == Some(&(parent.start, parent.name.as_str()))
            })
            .map(|parent| parent.name.clone());
        if p.pid == std::process::id() {
            host = Some(CareProcess {
                name: p.name.clone(),
                instances: 1,
                parent: None,
                cpu_percent: percent(ticks.zip(capacity).map(|(ticks, total)| 100. * ticks as f64 / total)),
                memory_bytes: p.memory.filter(|n| *n <= super::MAX_BYTES),
                quit_token: None,
                quit_asked: None,
            });
        }
        let row = groups.entry(p.name.clone()).or_insert_with(|| CareProcess {
            parent: parent.clone(),
            name: p.name.clone(),
            instances: 0,
            cpu_percent: Some(0.),
            memory_bytes: Some(0),
            quit_token: None,
            quit_asked: None,
        });
        if row.parent != parent {
            row.parent = None;
        }
        row.instances += 1;
        row.cpu_percent = row
            .cpu_percent
            .zip(ticks)
            .zip(capacity)
            .map(|((current, ticks), total)| current + 100. * ticks as f64 / total);
        row.memory_bytes = row
            .memory_bytes
            .zip(p.memory)
            .and_then(|(total, bytes)| total.checked_add(bytes))
            .filter(|n| *n <= super::MAX_BYTES);
    }
    let mut entries: Vec<_> = groups.into_values().collect();
    for entry in &mut entries {
        entry.cpu_percent = entry.cpu_percent.filter(|n| (0.0..=100.0).contains(n));
    }
    entries.sort_by(|a, b| {
        b.cpu_percent
            .partial_cmp(&a.cpu_percent)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.memory_bytes.cmp(&a.memory_bytes))
            .then(a.name.cmp(&b.name))
    });
    // A name that disappeared between snapshots or an unavailable memory
    // counter is not a gap in whole-computer CPU coverage. Keep the veto for
    // cache operations strict and report even minor misses separately below.
    let count = last.items.len();
    let missed = changed + last.skipped;
    let partial = limited || count == 0 || capacity.is_none() || (missed > 0 && missed * 10 > count + last.skipped);
    CareActivity {
        total_cpu_percent: None,
        system_cpu_percent: None,
        process_count: Some(count),
        skipped: Some(last.skipped),
        changed: Some(changed),
        memory_missing: Some(memory_missing),
        limited: Some(limited),
        cores: None,
        memory_pressure: None,
        observed_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        elapsed_ms: elapsed.as_millis() as u64,
        partial,
        entries,
        host,
        thermal_pressure: None,
        io_stall_percent: None,
        memory_stall_percent: None,
    }
}

fn percent(value: Option<f64>) -> Option<f64> {
    value
        .filter(|n| (0.0..=100.0).contains(n))
        .map(|n| (n * 10.).round() / 10.)
}

// Linux PSI reports the share of the last ten seconds when at least one task was stalled.
#[cfg(any(test, target_os = "linux"))]
fn stalled(text: &str) -> Option<f64> {
    let line = text.lines().find_map(|s| s.strip_prefix("some "))?;
    let value = line.split_ascii_whitespace().find_map(|f| f.strip_prefix("avg10="))?;
    percent(value.parse().ok())
}

#[cfg(target_os = "linux")]
fn pressure(file: &str) -> Option<f64> {
    use std::io::Read;
    let mut data = String::new();
    std::fs::File::open(file)
        .ok()?
        .take(1024)
        .read_to_string(&mut data)
        .ok()?;
    stalled(&data)
}

pub(crate) fn sample() -> CareActivity {
    static RUNNING: Mutex<()> = Mutex::new(());
    measure(&RUNNING, Duration::from_millis(450))
}

/// Driven only by a visible Speed room. Each interval ends on its own, even
/// when the client goes away. A manual check does not cancel the longer read.
pub(crate) fn sample_window() -> CareActivity {
    static RUNNING: Mutex<()> = Mutex::new(());
    measure(&RUNNING, Duration::from_secs(2))
}

fn reconcile(report: &mut CareActivity, busy: u64, total: u64) {
    if total == 0 || busy > total {
        return;
    }
    let whole = 100. * busy as f64 / total as f64;
    let attributed: f64 = report.entries.iter().filter_map(|row| row.cpu_percent).sum();
    report.total_cpu_percent = Some(whole);
    // System ticks also include other accounts and processes without a matched
    // start time. Counters can update at different instants. Never invent a
    // negative residual or silently scale an app to force an exact match.
    report.system_cpu_percent = (whole >= attributed).then_some(whole - attributed);
}

fn measure(running: &Mutex<()>, interval: Duration) -> CareActivity {
    let Ok(_guard) = running.try_lock() else {
        return combine(Snapshot::default(), Snapshot::default(), Duration::ZERO, None);
    };
    let start = Instant::now();
    let before = super::cpu::counters();
    let first = capture();
    std::thread::sleep(interval);
    let elapsed = start.elapsed();
    let delta = before
        .zip(super::cpu::counters())
        .and_then(|(a, b)| Some((b.0.checked_sub(a.0)?, b.1.checked_sub(a.1)?)));
    #[cfg(target_os = "linux")]
    let capacity = delta.map(|(_, total)| total as f64);
    #[cfg(not(target_os = "linux"))]
    let capacity = capacity(elapsed);
    let mut last = capture();
    memory::measure(&mut last);
    let offers = quit::offers(&last);
    let mut report = combine(first, last, elapsed, capacity);
    offers.attach(&mut report.entries);
    if let Some((busy, total)) = delta.filter(|_| elapsed < Duration::from_secs(3)) {
        reconcile(&mut report, busy, total);
    }
    report.cores = logical_cores();
    report.thermal_pressure = super::device::thermal_pressure();
    report.memory_pressure = memory::low();
    #[cfg(target_os = "linux")]
    {
        report.io_stall_percent = pressure("/proc/pressure/io");
        report.memory_stall_percent = pressure("/proc/pressure/memory");
    }
    report
}

fn logical_cores() -> Option<u32> {
    #[cfg(unix)]
    // SAFETY: sysconf takes a constant selector and no pointers.
    let count = u32::try_from(unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) }).ok()?;
    #[cfg(windows)]
    // SAFETY: ALL_PROCESSOR_GROUPS, no caller-allocated storage.
    let count = unsafe { windows_sys::Win32::System::Threading::GetActiveProcessorCount(u16::MAX) };
    (count > 0).then_some(count)
}

#[cfg(target_os = "macos")]
fn capacity(elapsed: Duration) -> Option<f64> {
    #[repr(C)]
    struct Timebase {
        numer: u32,
        denom: u32,
    }
    unsafe extern "C" {
        fn mach_timebase_info(info: *mut Timebase) -> i32;
    }
    let mut ratio = Timebase { numer: 0, denom: 0 };
    // SAFETY: the OS writes one timebase. Process counters use Mach absolute units.
    let count = unsafe {
        if mach_timebase_info(&raw mut ratio) != 0 || ratio.numer == 0 {
            return None;
        }
        libc::sysconf(libc::_SC_NPROCESSORS_ONLN)
    };
    Some(elapsed.as_nanos() as f64 * count as f64 * f64::from(ratio.denom) / f64::from(ratio.numer))
}

#[cfg(target_os = "macos")]
fn capture() -> Snapshot {
    use std::{
        ffi::CStr,
        mem::{size_of, size_of_val},
    };
    let mut out = Snapshot::default();
    let mut ids = vec![0i32; MAX_PROCESSES];
    // SAFETY: PROC_UID_ONLY (4) lists the current user's process IDs in a byte-bounded array.
    let uid = unsafe { libc::geteuid() };
    let bytes = unsafe { libc::proc_listpids(4, uid, ids.as_mut_ptr().cast(), size_of_val(ids.as_slice()) as i32) };
    out.partial = bytes <= 0
        || bytes as usize >= size_of_val(ids.as_slice())
        || !(bytes as usize).is_multiple_of(size_of::<i32>());
    for pid in ids.into_iter().take(bytes.max(0) as usize / size_of::<i32>()) {
        // SAFETY: taskallinfo is a C structure of integers. Require both the full
        // result size and a matching owner again, since list membership can change.
        let mut info: libc::proc_taskallinfo = unsafe { std::mem::zeroed() };
        let size = size_of_val(&info) as i32;
        let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTASKALLINFO, 0, (&raw mut info).cast(), size) };
        if n == 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
            out.skipped += 1;
            continue;
        }
        out.record((|| {
            let b = info.pbsd;
            if n != size || b.pbi_uid != uid || b.pbi_pid != pid as u32 {
                return None;
            }
            let name = CStr::from_bytes_until_nul(&b.pbi_name.map(|c| c as u8))
                .ok()?
                .to_str()
                .ok()?
                .to_owned();
            let t = info.ptinfo;
            Some(Reading {
                pid: b.pbi_pid,
                parent: b.pbi_ppid,
                name,
                start: b
                    .pbi_start_tvsec
                    .checked_mul(1_000_000)?
                    .checked_add(b.pbi_start_tvusec)?,
                time: t.pti_total_system.checked_add(t.pti_total_user)?,
                memory: Some(t.pti_resident_size),
            })
        })());
    }
    out
}

#[cfg(any(target_os = "linux", test))]
fn linux_stat(data: &str, pid: u32, page_size: u64) -> Option<Reading> {
    // comm can contain spaces and parentheses. The remaining fields start at field 3.
    let (header, tail) = data.rsplit_once(") ")?;
    let (id, name) = header.split_once(" (")?;
    if id.parse::<u32>().ok()? != pid {
        return None;
    }
    let mut fields = tail.split_ascii_whitespace();
    let parent = fields.nth(1)?.parse().ok()?;
    let user = fields.nth(9)?.parse::<u64>().ok()?;
    let time = user.checked_add(fields.next()?.parse::<u64>().ok()?)?;
    let start = fields.nth(6)?.parse::<u64>().ok()?;
    let pages = fields.nth(1)?.parse::<u64>().ok()?;
    Some(Reading {
        pid,
        parent,
        name: name.into(),
        start,
        time,
        memory: pages.checked_mul(page_size),
    })
}

#[cfg(target_os = "linux")]
fn capture() -> Snapshot {
    use std::{fs, io::Read, os::unix::fs::MetadataExt};
    let mut out = Snapshot::default();
    // SAFETY: both queries take no pointers.
    let (uid, page) = unsafe { (libc::geteuid(), libc::sysconf(libc::_SC_PAGESIZE)) };
    let Ok(entries) = fs::read_dir("/proc") else {
        out.partial = true;
        return out;
    };
    let mut inspected = 0;
    for entry in entries {
        let Ok(entry) = entry else {
            out.partial = true;
            continue;
        };
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        inspected += 1;
        if inspected > MAX_PROCESSES {
            out.partial = true;
            break;
        }
        let read = || -> std::io::Result<Option<String>> {
            let file = fs::File::open(format!("/proc/{pid}/stat"))?;
            if file.metadata()?.uid() != uid {
                return Ok(None);
            }
            let mut line = String::new();
            file.take(4096).read_to_string(&mut line)?;
            Ok(Some(line))
        };
        match read() {
            Ok(Some(line)) => out.record(u64::try_from(page).ok().and_then(|page| linux_stat(&line, pid, page))),
            Ok(None) => {}
            // A process can exit between enumeration and reading its stat file.
            Err(e) if matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ESRCH)) => out.skipped += 1,
            Err(_) => out.skip(None),
        }
    }
    out
}

#[cfg(windows)]
fn capacity(elapsed: Duration) -> Option<f64> {
    // SAFETY: ALL_PROCESSOR_GROUPS, no caller-allocated storage.
    Some(
        elapsed.as_secs_f64()
            * 10_000_000.
            * f64::from(unsafe { windows_sys::Win32::System::Threading::GetActiveProcessorCount(u16::MAX) }),
    )
}

#[cfg(windows)]
fn capture() -> Snapshot {
    process_snapshot(None)
}

#[cfg(windows)]
fn process_snapshot(shared: Option<&[CareProgram]>) -> Snapshot {
    use std::mem::size_of;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, GetLastError, ERROR_NO_MORE_FILES, FILETIME, INVALID_HANDLE_VALUE},
        System::{
            Diagnostics::ToolHelp::*,
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        },
    };
    let mut out = Snapshot::default();
    let mut session = 0;
    // SAFETY: all structures are writable for the requested sizes. The snapshot
    // and each successfully opened query handle are closed once, before parsing.
    unsafe {
        if ProcessIdToSessionId(std::process::id(), &mut session) == 0 {
            out.partial = true;
            return out;
        }
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            out.partial = true;
            return out;
        }
        let mut info = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snapshot, &mut info);
        out.partial = ok == 0;
        let mut seen = 0;
        while ok != 0 {
            seen += 1;
            if seen > MAX_PROCESSES {
                out.partial = true;
                break;
            }
            let pid = info.th32ProcessID;
            let mut id = 0;
            // The snapshot still names a protected process when its counters cannot be read.
            let name = || String::from_utf16(&info.szExeFile[..info.szExeFile.iter().position(|v| *v == 0)?]).ok();
            if ProcessIdToSessionId(pid, &mut id) == 0 {
                out.skip(name());
            } else if id == session {
                let reading = (|| {
                    // Cleanup needs a fresh list, but only shared tools need start times.
                    // Keep our own process as evidence that the census succeeded.
                    if let Some(programs) = shared {
                        let lower = name()?.to_ascii_lowercase();
                        let exe = lower.strip_suffix(".exe").unwrap_or(&lower);
                        if pid != std::process::id() && !programs.iter().any(|p| p.names().contains(&exe)) {
                            return None;
                        }
                    }
                    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                    if handle.is_null() {
                        return None;
                    }
                    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
                    let timed = GetProcessTimes(handle, &mut start, &mut end, &mut kernel, &mut user) != 0;
                    let len = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
                    let mut m = PROCESS_MEMORY_COUNTERS_EX2 {
                        PrivateWorkingSetSize: usize::MAX,
                        cb: len,
                        ..Default::default()
                    };
                    // SAFETY: EX2 begins with the requested base structure. Older systems may
                    // leave the extended field untouched. Do not substitute resident memory.
                    let reported = shared.is_none() && K32GetProcessMemoryInfo(handle, (&raw mut m).cast(), len) != 0;
                    CloseHandle(handle);
                    let memory = if shared.is_none() {
                        memory::private_bytes(pid, reported, m.PrivateWorkingSetSize, m.WorkingSetSize)
                    } else {
                        None
                    };
                    if !timed {
                        return None;
                    }
                    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
                    Some(Reading {
                        pid,
                        parent: info.th32ParentProcessID,
                        name: name()?,
                        start: ticks(start),
                        time: ticks(kernel).checked_add(ticks(user))?,
                        memory,
                    })
                })();
                if reading.is_some() {
                    out.record(reading);
                } else {
                    out.skip(name());
                }
            }
            ok = Process32NextW(snapshot, &mut info);
            if ok == 0 && GetLastError() != ERROR_NO_MORE_FILES {
                out.partial = true;
            }
        }
        CloseHandle(snapshot);
    }
    out
}

#[cfg(test)]
mod native_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_host_can_measure_this_process_without_reading_command_lines() {
        let pid = std::process::id();
        let data = capture();
        let current = data
            .items
            .iter()
            .find(|p| p.pid == pid)
            .expect("current test executable");
        assert!(current.memory.is_some_and(|n| n > 0));
        assert!(super::super::apps::displayable(&current.name));
        let result = sample();
        assert!(!result.entries.is_empty() && result.entries.len() <= MAX_PROCESSES);
        assert_eq!(
            result.process_count,
            Some(result.entries.iter().map(|p| p.instances as usize).sum())
        );
        assert!(result.entries.iter().any(|entry| entry.cpu_percent.is_some()));
    }

    fn row(pid: u32, start: u64, time: u64) -> Reading {
        Reading {
            pid,
            parent: 0,
            start,
            name: "Editor".into(),
            time,
            memory: Some(1024),
        }
    }
    fn snapshot(items: Vec<Reading>) -> Snapshot {
        Snapshot {
            items,
            ..Default::default()
        }
    }
    #[test]
    fn host_measurement_excludes_other_processes_using_the_same_label() {
        let pid = std::process::id();
        let other = pid.wrapping_add(1);
        let sample = combine(
            snapshot(vec![row(pid, 5, 0), row(other, 3, 7)]),
            snapshot(vec![row(pid, 5, 4), row(other, 3, 12)]),
            Duration::from_secs(1),
            Some(100.),
        );
        assert_eq!(sample.host.as_ref().unwrap().cpu_percent, Some(4.));
        assert_eq!(sample.entries[0].cpu_percent, Some(9.));
        assert!(serde_json::to_value(sample).unwrap()["host"].get("pid").is_none());
    }
    #[test]
    fn only_a_stable_parent_is_shown_for_an_entire_group() {
        let group = |start, parent| {
            snapshot(vec![
                Reading {
                    name: "Studio".into(),
                    ..row(20, start, 1)
                },
                Reading {
                    parent: 20,
                    ..row(21, 3, 2)
                },
                Reading {
                    parent,
                    ..row(22, 4, 3)
                },
            ])
        };
        let label = |start, parent| {
            combine(group(1, 20), group(start, parent), Duration::from_secs(1), Some(100.))
                .entries
                .into_iter()
                .find(|r| r.name == "Editor")
                .unwrap()
                .parent
        };
        assert_eq!(label(1, 20).as_deref(), Some("Studio"));
        assert!(label(1, 23).is_none());
        assert!(label(2, 20).is_none());
        let mut duplicate = group(1, 20);
        duplicate.items.push(Reading {
            name: "Studio".into(),
            ..row(23, 2, 1)
        });
        let report = combine(group(1, 20), duplicate, Duration::from_secs(1), Some(100.));
        assert!(report.entries.iter().all(|r| r.parent.is_none()));
    }
    #[test]
    fn linux_stall_readings_require_the_requested_window_and_valid_percentage() {
        assert_eq!(stalled("some avg10=3.10 avg60=2.30\nfull avg10=1.00"), Some(3.1));
        for line in [
            "full avg10=9",
            "some avg10=NaN",
            "some avg60=50",
            "some avg10=-0.1",
            "some avg10=110",
        ] {
            assert_eq!(stalled(line), None);
        }
    }
    #[test]
    fn cpu_groups_keep_process_identity_and_show_new_instances_as_unknown() {
        let previous = || snapshot(vec![row(2, 7, 5), row(3, 8, 7)]);
        let read = |start| {
            combine(
                previous(),
                snapshot(vec![row(2, 7, 20), row(3, start, 12)]),
                Duration::from_secs(1),
                Some(100.),
            )
        };
        let report = read(8);
        assert_eq!(report.entries.len(), 1);
        assert_eq!(report.entries[0].memory_bytes, Some(2048));
        assert_eq!(report.entries[0].cpu_percent, Some(20.));
        assert!(read(9).entries[0].cpu_percent.is_none());
        assert!(read(9).partial);
    }
    #[test]
    fn linux_names_can_contain_parentheses_without_shifting_memory_or_time() {
        let item = linux_stat(
            "22 (Edit (copy)) R 1 1 1 1 1 1 1 1 1 1 50 6 1 1 1 1 1 1 100 9000 2",
            22,
            4096,
        )
        .unwrap();
        assert_eq!(
            (item.name.as_str(), item.start, item.time, item.memory),
            ("Edit (copy)", 100, 56, Some(8192))
        );
    }
    #[test]
    fn process_labels_never_expose_paths_or_arguments_and_the_review_is_bounded() {
        let mut group = Snapshot::default();
        for n in 0..60 {
            let mut item = row(n, 1, 1);
            item.name = format!("App {n}");
            group.record(Some(item));
        }
        group.record(Some(Reading {
            name: "/home/file".into(),
            ..row(60, 1, 1)
        }));
        assert_eq!(group.items.len(), 60);
        let report = combine(Snapshot::default(), group, Duration::ZERO, None);
        assert!(report.partial);
        assert_eq!(report.entries.len(), 60);
        assert_eq!(report.skipped, Some(1));
    }

    #[test]
    fn four_hundred_processes_are_measured_before_display_limits() {
        let make = |time| {
            let mut s = Snapshot::default();
            for pid in 1..=400 {
                let name = match pid {
                    1..=40 => "Browser Helper".into(),
                    41 => "Browser".into(),
                    _ => format!("Application {pid}"),
                };
                s.record(Some(Reading {
                    name,
                    parent: if pid <= 40 { 41 } else { 0 },
                    ..row(pid, if pid == 41 { 1 } else { 2 }, time)
                }));
            }
            s.record(None);
            s
        };
        let mut sample = combine(make(0), make(1), Duration::from_secs(2), Some(1000.));
        reconcile(&mut sample, 45, 100);
        assert_eq!(sample.process_count, Some(400));
        assert_eq!(sample.skipped, Some(1));
        assert_eq!(sample.entries.len(), 361);
        let helper = &sample.entries[0];
        assert_eq!(helper.instances, 40);
        assert_eq!(helper.name, "Browser Helper");
        assert_eq!(helper.parent.as_deref(), Some("Browser"));
        assert_eq!(helper.memory_bytes, Some(40 * 1024));
        assert!((helper.cpu_percent.unwrap() - 4.).abs() < 0.00001);
        assert_eq!(sample.entries.iter().map(|row| row.instances).sum::<u32>(), 400);
        assert!(!sample.partial);
        assert_eq!(sample.total_cpu_percent, Some(45.));
        assert!((sample.system_cpu_percent.unwrap() - 5.).abs() < 0.00001);
        reconcile(&mut sample, 1, 100);
        assert!(sample.system_cpu_percent.is_none());
    }

    #[test]
    fn unrelated_skipped_or_oddly_named_processes_do_not_block_editor_cleanup() {
        let editor = ["code", "code helper", "visual studio code", "electron"];
        let mut snap = Snapshot::default();
        snap.record(Some(Reading {
            name: "Finder".into(),
            ..row(10, 1, 1)
        }));
        // A known name without performance counters still identifies the program.
        snap.skip(Some("Unrelated.exe".into()));
        snap.record(Some(Reading {
            name: "tmux: server".into(),
            ..row(11, 1, 1)
        }));
        snap.record(Some(Reading {
            name: "/usr/bin/helper".into(),
            ..row(12, 1, 1)
        }));
        assert_eq!(snap.skipped, 3);
        assert!(!running_in(&snap, &editor));
        assert!(running_in(&snap, &["unrelated"]));

        // Still refuse when the editor itself is running (case-insensitive and .exe).
        snap.record(Some(Reading {
            name: "Code.exe".into(),
            ..row(13, 1, 1)
        }));
        assert!(running_in(&snap, &editor));

        // Still refuse when the whole process list failed or returned nothing.
        let partial = Snapshot {
            items: vec![row(10, 1, 1)],
            partial: true,
            ..Default::default()
        };
        assert!(running_in(&partial, &editor));
        assert!(running_in(&Snapshot::default(), &editor));

        // Live check: the current process is detected, while an absent name is not blocked.
        let own = capture()
            .items
            .into_iter()
            .find(|p| p.pid == std::process::id())
            .expect("current test executable")
            .name
            .to_ascii_lowercase();
        let own = own.strip_suffix(".exe").unwrap_or(&own);
        assert!(may_be_running(&[own]));
        assert!(!may_be_running(&["quirehut-absent-editor-fixture"]));
    }

    #[test]
    fn one_unidentified_process_cannot_establish_that_an_app_is_closed() {
        let mut snap = made_up(&[]);
        let browsers = ["chrome", "firefox*"];
        assert!(!running_in(&snap, &browsers));
        snap.skip(Some("Chrome.exe".into()));
        assert!(running_in(&snap, &browsers));
        assert!(!running_in(&snap, &["code"]));
        snap.record(None);
        assert!(running_in(&snap, &["code"]));
        set_test_programs(&[""]);
        assert!(may_be_running(&browsers));
        assert_eq!(tool_activity(&["cargo"], &[]), ToolActivity::Open);
    }
}
