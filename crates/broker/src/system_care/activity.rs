//! Two explicit, bounded observations. Never inspect arguments, environment or open documents.
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

mod memory;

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
}

#[derive(Clone)]
struct QuitTarget {
    pid: u32,
    start: u64,
    name: String,
}

static QUIT_TARGETS: std::sync::LazyLock<Mutex<HashMap<String, QuitTarget>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn can_quit_process(pid: u32, name: &str) -> bool {
    if pid <= 1 || pid == std::process::id() {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    let base = lower.strip_suffix(".exe").unwrap_or(&lower);
    if base.is_empty() || base.contains("quirehut") || base.contains("foliofern") || base == "ff-worker" {
        return false;
    }
    !matches!(
        base,
        "launchd"
            | "kernel_task"
            | "windowserver"
            | "loginwindow"
            | "finder"
            | "dock"
            | "systemuiserver"
            | "cfprefsd"
            | "mds"
            | "mds_stores"
            | "systemd"
            | "init"
            | "dbus-daemon"
            | "xorg"
            | "xwayland"
            | "gnome-shell"
            | "kwin_wayland"
            | "kwin_x11"
            | "explorer"
            | "csrss"
            | "smss"
            | "wininit"
            | "winlogon"
            | "services"
            | "lsass"
            | "svchost"
            | "dwm"
            | "system"
            | "registry"
    )
}

/// Ask a user-owned app to quit normally (`force = false`) or force quit (`force = true`).
/// Verifies PID + start time + user ownership immediately before sending any signal.
pub(crate) fn quit_app(token: &str, force: bool) -> ff_core::Result<bool> {
    let target = QUIT_TARGETS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(token)
        .cloned()
        .ok_or_else(|| ff_core::FfError::invalid("refresh running apps before quitting"))?;
    if !can_quit_process(target.pid, &target.name) {
        return Err(ff_core::FfError::invalid("this process cannot be closed from QuireHut"));
    }
    // Recheck live process table for exact PID + start time + name (blocks PID reuse!).
    let live = capture();
    let still_same = live
        .items
        .iter()
        .any(|p| p.pid == target.pid && p.start == target.start && p.name == target.name);
    if !still_same {
        return Err(ff_core::FfError::InputChanged);
    }
    #[cfg(unix)]
    {
        let sig = if force { libc::SIGKILL } else { libc::SIGTERM };
        // SAFETY: target.pid was verified as owned by current user with matching start time.
        let rc = unsafe { libc::kill(target.pid as libc::pid_t, sig) };
        if rc == 0 {
            Ok(true)
        } else {
            Err(ff_core::FfError::invalid("could not close the app"))
        }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE},
        };
        if force {
            // SAFETY: opens verified user PID for termination only after explicit force quit.
            let handle = unsafe { OpenProcess(PROCESS_TERMINATE, 0, target.pid) };
            if handle.is_null() {
                return Err(ff_core::FfError::invalid("could not close the app"));
            }
            // SAFETY: valid process handle.
            let ok = unsafe { TerminateProcess(handle, 1) } != 0;
            // SAFETY: balances OpenProcess.
            unsafe { CloseHandle(handle) };
            if ok {
                Ok(true)
            } else {
                Err(ff_core::FfError::invalid("could not close the app"))
            }
        } else {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
            };
            struct Ctx {
                pid: u32,
                sent: bool,
            }
            unsafe extern "system" fn cb(hwnd: windows_sys::Win32::Foundation::HWND, lparam: isize) -> i32 {
                // SAFETY: lparam points to Ctx for the duration of EnumWindows.
                let ctx = unsafe { &mut *(lparam as *mut Ctx) };
                let mut wpid = 0u32;
                // SAFETY: retrieves owner PID of hwnd.
                unsafe { GetWindowThreadProcessId(hwnd, &raw mut wpid) };
                if wpid == ctx.pid {
                    // SAFETY: posts polite WM_CLOSE to the app's window.
                    unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
                    ctx.sent = true;
                }
                1
            }
            let mut ctx = Ctx {
                pid: target.pid,
                sent: false,
            };
            // SAFETY: EnumWindows invokes cb synchronously with pointer to ctx.
            unsafe { EnumWindows(Some(cb), (&raw mut ctx) as isize) };
            Ok(ctx.sent)
        }
    }
}

// The start marker prevents assigning CPU use to a process that reused a PID.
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
}

impl Snapshot {
    fn record(&mut self, item: Option<Reading>) {
        if let Some(item) = item.filter(|p| super::apps::displayable(&p.name)) {
            self.items.push(item);
        } else {
            self.skipped += 1;
        }
    }
}

fn running_in(running: &Snapshot, names: &[&str]) -> bool {
    running.partial
        || running.items.is_empty()
        || running.items.iter().any(|r| {
            let name = r.name.to_ascii_lowercase();
            let name = name.strip_suffix(".exe").unwrap_or(&name);
            names.contains(&name)
        })
}

/// Process names can veto a cache move, never authorise one. Refuse when a
/// matching process is found or the whole process list failed, not when an
/// unrelated process exited or had an undisplayable name.
pub(super) fn may_be_running(names: &[&str]) -> bool {
    running_in(&capture(), names)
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
            });
        }
        let row = groups.entry(p.name.clone()).or_insert_with(|| {
            let quit_token = can_quit_process(p.pid, &p.name).then(|| {
                let tok = ff_jobs::id();
                let mut map = QUIT_TARGETS.lock().unwrap_or_else(|e| e.into_inner());
                if map.len() > 2048 {
                    map.clear();
                }
                map.insert(
                    tok.clone(),
                    QuitTarget {
                        pid: p.pid,
                        start: p.start,
                        name: p.name.clone(),
                    },
                );
                tok
            });
            CareProcess {
                parent: parent.clone(),
                name: p.name.clone(),
                instances: 0,
                cpu_percent: Some(0.),
                memory_bytes: Some(0),
                quit_token,
            }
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
    let mut report = combine(first, last, elapsed, capacity);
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
    out.partial = bytes <= 0 || bytes as usize >= size_of_val(ids.as_slice());
    for pid in ids.into_iter().take(bytes.max(0) as usize / size_of::<i32>()) {
        out.record((|| {
            // SAFETY: taskallinfo is a C structure of integers. Require both the full
            // result size and a matching owner again, since list membership can change.
            let mut info: libc::proc_taskallinfo = unsafe { std::mem::zeroed() };
            let size = size_of_val(&info) as i32;
            let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTASKALLINFO, 0, (&raw mut info).cast(), size) };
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
        let Ok(file) = fs::File::open(format!("/proc/{pid}/stat")) else {
            out.skipped += 1;
            continue;
        };
        let Ok(meta) = file.metadata() else {
            out.skipped += 1;
            continue;
        };
        if meta.uid() != uid {
            continue;
        }
        let mut line = String::new();
        out.record(
            file.take(4096)
                .read_to_string(&mut line)
                .ok()
                .and_then(|_| linux_stat(&line, pid, u64::try_from(page).ok()?)),
        );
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
    use std::mem::size_of;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE},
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
            if ProcessIdToSessionId(pid, &mut id) == 0 {
                out.skipped += 1;
            } else if id == session {
                out.record((|| {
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
                    let reported = K32GetProcessMemoryInfo(handle, (&raw mut m).cast(), len) != 0;
                    CloseHandle(handle);
                    let memory = memory::private_bytes(pid, reported, m.PrivateWorkingSetSize, m.WorkingSetSize);
                    if !timed {
                        return None;
                    }
                    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
                    let name =
                        String::from_utf16(&info.szExeFile[..info.szExeFile.iter().position(|v| *v == 0)?]).ok()?;
                    Some(Reading {
                        pid,
                        parent: info.th32ParentProcessID,
                        name,
                        start: ticks(start),
                        time: ticks(kernel).checked_add(ticks(user))?,
                        memory,
                    })
                })());
            }
            ok = Process32NextW(snapshot, &mut info);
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
        // Unreadable process and oddly named unrelated processes increment `skipped`.
        snap.record(None);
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

        // Still refuse when the editor itself is running (case-insensitive and .exe).
        let mut with_editor = Snapshot {
            items: snap
                .items
                .iter()
                .map(|r| Reading {
                    name: r.name.clone(),
                    ..*r
                })
                .collect(),
            partial: false,
            skipped: snap.skipped,
        };
        with_editor.record(Some(Reading {
            name: "Code.exe".into(),
            ..row(13, 1, 1)
        }));
        assert!(running_in(&with_editor, &editor));

        // Still refuse when the whole process list failed or returned nothing.
        let partial = Snapshot {
            items: vec![row(10, 1, 1)],
            partial: true,
            skipped: 0,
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
    fn quit_blocks_system_processes_and_quirehut_and_rejects_stale_or_reused_pids() {
        assert!(!can_quit_process(0, "kernel_task"));
        assert!(!can_quit_process(1, "launchd"));
        assert!(!can_quit_process(std::process::id(), "MyApp"));
        assert!(!can_quit_process(4242, "QuireHut"));
        assert!(!can_quit_process(4243, "Finder"));
        assert!(!can_quit_process(4244, "WindowServer"));
        assert!(!can_quit_process(4245, "explorer.exe"));
        assert!(!can_quit_process(4246, "svchost.exe"));
        assert!(!can_quit_process(4247, "systemd"));
        assert!(can_quit_process(99999, "ExampleEditor"));

        // Unknown token is rejected.
        assert!(quit_app("nonexistent-token", false).is_err());

        // Stale start time (PID reuse) is rejected even if PID is alive.
        let tok = ff_jobs::id();
        QUIT_TARGETS.lock().unwrap().insert(
            tok.clone(),
            QuitTarget {
                pid: 999_999,
                start: 1,
                name: "ExampleEditor".into(),
            },
        );
        assert!(quit_app(&tok, false).is_err());
    }
}
