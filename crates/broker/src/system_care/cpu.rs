//! Cumulative busy and total processor ticks. Only a difference between two readings gives a load.

#[cfg(target_os = "macos")]
pub(super) fn counters() -> Option<(u64, u64)> {
    unsafe extern "C" {
        fn mach_host_self() -> libc::host_t;
        static mach_task_self_: libc::mach_port_t;
        fn mach_port_deallocate(task: libc::mach_port_t, name: libc::mach_port_t) -> libc::kern_return_t;
    }
    let mut ticks = [0_u32; libc::HOST_CPU_LOAD_INFO_COUNT as usize];
    let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
    // SAFETY: the CPU load reply is an array of natural_t words. Release our host send right even on error.
    let result = unsafe {
        let host = mach_host_self();
        let result = libc::host_statistics(host, libc::HOST_CPU_LOAD_INFO, ticks.as_mut_ptr().cast(), &mut count);
        mach_port_deallocate(mach_task_self_, host);
        result
    };
    if result != libc::KERN_SUCCESS || count != libc::HOST_CPU_LOAD_INFO_COUNT {
        return None;
    }
    let total = ticks.into_iter().map(u64::from).sum::<u64>();
    Some((total - u64::from(ticks[libc::CPU_STATE_IDLE as usize]), total))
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
    let idle = ticks(idle);
    let busy = ticks(kernel).checked_sub(idle)?.checked_add(ticks(user))? / 10_000;
    Some((busy, busy + idle / 10_000))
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

    #[test]
    fn aggregate_ticks_exclude_idle_and_wait_and_count_guests_only_once() {
        assert_eq!(linux_ticks("cpu  10 2 3 60 15 1 4 5 7 1"), Some((25, 100)));
        assert_eq!(linux_ticks("cpu0 10 2 3 60 15 1 4 5"), None);
        assert_eq!(linux_ticks("cpu 1 2 3 4"), None);
        assert_eq!(linux_ticks("cpu 18446744073709551615 1 0 0 0 0 0 0"), None);
    }
}
