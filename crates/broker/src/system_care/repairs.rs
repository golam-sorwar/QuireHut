//! Small repairs for this account. None asks for administrator rights.
use ff_core::{FfError, Result};
use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareRepairTask {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// What the person has to confirm first.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub warning: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareRepairResult {
    pub ok: bool,
    pub message: String,
}

pub(crate) fn tasks() -> Vec<CareRepairTask> {
    #[cfg(target_os = "macos")]
    let tasks = vec![
        CareRepairTask {
            id: "file-manager",
            title: "Restart Finder",
            description: "Helps when Finder windows or desktop icons stop responding.",
            warning: Some("Files that Finder is copying or moving now will stop part way. Let them finish first."),
        },
        CareRepairTask {
            id: "thumbnails",
            title: "Reset Quick Look previews",
            description: "Helps when a preview is wrong or missing. macOS makes the previews again as you browse.",
            warning: None,
        },
    ];
    #[cfg(windows)]
    let tasks = vec![CareRepairTask {
        id: "file-manager",
        title: "Refresh desktop icons",
        description: "Asks Windows to read file icons and file types again.",
        warning: None,
    }];
    #[cfg(target_os = "linux")]
    let tasks = vec![
        CareRepairTask {
            id: "file-manager",
            title: "Refresh app launchers",
            description: "Reads the launchers in your account again. Helps when a file opens with the wrong app.",
            warning: None,
        },
        CareRepairTask {
            id: "thumbnails",
            title: "Clear preview pictures",
            description: "Moves the saved previews of your files to Trash. Your file manager makes them again.",
            warning: None,
        },
        CareRepairTask {
            id: "fonts",
            title: "Read fonts again",
            description: "Helps when a font you installed does not appear in apps.",
            warning: None,
        },
    ];
    tasks
}

/// `confirmed` says that the person read the warning of this repair.
pub(crate) fn run(id: &str, confirmed: bool) -> Result<CareRepairResult> {
    let task = tasks()
        .into_iter()
        .find(|task| task.id == id)
        .ok_or_else(|| FfError::invalid("this repair is not available here"))?;
    if task.warning.is_some() && !confirmed {
        return Err(FfError::invalid("confirm the warning before this repair"));
    }
    let (ok, message) = repair(id);
    Ok(CareRepairResult {
        ok,
        message: message.into(),
    })
}

#[cfg(unix)]
fn start(program: &str, args: &[&std::ffi::OsStr]) -> bool {
    use std::process::{Command, Stdio};
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(target_os = "macos")]
fn repair(id: &str) -> (bool, &'static str) {
    let (program, args, done, failed) = if id == "file-manager" {
        (
            "/usr/bin/killall",
            ["Finder"].as_slice(),
            "Finder is starting again.",
            "Finder could not be restarted.",
        )
    } else {
        (
            "/usr/bin/qlmanage",
            ["-r", "cache"].as_slice(),
            "macOS was asked to reset its previews.",
            "The previews could not be reset.",
        )
    };
    let args: Vec<_> = args.iter().map(std::ffi::OsStr::new).collect();
    let ok = start(program, &args);
    (ok, if ok { done } else { failed })
}

#[cfg(windows)]
fn repair(_: &str) -> (bool, &'static str) {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    // SAFETY: this event takes no items, so both pointers are null.
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    (true, "Windows was asked to read file icons again.")
}

#[cfg(target_os = "linux")]
fn repair(id: &str) -> (bool, &'static str) {
    use std::ffi::OsStr;
    let Some(home) = std::env::home_dir().and_then(|h| h.canonicalize().ok()) else {
        return (false, "Your home folder could not be read.");
    };
    match id {
        "file-manager" => {
            let dir = home.join(".local/share/applications");
            if start("/usr/bin/update-desktop-database", &[dir.as_os_str()]) {
                (true, "The launchers of your account were read again.")
            } else {
                (false, "This system has no tool for this, or it could not finish.")
            }
        }
        "fonts" => {
            if start("/usr/bin/fc-cache", &[OsStr::new("-f")]) {
                (true, "The fonts were read again. Open your app again to see them.")
            } else {
                (false, "This system has no tool for this, or it could not finish.")
            }
        }
        _ => {
            let (mut moved, mut left) = (0, 0);
            for size in ["normal", "large", "x-large", "xx-large", "fail"] {
                let dir = home.join(".cache/thumbnails").join(size);
                if std::fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_some()) {
                    let root = ff_export::transfer::Root::new(&dir);
                    match root.and_then(|root| super::cleanup::trash_now(&dir, None, Some(&root))) {
                        Ok(()) => moved += 1,
                        Err(_) => left += 1,
                    }
                }
            }
            match (moved, left) {
                (0, 0) => (true, "There were no saved previews."),
                (_, 0) => (true, "The saved previews are in Trash."),
                (0, _) => (false, "The saved previews could not be moved."),
                _ => (false, "Some saved previews could not be moved."),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repair_with_a_warning_needs_a_confirmation_and_unknown_repairs_are_refused() {
        assert!(run("clear-font-cache", true).is_err());
        assert!(run("../fonts", true).is_err());
        for task in tasks().iter().filter(|t| t.warning.is_some()) {
            assert!(run(task.id, false).is_err());
        }
        #[cfg(target_os = "macos")]
        assert!(tasks()[0].warning.is_some_and(|w| w.contains("copying")));
    }
}
