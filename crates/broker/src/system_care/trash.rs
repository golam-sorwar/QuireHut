//! Read the system's disposal area on request. Only aggregate observations leave the broker.
use super::{FfError, Result, MAX_BYTES};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use ts_rs::TS;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub(crate) struct CareTrash {
    volumes: Vec<TrashVolume>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
struct TrashVolume {
    label: String,
    items: Option<u64>,
    bytes: Option<u64>,
    partial: bool,
}

impl TrashVolume {
    fn missing(label: String) -> Self {
        Self {
            label,
            items: None,
            bytes: None,
            partial: true,
        }
    }
}

pub(crate) fn review(stop: &AtomicBool) -> Result<CareTrash> {
    if stop.load(Relaxed) {
        return Err(FfError::Cancelled);
    }
    #[cfg(windows)]
    let volumes = fixed_drives(stop);
    #[cfg(unix)]
    let volumes = vec![home::check(stop)];
    if stop.load(Relaxed) {
        Err(FfError::Cancelled)
    } else {
        Ok(CareTrash { volumes })
    }
}

#[cfg(any(windows, test))]
fn reported(label: String, status: i32, count: i64, size: i64) -> TrashVolume {
    let valid = 0..=MAX_BYTES as i64;
    if status != 0 || !valid.contains(&count) || !valid.contains(&size) || (count == 0 && size != 0) {
        return TrashVolume::missing(label);
    }
    TrashVolume {
        label,
        items: Some(count as u64),
        bytes: Some(size as u64),
        partial: false,
    }
}

#[cfg(windows)]
fn fixed_drives(stop: &AtomicBool) -> Vec<TrashVolume> {
    use windows_sys::Win32::{
        Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives},
        UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO},
    };
    // SAFETY: this call returns a drive mask without accessing caller-owned storage.
    let mask = unsafe { GetLogicalDrives() };
    let mut list = Vec::new();
    for i in 0..26u8 {
        if stop.load(Relaxed) {
            break;
        }
        if mask & (1u32 << i) == 0 {
            continue;
        }
        let letter = b'A' + i;
        let root = [u16::from(letter), 58, 92, 0];
        // SAFETY: root is a terminated local drive designator. Ignore removable and network drives.
        if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 {
            continue;
        }
        let mut info = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: only the count and aggregate byte size are requested, with the size field initialised.
        let status = unsafe { SHQueryRecycleBinW(root.as_ptr(), &raw mut info) };
        list.push(reported(
            format!("Drive {}", char::from(letter)),
            status,
            info.i64NumItems,
            info.i64Size,
        ));
    }
    list
}

#[cfg(unix)]
mod home {
    use super::super::{ordinary, MAX_DEPTH, MAX_ENTRIES};
    use super::*;
    use std::{
        ffi::{CStr, CString},
        fs::File,
        os::{
            fd::{AsRawFd, FromRawFd, IntoRawFd},
            unix::fs::MetadataExt,
        },
        path::{Component, Path, PathBuf},
        time::{Duration, Instant},
    };

    #[cfg(target_os = "macos")]
    fn location(home: &Path) -> Option<PathBuf> {
        Some(home.join(".Trash"))
    }

    #[cfg(target_os = "linux")]
    fn location(home: &Path) -> Option<PathBuf> {
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"));
        data.starts_with(home).then(|| data.join("Trash/files"))
    }

    pub(super) fn check(stop: &AtomicBool) -> TrashVolume {
        std::env::home_dir()
            .and_then(|base| location(&base))
            .and_then(|p| measure(&p, stop))
            .unwrap_or_else(|| TrashVolume::missing("Home Trash".into()))
    }

    fn child(parent: i32, name: &CStr) -> Option<File> {
        // SAFETY: a single terminated component is resolved relative to an open directory.
        let fd = unsafe {
            libc::openat(
                parent,
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return None;
        }
        // SAFETY: openat gave us exclusive ownership of this new descriptor.
        Some(unsafe { File::from_raw_fd(fd) })
    }

    fn info(parent: i32, name: &CStr) -> Option<libc::stat> {
        let mut stat = std::mem::MaybeUninit::uninit();
        // SAFETY: the name remains live through the call and only a successful stat initialises the record.
        let data = unsafe {
            if libc::fstatat(parent, name.as_ptr(), stat.as_mut_ptr(), libc::AT_SYMLINK_NOFOLLOW) != 0 {
                return None;
            }
            stat.assume_init()
        };
        #[cfg(target_os = "macos")]
        if data.st_flags & 0x4000_0000 != 0 {
            return None;
        }
        Some(data)
    }

    struct Stream(*mut libc::DIR);
    impl Drop for Stream {
        fn drop(&mut self) {
            // SAFETY: a successful fdopendir hands ownership to the stream.
            unsafe {
                libc::closedir(self.0);
            }
        }
    }

    struct Walk<'a> {
        device: u64,
        stop: &'a AtomicBool,
        until: Instant,
        entries: usize,
        items: u64,
        bytes: u64,
        partial: bool,
    }
    impl Walk<'_> {
        fn stopped(&self) -> bool {
            self.stop.load(Relaxed) || self.entries >= MAX_ENTRIES || Instant::now() >= self.until
        }

        fn visit(&mut self, dir: File, depth: usize) {
            if self.stopped() || depth > MAX_DEPTH {
                self.partial = true;
                return;
            }
            let fd = dir.as_raw_fd();
            // SAFETY: dir is a live descriptor for a directory, owned here until fdopendir succeeds.
            let ptr = unsafe { libc::fdopendir(fd) };
            if ptr.is_null() {
                self.partial = true;
                return;
            }
            let stream = Stream(ptr);
            let _ = dir.into_raw_fd();
            while !self.stopped() {
                // SAFETY: the thread-local error indicator distinguishes end-of-directory from a failed
                // read. Use the borrowed, terminated name before the next read from this stream.
                let name = unsafe {
                    #[cfg(target_os = "macos")]
                    let errno = libc::__error();
                    #[cfg(target_os = "linux")]
                    let errno = libc::__errno_location();
                    *errno = 0;
                    let entry = libc::readdir(stream.0);
                    if entry.is_null() {
                        self.partial |= *errno != 0;
                        return;
                    }
                    CStr::from_ptr((*entry).d_name.as_ptr())
                };
                if matches!(name.to_bytes(), b"." | b"..") {
                    continue;
                }
                #[cfg(target_os = "macos")]
                if depth == 0 && matches!(name.to_bytes(), b".DS_Store" | b".localized") {
                    continue;
                }
                self.entries += 1;
                if !self.entry(fd, name, depth) {
                    self.partial = true;
                }
            }
            self.partial = true;
        }

        fn entry(&mut self, fd: i32, name: &CStr, depth: usize) -> bool {
            let Some(stat) = info(fd, name) else {
                return false;
            };
            #[cfg(target_os = "macos")]
            let device = stat.st_dev as u64;
            #[cfg(target_os = "linux")]
            let device = stat.st_dev;
            if device != self.device {
                return false;
            }
            match stat.st_mode & libc::S_IFMT {
                libc::S_IFDIR => {
                    let Some(folder) = child(fd, name) else {
                        return false;
                    };
                    if !folder
                        .metadata()
                        .is_ok_and(|m| ordinary(&m) && m.dev() == self.device && m.ino() == stat.st_ino)
                    {
                        return false;
                    }
                    self.visit(folder, depth + 1);
                }
                libc::S_IFREG if stat.st_nlink == 1 && stat.st_size >= 0 => {
                    let size = self.bytes.saturating_add(stat.st_size as u64);
                    if size > MAX_BYTES {
                        return false;
                    }
                    self.bytes = size;
                }
                _ => return false,
            }
            if depth == 0 {
                self.items += 1;
            }
            true
        }
    }

    pub(super) fn measure(path: &Path, stop: &AtomicBool) -> Option<TrashVolume> {
        if !path.is_absolute() {
            return None;
        }
        let mut dir = File::open("/").ok()?;
        for component in path.components() {
            if component == Component::RootDir {
                continue;
            }
            let Component::Normal(part) = component else {
                return None;
            };
            let name = CString::new(part.as_encoded_bytes()).ok()?;
            if info(dir.as_raw_fd(), &name)?.st_mode & libc::S_IFMT != libc::S_IFDIR {
                return None;
            }
            dir = child(dir.as_raw_fd(), &name)?;
        }
        let root = dir.metadata().ok()?;
        // SAFETY: this reads the effective user ID, with no pointer arguments.
        if !ordinary(&root) || root.uid() != unsafe { libc::geteuid() } || root.mode() & 0o022 != 0 {
            return None;
        }
        let mut walk = Walk {
            device: root.dev(),
            stop,
            until: Instant::now() + Duration::from_secs(5),
            entries: 0,
            items: 0,
            bytes: 0,
            partial: false,
        };
        walk.visit(dir, 0);
        Some(TrashVolume {
            label: "Home Trash".into(),
            items: (!walk.partial || walk.items > 0).then_some(walk.items),
            bytes: (!walk.partial || walk.bytes > 0).then_some(walk.bytes),
            partial: walk.partial,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_checks_never_start_and_failed_queries_never_look_empty() {
        assert!(review(&AtomicBool::new(true)).is_err());
        for (status, n, bytes) in [(1, 0, 0), (0, -1, 30), (0, 0, 100), (0, 1, -1), (0, 20, i64::MAX)] {
            let item = reported("Drive C".into(), status, n, bytes);
            assert!(item.partial && item.bytes.is_none() && item.items.is_none());
        }
        assert_eq!(reported("Drive C".into(), 0, 0, 0).bytes, Some(0));
    }
    #[test]
    #[cfg(unix)]
    fn trash_counts_top_level_items_and_never_opens_links_or_reports_personal_names() {
        use std::{
            fs,
            os::unix::fs::{symlink, PermissionsExt},
        };
        let base = tempfile::tempdir().unwrap();
        let root = base.path().canonicalize().unwrap().join("bin");
        let stop = AtomicBool::new(false);
        assert!(home::measure(&root, &stop).is_none());
        assert!(!root.exists());
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(home::measure(&root, &stop).unwrap().bytes, Some(0));
        fs::create_dir(root.join("private-folder")).unwrap();
        fs::write(root.join("private-folder/note"), b"abc").unwrap();
        fs::write(root.join("draft"), b"12345").unwrap();
        let found = home::measure(&root, &stop).unwrap();
        assert_eq!((found.items, found.bytes, found.partial), (Some(2), Some(8), false));
        assert!(!serde_json::to_string(&found).unwrap().contains("private-folder"));
        let shortcut = root.with_file_name("link");
        symlink(&root, &shortcut).unwrap();
        assert!(home::measure(&shortcut, &stop).is_none());
        symlink(&root, root.join("loop")).unwrap();
        fs::hard_link(root.join("draft"), root.join("second")).unwrap();
        let report = home::measure(&root, &stop).unwrap();
        assert_eq!((report.bytes, report.partial), (Some(3), true));
        assert_eq!(fs::read(root.join("draft")).unwrap(), b"12345");
    }
}
