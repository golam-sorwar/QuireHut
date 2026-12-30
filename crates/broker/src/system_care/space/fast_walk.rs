//! Folder browsing with several threads (using `getattrlistbulk` on macOS and
//! `FindFirstFileExW` on Windows), the private saved map, actions on its folders
//! and the local Time Machine snapshots of macOS.

use super::{
    super::{label, ordinary, unavailable, CareFolder, MAX_BYTES, MAX_DEPTH},
    access::Access,
};
use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{
            AtomicBool, AtomicUsize,
            Ordering::{Relaxed, SeqCst},
        },
        Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

#[derive(Debug, Default, Clone)]
pub(crate) struct TreeTotals {
    pub files: usize,
    pub directories: usize,
    pub logical: u64,
    pub allocated: u64,
    pub skipped: usize,
    pub truncated: bool,
    pub children: Vec<ChildSummary>,
}

#[derive(Debug, Clone)]
pub(crate) struct ChildSummary {
    pub name: String,
    pub path: PathBuf,
    pub directory: bool,
    pub files: usize,
    pub logical: u64,
    pub allocated: u64,
}

#[derive(Default)]
struct Bucket {
    files: usize,
    directories: usize,
    logical: u64,
    allocated: u64,
    skipped: usize,
}

/// Counts a folder as finished however its thread ends. The others wait until none is active.
struct Active<'a>(&'a AtomicUsize);

impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

/// Fast scan of `root` with the bulk calls of the system where they exist.
/// Never crosses devices, never follows symlinks, and never requests administrator rights.
/// `omit` names places that must not be opened.
pub(crate) fn scan_tree(
    root: &Path,
    omit: &(dyn Fn(&Path) -> bool + Sync),
    stop: &AtomicBool,
    max_entries: usize,
) -> Result<TreeTotals> {
    let until = Instant::now() + Duration::from_secs(60);
    let meta = fs::symlink_metadata(root).map_err(|_| unavailable())?;
    if !ordinary(&meta) || !meta.is_dir() {
        return Err(unavailable());
    }
    let root = root.canonicalize().map_err(|_| unavailable())?;
    #[cfg(unix)]
    let root_dev = {
        use std::os::unix::fs::MetadataExt;
        meta.dev()
    };

    let mut direct_children = Vec::new();
    let mut work_items = VecDeque::new();
    let mut totals = TreeTotals::default();
    let seen = Mutex::new(HashSet::<(u64, u64)>::new());

    // Enumerate top-level entries first so each top-level child becomes an independent work unit.
    let top_entries = read_dir_entries(&root)?;
    for entry in top_entries {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        #[cfg(unix)]
        if entry.dev.is_some_and(|d| d != root_dev) {
            totals.skipped += 1;
            continue;
        }
        let child_path = root.join(&entry.name);
        if omit(&child_path) {
            totals.skipped += 1;
        } else if entry.is_dir {
            totals.directories += 1;
            // Not every entry becomes a child, so the place in this list is what counts.
            work_items.push_back((direct_children.len(), child_path.clone(), 1usize));
            direct_children.push(ChildSummary {
                name: label(entry.name.as_ref()),
                path: child_path,
                directory: true,
                files: 0,
                logical: 0,
                allocated: 0,
            });
        } else if entry.is_file {
            if let Some(key) = entry.multi_link_key {
                if !seen.lock().unwrap_or_else(|e| e.into_inner()).insert(key) {
                    continue;
                }
            }
            totals.files += 1;
            totals.logical = totals.logical.saturating_add(entry.logical).min(MAX_BYTES);
            totals.allocated = totals.allocated.saturating_add(entry.allocated).min(MAX_BYTES);
            direct_children.push(ChildSummary {
                name: label(entry.name.as_ref()),
                path: child_path,
                directory: false,
                files: 1,
                logical: entry.logical,
                allocated: entry.allocated,
            });
        } else {
            totals.skipped += 1;
        }
    }

    let queue = Mutex::new(work_items);
    let child_stats: Vec<Mutex<Bucket>> = direct_children.iter().map(|_| Mutex::default()).collect();
    let count = AtomicUsize::new(direct_children.len());
    let truncated = AtomicBool::new(false);
    let active = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8))
        .unwrap_or(4);

    std::thread::scope(|scope| {
        for _ in 0..threads {
            let queue = &queue;
            let child_stats = &child_stats;
            let seen = &seen;
            let count = &count;
            let truncated = &truncated;
            let active = &active;
            scope.spawn(move || loop {
                if stop.load(Relaxed) {
                    return;
                }
                let next = {
                    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(item) = q.pop_front() {
                        // Raised while the queue is locked, so an empty queue with no one active is the end.
                        active.fetch_add(1, SeqCst);
                        Some(item)
                    } else {
                        None
                    }
                };
                let Some((bucket, dir, depth)) = next else {
                    if active.load(SeqCst) == 0 && queue.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
                        return;
                    }
                    std::thread::sleep(Duration::from_micros(200));
                    continue;
                };
                let _active = Active(active);
                if count.load(Relaxed) >= max_entries || Instant::now() >= until {
                    truncated.store(true, Relaxed);
                    return;
                }
                let mut local = Bucket::default();
                let mut subdirs = Vec::new();
                match read_dir_entries(&dir) {
                    Ok(entries) => {
                        let prev = count.fetch_add(entries.len(), Relaxed);
                        if prev >= max_entries {
                            truncated.store(true, Relaxed);
                        } else {
                            let budget = max_entries - prev;
                            if entries.len() > budget {
                                truncated.store(true, Relaxed);
                            }
                            for entry in entries.into_iter().take(budget) {
                                if stop.load(Relaxed) {
                                    return;
                                }
                                #[cfg(unix)]
                                if entry.dev.is_some_and(|d| d != root_dev) {
                                    local.skipped += 1;
                                    continue;
                                }
                                let path = dir.join(&entry.name);
                                if omit(&path) {
                                    local.skipped += 1;
                                } else if entry.is_dir {
                                    local.directories += 1;
                                    if depth < MAX_DEPTH {
                                        subdirs.push((bucket, path, depth + 1));
                                    } else {
                                        local.skipped += 1;
                                        truncated.store(true, Relaxed);
                                    }
                                } else if entry.is_file {
                                    if let Some(key) = entry.multi_link_key {
                                        if !seen.lock().unwrap_or_else(|e| e.into_inner()).insert(key) {
                                            continue;
                                        }
                                    }
                                    local.files += 1;
                                    local.logical = local.logical.saturating_add(entry.logical);
                                    local.allocated = local.allocated.saturating_add(entry.allocated);
                                } else {
                                    local.skipped += 1;
                                }
                            }
                        }
                    }
                    Err(_) => {
                        local.skipped += 1;
                    }
                }
                if !subdirs.is_empty() {
                    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                    for sub in subdirs {
                        q.push_back(sub);
                    }
                }
                {
                    let mut sum = child_stats[bucket].lock().unwrap_or_else(|e| e.into_inner());
                    sum.files += local.files;
                    sum.directories += local.directories;
                    sum.logical = sum.logical.saturating_add(local.logical);
                    sum.allocated = sum.allocated.saturating_add(local.allocated);
                    sum.skipped += local.skipped;
                }
            });
        }
    });

    if stop.load(Relaxed) {
        return Err(FfError::Cancelled);
    }
    for (child, sum) in direct_children.iter_mut().zip(child_stats) {
        let sum = sum.into_inner().unwrap_or_else(|e| e.into_inner());
        child.files += sum.files;
        child.logical = child.logical.saturating_add(sum.logical).min(MAX_BYTES);
        child.allocated = child.allocated.saturating_add(sum.allocated).min(MAX_BYTES);
        totals.files += sum.files;
        totals.directories += sum.directories;
        totals.logical = totals.logical.saturating_add(sum.logical).min(MAX_BYTES);
        totals.allocated = totals.allocated.saturating_add(sum.allocated).min(MAX_BYTES);
        totals.skipped += sum.skipped;
    }
    totals.truncated = truncated.load(Relaxed);
    direct_children.sort_by(|a, b| b.logical.cmp(&a.logical).then(a.name.cmp(&b.name)));
    totals.children = direct_children;
    Ok(totals)
}

struct BulkEntry {
    name: std::ffi::OsString,
    is_dir: bool,
    is_file: bool,
    logical: u64,
    allocated: u64,
    #[cfg(unix)]
    dev: Option<u64>,
    multi_link_key: Option<(u64, u64)>,
}

/// Bulk directory enumeration:
/// - macOS: `getattrlistbulk(2)` fetches names, types, sizes, allocations, link counts, inodes and flags in one syscall per batch.
/// - Windows: `FindFirstFileExW` with `FindExInfoBasic` and `FIND_FIRST_EX_LARGE_FETCH` returns sizes with names.
/// - Linux: `read_dir` + `symlink_metadata` run concurrently across worker threads.
#[cfg(target_os = "macos")]
fn read_dir_entries(dir: &Path) -> Result<Vec<BulkEntry>> {
    use std::{
        ffi::{CStr, OsString},
        os::{
            fd::AsRawFd,
            unix::{
                ffi::OsStringExt,
                fs::{MetadataExt, OpenOptionsExt},
            },
        },
    };

    const ATTR_BIT_MAP_COUNT: u16 = 5;
    const ATTR_CMN_RETURNED_ATTRS: u32 = 0x8000_0000;
    const ATTR_CMN_NAME: u32 = 0x0000_0001;
    const ATTR_CMN_OBJTYPE: u32 = 0x0000_0008;
    const ATTR_CMN_FLAGS: u32 = 0x0004_0000;
    const ATTR_CMN_FILEID: u32 = 0x0200_0000;
    const ATTR_FILE_LINKCOUNT: u32 = 0x0000_0001;
    const ATTR_FILE_TOTALSIZE: u32 = 0x0000_0002;
    const ATTR_FILE_ALLOCSIZE: u32 = 0x0000_0004;
    const VREG: u32 = 1;
    const VDIR: u32 = 2;
    const SF_DATALESS: u32 = 0x4000_0000;

    #[repr(C)]
    struct AttrList {
        bitmapcount: u16,
        reserved: u16,
        commonattr: u32,
        volattr: u32,
        dirattr: u32,
        fileattr: u32,
        forkattr: u32,
    }

    unsafe extern "C" {
        fn getattrlistbulk(
            dirfd: libc::c_int,
            alist: *mut AttrList,
            attribute_buffer: *mut libc::c_void,
            buffer_size: libc::size_t,
            options: u64,
        ) -> libc::c_int;
    }

    let handle = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(dir)?;
    let dev = handle.metadata()?.dev();
    let mut alist = AttrList {
        bitmapcount: ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: ATTR_CMN_RETURNED_ATTRS | ATTR_CMN_NAME | ATTR_CMN_OBJTYPE | ATTR_CMN_FLAGS | ATTR_CMN_FILEID,
        volattr: 0,
        dirattr: 0,
        fileattr: ATTR_FILE_LINKCOUNT | ATTR_FILE_TOTALSIZE | ATTR_FILE_ALLOCSIZE,
        forkattr: 0,
    };
    let mut buf = vec![0u8; 64 * 1024];
    let mut out = Vec::new();
    loop {
        // SAFETY: `handle` is an open directory fd, `alist` is properly initialized, and `buf` is writable for `buf.len()`.
        let count = unsafe {
            getattrlistbulk(
                handle.as_raw_fd(),
                &raw mut alist,
                buf.as_mut_ptr().cast(),
                buf.len(),
                0,
            )
        };
        if count < 0 {
            return Err(unavailable());
        }
        if count == 0 {
            break;
        }
        let mut offset = 0usize;
        for _ in 0..count {
            if offset + 24 > buf.len() {
                break;
            }
            let entry_len = u32::from_ne_bytes(buf[offset..offset + 4].try_into().unwrap_or([0; 4])) as usize;
            if entry_len < 24 || offset + entry_len > buf.len() {
                break;
            }
            let mut cur = offset + 4;
            let returned_common = u32::from_ne_bytes(buf[cur..cur + 4].try_into().unwrap_or([0; 4]));
            let returned_file = u32::from_ne_bytes(buf[cur + 12..cur + 16].try_into().unwrap_or([0; 4]));
            cur += 20; // attribute_set_t is 5 * u32

            let mut name_bytes: Option<Vec<u8>> = None;
            if returned_common & ATTR_CMN_NAME != 0 && cur + 8 <= offset + entry_len {
                let rel = i32::from_ne_bytes(buf[cur..cur + 4].try_into().unwrap_or([0; 4])) as isize;
                let data_len = u32::from_ne_bytes(buf[cur + 4..cur + 8].try_into().unwrap_or([0; 4])) as usize;
                let name_pos = (cur as isize + rel) as usize;
                if name_pos < offset + entry_len && name_pos + data_len <= offset + entry_len {
                    if let Ok(cstr) = CStr::from_bytes_until_nul(&buf[name_pos..name_pos + data_len]) {
                        name_bytes = Some(cstr.to_bytes().to_vec());
                    }
                }
                cur += 8;
            }
            let obj_type = if returned_common & ATTR_CMN_OBJTYPE != 0 && cur + 4 <= offset + entry_len {
                let v = u32::from_ne_bytes(buf[cur..cur + 4].try_into().unwrap_or([0; 4]));
                cur += 4;
                v
            } else {
                0
            };
            let flags = if returned_common & ATTR_CMN_FLAGS != 0 && cur + 4 <= offset + entry_len {
                let v = u32::from_ne_bytes(buf[cur..cur + 4].try_into().unwrap_or([0; 4]));
                cur += 4;
                v
            } else {
                0
            };
            let file_id = if returned_common & ATTR_CMN_FILEID != 0 && cur + 8 <= offset + entry_len {
                let v = u64::from_ne_bytes(buf[cur..cur + 8].try_into().unwrap_or([0; 8]));
                cur += 8;
                v
            } else {
                0
            };
            let link_count = if returned_file & ATTR_FILE_LINKCOUNT != 0 && cur + 4 <= offset + entry_len {
                let v = u32::from_ne_bytes(buf[cur..cur + 4].try_into().unwrap_or([0; 4]));
                cur += 4;
                v
            } else {
                1
            };
            let logical = if returned_file & ATTR_FILE_TOTALSIZE != 0 && cur + 8 <= offset + entry_len {
                let v = u64::from_ne_bytes(buf[cur..cur + 8].try_into().unwrap_or([0; 8]));
                cur += 8;
                v
            } else {
                0
            };
            let allocated = if returned_file & ATTR_FILE_ALLOCSIZE != 0 && cur + 8 <= offset + entry_len {
                u64::from_ne_bytes(buf[cur..cur + 8].try_into().unwrap_or([0; 8]))
            } else {
                logical
            };

            offset += entry_len;
            let Some(bytes) = name_bytes else { continue };
            if matches!(bytes.as_slice(), b"." | b"..") {
                continue;
            }
            let dataless = flags & SF_DATALESS != 0;
            out.push(BulkEntry {
                name: OsString::from_vec(bytes),
                is_dir: !dataless && obj_type == VDIR,
                is_file: !dataless && obj_type == VREG,
                logical,
                allocated,
                dev: Some(dev),
                multi_link_key: (link_count > 1 && file_id != 0).then_some((dev, file_id)),
            });
        }
    }
    Ok(out)
}

#[cfg(windows)]
fn read_dir_entries(dir: &Path) -> Result<Vec<BulkEntry>> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::{
        Foundation::{ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{
            FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
            FILE_ATTRIBUTE_DIRECTORY, FIND_FIRST_EX_LARGE_FETCH, WIN32_FIND_DATAW,
        },
    };
    let mut pattern: Vec<u16> = dir.as_os_str().encode_wide().collect();
    if !pattern.ends_with(&[b'\\' as u16]) {
        pattern.push(b'\\' as u16);
    }
    pattern.push(b'*' as u16);
    pattern.push(0);

    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: `pattern` is NUL-terminated UTF-16 and `data` is writable.
    let handle = unsafe {
        FindFirstFileExW(
            pattern.as_ptr(),
            FindExInfoBasic,
            (&raw mut data).cast(),
            FindExSearchNameMatch,
            std::ptr::null(),
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(unavailable());
    }
    let mut out = Vec::new();
    let complete;
    loop {
        let len = data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(data.cFileName.len());
        let name = std::ffi::OsString::from_wide(&data.cFileName[..len]);
        let name_str = name.to_string_lossy();
        if name_str != "." && name_str != ".." {
            let attrs = data.dwFileAttributes;
            let reparse_or_offline = attrs & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0;
            let is_dir = !reparse_or_offline && (attrs & FILE_ATTRIBUTE_DIRECTORY != 0);
            let is_file = !reparse_or_offline && !is_dir;
            let logical = (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow);
            out.push(BulkEntry {
                name,
                is_dir,
                is_file,
                logical,
                allocated: logical,
                // This call does not tell how many names a file has. A second name counts again here.
                multi_link_key: None,
            });
        }
        // SAFETY: `handle` is live and `data` is writable.
        if unsafe { FindNextFileW(handle, &raw mut data) } == 0 {
            // Read the reason before another call replaces it. Only this one means a complete list.
            complete = std::io::Error::last_os_error().raw_os_error() == Some(ERROR_NO_MORE_FILES as i32);
            break;
        }
    }
    // SAFETY: `handle` was returned by FindFirstFileExW.
    unsafe { FindClose(handle) };
    if !complete {
        return Err(unavailable());
    }
    Ok(out)
}

#[cfg(target_os = "linux")]
fn read_dir_entries(dir: &Path) -> Result<Vec<BulkEntry>> {
    use std::os::unix::fs::MetadataExt;
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let ok = ordinary(&meta);
        out.push(BulkEntry {
            name: entry.file_name(),
            is_dir: ok && meta.is_dir(),
            is_file: ok && meta.is_file(),
            logical: meta.len(),
            allocated: meta.blocks().saturating_mul(512),
            dev: Some(meta.dev()),
            multi_link_key: (meta.nlink() > 1 && meta.ino() != 0).then_some((meta.dev(), meta.ino())),
        });
    }
    Ok(out)
}

// --- Saved Space Map cache ---

#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareSavedMap {
    pub saved_at: u64,
    #[ts(type = "Record<string, unknown>")]
    pub map: serde_json::Value,
}

const PRIVATE_LIMIT: u64 = 8 << 20;

fn cache_path(config: &Path) -> PathBuf {
    config.join("care-space-cache.json")
}

/// Save the last Space Map privately (owner-only 0o600 on Unix). Only called when opted in.
pub(crate) fn save_map_cache(config: &Path, map: &CareFolder) -> Result<()> {
    let payload = CareSavedMap {
        saved_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        map: serde_json::to_value(map).map_err(|_| unavailable())?,
    };
    write_private(
        &cache_path(config),
        &serde_json::to_vec(&payload).map_err(|_| unavailable())?,
    )
}

/// Names of folders are private, so only the owner may read these files.
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    if bytes.len() > PRIVATE_LIMIT as usize {
        return Err(unavailable());
    }
    fs::create_dir_all(path.parent().ok_or_else(unavailable)?)?;
    crate::settings::write_with(path, |f| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(bytes)?;
        Ok(())
    })?;
    Ok(())
}

fn read_private(path: &Path) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !ordinary(&meta) || !meta.is_file() || meta.len() > PRIVATE_LIMIT {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no arguments.
        if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
            return None;
        }
    }
    fs::read(path).ok()
}

/// Load the private saved Space Map if present and valid.
pub(crate) fn load_map_cache(config: &Path) -> Option<CareSavedMap> {
    serde_json::from_slice(&read_private(&cache_path(config))?).ok()
}

/// Delete the saved Space Map immediately (called when folder access or map saving is turned off).
pub(crate) fn clear_map_cache(config: &Path) {
    let _ = fs::remove_file(cache_path(config));
}

// --- macOS local Time Machine snapshots ---

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareSnapshots {
    pub supported: bool,
    pub snapshots: Vec<String>,
    pub message: String,
}

#[cfg(target_os = "macos")]
pub(crate) fn mac_snapshots(thin_bytes: Option<u64>) -> CareSnapshots {
    use std::process::Command;
    if let Some(bytes) = thin_bytes {
        let clamped = bytes.clamp(100 * 1024 * 1024, 500 * 1024 * 1024 * 1024);
        let thin = Command::new("/usr/bin/tmutil")
            .args(["thinlocalsnapshots", "/", &clamped.to_string(), "1"])
            .output();
        let note = match thin {
            Ok(out) if out.status.success() => {
                "Asked macOS to thin local Time Machine snapshots. Check free space again in a moment."
            }
            _ => {
                "macOS did not remove local snapshots. It may need administrator rights, which QuireHut never asks for."
            }
        };
        let mut report = mac_snapshots(None);
        report.message = note.into();
        return report;
    }
    let output = Command::new("/usr/bin/tmutil")
        .args(["listlocalsnapshots", "/"])
        .output();
    let Some(out) = output.ok().filter(|out| out.status.success()) else {
        return CareSnapshots {
            supported: true,
            snapshots: vec![],
            message: "Could not query local Time Machine snapshots.".into(),
        };
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let snapshots: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("com.apple.TimeMachine."))
        .take(64)
        .map(String::from)
        .collect();
    let message = if snapshots.is_empty() {
        "No local Time Machine snapshots found on this volume.".into()
    } else {
        "Local snapshots hold recent copies on this Mac until your backup drive connects. macOS reclaims them automatically when space runs low.".into()
    };
    CareSnapshots {
        supported: true,
        snapshots,
        message,
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn mac_snapshots(_thin_bytes: Option<u64>) -> CareSnapshots {
    CareSnapshots {
        supported: false,
        snapshots: vec![],
        message: "Local Time Machine snapshots exist only on macOS.".into(),
    }
}

// --- Drill-down & per-item map actions without a second picker ---

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareMapNode {
    pub token: String,
    pub name: String,
    pub directory: bool,
    pub logical: u64,
    pub files: usize,
    pub can_trash: bool,
    /// The person chose to always leave this place.
    pub left: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareMapView {
    pub trail: Vec<CareMapCrumb>,
    pub entries: Vec<CareMapNode>,
    pub total_bytes: u64,
    pub truncated: bool,
    /// Entries that could not be read or were left out.
    pub skipped: usize,
    /// Smaller entries that are not listed.
    pub more: usize,
    /// The list of places that always stay is damaged, so nothing can be moved.
    pub unread: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareMapCrumb {
    pub token: String,
    pub name: String,
}

#[derive(Clone)]
struct MapTarget {
    path: PathBuf,
    is_dir: bool,
    can_trash: bool,
    identity: Option<ff_export::Identity>,
    dir_root: Option<ff_export::transfer::Root>,
}

#[derive(Default)]
pub(crate) struct MapSession {
    nodes: Mutex<HashMap<String, MapTarget>>,
    /// Places the person chose to leave alone. Read from the private settings folder once.
    left: Mutex<Option<BTreeSet<PathBuf>>>,
}

const ENTRIES: usize = 200;
const LEFT: usize = 100;
/// Folders that belong to the person. Only something inside one of them can go to the Trash.
/// Everything else on the map, known or not, is only shown.
const PERSONAL: &[&str] = &[
    "desktop",
    "documents",
    "downloads",
    "pictures",
    "movies",
    "videos",
    "music",
];

pub(crate) fn may_trash(home: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(home) else {
        return false;
    };
    let names: Vec<_> = relative
        .iter()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .collect();
    let Some((last, above)) = names.split_last() else {
        return false;
    };
    !above.is_empty()
        && PERSONAL.contains(&names[0].as_str())
        && !names.iter().any(|n| n.starts_with('.') || super::cloud(n))
        && !super::library(last)
        && !above.iter().any(|n| super::package(n))
        && path
            .ancestors()
            .skip(1)
            .take_while(|p| *p != home)
            .all(|p| !super::system_package(p) && !super::synced(p))
}

/// A library or a cloud folder deeper down would go along, and changes there reach other devices.
fn holds_managed(dir: &Path) -> Result<bool> {
    let until = Instant::now() + Duration::from_secs(20);
    let mut dirs = vec![dir.to_path_buf()];
    let mut left = 500_000usize;
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).map_err(|_| unavailable())? {
            let entry = entry.map_err(|_| unavailable())?;
            left = left.checked_sub(1).ok_or_else(unavailable)?;
            if Instant::now() >= until {
                return Err(unavailable());
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if super::library(&name) || super::cloud(&name) {
                return Ok(true);
            }
            if entry.file_type().map_err(|_| unavailable())?.is_dir() {
                dirs.push(entry.path());
            }
        }
    }
    Ok(false)
}

fn left_path(config: &Path) -> PathBuf {
    config.join("care-left-places.json")
}

impl MapSession {
    pub(crate) fn clear(&self) {
        self.nodes.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// The list must be known. A damaged one is an error, so that nothing in it can be moved by mistake.
    fn with_left<T>(&self, config: &Path, work: impl FnOnce(&mut BTreeSet<PathBuf>) -> Result<T>) -> Result<T> {
        let mut left = self.left.lock().unwrap_or_else(|e| e.into_inner());
        if left.is_none() {
            let file = left_path(config);
            *left = Some(match fs::symlink_metadata(&file) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeSet::new(),
                _ => read_private(&file)
                    .and_then(|data| serde_json::from_slice(&data).ok())
                    .ok_or_else(unavailable)?,
            });
        }
        work(left.get_or_insert_default())
    }

    /// Whether the person chose to always leave this place, one that holds it or one inside it.
    pub(crate) fn is_left(&self, config: &Path, path: &Path) -> bool {
        self.with_left(config, |left| {
            Ok(path.ancestors().any(|p| left.contains(p)) || left.iter().any(|p| p.starts_with(path)))
        })
        .unwrap_or(true)
    }

    /// Put a damaged list aside. Its places are no longer known, so the person decides this.
    pub(crate) fn renew_left(&self, config: &Path) -> Result<()> {
        let left = self.left.lock().unwrap_or_else(|e| e.into_inner());
        if left.is_none() {
            let file = left_path(config);
            fs::rename(&file, file.with_extension("damaged")).map_err(|_| unavailable())?;
        }
        Ok(())
    }

    /// Remember or forget a place. Nothing changes when the choice could not be saved.
    pub(crate) fn leave(&self, config: &Path, home: &Path, token: &str, on: bool) -> Result<()> {
        let path = self.seen(home, token)?.path;
        self.with_left(config, |left| {
            let mut next = left.clone();
            if on {
                next.insert(path);
            } else {
                next.remove(&path);
            }
            if next.len() > LEFT {
                return Err(FfError::invalid("too many places are left alone"));
            }
            write_private(
                &left_path(config),
                &serde_json::to_vec(&next).map_err(|_| unavailable())?,
            )?;
            *left = next;
            Ok(())
        })
    }

    /// Browse `token` (or the user's home folder when `token` is None) with a trail back to the top.
    pub(crate) fn browse(
        &self,
        config: &Path,
        home: &Path,
        protected: bool,
        token: Option<&str>,
        stop: &AtomicBool,
    ) -> Result<CareMapView> {
        let home = home.canonicalize().map_err(|_| unavailable())?;
        let access = Access {
            protected,
            drives: false,
        };
        let omit = |path: &Path| {
            path.strip_prefix(&home).is_ok_and(|p| access.omits(p))
                || path
                    .file_name()
                    .is_some_and(|n| super::cloud(&n.to_string_lossy().to_ascii_lowercase()))
        };
        let current = match token {
            None | Some("") => home.clone(),
            Some(token) => {
                let target = self.seen(&home, token)?;
                if !target.is_dir {
                    return Err(unavailable());
                }
                target.path
            }
        };
        if omit(&current) {
            return Err(unavailable());
        }
        let summary = scan_tree(&current, &omit, stop, 2_000_000)?;
        let mut nodes = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
        if nodes.len() > 4096 {
            nodes.clear();
        }
        let mut remember = |path: &Path, is_dir: bool, can_trash: bool| {
            let token = ff_jobs::id();
            nodes.insert(
                token.clone(),
                MapTarget {
                    path: path.to_owned(),
                    is_dir,
                    can_trash,
                    identity: (!is_dir).then(|| ff_export::Identity::of(path).ok()).flatten(),
                    dir_root: is_dir.then(|| ff_export::transfer::Root::new(path).ok()).flatten(),
                },
            );
            token
        };
        let mut place = home.clone();
        let mut trail = vec![CareMapCrumb {
            token: remember(&home, true, false),
            name: "Home".into(),
        }];
        for part in current.strip_prefix(&home).map_err(|_| unavailable())? {
            place.push(part);
            trail.push(CareMapCrumb {
                token: remember(&place, true, false),
                name: label(part),
            });
        }
        let chosen = self.with_left(config, |left| Ok(left.clone()));
        let more = summary.children.len().saturating_sub(ENTRIES);
        let entries = summary
            .children
            .into_iter()
            .take(ENTRIES)
            .map(|child| {
                let left = chosen
                    .as_ref()
                    .is_ok_and(|all| child.path.ancestors().any(|p| all.contains(p)));
                let holds = chosen
                    .as_ref()
                    .map_or(true, |all| all.iter().any(|p| p.starts_with(&child.path)));
                // An empty folder has nothing by which it could be recognised again.
                let can_trash = !left && !holds && child.files > 0 && may_trash(&home, &child.path);
                CareMapNode {
                    token: remember(&child.path, child.directory, can_trash),
                    name: child.name,
                    directory: child.directory,
                    logical: child.logical,
                    files: child.files,
                    can_trash,
                    left,
                }
            })
            .collect();
        Ok(CareMapView {
            trail,
            entries,
            total_bytes: summary.logical,
            truncated: summary.truncated,
            skipped: summary.skipped,
            more,
            unread: chosen.is_err(),
        })
    }

    /// The place behind a token, if it is still the same object.
    fn seen(&self, home: &Path, token: &str) -> Result<MapTarget> {
        let home = home.canonicalize().map_err(|_| unavailable())?;
        let target = self
            .nodes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(token)
            .cloned()
            .ok_or_else(unavailable)?;
        if !target.path.starts_with(&home) {
            return Err(unavailable());
        }
        let meta = fs::symlink_metadata(&target.path).map_err(|_| FfError::InputChanged)?;
        if !ordinary(&meta) || meta.is_dir() != target.is_dir {
            return Err(FfError::InputChanged);
        }
        match (&target.identity, &target.dir_root) {
            (Some(id), None) if !target.is_dir => id.check(&target.path)?,
            (None, Some(root)) if target.is_dir && root.path == target.path => root.check()?,
            // What could not be recognised when it was listed can't be recognised now.
            _ => return Err(FfError::InputChanged),
        }
        Ok(target)
    }

    pub(crate) fn show(&self, home: &Path, token: &str) -> Result<PathBuf> {
        Ok(self.seen(home, token)?.path)
    }

    /// Move one listed item to the Trash. `free` says whether nothing uses a place or anything inside it.
    pub(crate) fn trash(&self, config: &Path, home: &Path, token: &str, free: impl Fn(&Path) -> bool) -> Result<()> {
        let target = self.seen(home, token)?;
        let home = home.canonicalize().map_err(|_| unavailable())?;
        if !target.can_trash || !may_trash(&home, &target.path) || self.is_left(config, &target.path) {
            return Err(FfError::invalid("this place can't be moved to Trash here"));
        }
        if !free(&target.path) {
            return Err(FfError::invalid("something in this place is in use"));
        }
        if target.is_dir && holds_managed(&target.path)? {
            return Err(FfError::invalid("a library or cloud folder is inside"));
        }
        crate::system_care::cleanup::trash_now(&target.path, target.identity.as_ref(), target.dir_root.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single_thread_walk(root: &Path) -> (usize, u64) {
        let mut stack = vec![root.to_path_buf()];
        let mut files = 0usize;
        let mut bytes = 0u64;
        while let Some(dir) = stack.pop() {
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    if let Ok(meta) = fs::symlink_metadata(entry.path()) {
                        if meta.is_dir() {
                            stack.push(entry.path());
                        } else if meta.is_file() {
                            files += 1;
                            bytes += meta.len();
                        }
                    }
                }
            }
        }
        (files, bytes)
    }

    #[test]
    fn a_scan_on_several_threads_finds_the_same_totals_as_a_plain_walk() {
        let d = tempfile::Builder::new().prefix("care-fast-scan-").tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        for dir_i in 0..40 {
            let sub = root.join(format!("dir-{dir_i:02}"));
            fs::create_dir(&sub).unwrap();
            for file_i in 0..250 {
                fs::write(sub.join(format!("f-{file_i:03}.dat")), [dir_i as u8; 32]).unwrap();
            }
        }
        // Warm cache once, then measure both.
        let _ = single_thread_walk(&root);
        let t_old = Instant::now();
        let (old_files, old_bytes) = single_thread_walk(&root);
        let old_ms = t_old.elapsed().as_secs_f64() * 1000.0;

        let t_new = Instant::now();
        let fast = scan_tree(&root, &|_| false, &AtomicBool::new(false), 500_000).unwrap();
        let new_ms = t_new.elapsed().as_secs_f64() * 1000.0;

        assert_eq!(fast.files, old_files);
        assert_eq!(fast.files, 10_000);
        assert_eq!(fast.logical, old_bytes);
        assert!(!fast.truncated);
        // Times depend on the computer, so they are shown and not checked.
        eprintln!(
            "SCAN 10,000 files: single-thread={old_ms:.2} ms, fast_walk={new_ms:.2} ms (speedup={:.2}x)",
            old_ms / new_ms.max(0.001)
        );
    }

    #[test]
    fn saved_map_cache_is_private_loads_fast_and_deletes_on_clear() {
        let d = tempfile::Builder::new().prefix("care-saved-map-").tempdir().unwrap();
        let cfg = d.path().canonicalize().unwrap();
        let sample = CareFolder {
            logical: 42_000,
            files: 12,
            directories: 3,
            ..Default::default()
        };
        save_map_cache(&cfg, &sample).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let mode = fs::symlink_metadata(cache_path(&cfg)).unwrap().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let t0 = Instant::now();
        let loaded = load_map_cache(&cfg).unwrap();
        assert!(t0.elapsed() < Duration::from_secs(1));
        assert_eq!(loaded.map["logical"], 42_000);
        clear_map_cache(&cfg);
        assert!(load_map_cache(&cfg).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn links_and_second_names_never_shift_the_sizes_of_other_folders() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("large"), vec![1; 9000]).unwrap();
        for n in 0..6 {
            // Every second entry is one that adds no row.
            std::os::unix::fs::symlink(outside.path(), root.join(format!("{n}-link"))).unwrap();
            fs::create_dir_all(root.join(format!("{n}-dir/deep"))).unwrap();
            fs::write(root.join(format!("{n}-dir/deep/file")), vec![0; 100 * (n + 1)]).unwrap();
        }
        fs::write(root.join("one"), b"12345").unwrap();
        fs::hard_link(root.join("one"), root.join("two")).unwrap();
        for _ in 0..20 {
            let found = scan_tree(&root, &|_| false, &AtomicBool::new(false), 1000).unwrap();
            assert_eq!((found.files, found.logical, found.skipped), (7, 2105, 6));
            for child in found.children.iter().filter(|c| c.directory) {
                let n: u64 = child.name[..1].parse().unwrap();
                assert_eq!((child.files, child.logical), (1, 100 * (n + 1)), "{}", child.name);
            }
        }
        let some = scan_tree(&root, &|p| p.ends_with("5-dir"), &AtomicBool::new(false), 1000).unwrap();
        assert_eq!((some.files, some.skipped), (6, 7));
        assert!(
            scan_tree(&root, &|_| false, &AtomicBool::new(false), 15)
                .unwrap()
                .truncated
        );
    }

    #[test]
    fn every_folder_opens_without_a_picker_and_only_personal_things_can_go_to_the_trash() {
        let d = tempfile::Builder::new().prefix("care-drill-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let (home, config) = (base.join("home"), base.join("config"));
        for file in [
            "Documents/Reports/q1.pdf",
            "Documents/Dropbox/x",
            "Documents/Holiday/Old.photoslibrary/data",
            "Library/Caches/app.cache",
            "Library/Mail/private",
            "snap/app/data",
            "Dokumente/brief.odt",
            "Videos/film.mp4",
            ".ssh/key",
        ] {
            fs::create_dir_all(home.join(file).parent().unwrap()).unwrap();
            fs::write(home.join(file), b"made up").unwrap();
        }
        let session = MapSession::default();
        let stop = AtomicBool::new(false);
        let open = |token: Option<&str>, protected| session.browse(&config, &home, protected, token, &stop).unwrap();
        let find = |view: &CareMapView, name: &str| {
            let entry = view
                .entries
                .iter()
                .find(|e| e.name == name)
                .unwrap_or_else(|| panic!("{name}"));
            (entry.token.clone(), entry.can_trash, entry.left)
        };
        let free = |_: &Path| true;
        let top = open(None, true);
        assert!(
            top.entries.iter().all(|e| !e.can_trash),
            "nothing directly in the home folder"
        );
        for name in ["Library", "snap", "Dokumente", ".ssh"] {
            let inside = open(Some(&find(&top, name).0), true);
            assert!(inside.entries.iter().all(|e| !e.can_trash), "{name}");
            assert!(
                session.trash(&config, &home, &inside.entries[0].token, free).is_err(),
                "{name}"
            );
        }

        // Without the choice for protected app data its names and sizes stay out.
        let closed = open(None, false);
        let library = open(Some(&find(&closed, "Library").0), false);
        assert_eq!(
            library.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["Caches"]
        );
        assert_eq!(library.skipped, 1);

        let documents = open(Some(&find(&top, "Documents").0), true);
        assert_eq!(documents.trail.len(), 2);
        assert!(!documents.entries.iter().any(|e| e.name == "Dropbox"));
        let holiday = find(&documents, "Holiday");
        assert!(
            session.trash(&config, &home, &holiday.0, free).is_err(),
            "a photo library is inside"
        );
        let (reports, can_trash, _) = find(&documents, "Reports");
        assert!(can_trash);
        assert!(
            session.trash(&config, &home, &reports, |_| false).is_err(),
            "something is open inside"
        );

        // A place that always stays has no button, and neither has anything in it. The choice lasts.
        session.leave(&config, &home, &reports, true).unwrap();
        assert!(session.trash(&config, &home, &reports, free).is_err());
        let later = MapSession::default();
        assert!(later.is_left(&config, &home.join("Documents/Reports/q1.pdf")));
        let leaf = open(Some(&reports), true);
        assert!(!find(&leaf, "q1.pdf").1);
        session.leave(&config, &home, &reports, false).unwrap();
        let leaf = open(Some(&reports), true);
        let (pdf, can_trash, left) = find(&leaf, "q1.pdf");
        assert!(can_trash && !left);
        assert_eq!(
            session.show(&home, &pdf).unwrap(),
            home.join("Documents/Reports/q1.pdf")
        );

        // A file or folder that was replaced since the list was made stays.
        fs::write(home.join("Documents/Reports/q1.pdf"), b"other words").unwrap();
        assert!(session.trash(&config, &home, &pdf, free).is_err());
        fs::rename(home.join("Documents/Reports"), home.join("Documents/Kept")).unwrap();
        fs::create_dir(home.join("Documents/Reports")).unwrap();
        fs::write(home.join("Documents/Reports/new.pdf"), b"new").unwrap();
        assert!(session.trash(&config, &home, &reports, free).is_err());
        assert!(home.join("Documents/Reports/new.pdf").exists());
    }

    #[test]
    fn a_folder_stays_while_it_holds_a_place_that_always_stays_or_part_of_a_library() {
        let d = tempfile::Builder::new().prefix("care-inside-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let (home, config) = (base.join("home"), base.join("config"));
        for file in [
            "Documents/Work/Contract/signed.pdf",
            "Movies/Trip.fcpbundle/Media/clip.mov",
            "Movies/Cuts/Old.imovielibrary/clip.mov",
            "Music/Song.logicx/Media/take.wav",
        ] {
            fs::create_dir_all(home.join(file).parent().unwrap()).unwrap();
            fs::write(home.join(file), b"made up").unwrap();
        }
        let session = MapSession::default();
        let stop = AtomicBool::new(false);
        let open = |token: Option<&str>| session.browse(&config, &home, true, token, &stop).unwrap();
        let find = |view: &CareMapView, name: &str| {
            let entry = view.entries.iter().find(|e| e.name == name).unwrap();
            (entry.token.clone(), entry.can_trash)
        };
        let top = open(None);
        let documents = open(Some(&find(&top, "Documents").0));
        let work = find(&documents, "Work").0;
        let contract = find(&open(Some(&work)), "Contract").0;
        session.leave(&config, &home, &contract, true).unwrap();
        let (work, can_trash) = find(&open(Some(&find(&top, "Documents").0)), "Work");
        assert!(!can_trash);
        assert!(session.trash(&config, &home, &work, |_| true).is_err());
        assert!(session.is_left(&config, &home.join("Documents")));

        let movies = open(Some(&find(&top, "Movies").0));
        let (trip, whole) = find(&movies, "Trip.fcpbundle");
        assert!(!whole);
        let part = find(&open(Some(&trip)), "Media");
        assert!(!part.1 && session.trash(&config, &home, &part.0, |_| true).is_err());
        let cuts = find(&movies, "Cuts").0;
        assert!(session.trash(&config, &home, &cuts, |_| true).is_err());
        let music = open(Some(&find(&top, "Music").0));
        let (song, whole) = find(&music, "Song.logicx");
        assert!(whole, "one song can go as a whole");
        assert!(!find(&open(Some(&song)), "Media").1, "but not in parts");
        assert!(home.join("Documents/Work/Contract/signed.pdf").exists());
    }

    #[test]
    fn a_damaged_list_of_places_that_stay_stops_every_move_and_is_not_replaced() {
        let d = tempfile::Builder::new().prefix("care-damaged-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let (home, config) = (base.join("home"), base.join("config"));
        fs::create_dir_all(home.join("Documents/Old")).unwrap();
        fs::write(home.join("Documents/Old/a.txt"), b"made up").unwrap();
        write_private(&left_path(&config), b"[\"/half").unwrap();
        let session = MapSession::default();
        let stop = AtomicBool::new(false);
        let open = |token: Option<&str>| session.browse(&config, &home, true, token, &stop).unwrap();
        let documents = open(Some(&open(None).entries[0].token));
        let old = &documents.entries[0];
        assert!(documents.unread && !old.can_trash);
        assert!(session.trash(&config, &home, &old.token, |_| true).is_err());
        assert!(session.leave(&config, &home, &old.token, true).is_err());
        assert_eq!(fs::read(left_path(&config)).unwrap(), b"[\"/half");

        session.renew_left(&config).unwrap();
        assert!(!open(None).unread);
        assert!(left_path(&config).with_extension("damaged").exists());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_folder_from_the_map_reaches_the_trash_as_one_item() {
        let d = tempfile::Builder::new().prefix("care-map-trash-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let (home, config) = (base.join("home"), base.join("config"));
        let name = format!("Made up {}", ff_jobs::id());
        fs::create_dir_all(home.join("Documents").join(&name)).unwrap();
        fs::write(home.join("Documents").join(&name).join("a.txt"), b"made up").unwrap();
        let session = MapSession::default();
        let stop = AtomicBool::new(false);
        let top = session.browse(&config, &home, true, None, &stop).unwrap();
        let documents = session
            .browse(&config, &home, true, Some(&top.entries[0].token), &stop)
            .unwrap();
        session
            .trash(&config, &home, &documents.entries[0].token, |_| true)
            .unwrap();
        assert!(!home.join("Documents").join(&name).exists());
        let moved = crate::system_care::cleanup::take_test_trashed();
        assert_eq!(moved.len(), 1);
        assert_eq!(fs::read(moved[0].join("a.txt")).unwrap(), b"made up");
        fs::remove_dir_all(&moved[0]).unwrap();
    }
}
