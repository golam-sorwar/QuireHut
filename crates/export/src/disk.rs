//! Free space, asked for before work that would need it.
use ff_core::{FfError, Result};
use std::path::Path;

const MIB: u64 = 1 << 20;

/// Bytes this person may still write in a folder. `None` where the system doesn't tell.
pub fn free(dir: &Path) -> Option<u64> {
    space(dir).map(|(free, _)| free)
}

/// Bytes available to the caller and the volume capacity reported to that account.
/// Their difference can include reserved space, shared volumes and quota limits.
#[cfg(unix)]
pub fn space(dir: &Path) -> Option<(u64, u64)> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let p = CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: the path ends with a zero byte, and the structure is plain data that the call fills.
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        // The types of the fields differ between systems.
        #[allow(clippy::unnecessary_cast)]
        (libc::statvfs(p.as_ptr(), &mut s) == 0).then(|| {
            (
                (s.f_bavail as u64).saturating_mul(s.f_frsize as u64),
                (s.f_blocks as u64).saturating_mul(s.f_frsize as u64),
            )
        })
    }
}
#[cfg(windows)]
pub fn space(dir: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    let p: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let (mut n, mut total) = (0u64, 0u64);
    // SAFETY: the path ends with a zero, and the number outlives the call.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            p.as_ptr(),
            &mut n,
            &mut total,
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some((n, total))
}

/// Refuses work that can't fit. Some drives of a network report nothing free, so those are left to the write itself.
pub fn room(dir: &Path, needed: u64, scratch: bool) -> Result<()> {
    match free(dir) {
        Some(n) if n < needed && n > 0 => Err(FfError::LowSpace {
            needed_mib: needed.div_ceil(MIB),
            free_mib: n / MIB,
            scratch,
        }),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn work_that_cannot_fit_is_refused_before_it_starts() {
        let d = std::env::temp_dir();
        assert!(space(&d).is_some_and(|(available, total)| total > 0 && available <= total));
        assert!(free(&d).is_some() && free(Path::new("/no/such/place")).is_none());
        assert!(room(&d, 1, true).is_ok());
        assert!(matches!(
            room(&d, 1 << 60, true),
            Err(FfError::LowSpace { scratch: true, .. })
        ));
    }
}
