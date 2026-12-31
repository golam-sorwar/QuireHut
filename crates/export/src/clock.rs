//! Dates of files as the clock on the wall shows them. A ZIP file stores them that way, without a time zone.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Year, month, day, hour, minute and second.
pub(crate) type Wall = [u16; 6];

#[cfg(unix)]
pub(crate) fn wall(t: SystemTime) -> Option<Wall> {
    let secs = libc::time_t::try_from(t.duration_since(UNIX_EPOCH).ok()?.as_secs()).ok()?;
    // SAFETY: a tm holds only numbers and a pointer that localtime_r sets, and both arguments live here.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&secs, &mut tm).is_null() {
            return None;
        }
        tm
    };
    let small = |n: libc::c_int| u16::try_from(n).ok();
    Some([
        small(tm.tm_year.checked_add(1900)?)?,
        small(tm.tm_mon + 1)?,
        small(tm.tm_mday)?,
        small(tm.tm_hour)?,
        small(tm.tm_min)?,
        small(tm.tm_sec)?,
    ])
}

#[cfg(unix)]
pub(crate) fn from_wall([year, month, day, hour, minute, second]: Wall) -> Option<SystemTime> {
    // SAFETY: as above; mktime reads and corrects this value only.
    let secs = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = libc::c_int::from(year) - 1900;
        tm.tm_mon = libc::c_int::from(month) - 1;
        tm.tm_mday = day.into();
        tm.tm_hour = hour.into();
        tm.tm_min = minute.into();
        tm.tm_sec = second.into();
        // The system knows whether summer time was in force on that day.
        tm.tm_isdst = -1;
        libc::mktime(&mut tm)
    };
    since_1970(u64::try_from(secs).ok()?)
}

/// Seconds between 1601, where Windows starts to count, and 1970.
#[cfg(windows)]
const EPOCH: u64 = 11_644_473_600;

#[cfg(windows)]
pub(crate) fn wall(t: SystemTime) -> Option<Wall> {
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    };
    let ticks = t
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs()
        .checked_add(EPOCH)?
        .checked_mul(10_000_000)?;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: these structures hold only numbers, and every pointer is to a value here or absent.
    let local = unsafe {
        let mut utc: SYSTEMTIME = std::mem::zeroed();
        let mut local: SYSTEMTIME = std::mem::zeroed();
        if FileTimeToSystemTime(&file, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
        {
            return None;
        }
        local
    };
    Some([
        local.wYear,
        local.wMonth,
        local.wDay,
        local.wHour,
        local.wMinute,
        local.wSecond,
    ])
}

#[cfg(windows)]
pub(crate) fn from_wall([year, month, day, hour, minute, second]: Wall) -> Option<SystemTime> {
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime},
    };
    let local = SYSTEMTIME {
        wYear: year,
        wMonth: month,
        wDayOfWeek: 0,
        wDay: day,
        wHour: hour,
        wMinute: minute,
        wSecond: second,
        wMilliseconds: 0,
    };
    // SAFETY: as above.
    let file = unsafe {
        let mut utc: SYSTEMTIME = std::mem::zeroed();
        let mut file: FILETIME = std::mem::zeroed();
        if TzSpecificLocalTimeToSystemTime(std::ptr::null(), &local, &mut utc) == 0
            || SystemTimeToFileTime(&utc, &mut file) == 0
        {
            return None;
        }
        file
    };
    let ticks = u64::from(file.dwHighDateTime) << 32 | u64::from(file.dwLowDateTime);
    since_1970((ticks / 10_000_000).checked_sub(EPOCH)?)
}

pub(crate) fn since_1970(secs: u64) -> Option<SystemTime> {
    UNIX_EPOCH.checked_add(Duration::from_secs(secs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_read_from_the_wall_clock_is_the_same_moment() {
        // In winter and in summer, so that a zone with summer time is right on both.
        for secs in [1_000_000_000, 1_705_314_600, 1_721_000_000] {
            let t = since_1970(secs).unwrap();
            assert_eq!(from_wall(wall(t).unwrap()), Some(t));
        }
    }
}
