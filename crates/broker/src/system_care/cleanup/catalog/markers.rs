//! What the lock files of a browser say. Firefox keeps its lock file after a normal exit, and Chromium
//! leaves its links behind after a crash, so a marker alone does not prove that the browser is open.
//! This only reads. A marker is never made, changed or removed.
use std::{fs, io::ErrorKind, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Marker {
    Free,
    /// The browser that made it is gone. The process list still has to show no program of that browser.
    Left,
    /// Somebody holds it, or nothing proves that it was left behind.
    Held,
}

/// Look at one marker. Only those of a `browser` can count as left behind.
pub(super) fn read(path: &Path, browser: bool) -> Result<Marker, &'static str> {
    match fs::symlink_metadata(path) {
        Ok(_) if browser && left_behind(path)? => Ok(Marker::Left),
        Ok(_) => Ok(Marker::Held),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Marker::Free),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => Err("Not allowed"),
        Err(_) => Err("Missing or unavailable"),
    }
}

#[cfg(unix)]
fn left_behind(path: &Path) -> Result<bool, &'static str> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return Ok(false);
    };
    // Another computer can use a profile on a shared drive, and its processes are not listed here.
    if !super::super::super::insight::local_mount(dir) {
        return Ok(false);
    }
    Ok(match name {
        ".parentlock" | "parent.lock" => unlocked(path)?,
        "lock" => firefox_process(path).is_some_and(gone) && unlocked(&dir.join(".parentlock"))?,
        "SingletonLock" => chromium_process(path).is_some_and(gone),
        // These two say nothing about the process, so they follow the lock that was made with them.
        "SingletonSocket" | "SingletonCookie" => {
            own_link(path).is_some() && chromium_process(&dir.join("SingletonLock")).is_some_and(gone)
        }
        _ => false,
    })
}

/// Ask whether another process holds the lock of Firefox. The question neither takes nor changes it.
#[cfg(unix)]
fn unlocked(path: &Path) -> Result<bool, &'static str> {
    use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && super::ordinary(&m)) {
        return Ok(false);
    }
    let file = match fs::File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::PermissionDenied => return Err("Not allowed"),
        Err(_) => return Ok(false),
    };
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && super::super::move_file::owned_single(&file, &m))
    {
        return Ok(false);
    }
    // SAFETY: flock is a C structure of integers. Zero means the whole file from its start.
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = libc::F_WRLCK as _;
    lock.l_whence = libc::SEEK_SET as _;
    // SAFETY: the file stays open and the structure is writable during the call.
    let asked = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETLK, &raw mut lock) };
    let free: libc::c_short = libc::F_UNLCK as _;
    Ok(asked != -1 && lock.l_type == free)
}

/// The target of a link that this account made.
#[cfg(unix)]
fn own_link(path: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path).ok()?;
    // SAFETY: geteuid has no arguments or preconditions.
    (meta.is_symlink() && meta.nlink() == 1 && meta.uid() == unsafe { libc::geteuid() })
        .then(|| fs::read_link(path).ok())
        .flatten()?
        .into_os_string()
        .into_string()
        .ok()
}

/// The process in `127.0.1.1:+1234`. Without the plus sign Firefox had no file lock to ask about.
#[cfg(unix)]
fn firefox_process(link: &Path) -> Option<i32> {
    let target = own_link(link)?;
    let (address, process) = target.split_once(":+")?;
    address.parse::<std::net::Ipv4Addr>().ok()?;
    number(process)
}

/// The process in `name-of-this-computer-1234`.
#[cfg(unix)]
fn chromium_process(link: &Path) -> Option<i32> {
    let target = own_link(link)?;
    let (host, process) = target.rsplit_once('-')?;
    (!host.is_empty() && host == this_host()?)
        .then(|| number(process))
        .flatten()
}

#[cfg(unix)]
fn number(process: &str) -> Option<i32> {
    process
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| process.parse().ok())
        .flatten()
        .filter(|id| *id > 0)
}

#[cfg(unix)]
fn this_host() -> Option<String> {
    let mut name = [0u8; 256];
    // SAFETY: the buffer is writable for the length that is passed.
    if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } != 0 {
        return None;
    }
    let name = std::ffi::CStr::from_bytes_until_nul(&name).ok()?;
    name.to_str().ok().map(str::to_owned)
}

/// Refusal to inspect a PID is not evidence of exit, even on a system with PID namespaces.
#[cfg(unix)]
fn gone(process: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process is there.
    let asked = unsafe { libc::kill(process, 0) };
    asked != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

/// Firefox opens its file without sharing, and Chromium opens its file for writing. Neither allows
/// a reader that shares only with other readers.
#[cfg(windows)]
fn left_behind(path: &Path) -> Result<bool, &'static str> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
    if !matches!(
        path.file_name().and_then(|n| n.to_str()),
        Some("parent.lock" | "lockfile")
    ) || !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && super::ordinary(&m))
    {
        return Ok(false);
    }
    match fs::File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(file) => Ok(file
            .metadata()
            .is_ok_and(|m| m.is_file() && super::ordinary(&m) && super::super::move_file::owned_single(&file, &m))),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => Err("Not allowed"),
        Err(_) => Ok(false),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_marker_counts_as_left_behind_only_when_everything_about_it_is_known() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().canonicalize().unwrap();
        let (file, link) = (dir.join(".parentlock"), dir.join("lock"));
        // No system gives a process this number.
        let ended = i32::MAX;
        let sign = |target: &str| {
            let _ = fs::remove_file(&link);
            symlink(target, &link).unwrap();
            read(&link, true)
        };
        assert_eq!(read(&link, true), Ok(Marker::Free));
        assert_eq!(
            sign(&format!("127.0.0.1:+{ended}")),
            Ok(Marker::Held),
            "no file to ask about"
        );
        fs::write(&file, b"").unwrap();
        assert_eq!(read(&file, true), Ok(Marker::Left));
        assert_eq!(sign(&format!("127.0.0.1:+{ended}")), Ok(Marker::Left));
        assert_eq!(read(&link, false), Ok(Marker::Held), "not a browser");
        for unclear in [
            format!("127.0.0.1:{ended}"),
            format!("somewhere:+{ended}"),
            "127.0.0.1:+".into(),
            "127.0.0.1:+0".into(),
            "127.0.0.1:++5".into(),
            "127.0.0.1:+99999999999".into(),
            format!("127.0.0.1:+{}", std::process::id()),
        ] {
            assert_eq!(sign(&unclear), Ok(Marker::Held), "{unclear}");
        }
        // Even if permission to query the first process is denied, it is not known to be gone.
        assert_eq!(sign("127.0.0.1:+1"), Ok(Marker::Held));
        let alias = dir.join("alias");
        fs::hard_link(&file, &alias).unwrap();
        assert_eq!(read(&file, true), Ok(Marker::Held));
        fs::remove_file(alias).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(&file).is_err() {
            assert_eq!(read(&file, true), Err("Not allowed"));
        }
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(read(&file, true), Ok(Marker::Left));
        // A link in the place of the file, a folder and another name prove nothing.
        fs::rename(&file, dir.join("LOCK")).unwrap();
        assert_eq!(read(&dir.join("LOCK"), true), Ok(Marker::Held));
        symlink(dir.join("LOCK"), &file).unwrap();
        assert_eq!(read(&file, true), Ok(Marker::Held));
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert_eq!(read(&file, true), Ok(Marker::Held));
    }
}
