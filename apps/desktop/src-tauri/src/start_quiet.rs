//! Optional per-user login item. A normal app launch, a document, or a
//! missing tray always opens the window. No command or path comes from the page.
use ff_core::FfError;
use std::io;
#[cfg(unix)]
use std::path::Path;
#[cfg(unix)]
use tauri::Manager;

const FLAG: &str = "--start-quietly";

fn quiet(asked: bool, no_files: bool, tray: bool, registered: bool) -> bool {
    asked && no_files && tray && registered
}

pub(super) fn at_login(app: &tauri::AppHandle, no_files: bool) -> bool {
    let asked = std::env::args_os().skip(1).eq([std::ffi::OsStr::new(FLAG)]);
    quiet(
        asked,
        no_files,
        super::tray::here(app),
        asked && preference(app, None).unwrap_or(false),
    )
}

#[derive(serde::Serialize)]
pub(super) struct Login {
    enabled: bool,
    available: bool,
}

#[tauri::command]
pub(super) fn quiet_start(app: tauri::AppHandle, enabled: Option<bool>) -> Result<Login, FfError> {
    let available = super::tray::here(&app);
    if enabled == Some(true) && !available {
        return Err(FfError::invalid("A tray icon is needed to start quietly."));
    }
    let enabled =
        preference(&app, enabled).map_err(|_| FfError::invalid("Check login items in your system settings."))?;
    Ok(Login { enabled, available })
}

fn invalid() -> io::Error {
    io::Error::other("Check the existing login item.")
}

fn preference(_app: &tauri::AppHandle, enabled: Option<bool>) -> io::Result<bool> {
    let path = std::env::current_exe()?;
    // An AppImage runs from a folder that is gone after the program ends. The file itself stays.
    #[cfg(target_os = "linux")]
    let path = _app.env().appimage.map_or(path, std::path::PathBuf::from);
    let executable = path.to_str().ok_or_else(invalid)?;
    #[cfg(target_os = "windows")]
    {
        windows::registration(executable, enabled)
    }
    #[cfg(unix)]
    {
        #[cfg(target_os = "macos")]
        let file = _app
            .path()
            .home_dir()
            .map_err(|_| invalid())?
            .join("Library/LaunchAgents/studio.foliofern.desktop.login.plist");
        #[cfg(not(target_os = "macos"))]
        let file = _app
            .path()
            .config_dir()
            .map_err(|_| invalid())?
            .join("autostart/QuireHut.desktop");
        registration(&file, &entry(executable)?, enabled)
    }
}

#[cfg(unix)]
fn entry(path: &str) -> io::Result<String> {
    if !Path::new(path).is_absolute() || path.chars().any(char::is_control) {
        return Err(invalid());
    }
    #[cfg(target_os = "macos")]
    {
        let path = path.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        Ok(format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Label</key><string>studio.foliofern.desktop.login</string>
<key>ProgramArguments</key><array><string>{path}</string><string>{FLAG}</string></array>
<key>RunAtLoad</key><true/>
</dict></plist>
"#
        ))
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Desktop files first unescape strings and then parse the quoted Exec argument.
        let mut quoted = String::new();
        for c in path.chars() {
            if matches!(c, '"' | '$' | '`' | '\\') {
                quoted.push('\\');
            }
            if c == '%' {
                quoted.push('%');
            }
            quoted.push(c);
        }
        let quoted = quoted.replace('\\', "\\\\");
        Ok(format!(
            "[Desktop Entry]\nType=Application\nName=QuireHut\nExec=\"{quoted}\" {FLAG}\nTerminal=false\n"
        ))
    }
}

/// Whether an entry was written here for a program at another place. After an update or a move the person must still be
/// able to turn it off. Only the path inside the entry may differ.
#[cfg(unix)]
fn earlier(found: &str, body: &str) -> bool {
    // The place of the program is the only part that begins with a slash after this mark.
    #[cfg(target_os = "macos")]
    let (mark, end) = ("<array><string>", "</string>");
    #[cfg(not(target_os = "macos"))]
    let (mark, end) = ("Exec=\"", "\" ");
    let parts = |text: &str| {
        let (before, rest) = text.split_once(mark)?;
        let (path, after) = rest.split_once(end)?;
        let plain = path.starts_with('/') && !path.chars().any(char::is_control);
        plain.then(|| (before.to_owned(), after.to_owned()))
    };
    parts(found).is_some_and(|f| Some(f) == parts(body))
}

#[cfg(unix)]
fn registration(path: &Path, body: &str, enabled: Option<bool>) -> io::Result<bool> {
    use std::{fs, io::Write};
    let exists = match path.symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.len() <= 16 << 10 => {
            let found = fs::read(path)?;
            if found != body.as_bytes() && !std::str::from_utf8(&found).is_ok_and(|f| earlier(f, body)) {
                return Err(invalid());
            }
            if found != body.as_bytes() && enabled == Some(true) {
                fs::remove_file(path)?;
                false
            } else {
                true
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
        _ => return Err(invalid()),
    };
    match enabled {
        Some(true) if !exists => {
            let folder = path.parent().ok_or_else(invalid)?;
            fs::create_dir_all(folder)?;
            if folder.is_symlink() {
                return Err(invalid());
            }
            let mut item = tempfile::NamedTempFile::new_in(folder)?;
            item.write_all(body.as_bytes())?;
            item.as_file().sync_all()?;
            if fs::read(item.path())? != body.as_bytes() {
                return Err(invalid());
            }
            item.persist_noclobber(path).map_err(|e| e.error)?;
            Ok(true)
        }
        Some(false) if exists => {
            fs::remove_file(path)?;
            Ok(false)
        }
        _ => Ok(exists),
    }
}

// Use only the current account's named startup value. Calling the system
// directly avoids interpreting spaces or metacharacters in the executable name.
#[cfg(windows)]
mod windows {
    use super::{invalid, io, FLAG};
    use std::ffi::c_void;
    type Key = *mut c_void;
    const USER: Key = 0x80000001u32 as i32 as isize as Key;
    const STRING: u32 = 1;
    const ONLY_STRING: u32 = 2;
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            key: Key,
            sub: *const u16,
            name: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut c_void,
            size: *mut u32,
        ) -> i32;
        fn RegSetKeyValueW(
            key: Key,
            sub: *const u16,
            name: *const u16,
            kind: u32,
            data: *const c_void,
            size: u32,
        ) -> i32;
        fn RegDeleteKeyValueW(key: Key, sub: *const u16, name: *const u16) -> i32;
    }
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }
    pub(super) fn registration(exe: &str, enabled: Option<bool>) -> io::Result<bool> {
        if exe.contains('"') || exe.chars().any(char::is_control) {
            return Err(invalid());
        }
        let value = wide(&format!("\"{exe}\" {FLAG}"));
        if value.len() > 260 {
            return Err(invalid());
        }
        let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = wide("QuireHut");
        let mut current = [0u16; 261];
        let mut size = std::mem::size_of_val(&current) as u32;
        // SAFETY: all strings end in zero. The writable array has size bytes.
        let status = unsafe {
            RegGetValueW(
                USER,
                key.as_ptr(),
                name.as_ptr(),
                ONLY_STRING,
                std::ptr::null_mut(),
                current.as_mut_ptr().cast(),
                &mut size,
            )
        };
        let bytes = (value.len() * 2) as u32;
        let exists = match status {
            0 if size == bytes && current[..value.len()] == value => true,
            2 => false,
            _ => return Err(invalid()),
        };
        let status = match enabled {
            // SAFETY: key and name are terminated. Byte count includes the trailing zero.
            Some(true) if !exists => unsafe {
                RegSetKeyValueW(USER, key.as_ptr(), name.as_ptr(), STRING, value.as_ptr().cast(), bytes)
            },
            // SAFETY: the terminated strings denote only the exact value checked above.
            Some(false) if exists => unsafe { RegDeleteKeyValueW(USER, key.as_ptr(), name.as_ptr()) },
            _ => return Ok(exists),
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        Ok(!exists)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_registered_login_launch_with_a_tray_can_stay_hidden() {
        for mask in 0..16 {
            assert_eq!(
                quiet(mask & 1 != 0, mask & 2 != 0, mask & 4 != 0, mask & 8 != 0),
                mask == 15
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn registration_uses_a_private_test_folder_and_never_replaces_unrelated_entries() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("entry");
        let body = entry("/Applications/Visit & notes/QuireHut").unwrap();
        assert!(!registration(&file, &body, None).unwrap());
        assert!(!file.exists());
        assert!(registration(&file, &body, Some(true)).unwrap());
        assert!(registration(&file, &body, None).unwrap());
        assert!(std::fs::read_to_string(&file).unwrap().contains(FLAG));
        assert!(!registration(&file, &body, Some(false)).unwrap());
        assert!(!file.exists());
        std::fs::write(&file, b"another item").unwrap();
        assert!(registration(&file, &body, Some(true)).is_err());
        assert!(registration(&file, &body, Some(false)).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"another item");
        assert!(entry("relative").is_err());
        assert!(entry("/tmp/entry\n[Other]").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn an_entry_from_before_a_move_can_be_turned_off_or_renewed() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("entry");
        let (old, new) = (entry("/opt/Quire 1/run").unwrap(), entry("/opt/Quire 2/run").unwrap());
        for change in [Some(false), Some(true)] {
            std::fs::write(&file, &old).unwrap();
            assert!(registration(&file, &new, None).unwrap());
            assert_eq!(registration(&file, &new, change).unwrap(), change == Some(true));
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), new);
        // Another program, or an entry with something added, is not touched.
        for other in [new.replace(FLAG, "--other"), format!("{old}Hidden=true\n")] {
            std::fs::write(&file, &other).unwrap();
            assert!(registration(&file, &new, Some(false)).is_err());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), other);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_cannot_be_used_as_a_login_entry() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("link");
        let target = dir.path().join("normal");
        std::fs::write(&target, b"matched").unwrap();
        std::os::unix::fs::symlink(&target, &file).unwrap();
        for change in [None, Some(false), Some(true)] {
            assert!(registration(&file, "matched", change).is_err());
        }
        assert!(file.is_symlink() && target.exists());
    }
}
