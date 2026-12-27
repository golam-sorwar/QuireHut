//! Match the platform's memory measure. Never add resident sets that include
//! the same shared pages, or infer memory pressure from unused bytes.
use super::Snapshot;

#[cfg(target_os = "macos")]
pub(super) fn measure(snapshot: &mut Snapshot) {
    for row in &mut snapshot.items {
        row.memory = footprint(row);
    }
}

#[cfg(target_os = "macos")]
fn footprint(row: &super::Reading) -> Option<u64> {
    let pid = row.pid as i32;
    // SAFETY: both C records contain integers only. The V0 flavor takes the
    // address of a complete rusage_info_v0, despite libproc's opaque typedef.
    let mut usage: libc::rusage_info_v0 = unsafe { std::mem::zeroed() };
    // SAFETY: usage stays writable for the entire call and matches RUSAGE_INFO_V0.
    if unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V0, (&raw mut usage).cast()) } != 0 {
        return None;
    }
    // SAFETY: proc_bsdinfo is an integer record. Revalidate process identity
    // before attributing the footprint to this process name.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let len = std::mem::size_of_val(&info) as i32;
    // SAFETY: PROC_PIDTBSDINFO writes the given byte count into the matching record.
    if unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), len) } != len {
        return None;
    }
    let start = info
        .pbi_start_tvsec
        .checked_mul(1_000_000)?
        .checked_add(info.pbi_start_tvusec)?;
    (info.pbi_pid == row.pid && start == row.start).then_some(usage.ri_phys_footprint)
}

#[cfg(target_os = "macos")]
pub(super) fn low() -> Option<bool> {
    let mut level = 0i32;
    let mut size = std::mem::size_of_val(&level);
    // SAFETY: constant NUL-terminated sysctl, writable integer with exact byte
    // count and no input value. The public notification masks are 1, 2 and 4.
    let status = unsafe {
        libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr(),
            (&raw mut level).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 || size != std::mem::size_of_val(&level) {
        return None;
    }
    match level {
        1 => Some(false),
        2 | 4 => Some(true),
        _ => None,
    }
}

#[cfg(windows)]
pub(super) fn measure(_: &mut Snapshot) {
    // Collected with the query-only handle used to read CPU time.
}

#[cfg(windows)]
pub(super) fn low() -> Option<bool> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Memory::{
            CreateMemoryResourceNotification, LowMemoryResourceNotification, QueryMemoryResourceNotification,
        },
    };
    // SAFETY: create a read-only OS state query, pass a writable BOOL and
    // close the successful handle exactly once on this thread.
    unsafe {
        let handle = CreateMemoryResourceNotification(LowMemoryResourceNotification);
        if handle.is_null() {
            return None;
        }
        let mut flag = 0;
        let ok = QueryMemoryResourceNotification(handle, &mut flag);
        CloseHandle(handle);
        (ok != 0).then_some(flag != 0)
    }
}

#[cfg(any(test, target_os = "linux"))]
fn proportional(text: &str) -> Option<u64> {
    let kb = text
        .lines()
        .find_map(|s| s.strip_prefix("Pss:"))?
        .trim()
        .strip_suffix(" kB")?
        .trim()
        .parse::<u64>()
        .ok()?;
    kb.checked_mul(1024)
}

#[cfg(target_os = "linux")]
fn small(path: &std::path::Path) -> Option<String> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(4096)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

#[cfg(target_os = "linux")]
pub(super) fn measure(snapshot: &mut Snapshot) {
    // smaps_rollup is kernel accounting, never a process's address space or
    // arguments. Keep CPU observations available even when PSS is expensive.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(220);
    for row in &mut snapshot.items {
        row.memory = None;
        if std::time::Instant::now() >= deadline {
            continue;
        }
        let root = std::path::PathBuf::from(format!("/proc/{}", row.pid));
        let Some(text) = small(&root.join("smaps_rollup")) else {
            continue;
        };
        let same = small(&root.join("stat"))
            .and_then(|line| super::linux_stat(&line, row.pid, 1))
            .is_some_and(|check| check.start == row.start && check.name == row.name);
        if same {
            row.memory = proportional(&text)
        }
    }
}

#[cfg(target_os = "linux")]
pub(super) fn low() -> Option<bool> {
    let text = small(std::path::Path::new("/proc/pressure/memory"))?;
    let full = text.lines().find_map(|line| line.strip_prefix("full "))?;
    let stall = full
        .split_ascii_whitespace()
        .find_map(|part| part.strip_prefix("avg10="))?
        .parse::<f64>()
        .ok()?;
    // Only the kernel's full memory-stall signal counts, never low free RAM.
    (0.0..=100.0).contains(&stall).then_some(stall > 0.)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proportional_memory_never_uses_resident_or_swap_values() {
        assert_eq!(
            proportional("Rss: 900 kB\nPss:       156 kB\nSwapPss: 4 kB"),
            Some(156 * 1024)
        );
        for text in ["Rss: 500 kB", "SwapPss: 2 kB", "Pss: -1 kB", "Pss: 4 MB"] {
            assert_eq!(proportional(text), None);
        }
    }
}
