use super::{CareBackup, CareFileUse};
use std::{
    ffi::{c_char, c_void, CStr, CString, OsStr},
    fs::Metadata,
    mem::{size_of, size_of_val},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn proc_listpidspath(kind: u32, id: u32, path: *const c_char, flags: u32, out: *mut c_void, bytes: i32) -> i32;
}

fn cached_mounts() -> Option<Vec<libc::statfs>> {
    // SAFETY: statfs is a plain C record. MNT_NOWAIT only consults the cached mount table.
    let mut mounts: Vec<libc::statfs> = (0..256).map(|_| unsafe { std::mem::zeroed() }).collect();
    // SAFETY: mounts has room for exactly the supplied number of bytes.
    let n = unsafe {
        libc::getfsstat(
            mounts.as_mut_ptr(),
            size_of_val(mounts.as_slice()) as i32,
            libc::MNT_NOWAIT,
        )
    };
    if n <= 0 || n as usize >= mounts.len() {
        return None;
    }
    mounts.truncate(n as usize);
    Some(mounts)
}

pub(super) fn local_mount(path: &Path) -> bool {
    let Some(mounts) = cached_mounts() else { return false };
    let mut root = false;
    for mount in &mounts {
        let bytes = mount.f_mntonname.map(|c| c as u8);
        let Ok(name) = CStr::from_bytes_until_nul(&bytes) else {
            return false;
        };
        let point = Path::new(OsStr::from_bytes(name.to_bytes()));
        root |= point == Path::new("/");
        if path.starts_with(point) && mount.f_flags & libc::MNT_LOCAL as u32 == 0 {
            return false;
        }
    }
    root
}

fn process_name(pid: i32, uid: u32) -> Option<String> {
    // SAFETY: taskallinfo is a C structure of integers. Require a full-size reply,
    // a matching pid and the current user before reading the bounded name.
    let mut info: libc::proc_taskallinfo = unsafe { std::mem::zeroed() };
    let size = size_of_val(&info) as i32;
    // SAFETY: PROC_PIDTASKALLINFO writes into the matching record of exactly size bytes.
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTASKALLINFO, 0, (&raw mut info).cast(), size) };
    let b = info.pbsd;
    if n != size || b.pbi_uid != uid || b.pbi_pid != pid as u32 {
        return None;
    }
    let bytes = b.pbi_name.map(|c| c as u8);
    Some(CStr::from_bytes_until_nul(&bytes).ok()?.to_str().ok()?.to_owned())
}

/// The kernel's vnode_fdinfo, which libc does not define. The size is checked with every reply.
#[repr(C)]
struct OpenFile {
    flags: u32,
    status: u32,
    offset: libc::off_t,
    kind: i32,
    guard: u32,
    node: libc::vnode_info,
}
const _: () = assert!(size_of::<OpenFile>() == 176 && size_of::<libc::proc_fdinfo>() == 8);

const MAX_DESCRIPTORS: usize = 1 << 18;

/// Why a question failed. Only a closed file or an ended process is certain not to use anything.
fn over(error: Option<i32>) -> bool {
    matches!(error, Some(libc::EBADF | libc::ESRCH))
}

fn descriptors(pid: i32, most: usize) -> std::io::Result<Vec<libc::proc_fdinfo>> {
    let each = size_of::<libc::proc_fdinfo>();
    let ask = |out: *mut c_void, size: i32| {
        // SAFETY: __error points to this thread's errno. A process without files answers 0 and leaves errno alone.
        // The second call writes at most size bytes, and out is either writable for that many or null with none.
        let bytes = unsafe {
            *libc::__error() = 0;
            libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, out, size)
        };
        let error = std::io::Error::last_os_error();
        match usize::try_from(bytes) {
            Ok(0) | Err(_) if error.raw_os_error() != Some(0) => Err(error),
            bytes => Ok(bytes.unwrap_or(0)),
        }
    };
    let mut bytes = ask(null_mut(), 0)?;
    for _ in 0..4 {
        let room = bytes / each + 64;
        if room > most {
            break;
        }
        let mut list = vec![
            libc::proc_fdinfo {
                proc_fd: 0,
                proc_fdtype: 0
            };
            room
        ];
        let size = size_of_val(list.as_slice());
        bytes = ask(list.as_mut_ptr().cast(), size as i32)?;
        // A full buffer means that more files were opened meanwhile.
        if bytes < size {
            list.truncate(bytes / each);
            return Ok(list);
        }
    }
    Err(std::io::ErrorKind::OutOfMemory.into())
}

/// Whether a process has the file, or any file on the drive, open now. `None` if it could not be looked at in full.
fn has_open(pid: i32, item: &Metadata, volume: bool) -> Option<bool> {
    let list = match descriptors(pid, MAX_DESCRIPTORS) {
        Ok(list) => list,
        Err(e) => return over(e.raw_os_error()).then_some(false),
    };
    let size = size_of::<OpenFile>() as i32;
    let mut complete = true;
    for fd in list
        .iter()
        .filter(|fd| fd.proc_fdtype == libc::PROX_FDTYPE_VNODE as u32)
    {
        // SAFETY: OpenFile is a C record of integers, for which zero is a valid value.
        let mut open: OpenFile = unsafe { std::mem::zeroed() };
        // SAFETY: PROC_PIDFDVNODEINFO (1) writes at most size bytes into the matching, writable record.
        let n = unsafe { libc::proc_pidfdinfo(pid, fd.proc_fd, 1, (&raw mut open).cast(), size) };
        if n != size {
            complete &= over(std::io::Error::last_os_error().raw_os_error());
            continue;
        }
        // Finder and similar only wait for changes and do not use the file.
        if open.flags & libc::O_EVTONLY as u32 != 0 {
            continue;
        }
        let at = &open.node.vi_stat;
        if at.vst_dev == item.dev() as u32 && (volume || at.vst_ino == item.ino()) {
            return Some(true);
        }
    }
    complete.then_some(false)
}

/// The processes of this user, and whether the list may be cut short.
fn listed(uid: u32, path: Option<(&CStr, bool)>, room: usize) -> Option<(Vec<i32>, bool)> {
    let mut ids = vec![0i32; room];
    let size = size_of_val(ids.as_slice()) as i32;
    let out = ids.as_mut_ptr().cast();
    // SAFETY: PROC_UID_ONLY (4), EXCLUDE_EVTONLY (2), PATH_IS_VOLUME (1).
    // The path is NUL-terminated and the byte count matches the writable pid buffer.
    let bytes = unsafe {
        match path {
            Some((path, volume)) => proc_listpidspath(4, uid, path.as_ptr(), 2 | u32::from(volume), out, size),
            None => libc::proc_listpids(4, uid, out, size),
        }
    };
    ids.truncate(usize::try_from(bytes).ok()? / size_of::<i32>());
    Some((ids, bytes >= size))
}

/// Adds the processes that use the item to `users`. False if one could not be looked at, or time ran out.
fn ask_the_rest(users: &mut Vec<i32>, all: &[i32], until: Instant, uses: impl Fn(i32) -> Option<bool>) -> bool {
    let mut complete = true;
    for &pid in all {
        if users.contains(&pid) {
            continue;
        }
        if Instant::now() >= until {
            return false;
        }
        match uses(pid) {
            Some(true) => users.push(pid),
            Some(false) => {}
            None => complete = false,
        }
    }
    complete
}

pub(super) fn applications(path: &Path, before: &Metadata, out: &mut CareFileUse) -> Option<()> {
    let until = Instant::now() + Duration::from_millis(1800);
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: geteuid takes no inputs.
    let uid = unsafe { libc::geteuid() };
    // This also finds mapped files and working folders. But it gives up on a process without
    // a word if one of its files closes meanwhile or cannot be read. So ask the others again.
    let (mut users, cut) = listed(uid, Some((&path, out.volume)), 256)?;
    let (all, more) = listed(uid, None, 16384)?;
    let complete = ask_the_rest(&mut users, &all, until, |pid| has_open(pid, before, out.volume));
    out.partial = cut || more || !complete;
    for pid in users {
        out.record(process_name(pid, uid));
    }
    Some(())
}

type Ref = *const c_void;
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanFalse: Ref;
    fn CFStringGetTypeID() -> usize;
    fn CFStringGetCString(string: Ref, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
    static kCFPreferencesAnyUser: Ref;
    static kCFPreferencesAnyHost: Ref;
    fn CFPreferencesCopyValue(key: Ref, application: Ref, user: Ref, host: Ref) -> Ref;
    fn CFStringCreateWithCString(allocator: Ref, string: *const c_char, encoding: u32) -> Ref;
    fn CFRelease(value: Ref);
    fn CFGetTypeID(value: Ref) -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(array: Ref) -> isize;
    fn CFArrayGetValueAtIndex(array: Ref, index: isize) -> Ref;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFDictionaryGetValue(dict: Ref, key: Ref) -> Ref;
    fn CFDateGetTypeID() -> usize;
    fn CFDateGetAbsoluteTime(date: Ref) -> f64;
}

#[link(name = "DiskArbitration", kind = "framework")]
unsafe extern "C" {
    static kDADiskDescriptionDeviceInternalKey: Ref;
    static kDADiskDescriptionDeviceProtocolKey: Ref;
    fn DASessionCreate(allocator: Ref) -> Ref;
    fn DADiskCreateFromBSDName(allocator: Ref, session: Ref, name: *const c_char) -> Ref;
    fn DADiskCopyDescription(disk: Ref) -> Ref;
}

struct Owned(Ref);
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: each owner holds one Create/Copy result, released exactly once.
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}

fn string(key: &CStr) -> Option<Owned> {
    // SAFETY: null selects the default allocator. key is a live NUL-terminated UTF-8 literal.
    let raw = unsafe { CFStringCreateWithCString(null(), key.as_ptr(), 0x0800_0100) };
    (!raw.is_null()).then_some(Owned(raw))
}

fn physical_external(protocol: &[u8]) -> bool {
    matches!(
        protocol,
        b"USB" | b"Thunderbolt" | b"FireWire" | b"Secure Digital" | b"PCI-Express"
    )
}

pub(super) fn external_drive() -> bool {
    let Some(mounts) = cached_mounts() else { return false };
    // SAFETY: null selects the default allocator. The owner releases the local session.
    let session = Owned(unsafe { DASessionCreate(null()) });
    if session.0.is_null() {
        return false;
    }
    for mount in &mounts {
        if mount.f_flags & libc::MNT_LOCAL as u32 == 0 {
            continue;
        }
        let point = mount.f_mntonname.map(|c| c as u8);
        let source = mount.f_mntfromname.map(|c| c as u8);
        let Ok(at) = CStr::from_bytes_until_nul(&point) else {
            continue;
        };
        let Ok(bsd) = CStr::from_bytes_until_nul(&source) else {
            continue;
        };
        if !at.to_bytes().starts_with(b"/Volumes/") || !bsd.to_bytes().starts_with(b"/dev/disk") {
            continue;
        }
        // SAFETY: use only the NUL-terminated BSD name from the cached local mount table.
        // Each created object remains owned while its borrowed values are used. Protocol
        // is type checked before copying to a size-bounded, UTF-8 output buffer.
        unsafe {
            let disk = Owned(DADiskCreateFromBSDName(null(), session.0, bsd.as_ptr()));
            if disk.0.is_null() {
                continue;
            }
            let info = Owned(DADiskCopyDescription(disk.0));
            if info.0.is_null() || CFDictionaryGetValue(info.0, kDADiskDescriptionDeviceInternalKey) != kCFBooleanFalse
            {
                continue;
            }
            let protocol = CFDictionaryGetValue(info.0, kDADiskDescriptionDeviceProtocolKey);
            let mut buffer = [0u8; 64];
            if !protocol.is_null()
                && CFGetTypeID(protocol) == CFStringGetTypeID()
                && CFStringGetCString(protocol, buffer.as_mut_ptr().cast(), buffer.len() as isize, 0x0800_0100) != 0
                && CStr::from_bytes_until_nul(&buffer).is_ok_and(|name| physical_external(name.to_bytes()))
            {
                return true;
            }
        }
    }
    false
}

fn snapshot_date() -> Option<u64> {
    // Use locally cached destination records only. Do not mount or inspect backup destinations.
    let domain = string(c"com.apple.TimeMachine")?;
    let key = string(c"Destinations")?;
    let dates_key = string(c"SnapshotDates")?;
    let mut latest = None;
    // SAFETY: the string owners stay live throughout. Each borrowed child is type checked
    // and used only while the copied preferences array is retained. Indices stay in bounds.
    unsafe {
        let prefs = Owned(CFPreferencesCopyValue(
            key.0,
            domain.0,
            kCFPreferencesAnyUser,
            kCFPreferencesAnyHost,
        ));
        if prefs.0.is_null() || CFGetTypeID(prefs.0) != CFArrayGetTypeID() {
            return None;
        }
        let count = CFArrayGetCount(prefs.0);
        if count > 32 {
            return None;
        }
        for i in 0..count {
            let item = CFArrayGetValueAtIndex(prefs.0, i);
            if item.is_null() || CFGetTypeID(item) != CFDictionaryGetTypeID() {
                continue;
            }
            let dates = CFDictionaryGetValue(item, dates_key.0);
            if dates.is_null() || CFGetTypeID(dates) != CFArrayGetTypeID() {
                continue;
            }
            let size = CFArrayGetCount(dates);
            for j in (size - 1024).max(0)..size {
                let date = CFArrayGetValueAtIndex(dates, j);
                if date.is_null() || CFGetTypeID(date) != CFDateGetTypeID() {
                    continue;
                }
                let unix = CFDateGetAbsoluteTime(date) + 978_307_200.0;
                if unix.is_finite() {
                    latest = latest.max(Some((unix * 1000.0) as u64));
                }
            }
        }
    }
    latest
}

pub(super) fn backup() -> CareBackup {
    CareBackup::observed("Time Machine", true, snapshot_date())
}

#[cfg(test)]
mod tests {
    use super::*;
    // People delete files after reading that nothing uses them.
    #[test]
    fn only_a_closed_file_or_an_ended_program_counts_as_not_using_it() {
        assert!(over(Some(libc::EBADF)) && over(Some(libc::ESRCH)));
        for error in [libc::EPERM, libc::EACCES, libc::ENOENT, libc::ENOMEM, libc::EINVAL, 0] {
            assert!(!over(Some(error)), "{error}");
        }
        assert!(!over(None));
        let item = std::fs::metadata("/").unwrap();
        let mut ended = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        ended.wait().unwrap();
        assert_eq!(has_open(ended.id() as i32, &item, false), Some(false));
        // SAFETY: geteuid takes no inputs.
        if unsafe { libc::geteuid() } != 0 {
            // The first process belongs to the system and does not show its files.
            assert_eq!(has_open(1, &item, false), None);
        }
    }

    #[test]
    fn a_list_that_is_too_long_or_a_program_that_cannot_be_read_leaves_the_answer_incomplete() {
        let own = std::process::id() as i32;
        assert!(descriptors(own, MAX_DESCRIPTORS).is_ok_and(|list| !list.is_empty()));
        let error = descriptors(own, 1).unwrap_err();
        assert!(!over(error.raw_os_error()));
        // SAFETY: geteuid takes no inputs.
        let uid = unsafe { libc::geteuid() };
        assert!(listed(uid, None, 1).unwrap().1);
        assert!(!listed(uid, None, 16384).unwrap().1);
        let later = Instant::now() + Duration::from_secs(60);
        let mut users = vec![4];
        assert!(ask_the_rest(&mut users, &[4, 5, 6], later, |pid| Some(pid == 6)));
        assert_eq!(users, [4, 6]);
        assert!(!ask_the_rest(&mut users, &[5, 7], later, |pid| (pid == 7).then_some(true)));
        assert_eq!(users, [4, 6, 7]);
        assert!(!ask_the_rest(&mut users, &[8], Instant::now(), |_| Some(false)));
    }

    #[test]
    fn disk_images_and_networks_do_not_count_as_external_storage() {
        assert!(physical_external(b"USB"));
        assert!(!physical_external(b"Disk Image"));
        assert!(!physical_external(b"SMB"));
    }
}
