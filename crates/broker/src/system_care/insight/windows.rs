use super::{CareBackup, CareFileUse};
use std::{fs::Metadata, mem::size_of_val, os::windows::ffi::OsStrExt, path::Path, ptr::null};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_SUCCESS},
    Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, QueryDosDeviceW},
    System::{
        EventLog::*,
        ProcessStatus::K32EnumProcesses,
        RemoteDesktop::ProcessIdToSessionId,
        RestartManager::*,
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_NATIVE, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

// Compare NT volume names in memory. A drive letter alone can be remapped and
// querying remote mappings through a filesystem call could wake a network share.
fn device(path: &Path) -> Option<String> {
    use std::path::{Component, Prefix};
    let Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    let key = [letter as u16, b':' as u16, 0];
    let mut buffer = [0u16; 512];
    // SAFETY: the name is NUL terminated, and the capacity counts UTF-16 code units.
    let len = unsafe { QueryDosDeviceW(key.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    let end = buffer.get(..len)?.iter().position(|v| *v == 0)?;
    let target = String::from_utf16(&buffer[..end]).ok()?;
    let number = target.strip_prefix(r"\Device\HarddiskVolume")?;
    (!number.is_empty() && number.bytes().all(|v| v.is_ascii_digit())).then_some(target)
}

pub(super) fn external_drive() -> bool {
    // SAFETY: the OS returns a logical-drive bitmask and takes no inputs.
    let mask = unsafe { GetLogicalDrives() };
    (b'A'..=b'Z').any(|letter| {
        let path = format!("{}:\\", letter as char);
        if mask & (1u32 << (letter - b'A')) == 0 || device(Path::new(&path)).is_none() {
            return false;
        }
        let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
        // SAFETY: root is a NUL-terminated drive root, already verified as a local device.
        // DRIVE_REMOVABLE is positive evidence only. Some USB drives present as fixed.
        unsafe { GetDriveTypeW(root.as_ptr()) == 2 }
    })
}

pub(super) fn local_mount(path: &Path) -> bool {
    device(path).is_some()
        && !path
            .components()
            .any(|c| matches!(c,std::path::Component::Normal(n) if n.to_string_lossy().contains(':')))
}

fn image_label(image: &str, device: &str) -> Option<String> {
    // Match a full component. Volume1 and Volume10 are different volumes.
    let tail = image.strip_prefix(device)?.strip_prefix('\\')?;
    let file = tail.rsplit('\\').next()?;
    Some(file.strip_suffix(".exe").unwrap_or(file).to_owned())
}

fn volume_apps(path: &Path, out: &mut CareFileUse) -> Option<()> {
    let drive = device(path)?;
    let mut pids = [0u32; 4096];
    let (mut bytes, mut sid) = (0, 0);
    // SAFETY: both DWORD outputs are writable, and the PID buffer is sized in bytes.
    unsafe {
        if ProcessIdToSessionId(std::process::id(), &mut sid) == 0
            || K32EnumProcesses(pids.as_mut_ptr(), size_of_val(&pids) as u32, &mut bytes) == 0
        {
            return None;
        }
    }
    // This covers running executables only. Apps on other drives may still have files open.
    out.partial = true;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1800);
    for pid in pids.into_iter().take(bytes as usize / std::mem::size_of::<u32>()) {
        if std::time::Instant::now() >= deadline {
            break;
        }
        let mut current = 0;
        let mut buf = [0u16; 2048];
        let mut len = buf.len() as u32;
        // SAFETY: both session checks write to a DWORD. The non-inheritable process handle
        // is query-only, stays live during the call, and is closed once. The image buffer
        // holds len UTF-16 units. PROCESS_NAME_NATIVE does not open the named image.
        unsafe {
            if ProcessIdToSessionId(pid, &mut current) == 0 || current != sid {
                continue;
            }
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                continue;
            }
            let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_NATIVE, buf.as_mut_ptr(), &mut len);
            CloseHandle(handle);
            if ok == 0 || ProcessIdToSessionId(pid, &mut current) == 0 || current != sid {
                continue;
            }
        }
        let Some(units) = buf.get(..len as usize) else { continue };
        if let Some(name) = String::from_utf16(units)
            .ok()
            .and_then(|image| image_label(&image, &drive))
        {
            out.record(Some(name));
        }
    }
    (device(path).as_deref() == Some(drive.as_str())).then_some(())
}

struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner of a successfully opened Restart Manager session.
        unsafe {
            RmEndSession(self.0);
        }
    }
}

pub(super) fn applications(path: &Path, _: &Metadata, out: &mut CareFileUse) -> Option<()> {
    // Restart Manager takes files, never directories or volume names.
    if out.volume {
        return volume_apps(path, out);
    }
    let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut sid = 0;
    let mut id = 0;
    let mut key = [0u16; 33];
    // SAFETY: sid and id point to writable DWORDs, the scratch key holds 32 UTF-16 units + NUL.
    unsafe {
        if ProcessIdToSessionId(std::process::id(), &mut sid) == 0
            || RmStartSession(&mut id, 0, key.as_mut_ptr()) != ERROR_SUCCESS
        {
            return None;
        }
    }
    let session = Session(id);
    let name = file.as_ptr();
    let mut rows = vec![RM_PROCESS_INFO::default(); 128];
    let (mut count, mut needed, mut reasons) = (rows.len() as u32, 0, 0);
    // SAFETY: session remains open. Register one live NUL-terminated file, no apps or services.
    // RmGetList receives writable DWORDs and count initialized process records. No shutdown call.
    unsafe {
        if RmRegisterResources(session.0, 1, &name, 0, null(), 0, null()) != ERROR_SUCCESS
            || RmGetList(session.0, &mut needed, &mut count, rows.as_mut_ptr(), &mut reasons) != ERROR_SUCCESS
        {
            return None;
        }
    }
    out.partial = reasons != 0 || count as usize > rows.len();
    for row in rows.iter().take(count as usize) {
        if row.TSSessionId != sid {
            out.partial = true;
            continue;
        }
        let name = row
            .strAppName
            .iter()
            .position(|v| *v == 0)
            .and_then(|end| String::from_utf16(&row.strAppName[..end]).ok());
        out.record(name);
    }
    Some(())
}

struct Event(EVT_HANDLE);
impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: each successful Event Log handle has one owner on this thread.
        if self.0 != 0 {
            unsafe {
                EvtClose(self.0);
            }
        }
    }
}

fn last_success(channel: &str) -> Option<u64> {
    let path: Vec<u16> = channel.encode_utf16().chain([0]).collect();
    let filter: Vec<u16> = "*[System[Provider[@Name='Microsoft-Windows-Backup'] and (EventID=4) and (Level=4)]]"
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: local session, two live NUL-terminated UTF-16 strings, reverse chronological order.
    let query = Event(unsafe {
        EvtQuery(
            0,
            path.as_ptr(),
            filter.as_ptr(),
            EvtQueryChannelPath | EvtQueryReverseDirection,
        )
    });
    if query.0 == 0 {
        return None;
    }
    let mut event = Event(0);
    let mut n = 0;
    // SAFETY: request one event into a writable handle. n is the writable result count.
    if unsafe { EvtNext(query.0, 1, &mut event.0, 250, 0, &mut n) } == 0 || n != 1 || event.0 == 0 {
        return None;
    }
    // SAFETY: rendering system properties takes no custom paths.
    let context = Event(unsafe { EvtCreateRenderContext(0, null(), EvtRenderContextSystem) });
    if context.0 == 0 {
        return None;
    }
    let mut rows = [EVT_VARIANT::default(); 256];
    let (mut bytes, mut count) = (0, 0);
    // SAFETY: context and event remain live, aligned writable storage has the stated
    // byte capacity, and both output lengths are writable DWORDs.
    let ok = unsafe {
        EvtRender(
            context.0,
            event.0,
            EvtRenderEventValues,
            size_of_val(&rows) as u32,
            rows.as_mut_ptr().cast(),
            &mut bytes,
            &mut count,
        )
    };
    let i = EvtSystemTimeCreated as usize;
    if ok == 0 || count as usize <= i || rows[i].Type != EvtVarTypeFileTime as u32 {
        return None;
    }
    // SAFETY: system time is present and the variant discriminant is a scalar FILETIME.
    let ticks = unsafe { rows[i].Anonymous.FileTimeVal };
    (ticks / 10_000).checked_sub(11_644_473_600_000)
}

pub(super) fn backup() -> CareBackup {
    let latest = last_success("Microsoft-Windows-Backup").max(last_success("Application"));
    CareBackup::observed("Windows Backup", false, latest)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_drive_and_file_observations_do_not_close_or_change_the_selected_file() {
        use std::io::{Read, Seek, Write};

        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("open.txt");
        let mut file = std::fs::File::create_new(&path).unwrap();
        file.write_all(b"unchanged").unwrap();
        file.rewind().unwrap();
        assert!(local_mount(&path));
        let mut opened = CareFileUse::default();
        applications(&path, &file.metadata().unwrap(), &mut opened).unwrap();
        let mut running = CareFileUse {
            volume: true,
            ..Default::default()
        };
        applications(temp.path(), &temp.path().metadata().unwrap(), &mut running).unwrap();
        assert!(running.partial);
        for app in opened.applications.iter().chain(&running.applications) {
            assert!(!app.contains(['/', '\\']));
        }
        let mut contents = String::new();
        file.read_to_string(&mut contents).unwrap();
        assert_eq!(contents, "unchanged");
    }

    #[test]
    fn exact_volume_prefix_drops_private_directories() {
        let volume = r"\Device\HarddiskVolume1";
        assert_eq!(
            image_label(r"\Device\HarddiskVolume1\Users\alice\Player.exe", volume).as_deref(),
            Some("Player")
        );
        assert!(image_label(r"\Device\HarddiskVolume10\Viewer.exe", volume).is_none());
        assert!(image_label(r"\Device\Mup\host\name.exe", volume).is_none());
        assert!(!local_mount(Path::new(r"\\host\share\file")));
    }
}
