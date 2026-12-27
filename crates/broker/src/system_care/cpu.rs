//! Cumulative busy and total processor ticks. Only a difference between two readings gives a load.

#[cfg(target_os = "macos")]
pub(super) fn counters() -> Option<(u64, u64)> {
    unsafe extern "C" {
        fn mach_host_self() -> libc::host_t;
        static mach_task_self_: libc::mach_port_t;
        fn mach_port_deallocate(task: libc::mach_port_t, name: libc::mach_port_t) -> libc::kern_return_t;
    }
    const STATES: usize = libc::CPU_STATE_MAX as usize;
    let mut processors = 0;
    let mut words = 0;
    let mut list: libc::processor_info_array_t = std::ptr::null_mut();
    // Ask for every processor. The sum for the whole computer (host_statistics) is limited to a few
    // readings a second for all programs together. After that it repeats old numbers without an error.
    // SAFETY: the three outputs are writable. Release our host send right even on error.
    let result = unsafe {
        let host = mach_host_self();
        let result = libc::host_processor_info(
            host,
            libc::PROCESSOR_CPU_LOAD_INFO,
            &mut processors,
            &mut list,
            &mut words,
        );
        mach_port_deallocate(mach_task_self_, host);
        result
    };
    if result != libc::KERN_SUCCESS || list.is_null() {
        return None;
    }
    // SAFETY: on success the kernel gives us its own array of this many words, which we release once.
    let ticks = unsafe {
        let ticks = std::slice::from_raw_parts(list.cast::<u32>(), words as usize).to_vec();
        libc::vm_deallocate(mach_task_self_, list as usize, words as usize * size_of::<u32>());
        ticks
    };
    if processors == 0 || ticks.len() != processors as usize * STATES {
        return None;
    }
    let total = ticks.iter().copied().map(u64::from).sum::<u64>();
    let idle = ticks.as_chunks::<STATES>().0.iter();
    let idle = idle.map(|one| u64::from(one[libc::CPU_STATE_IDLE as usize]));
    Some((total - idle.sum::<u64>(), total))
}

#[cfg(windows)]
pub(super) fn counters() -> Option<(u64, u64)> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetActiveProcessorGroupCount, GetSystemTimes},
    };
    let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
    // SAFETY: each output has separate writable storage. A single group must cover the whole computer.
    if unsafe { GetActiveProcessorGroupCount() != 1 || GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 } {
        return None;
    }
    let ticks = |v: FILETIME| (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime);
    // Kernel time includes idle time. Milliseconds keep even long uptimes exact on the page.
    windows_ticks(ticks(idle), ticks(kernel), ticks(user))
}

#[cfg(any(windows, test))]
fn windows_ticks(idle: u64, kernel: u64, user: u64) -> Option<(u64, u64)> {
    // Dividing busy and idle separately can lose a millisecond and make the
    // total jump when two fractions cross the threshold together.
    let total = kernel.checked_add(user)?;
    let busy = kernel.checked_sub(idle)?.checked_add(user)?;
    Some((busy / 10_000, total / 10_000))
}

#[cfg(target_os = "linux")]
pub(super) fn counters() -> Option<(u64, u64)> {
    use std::io::{BufRead, BufReader, Read};
    let mut line = String::new();
    let file = std::fs::File::open("/proc/stat").ok()?;
    BufReader::new(file.take(512)).read_line(&mut line).ok()?;
    linux_ticks(line.strip_suffix('\n')?)
}

#[cfg(any(target_os = "linux", test))]
fn linux_ticks(line: &str) -> Option<(u64, u64)> {
    let mut fields = line.split_ascii_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    // User and nice already include guest ticks. Idle and I/O wait count as time without work.
    let mut ticks = [0_u64; 8];
    for tick in &mut ticks {
        *tick = fields.next()?.parse().ok()?;
    }
    let total = ticks.into_iter().try_fold(0_u64, u64::checked_add)?;
    Some((total - ticks[3] - ticks[4], total))
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
pub(super) fn counters() -> Option<(u64, u64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    // macOS repeats old sums when programs ask often. Two equal readings would leave the
    // whole computer without a figure.
    #[cfg(target_os = "macos")]
    #[test]
    fn processor_time_moves_on_however_often_programs_ask() {
        let read = || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            counters().unwrap()
        };
        let mut before = read();
        for _ in 0..30 {
            let after = read();
            assert!(after.1 > before.1 && after.0 >= before.0, "{before:?} {after:?}");
            before = after;
        }
    }

    #[test]
    fn windows_converts_total_time_only_after_accounting_for_idle() {
        assert_eq!(windows_ticks(6_500, 9_500, 500), Some((0, 1)));
        assert_eq!(windows_ticks(7_500, 19_500, 500), Some((1, 2)));
        assert_eq!(windows_ticks(99, 98, 1), None);
        assert_eq!(windows_ticks(0, u64::MAX, 1), None);
    }

    #[test]
    fn aggregate_ticks_exclude_idle_and_wait_and_count_guests_only_once() {
        assert_eq!(linux_ticks("cpu  10 2 3 60 15 1 4 5 7 1"), Some((25, 100)));
        assert_eq!(linux_ticks("cpu0 10 2 3 60 15 1 4 5"), None);
        assert_eq!(linux_ticks("cpu 1 2 3 4"), None);
        assert_eq!(linux_ticks("cpu 18446744073709551615 1 0 0 0 0 0 0"), None);
    }
}
