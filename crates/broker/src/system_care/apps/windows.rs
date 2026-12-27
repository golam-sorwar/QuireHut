//! Current-user shell registrations and visible logon triggers. Read only.
//! Never activate a discovered app or read task actions, arguments or credentials.
use super::*;
use ::windows::{
    core::{Result as WinResult, BSTR},
    Win32::{
        System::{Com::*, TaskScheduler::*, Variant::VARIANT},
        UI::Shell::{
            BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHGetKnownFolderItem, KF_FLAG_DEFAULT,
            SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
        },
    },
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: held on the same thread for exactly one successful initialization.
        unsafe { CoUninitialize() }
    }
}
fn apartment() -> Option<Apartment> {
    // SAFETY: reserved argument is null. A broker worker may already be MTA.
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() || CoInitializeEx(None, COINIT_MULTITHREADED).is_ok()
        {
            Some(Apartment)
        } else {
            None
        }
    }
}

fn display(item: &IShellItem, format: SIGDN) -> Option<String> {
    // SAFETY: a successful GetDisplayName returns a NUL-terminated COM allocation.
    unsafe {
        let text = item.GetDisplayName(format).ok()?;
        if text.is_null() {
            return None;
        }
        let result = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        result
    }
}
fn package_id(id: &str) -> bool {
    let Some((family, app)) = id.split_once('!') else {
        return false;
    };
    let Some((package, publisher)) = family.rsplit_once('_') else {
        return false;
    };
    !package.is_empty()
        && !publisher.is_empty()
        && !app.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-' | b'!'))
        && !app.contains('!')
}

fn packages(scan: &mut Scan, source: &mut AppLocation) -> WinResult<()> {
    // SAFETY: local known folder, current account and a live COM apartment.
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        for index in 0.. {
            if !scan.take(source, index) {
                break;
            }
            let mut slot = [None];
            let mut fetched = 0;
            items.Next(&mut slot, Some(&mut fetched))?;
            let Some(item) = &slot[0] else { break };
            let Some(id) = display(item, SIGDN_PARENTRELATIVEPARSING) else {
                source.skipped += 1;
                continue;
            };
            // Packaged AppUserModelIDs have family!app form. Classic desktop
            // programs are already supplied by Installed Apps registrations.
            if !package_id(&id) {
                source.exclude();
                continue;
            }
            let Some(name) = display(item, SIGDN_NORMALDISPLAY) else {
                source.skipped += 1;
                continue;
            };
            if let Some(row) = source.shown(&name, &id, None, true) {
                row.identity = Some(opaque(&id.to_lowercase()));
                row.origin = Some("Windows package".into());
            }
        }
        Ok(())
    }
}
fn logon(task: &IRegisteredTask) -> WinResult<Option<bool>> {
    // SAFETY: only trigger metadata and enabled flags are requested. All
    // interfaces and output values are scoped to this initialized thread.
    unsafe {
        let triggers = task.Definition()?.Triggers()?;
        let mut count = 0;
        triggers.Count(&mut count)?;
        let mut seen = false;
        for i in 1..=count.min(64) {
            let t = triggers.get_Item(i)?;
            let mut kind = TASK_TRIGGER_TYPE2::default();
            t.Type(&mut kind)?;
            if kind != TASK_TRIGGER_LOGON {
                continue;
            }
            seen = true;
            let mut enabled = Default::default();
            t.Enabled(&mut enabled)?;
            if enabled.as_bool() {
                return Ok(Some(task.Enabled()?.as_bool()));
            }
        }
        if count > 64 {
            return Err(::windows::core::Error::from_hresult(::windows::core::HRESULT(
                0x80004005u32 as i32,
            )));
        }
        Ok(seen.then_some(false))
    }
}
fn scheduled(scan: &mut Scan, source: &mut AppLocation) -> WinResult<()> {
    // SAFETY: empty server and identity variants confine Connect to the local
    // scheduler and current credentials. Hidden tasks are never requested.
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let empty = VARIANT::default();
        service.Connect(&empty, &empty, &empty, &empty)?;
        let root = service.GetFolder(&BSTR::from("\\"))?;
        let mut pending = vec![root];
        let mut visited = 0;
        while let Some(folder) = pending.pop() {
            if !scan.take(source, visited) {
                break;
            }
            visited += 1;
            let children = folder.GetFolders(0)?;
            for i in 1..=children.Count()? {
                if !scan.take(source, visited) {
                    return Ok(());
                }
                visited += 1;
                let Ok(child) = children.get_Item(&VARIANT::from(i)) else {
                    source.skipped += 1;
                    continue;
                };
                let Ok(name) = child.Name() else {
                    source.skipped += 1;
                    continue;
                };
                if name.to_string().eq_ignore_ascii_case("Microsoft") {
                    source.exclude();
                    continue;
                }
                pending.push(child);
            }
            let tasks = folder.GetTasks(0)?;
            for i in 1..=tasks.Count()? {
                if !scan.take(source, visited) {
                    return Ok(());
                }
                visited += 1;
                let Ok(task) = tasks.get_Item(&VARIANT::from(i)) else {
                    source.skipped += 1;
                    continue;
                };
                let enabled = match logon(&task) {
                    Ok(Some(value)) => value,
                    Ok(None) => {
                        source.exclude();
                        continue;
                    }
                    Err(_) => {
                        source.skipped += 1;
                        continue;
                    }
                };
                let Ok(name) = task.Name() else {
                    source.skipped += 1;
                    continue;
                };
                let name = name.to_string();
                if let Some(item) = source.shown(&name, &name, None, true) {
                    item.login = Some(if enabled { "enabled" } else { "disabled" }.into());
                }
            }
        }
        Ok(())
    }
}
pub(super) fn additional(scan: &mut Scan) {
    let apartment = apartment();
    let mut store = AppLocation::new("Windows packaged apps", true, AppEvidence::App);
    if apartment.is_none() || packages(scan, &mut store).is_err() {
        store.state = AppCoverage::Unavailable
    }
    scan.sources.push(store);
    let mut tasks = AppLocation::new("Scheduled logons", false, AppEvidence::Startup);
    if apartment.is_none() || scheduled(scan, &mut tasks).is_err() {
        tasks.state = AppCoverage::Unavailable
    }
    scan.sources.push(tasks);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_metadata_never_promotes_unknown_or_disabled_entries() {
        let mut bytes = [0; 12];
        bytes[0] = 2;
        assert_eq!(registry::approval_state(&bytes).as_deref(), Some("enabled"));
        bytes[0] = 3;
        bytes[7] = 42; // A disabled record can hold a timestamp.
        assert_eq!(registry::approval_state(&bytes).as_deref(), Some("disabled"));
        assert_eq!(registry::approval_state(&bytes[..11]), None);
        bytes[1] = 1;
        assert_eq!(registry::approval_state(&bytes), None);
        assert!(registry::approved(true, "RunOnce", "Demo").is_none());
    }

    #[test]
    fn package_names_are_not_classic_commands_or_paths() {
        assert!(package_id("Contoso.Editor_x1k2u3k4p5ab1!Editor.App"));
        for invalid in [
            r"C:\Folder\demo_test!app",
            "DesktopShortcut",
            "X_!App",
            "_x!App",
            "X_x!A!B",
            "X_x!data --secret",
        ] {
            assert!(!package_id(invalid));
        }
    }

    #[test]
    fn only_a_local_absolute_folder_can_be_walked_with_a_verbatim_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        assert!(discovery::local_dir(&base));
        assert!(
            matches!(base.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::VerbatimDisk(_)))
        );
        for invalid in [
            r"C:",
            r"C:relative",
            r"\\server\share\apps",
            r"\\?\UNC\server\share\apps",
            r"\\.\pipe\apps",
        ] {
            assert!(!registry::fixed_drive(Path::new(invalid)));
        }
        let mut parent = base.into_os_string();
        parent.push(r"\..");
        assert!(!discovery::local_dir(Path::new(&parent)));
    }
}
