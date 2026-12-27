use super::{CareBackup, CareFileUse};
use std::{
    fs::{self, File, Metadata},
    io::Read,
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::Path,
    time::{Duration, Instant},
};

fn small(path: &Path, limit: u64) -> Option<String> {
    let mut text = String::new();
    File::open(path).ok()?.take(limit + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= limit).then_some(text)
}

fn mount_allowed(path: &Path, mounts: &str) -> Option<bool> {
    let mut root = false;
    for row in mounts.lines() {
        let (info, kind) = row.split_once(" - ")?;
        let point = info
            .split_ascii_whitespace()
            .nth(4)?
            .replace("\\040", " ")
            .replace("\\011", "\t")
            .replace("\\012", "\n")
            .replace("\\134", "\\");
        root |= point == "/";
        if path.starts_with(&point)
            && !matches!(
                kind.split_ascii_whitespace().next()?,
                "ext2"
                    | "ext3"
                    | "ext4"
                    | "xfs"
                    | "btrfs"
                    | "f2fs"
                    | "zfs"
                    | "tmpfs"
                    | "overlay"
                    | "exfat"
                    | "ntfs"
                    | "ntfs3"
                    | "vfat"
                    | "bcachefs"
                    | "erofs"
                    | "rootfs"
                    | "ramfs"
            )
        {
            return Some(false);
        }
    }
    Some(root)
}

fn mounted_device(line: &str) -> Option<&str> {
    let (meta, details) = line.split_once(" - ")?;
    let mut fields = meta.split_ascii_whitespace();
    let id = fields.nth(2)?;
    let (major, minor) = id.split_once(':')?;
    if major.parse::<u32>().ok()? == 0
        || minor.parse::<u32>().is_err()
        || fields.next()? != "/"
        || fields.next()? == "/"
        || !details.split_ascii_whitespace().nth(1)?.starts_with("/dev/")
    {
        return None;
    }
    Some(id)
}

fn usb_disk(topology: &Path) -> bool {
    topology.starts_with("../../devices")
        && topology.iter().any(|part| {
            part.to_str()
                .and_then(|v| v.strip_prefix("usb"))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        && topology.iter().any(|part| part == "block")
}

pub(super) fn external_drive() -> bool {
    // Only the kernel mount table and sysfs link names are consulted. A missing USB
    // ancestor may be a non-USB drive, encrypted mapping or inaccessible metadata.
    let Some(table) = small(Path::new("/proc/self/mountinfo"), 1024 * 1024) else {
        return false;
    };
    table
        .lines()
        .filter_map(mounted_device)
        .take(256)
        .any(|id| fs::read_link(Path::new("/sys/dev/block").join(id)).is_ok_and(|topology| usb_disk(&topology)))
}

pub(super) fn local_mount(path: &Path) -> bool {
    small(Path::new("/proc/self/mountinfo"), 1024 * 1024)
        .and_then(|mounts| mount_allowed(path, &mounts))
        .unwrap_or(false)
}

fn field(text: &str, key: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(key))?
        .trim()
        .parse()
        .ok()
}

fn matches(text: &str, mount: u64, ino: u64, volume: bool) -> bool {
    field(text, "mnt_id:") == Some(mount) && (volume || field(text, "ino:") == Some(ino))
}

fn mount_id(path: &Path, before: &Metadata, volume: bool) -> Option<u64> {
    // O_PATH only pins the selected inode. Drop before scanning to avoid self-matches.
    let fd = File::options()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let item = fd.metadata().ok()?;
    if item.dev() != before.dev() || item.ino() != before.ino() {
        return None;
    }
    let text = small(Path::new(&format!("/proc/self/fdinfo/{}", fd.as_raw_fd())), 1024)?;
    // Older kernels expose a mount id without a usable inode. On those hosts
    // we can still inspect a drive, but cannot distinguish one selected file.
    if !volume && field(&text, "ino:") != Some(before.ino()) {
        return None;
    }
    field(&text, "mnt_id:")
}

pub(super) fn applications(path: &Path, before: &Metadata, out: &mut CareFileUse) -> Option<()> {
    let mount = mount_id(path, before, out.volume)?;
    // SAFETY: geteuid takes no inputs.
    let uid = unsafe { libc::geteuid() };
    let deadline = Instant::now() + Duration::from_millis(1800);
    let mut remaining = 32768;
    for (i, entry) in fs::read_dir("/proc").ok()?.enumerate() {
        if i >= 4096 || Instant::now() >= deadline {
            out.partial = true;
            break;
        }
        let Ok(entry) = entry else {
            out.partial = true;
            continue;
        };
        if entry.file_name().to_string_lossy().parse::<u32>().is_err() {
            continue;
        }
        let dir = entry.path();
        let owned = || dir.metadata().is_ok_and(|m| m.uid() == uid);
        if !owned() {
            continue;
        }
        let Ok(fds) = fs::read_dir(dir.join("fdinfo")) else {
            out.partial = true;
            continue;
        };
        for fd in fds {
            if remaining == 0 || Instant::now() >= deadline {
                out.partial = true;
                return Some(());
            }
            remaining -= 1;
            // Only kernel fdinfo is read. Never follow another process's file descriptors.
            let Some(text) = fd.ok().and_then(|entry| small(&entry.path(), 4096)) else {
                out.partial = true;
                continue;
            };
            if matches(&text, mount, before.ino(), out.volume) {
                let name = small(&dir.join("comm"), 160).map(|name| name.trim_end_matches('\n').to_owned());
                out.record(name.filter(|_| owned()));
                break;
            }
        }
    }
    Some(())
}

// Timeshift's directory label is local wall-clock time. An edited marker
// can have a much newer modification time than the snapshot it describes.
fn snapshot_time(name: &str) -> Option<u64> {
    if name.len() != 19
        || !name.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 | 13 | 16 => b == b'-',
            10 => b == b'_',
            _ => b.is_ascii_digit(),
        })
    {
        return None;
    }
    // SAFETY: tm contains integer fields and a nullable zone pointer. All date
    // inputs are initialized below and tm_isdst asks libc to resolve local DST.
    let mut time: libc::tm = unsafe { std::mem::zeroed() };
    time.tm_year = name[0..4].parse::<i32>().ok()? - 1900;
    time.tm_mon = name[5..7].parse::<i32>().ok()? - 1;
    time.tm_mday = name[8..10].parse().ok()?;
    time.tm_hour = name[11..13].parse().ok()?;
    time.tm_min = name[14..16].parse().ok()?;
    time.tm_sec = name[17..19].parse().ok()?;
    time.tm_isdst = -1;
    let fields = |t: &libc::tm| [t.tm_year, t.tm_mon, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec];
    let expected = fields(&time);
    // SAFETY: mktime receives a writable, initialized tm. Reject any normalized dates.
    let seconds = unsafe { libc::mktime(&mut time) };
    if fields(&time) != expected {
        return None;
    }
    u64::try_from(seconds).ok()?.checked_mul(1000)
}

fn latest(root: &Path) -> Option<u64> {
    if !super::local(root)?.is_dir() {
        return None;
    }
    let deadline = Instant::now() + Duration::from_millis(700);
    let mut latest = None;
    for (i, entry) in fs::read_dir(root).ok()?.enumerate() {
        if i >= 256 || Instant::now() >= deadline {
            return None;
        }
        let entry = entry.ok()?;
        let Some(recorded) = snapshot_time(entry.file_name().to_str()?) else {
            continue;
        };
        let path = entry.path();
        let Some(info) = super::local(&path.join("info.json")) else {
            continue;
        };
        if !info.is_file()
            || info.len() == 0
            || !["localhost", "@"]
                .iter()
                .any(|name| super::local(&path.join(name)).is_some_and(|m| m.is_dir()))
        {
            continue;
        }
        latest = latest.max(Some(recorded));
    }
    latest
}

pub(super) fn backup() -> CareBackup {
    let recorded =
        latest(Path::new("/timeshift/snapshots")).max(latest(Path::new("/run/timeshift/backup/timeshift/snapshots")));
    CareBackup::observed("Timeshift", true, recorded)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_remote_mounts_and_ambiguous_fd_matches() {
        let mounts = "1 2 0:1 / / rw - ext4 disk rw\n2 3 0:4 / /remote\\040files rw - nfs share rw";
        assert_eq!(mount_allowed(Path::new("/remote files/a"), mounts), Some(false));
        assert_eq!(mount_allowed(Path::new("/remote files2/a"), mounts), Some(true));
        let info = "mnt_id:\t3\nino:\t12\n";
        assert!(matches(info, 3, 12, false));
        assert!(matches(info, 3, 20, true));
        assert!(!matches(info, 3, 20, false));
        assert!(!matches(info, 4, 12, false));
    }
    #[test]
    fn only_a_local_mount_and_real_usb_topology_match() {
        assert_eq!(
            mounted_device("4 1 8:16 / /mnt/disk rw - ext4 /dev/sdb rw"),
            Some("8:16")
        );
        assert_eq!(mounted_device("4 1 8:16 / / rw - ext4 /dev/sdb rw"), None);
        assert_eq!(mounted_device("4 1 0:29 / /mnt/disk rw - nfs host rw"), None);
        assert!(usb_disk(Path::new("../../devices/pci/usb1/host0/block/sdb/sdb1")));
        assert!(!usb_disk(Path::new("../../devices/virtual/block/usb_backup")));
    }
    #[test]
    fn timeshift_requires_both_record_and_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let path = root.join("2025-11-17_19-30-02");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("info.json"), b"{}").unwrap();
        assert_eq!(latest(&root), None);
        fs::create_dir(path.join("localhost")).unwrap();
        let expected = snapshot_time("2025-11-17_19-30-02");
        assert!(expected.is_some());
        assert_eq!(latest(&root), expected);
        assert!(snapshot_time("2025-02-29_19-30-02").is_none());
        assert!(snapshot_time("2025-13-01_26-30-02").is_none());
    }
}
