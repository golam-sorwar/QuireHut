//! Allocation metadata only. In particular, never open file data to measure placeholders.
use super::{CareDriveVolume, MAX_BYTES};
use std::{fs, path::Path};

#[cfg(unix)]
pub(super) fn allocated(_: &fs::DirEntry, meta: &fs::Metadata) -> Option<u64> {
    super::super::allocation(meta)
}

#[cfg(windows)]
pub(super) fn allocated(entry: &fs::DirEntry, meta: &fs::Metadata) -> Option<u64> {
    use std::{
        mem::size_of,
        os::windows::{
            fs::{MetadataExt, OpenOptionsExt},
            io::AsRawHandle,
        },
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FileCompressionInfo, FileStandardInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_COMPRESSED,
        FILE_ATTRIBUTE_SPARSE_FILE, FILE_COMPRESSION_INFO, FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_STANDARD_INFO,
    };
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(entry.path())
        .ok()?;
    let checked = file.metadata().ok()?;
    if !super::ordinary(&checked)
        || !checked.is_file()
        || meta.len() != checked.len()
        || meta.modified().ok() != checked.modified().ok()
    {
        return None;
    }
    let handle = file.as_raw_handle();
    let compressed = checked.file_attributes() & (FILE_ATTRIBUTE_COMPRESSED | FILE_ATTRIBUTE_SPARSE_FILE) != 0;
    // SAFETY: the live metadata-only handle and output buffers are valid for the duration of the query.
    let bytes = unsafe {
        if compressed {
            let mut info = FILE_COMPRESSION_INFO::default();
            if GetFileInformationByHandleEx(
                handle,
                FileCompressionInfo,
                (&raw mut info).cast(),
                size_of::<FILE_COMPRESSION_INFO>() as u32,
            ) == 0
            {
                return None;
            }
            info.CompressedFileSize
        } else {
            let mut info = FILE_STANDARD_INFO::default();
            if GetFileInformationByHandleEx(
                handle,
                FileStandardInfo,
                (&raw mut info).cast(),
                size_of::<FILE_STANDARD_INFO>() as u32,
            ) == 0
            {
                return None;
            }
            info.AllocationSize
        }
    };
    u64::try_from(bytes).ok().filter(|n| *n <= MAX_BYTES)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn additional(_: &Path, _: u64, _: u64) -> Option<u64> {
    None
}

#[cfg(target_os = "macos")]
pub(super) fn additional(path: &Path, free: u64, capacity: u64) -> Option<u64> {
    use std::{
        ffi::c_void,
        os::unix::ffi::OsStrExt,
        ptr::{null, null_mut},
    };
    type Ref = *const c_void;
    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {
        static NSURLVolumeAvailableCapacityForImportantUsageKey: Ref;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(allocator: Ref, path: *const u8, size: isize, directory: u8) -> Ref;
        fn CFURLCopyResourcePropertyForKey(url: Ref, key: Ref, value: *mut Ref, error: *mut Ref) -> u8;
        fn CFRelease(value: Ref);
        fn CFGetTypeID(value: Ref) -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFNumberGetValue(value: Ref, kind: isize, output: *mut c_void) -> u8;
    }
    let bytes = path.as_os_str().as_bytes();
    // SAFETY: NSURL and NSString bridge to CFURL and CFString. The value is retained until its
    // type has been checked and copied as kCFNumberSInt64Type. Both Create/Copy results are released.
    unsafe {
        let url = CFURLCreateFromFileSystemRepresentation(null(), bytes.as_ptr(), bytes.len() as isize, 1);
        if url.is_null() {
            return None;
        }
        let mut value = null();
        let ok = CFURLCopyResourcePropertyForKey(
            url,
            NSURLVolumeAvailableCapacityForImportantUsageKey,
            &raw mut value,
            null_mut(),
        );
        CFRelease(url);
        if value.is_null() {
            return None;
        }
        let mut reported = 0i64;
        let number = ok != 0
            && CFGetTypeID(value) == CFNumberGetTypeID()
            && CFNumberGetValue(value, 4, (&raw mut reported).cast()) != 0;
        CFRelease(value);
        let available = u64::try_from(reported).ok()?;
        (number && available <= capacity)
            .then(|| available.checked_sub(free))
            .flatten()
    }
}

fn describe(path: &Path, name: String) -> Option<CareDriveVolume> {
    if name.is_empty() || !super::super::insight::local_mount(path) {
        return None;
    }
    let (free, capacity) = ff_export::disk::space(path)?;
    (capacity > 0 && capacity >= free && capacity <= MAX_BYTES).then_some(CareDriveVolume { name, free, capacity })
}

#[cfg(target_os = "macos")]
pub(super) fn volumes(home: &Path) -> Vec<CareDriveVolume> {
    use std::{
        ffi::{CStr, OsStr},
        mem::size_of_val,
        os::unix::ffi::OsStrExt,
    };
    // SAFETY: statfs is a plain C record. MNT_NOWAIT only consults the kernel's cached mount table.
    let mut mounts: Vec<libc::statfs> = (0..256).map(|_| unsafe { std::mem::zeroed() }).collect();
    // SAFETY: mounts has room for exactly the supplied size.
    let count = unsafe {
        libc::getfsstat(
            mounts.as_mut_ptr(),
            size_of_val(mounts.as_slice()) as i32,
            libc::MNT_NOWAIT,
        )
    };
    if count <= 0 || count as usize >= mounts.len() {
        return vec![];
    }
    mounts
        .iter()
        .take(count as usize)
        .filter_map(|m| {
            if m.f_flags & libc::MNT_LOCAL as u32 == 0 {
                return None;
            }
            let bytes = m.f_mntonname.map(|c| c as u8);
            let path = Path::new(OsStr::from_bytes(CStr::from_bytes_until_nul(&bytes).ok()?.to_bytes()));
            if path.parent()? != Path::new("/Volumes") || home.starts_with(path) {
                return None;
            }
            describe(path, super::label(path.file_name()?))
        })
        .take(16)
        .collect()
}

#[cfg(target_os = "linux")]
pub(super) fn volumes(home: &Path) -> Vec<CareDriveVolume> {
    use std::io::Read;
    let mut text = String::new();
    if fs::File::open("/proc/self/mountinfo")
        .and_then(|f| f.take(1 << 20).read_to_string(&mut text))
        .is_err()
    {
        return vec![];
    }
    text.lines()
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            if !right.split_ascii_whitespace().nth(1)?.starts_with("/dev/") {
                return None;
            }
            let root = left.split_ascii_whitespace().nth(4)?.replace("\\040", " ");
            let path = Path::new(&root);
            if !["/media", "/run/media", "/mnt"]
                .iter()
                .any(|base| path.starts_with(base))
                || home.starts_with(path)
            {
                return None;
            }
            describe(path, super::label(path.file_name()?))
        })
        .take(16)
        .collect()
}

#[cfg(windows)]
pub(super) fn volumes(home: &Path) -> Vec<CareDriveVolume> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    // SAFETY: GetLogicalDrives takes no arguments.
    let mask = unsafe { GetLogicalDrives() };
    (b'A'..=b'Z')
        .filter_map(|letter| {
            let root = [letter as u16, 58, 92, 0];
            // SAFETY: root is a NUL-terminated drive designator. Ignore remote and optical drives.
            if mask & (1u32 << (letter - b'A')) == 0 || !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3) {
                return None;
            }
            let path = format!("{}:\\", letter as char);
            if home.starts_with(&path) || home.starts_with(format!("\\\\?\\{path}")) {
                return None;
            }
            describe(Path::new(&path), format!("Drive {}", letter as char))
        })
        .take(16)
        .collect()
}
