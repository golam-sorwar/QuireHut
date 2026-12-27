//! Two explicit, bounded observations. Never inspect arguments, environment or open documents.
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const MAX_PROCESSES: usize = 2048;
const ROWS: usize = 48;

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
}

impl Snapshot {
    fn record(&mut self, item: Option<Reading>) {
        if let Some(item) = item.filter(|p| super::apps::displayable(&p.name)) {
            self.items.push(item);
        } else {
            self.partial = true;
        }
    }
}

/// Process names can veto a cache move, never authorise one. A missing
/// reading leaves editor-generated caches alone.
pub(super) fn may_be_running(names: &[&str]) -> bool {
    let running = capture();
    running.partial
        || running.items.is_empty()
        || running.items.iter().any(|r| {
            let name = r.name.to_ascii_lowercase();
            let name = name.strip_suffix(".exe").unwrap_or(&name);
            names.contains(&name)
        })
}

fn combine(first: Snapshot, last: Snapshot, elapsed: Duration, capacity: Option<f64>) -> CareActivity {
    let mut partial = first.partial || last.partial || last.items.is_empty();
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
            });
        }
        let row = groups.entry(p.name.clone()).or_insert_with(|| CareProcess {
            parent: parent.clone(),
            name: p.name.clone(),
            instances: 0,
            cpu_percent: Some(0.),
            memory_bytes: Some(0),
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
        entry.cpu_percent = percent(entry.cpu_percent);
        partial |= entry.memory_bytes.is_none() || entry.cpu_percent.is_none();
    }
    entries.sort_by(|a, b| {
        b.cpu_percent
            .partial_cmp(&a.cpu_percent)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.memory_bytes.cmp(&a.memory_bytes))
            .then(a.name.cmp(&b.name))
    });
    if entries.len() > ROWS {
        // Preserve large idle apps as well as a busy foreground group.
        entries[ROWS / 2..].sort_by_key(|row| std::cmp::Reverse(row.memory_bytes));
        entries.truncate(ROWS);
        partial = true;
    }
    CareActivity {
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
    let Ok(_guard) = RUNNING.try_lock() else {
        return combine(Snapshot::default(), Snapshot::default(), Duration::ZERO, None);
    };
    let start = Instant::now();
    #[cfg(target_os = "linux")]
    let before = super::cpu::counters();
    let first = capture();
    std::thread::sleep(Duration::from_millis(450));
    let elapsed = start.elapsed();
    #[cfg(target_os = "linux")]
    let capacity = before
        .zip(super::cpu::counters())
        .and_then(|(a, b)| b.1.checked_sub(a.1))
        .map(|n| n as f64);
    #[cfg(not(target_os = "linux"))]
    let capacity = capacity(elapsed);
    let mut report = combine(first, capture(), elapsed, capacity);
    report.thermal_pressure = super::device::thermal_pressure();
    #[cfg(target_os = "linux")]
    {
        report.io_stall_percent = pressure("/proc/pressure/io");
        report.memory_stall_percent = pressure("/proc/pressure/memory");
    }
    report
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
    let mut ids = [0i32; MAX_PROCESSES];
    // SAFETY: PROC_UID_ONLY (4) lists the current user's process IDs in a byte-bounded array.
    let uid = unsafe { libc::geteuid() };
    let bytes = unsafe { libc::proc_listpids(4, uid, ids.as_mut_ptr().cast(), size_of_val(&ids) as i32) };
    out.partial = bytes <= 0 || bytes as usize >= size_of_val(&ids);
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
            out.partial = true;
            continue;
        };
        if !file.metadata().is_ok_and(|m| m.uid() == uid) {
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
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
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
        let mut seen = 0;
        while ok != 0 {
            seen += 1;
            if seen > MAX_PROCESSES {
                out.partial = true;
                break;
            }
            let pid = info.th32ProcessID;
            let mut id = 0;
            if ProcessIdToSessionId(pid, &mut id) != 0 && id == session {
                out.record((|| {
                    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                    if handle.is_null() {
                        return None;
                    }
                    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
                    let timed = GetProcessTimes(handle, &mut start, &mut end, &mut kernel, &mut user) != 0;
                    let len = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                    let mut m = PROCESS_MEMORY_COUNTERS {
                        cb: len,
                        ..Default::default()
                    };
                    let memory = (K32GetProcessMemoryInfo(handle, &mut m, len) != 0).then_some(m.WorkingSetSize as u64);
                    CloseHandle(handle);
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
        assert!(!result.entries.is_empty() && result.entries.len() <= ROWS);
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
        Snapshot { items, partial: false }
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
        assert_eq!(report.entries.len(), ROWS);
    }
}
