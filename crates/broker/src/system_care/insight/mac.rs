use super::{CareBackup, CareFileUse};
use std::{
    ffi::{c_char, c_void, CStr, CString, OsStr},
    fs::Metadata,
    mem::{size_of, size_of_val},
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr::null,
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

pub(super) fn applications(path: &Path, _: &Metadata, out: &mut CareFileUse) -> Option<()> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut ids = [0i32; 256];
    // SAFETY: geteuid takes no inputs.
    let uid = unsafe { libc::geteuid() };
    // SAFETY: PROC_UID_ONLY (4), EXCLUDE_EVTONLY (2), PATH_IS_VOLUME (1).
    // The path is NUL-terminated and the byte count matches the writable pid buffer.
    let bytes = unsafe {
        proc_listpidspath(
            4,
            uid,
            path.as_ptr(),
            2 | u32::from(out.volume),
            ids.as_mut_ptr().cast(),
            size_of_val(&ids) as i32,
        )
    };
    if bytes < 0 {
        return None;
    }
    out.partial = bytes as usize >= size_of_val(&ids);
    for pid in ids.into_iter().take(bytes as usize / size_of::<i32>()) {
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
    #[test]
    fn disk_images_and_networks_do_not_count_as_external_storage() {
        assert!(physical_external(b"USB"));
        assert!(!physical_external(b"Disk Image"));
        assert!(!physical_external(b"SMB"));
    }
}
