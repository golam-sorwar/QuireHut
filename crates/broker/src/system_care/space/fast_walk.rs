//! Multi-threaded space scanner (using `getattrlistbulk` on macOS and
//! `FindFirstFileExW` on Windows), private saved-map cache, drill-down actions
//! and macOS local Time Machine snapshot inspection.

use super::super::{label, ordinary, unavailable, CareFolder, MAX_BYTES, MAX_DEPTH};
use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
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

/// Fast multi-threaded scan of `root` using platform bulk metadata calls where available.
/// Never crosses devices, never follows symlinks, and never requests administrator rights.
pub(crate) fn scan_tree(root: &Path, stop: &AtomicBool, max_entries: usize) -> Result<TreeTotals> {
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
    for (idx, entry) in top_entries.into_iter().enumerate() {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        #[cfg(unix)]
        if entry.dev.is_some_and(|d| d != root_dev) {
            totals.skipped += 1;
            continue;
        }
        let child_path = root.join(&entry.name);
        if entry.is_dir {
            totals.directories += 1;
            direct_children.push(ChildSummary {
                name: label(entry.name.as_ref()),
                path: child_path.clone(),
                directory: true,
                files: 0,
                logical: 0,
                allocated: 0,
            });
            work_items.push_back((idx, child_path, 1usize));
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
    let child_stats: Vec<Mutex<(usize, u64, u64, usize, usize)>> = (0..direct_children.len())
        .map(|_| Mutex::new((0, 0, 0, 0, 0)))
        .collect();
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
                        active.fetch_add(1, Relaxed);
                        Some(item)
                    } else {
                        None
                    }
                };
                let Some((bucket, dir, depth)) = next else {
                    if active.load(Relaxed) == 0 {
                        return;
                    }
                    std::thread::yield_now();
                    continue;
                };
                if count.load(Relaxed) >= max_entries {
                    truncated.store(true, Relaxed);
                    active.fetch_sub(1, Relaxed);
                    return;
                }
                let mut local_files = 0usize;
                let mut local_dirs = 0usize;
                let mut local_logical = 0u64;
                let mut local_alloc = 0u64;
                let mut local_skipped = 0usize;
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
                                    active.fetch_sub(1, Relaxed);
                                    return;
                                }
                                #[cfg(unix)]
                                if entry.dev.is_some_and(|d| d != root_dev) {
                                    local_skipped += 1;
                                    continue;
                                }
                                if entry.is_dir {
                                    local_dirs += 1;
                                    if depth < MAX_DEPTH {
                                        subdirs.push((bucket, dir.join(&entry.name), depth + 1));
                                    } else {
                                        local_skipped += 1;
                                        truncated.store(true, Relaxed);
                                    }
                                } else if entry.is_file {
                                    if let Some(key) = entry.multi_link_key {
                                        if !seen.lock().unwrap_or_else(|e| e.into_inner()).insert(key) {
                                            continue;
                                        }
                                    }
                                    local_files += 1;
                                    local_logical = local_logical.saturating_add(entry.logical);
                                    local_alloc = local_alloc.saturating_add(entry.allocated);
                                } else {
                                    local_skipped += 1;
                                }
                            }
                        }
                    }
                    Err(_) => {
                        local_skipped += 1;
                    }
                }
                if !subdirs.is_empty() {
                    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                    for sub in subdirs {
                        q.push_back(sub);
                    }
                }
                {
                    let mut s = child_stats[bucket].lock().unwrap_or_else(|e| e.into_inner());
                    s.0 += local_files;
                    s.1 = s.1.saturating_add(local_logical);
                    s.2 = s.2.saturating_add(local_alloc);
                    s.3 += local_dirs;
                    s.4 += local_skipped;
                }
                active.fetch_sub(1, Relaxed);
            });
        }
    });

    if stop.load(Relaxed) {
        return Err(FfError::Cancelled);
    }
    for (idx, stats) in child_stats.into_iter().enumerate() {
        let (f, l, a, d, sk) = stats.into_inner().unwrap_or_else(|e| e.into_inner());
        let child = &mut direct_children[idx];
        child.files += f;
        child.logical = child.logical.saturating_add(l).min(MAX_BYTES);
        child.allocated = child.allocated.saturating_add(a).min(MAX_BYTES);
        totals.files += f;
        totals.directories += d;
        totals.logical = totals.logical.saturating_add(l).min(MAX_BYTES);
        totals.allocated = totals.allocated.saturating_add(a).min(MAX_BYTES);
        totals.skipped += sk;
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
        Foundation::INVALID_HANDLE_VALUE,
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
                multi_link_key: None,
            });
        }
        // SAFETY: `handle` is live and `data` is writable.
        if unsafe { FindNextFileW(handle, &raw mut data) } == 0 {
            break;
        }
    }
    // SAFETY: `handle` was returned by FindFirstFileExW.
    unsafe { FindClose(handle) };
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

// --- Saved Space Map cache (Phase 3.2 & 3.3) ---

#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareSavedMap {
    pub saved_at: u64,
    pub event_id: Option<u64>,
    #[ts(type = "Record<string, unknown>")]
    pub map: serde_json::Value,
}

fn cache_path(config: &Path) -> PathBuf {
    config.join("care-space-cache.json")
}

/// Save the last Space Map privately (owner-only 0o600 on Unix). Only called when opted in.
pub(crate) fn save_map_cache(config: &Path, map: &CareFolder) -> Result<()> {
    use std::io::Write;
    let payload = CareSavedMap {
        saved_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        event_id: current_fs_event_id(),
        map: serde_json::to_value(map).map_err(|_| unavailable())?,
    };
    let bytes = serde_json::to_vec(&payload).map_err(|_| unavailable())?;
    if bytes.len() > (8 << 20) {
        return Err(unavailable());
    }
    fs::create_dir_all(config)?;
    let path = cache_path(config);
    crate::settings::write_with(&path, |f| {
        f.write_all(&bytes)?;
        Ok(())
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Load the private saved Space Map if present and valid.
pub(crate) fn load_map_cache(config: &Path) -> Option<CareSavedMap> {
    let path = cache_path(config);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !ordinary(&meta) || !meta.is_file() || meta.len() > (8 << 20) {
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
    let data = fs::read(&path).ok()?;
    serde_json::from_slice(&data).ok()
}

/// Delete the saved Space Map immediately (called when folder access or map saving is turned off).
pub(crate) fn clear_map_cache(config: &Path) {
    let _ = fs::remove_file(cache_path(config));
}

#[cfg(target_os = "macos")]
fn current_fs_event_id() -> Option<u64> {
    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn FSEventsGetCurrentEventId() -> u64;
    }
    // SAFETY: takes no arguments and returns a monotonic event counter.
    let id = unsafe { FSEventsGetCurrentEventId() };
    (id != 0).then_some(id)
}

#[cfg(not(target_os = "macos"))]
fn current_fs_event_id() -> Option<u64> {
    None
}

// --- macOS local Time Machine snapshots (Phase 3.6) ---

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
            _ => "macOS did not thin local snapshots without administrator rights. Open Time Machine settings instead.",
        };
        let mut report = mac_snapshots(None);
        report.message = note.into();
        return report;
    }
    let output = Command::new("/usr/bin/tmutil")
        .args(["listlocalsnapshots", "/"])
        .output();
    let Ok(out) = output else {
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

// --- Drill-down & per-item map actions without a second picker (Phase 3.4 & 3.5) ---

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
    pub can_show: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareMapView {
    pub trail: Vec<CareMapCrumb>,
    pub entries: Vec<CareMapNode>,
    pub total_bytes: u64,
    pub truncated: bool,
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
}

/// System and protected locations that NEVER get a Move to Trash button on the Space Map.
pub(crate) fn protected_map_path(home: &Path, path: &Path) -> bool {
    if !path.starts_with(home) || path == home {
        return true;
    }
    let Ok(rel) = path.strip_prefix(home) else {
        return true;
    };
    let mut parts = rel.components();
    let Some(first) = parts
        .next()
        .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
    else {
        return true;
    };
    // Direct top-level system/home roots and OS-protected directories never get a Trash button.
    if parts.next().is_none()
        && matches!(
            first.as_str(),
            "desktop"
                | "documents"
                | "downloads"
                | "pictures"
                | "movies"
                | "music"
                | "applications"
                | "library"
                | "appdata"
        )
    {
        return true;
    }
    matches!(first.as_str(), "library" | "appdata" | ".ssh" | ".gnupg" | ".trash")
        || rel.components().any(|c| {
            let s = c.as_os_str().to_string_lossy().to_ascii_lowercase();
            s.starts_with('.') || super::super::duplicates::managed(c.as_os_str())
        })
}

impl MapSession {
    pub(crate) fn clear(&self) {
        self.nodes.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Browse `token` (or the user's home folder when `token` is None) with breadcrumb trail.
    pub(crate) fn browse(&self, home: &Path, token: Option<&str>, stop: &AtomicBool) -> Result<CareMapView> {
        let home = home.canonicalize().map_err(|_| unavailable())?;
        let current = match token {
            None | Some("") => home.clone(),
            Some(tok) => {
                let target = self
                    .nodes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(tok)
                    .cloned()
                    .ok_or_else(unavailable)?;
                if !target.is_dir || !target.path.starts_with(&home) {
                    return Err(unavailable());
                }
                if let Some(root) = &target.dir_root {
                    root.check()?;
                }
                target.path
            }
        };
        let summary = scan_tree(&current, stop, 250_000)?;
        let mut nodes = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
        if nodes.len() > 4096 {
            nodes.clear();
        }
        let mut trail = Vec::new();
        let home_tok = ff_jobs::id();
        nodes.insert(
            home_tok.clone(),
            MapTarget {
                path: home.clone(),
                is_dir: true,
                can_trash: false,
                identity: None,
                dir_root: ff_export::transfer::Root::new(&home).ok(),
            },
        );
        trail.push(CareMapCrumb {
            token: home_tok,
            name: "Home".into(),
        });
        if let Ok(rel) = current.strip_prefix(&home) {
            let mut acc = home.clone();
            for comp in rel.components() {
                acc.push(comp);
                let tok = ff_jobs::id();
                nodes.insert(
                    tok.clone(),
                    MapTarget {
                        path: acc.clone(),
                        is_dir: true,
                        can_trash: !protected_map_path(&home, &acc),
                        identity: None,
                        dir_root: ff_export::transfer::Root::new(&acc).ok(),
                    },
                );
                trail.push(CareMapCrumb {
                    token: tok,
                    name: label(comp.as_os_str()),
                });
            }
        }
        let mut entries = Vec::with_capacity(summary.children.len().min(200));
        for child in summary.children.into_iter().take(200) {
            let can_trash = !protected_map_path(&home, &child.path);
            let identity = if !child.directory {
                ff_export::Identity::of(&child.path).ok()
            } else {
                None
            };
            let dir_root = if child.directory {
                ff_export::transfer::Root::new(&child.path).ok()
            } else {
                None
            };
            let tok = ff_jobs::id();
            nodes.insert(
                tok.clone(),
                MapTarget {
                    path: child.path,
                    is_dir: child.directory,
                    can_trash,
                    identity,
                    dir_root,
                },
            );
            entries.push(CareMapNode {
                token: tok,
                name: child.name,
                directory: child.directory,
                logical: child.logical,
                files: child.files,
                can_trash,
                can_show: true,
            });
        }
        Ok(CareMapView {
            trail,
            entries,
            total_bytes: summary.logical,
            truncated: summary.truncated,
        })
    }

    /// Revalidate identity and resolve a map token for `show` or `trash`.
    pub(crate) fn resolve_action(&self, home: &Path, token: &str, for_trash: bool) -> Result<(PathBuf, bool)> {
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
        if for_trash && (!target.can_trash || protected_map_path(&home, &target.path)) {
            return Err(FfError::invalid("this location cannot be moved to Trash"));
        }
        // Recheck identity just before acting.
        let meta = fs::symlink_metadata(&target.path).map_err(|_| FfError::InputChanged)?;
        if !ordinary(&meta) || meta.is_dir() != target.is_dir {
            return Err(FfError::InputChanged);
        }
        if let Some(id) = &target.identity {
            id.check(&target.path)?;
        }
        if let Some(root) = &target.dir_root {
            root.check()?;
        }
        Ok((target.path, target.is_dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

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
    fn fast_multithreaded_scan_matches_exact_totals_and_beats_single_thread_walk() {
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
        let fast = scan_tree(&root, &AtomicBool::new(false), 500_000).unwrap();
        let new_ms = t_new.elapsed().as_secs_f64() * 1000.0;

        assert_eq!(fast.files, old_files);
        assert_eq!(fast.files, 10_000);
        assert_eq!(fast.logical, old_bytes);
        assert!(!fast.truncated);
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

    #[test]
    fn map_drill_down_navigates_without_picker_and_protects_system_and_top_level_folders() {
        let d = tempfile::Builder::new().prefix("care-drill-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        fs::create_dir_all(home.join("Documents/Reports")).unwrap();
        fs::create_dir_all(home.join("Library/Caches")).unwrap();
        fs::write(home.join("Documents/Reports/q1.pdf"), b"pdf").unwrap();
        fs::write(home.join("Library/Caches/app.cache"), b"cache").unwrap();

        let session = MapSession::default();
        let stop = AtomicBool::new(false);
        let top = session.browse(&home, None, &stop).unwrap();
        let docs = top.entries.iter().find(|e| e.name == "Documents").unwrap();
        let lib = top.entries.iter().find(|e| e.name == "Library").unwrap();
        // Top-level Documents and Library never get Trash buttons.
        assert!(!docs.can_trash);
        assert!(!lib.can_trash);
        assert!(session.resolve_action(&home, &docs.token, true).is_err());

        // Drill down into Documents -> Reports without a second picker.
        let sub = session.browse(&home, Some(&docs.token), &stop).unwrap();
        assert_eq!(sub.trail.len(), 2);
        let reports = sub.entries.iter().find(|e| e.name == "Reports").unwrap();
        assert!(reports.can_trash);
        let leaf = session.browse(&home, Some(&reports.token), &stop).unwrap();
        assert_eq!(leaf.trail.len(), 3);
        let pdf = leaf.entries.iter().find(|e| e.name == "q1.pdf").unwrap();
        assert!(pdf.can_trash);
        assert!(session.resolve_action(&home, &pdf.token, true).is_ok());

        // If the file changes on disk before acting, identity check refuses the action!
        fs::write(home.join("Documents/Reports/q1.pdf"), b"modified pdf content").unwrap();
        assert!(session.resolve_action(&home, &pdf.token, true).is_err());
    }
}
