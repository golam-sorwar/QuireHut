//! Independent, live checks. Only the test process and aggregate OS counters
//! are queried here. No background workloads, app names or user documents.
use super::*;

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn mach_absolute_time() -> u64;
    static mach_task_self_: libc::mach_port_t;
}

#[cfg(target_os = "linux")]
#[test]
fn linux_self_cpu_ticks_match_posix_process_accounting() {
    fn ticks() -> u64 {
        let mut t = std::mem::MaybeUninit::<libc::tms>::uninit();
        // SAFETY: t is writable for exactly one tms. Do not read on failure.
        assert_ne!(unsafe { libc::times(t.as_mut_ptr()) }, -1);
        // SAFETY: times succeeded. Exclude child CPU time on both sides.
        let t = unsafe { t.assume_init() };
        u64::try_from(t.tms_utime + t.tms_stime).unwrap()
    }
    let before = ticks();
    let data = std::fs::read_to_string("/proc/self/stat").unwrap();
    let own = linux_stat(&data, std::process::id(), 1).unwrap();
    let after = ticks();
    // Bound the reading by adjacent native observations. Allow one tick
    // of rounding in each counter even on an otherwise idle machine.
    assert!(own.time + 2 >= before && own.time <= after + 2);
    // SAFETY: getppid has no arguments.
    assert_eq!(own.parent, unsafe { libc::getppid() } as u32);
}

#[cfg(target_os = "macos")]
#[test]
fn darwin_processor_capacity_matches_independent_clocks_and_core_count() {
    let mut cores = 0u32;
    let mut len = std::mem::size_of_val(&cores);
    // SAFETY: the name is NUL terminated. This reads one u32, with no write request.
    let status = unsafe {
        libc::sysctlbyname(
            c"hw.logicalcpu".as_ptr(),
            (&raw mut cores).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    assert_eq!(status, 0);
    assert_eq!(len, std::mem::size_of_val(&cores));
    assert_eq!(logical_cores(), Some(cores));
    // Nest clocks to avoid a dependence on the scheduler or actual wakeup time.
    let outer = Instant::now();
    // SAFETY: mach_absolute_time takes no pointers.
    let start = unsafe { mach_absolute_time() };
    let inner = Instant::now();
    std::thread::sleep(Duration::from_millis(12));
    let shortest = inner.elapsed();
    // SAFETY: mach_absolute_time takes no pointers.
    let stop = unsafe { mach_absolute_time() };
    let longest = outer.elapsed();
    let measured = (stop - start) as f64 * f64::from(cores);
    let rounding = 2.0 * f64::from(cores);
    assert!(capacity(shortest).unwrap() <= measured + rounding);
    assert!(capacity(longest).unwrap() + rounding >= measured);
}

#[cfg(target_os = "macos")]
fn native_memory() -> Option<u64> {
    // TASK_VM_INFO revision 1 ends at phys_footprint. The preceding fields
    // occupy eighteen 64-bit slots, including the two adjacent 32-bit fields.
    let mut info = [0u64; 64];
    let mut count = 128u32;
    // SAFETY: request our own task, with eight-byte aligned storage for 128
    // 32-bit Mach words. Only inspect the field after checking the returned count.
    let result = unsafe { libc::task_info(mach_task_self_, 22, info.as_mut_ptr().cast(), &mut count) };
    assert_eq!(result, libc::KERN_SUCCESS);
    assert!(count >= 38);
    Some(info[18])
}

#[cfg(target_os = "linux")]
fn native_memory() -> Option<u64> {
    // Parse the independent /proc/self alias by column, without sharing
    // production's line parser or per-PID lookup.
    let text = std::fs::read_to_string("/proc/self/smaps_rollup").ok()?;
    let line = text
        .lines()
        .find(|line| line.split_ascii_whitespace().next() == Some("Pss:"))?;
    let mut value = line.split_ascii_whitespace().skip(1);
    let kib = value.next()?.parse::<u64>().ok()?;
    assert_eq!(value.next(), Some("kB"));
    kib.checked_mul(1024)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn own_memory_matches_native_accounting_within_ten_percent() {
    let pid = std::process::id();
    #[cfg(target_os = "linux")]
    let own = linux_stat(&std::fs::read_to_string("/proc/self/stat").unwrap(), pid, 1).unwrap();
    #[cfg(target_os = "macos")]
    let own = {
        // SAFETY: proc_bsdinfo is an integer record. Request exactly its size
        // for the test process and require a complete reply before using it.
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of_val(&info) as i32;
        // SAFETY: PROC_PIDTBSDINFO matches the writable record and size above.
        let n = unsafe { libc::proc_pidinfo(pid as i32, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
        assert_eq!(n, size);
        Reading {
            pid,
            parent: 0,
            name: String::new(),
            start: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
            time: 0,
            memory: None,
        }
    };
    let mut snapshot = Snapshot {
        items: vec![own],
        ..Default::default()
    };
    // Another parallel test may allocate between reads. Bracket the measurement
    // and repeat only when both reference samples disagree by more than 10%.
    for _ in 0..4 {
        let before = native_memory();
        memory::measure(&mut snapshot);
        let after = native_memory();
        let measured = snapshot.items[0].memory;
        let (Some(a), Some(b)) = (before, after) else {
            // Kernels without PSS must never fall back to double-counting RSS.
            assert!(measured.is_none());
            return;
        };
        if a.abs_diff(b) > a / 10 {
            continue;
        }
        let value = measured.expect("native memory reading");
        let (low, high) = (a.min(b), a.max(b));
        assert!(value > 0 && value >= low - low / 10 && value <= high + high / 10);
        return;
    }
    panic!("native reference changed too quickly for a stable comparison")
}

#[cfg(windows)]
#[test]
fn windows_capacity_and_aggregate_ticks_match_native_processor_accounting() {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{
            SystemInformation::{GetNativeSystemInfo, SYSTEM_INFO},
            Threading::{GetActiveProcessorGroupCount, GetSystemTimes},
        },
    };
    // SAFETY: no arguments or buffers. Windows reports one group per GetSystemTimes call.
    if unsafe { GetActiveProcessorGroupCount() } != 1 {
        assert!(super::super::cpu::counters().is_none());
        return;
    }
    let mut info = SYSTEM_INFO::default();
    // SAFETY: output points to one writable native SYSTEM_INFO.
    unsafe { GetNativeSystemInfo(&mut info) };
    assert_eq!(logical_cores(), Some(info.dwNumberOfProcessors));
    assert_eq!(
        capacity(Duration::from_secs(1)),
        Some(10_000_000.0 * f64::from(info.dwNumberOfProcessors))
    );
    fn reference() -> (u64, u64) {
        let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
        // SAFETY: three independent, writable FILETIME buffers.
        assert_ne!(unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) }, 0);
        let raw = |t: FILETIME| u64::from(t.dwHighDateTime) * 4_294_967_296 + u64::from(t.dwLowDateTime);
        // Kernel time already includes idle. Use the system counters as bounds.
        let total = raw(kernel) + raw(user);
        ((total - raw(idle)) / 10_000, total / 10_000)
    }
    let before = reference();
    let (busy, total) = super::super::cpu::counters().unwrap();
    let after = reference();
    assert!(busy >= before.0 && busy <= after.0);
    assert!(total >= before.1 && total <= after.1);
}

#[cfg(windows)]
#[test]
fn windows_self_uses_private_resident_pages_when_extended_counters_are_missing() {
    use windows_sys::Win32::System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        SystemInformation::{GetNativeSystemInfo, SYSTEM_INFO},
        Threading::GetCurrentProcess,
    };
    let pid = std::process::id();
    // Simulate older systems, including an API success with an untouched EX2 field.
    let readings = [
        memory::private_bytes(pid, false, 0, 0),
        memory::private_bytes(pid, true, usize::MAX, 4096),
        memory::private_bytes(pid, true, 0, 4096),
        capture().items.into_iter().find(|row| row.pid == pid).unwrap().memory,
    ];
    let mut info = SYSTEM_INFO::default();
    let mut bounds = PROCESS_MEMORY_COUNTERS::default();
    let len = std::mem::size_of_val(&bounds) as u32;
    // SAFETY: the current-process pseudo-handle needs no close. Both initialized
    // output structures are writable, and the base counter size is exact.
    unsafe {
        GetNativeSystemInfo(&mut info);
        assert_ne!(K32GetProcessMemoryInfo(GetCurrentProcess(), &mut bounds, len), 0);
    }
    for value in readings {
        let bytes = value.expect("current process private working set");
        assert!(bytes > 0 && bytes <= bounds.PeakWorkingSetSize as u64);
        assert_eq!(bytes % u64::from(info.dwPageSize), 0);
    }
    // No additional access to other processes and no synthetic zero.
    assert_eq!(memory::private_bytes(0, true, 0, 4096), None);
    assert_eq!(memory::private_bytes(0, false, 4096, 4096), None);
    assert_eq!(memory::private_bytes(0, true, 8192, 4096), None);
    assert_eq!(memory::private_bytes(0, true, 4096, 8192), Some(4096));
}
