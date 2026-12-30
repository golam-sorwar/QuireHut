//! System dialogs, file opening and the clipboard.
use ff_broker::{DesktopAlert, Event, Shell};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};
use tauri_plugin_opener::OpenerExt;

pub const REMINDER: &str = "reminder";

pub fn opens_reminder(action: &str, kind: Option<&str>) -> bool {
    kind == Some(REMINDER) && matches!(action, "tap" | "done" | "snooze")
}

pub fn reminder_actions(app: &AppHandle) {
    use tauri_plugin_notification::{Action, ActionType, NotificationExt};
    let desktop = app.notification();
    let actions = ActionType::builder(REMINDER)
        .actions(vec![
            Action::builder("done", "Review Done").build(),
            Action::builder("snooze", "Review snooze").build(),
        ])
        .build();
    let _ = desktop.register_action_types(vec![actions]);
    let handle = app.clone();
    let _ = desktop.on_action(move |event| {
        let Some(alert) = event.notification() else {
            return;
        };
        if opens_reminder(event.action_id(), alert.action_type_id()) {
            crate::tray::show(&handle);
            let _ = handle.emit_to("main", "reminder-action", (alert.id(), event.action_id()));
        }
    });
}

pub struct Desktop(pub AppHandle);
impl Desktop {
    fn dialog(&self) -> FileDialogBuilder<tauri::Wry> {
        let d = self.0.dialog().file();
        match self.0.get_webview_window("main") {
            Some(w) => d.set_parent(&w),
            None => d,
        }
    }
}
fn path(p: FilePath) -> Option<PathBuf> {
    p.into_path().ok()
}
fn copy(put: impl FnOnce(&mut arboard::Clipboard) -> Result<(), arboard::Error>) -> std::io::Result<()> {
    let mut c = arboard::Clipboard::new().map_err(std::io::Error::other)?;
    put(&mut c).map_err(std::io::Error::other)?;
    // On Linux other programs ask this one for what was copied, for as long as the clipboard is held.
    #[cfg(target_os = "linux")]
    {
        static HELD: std::sync::Mutex<Option<arboard::Clipboard>> = std::sync::Mutex::new(None);
        *HELD.lock().unwrap_or_else(|e| e.into_inner()) = Some(c);
    }
    Ok(())
}
impl Shell for Desktop {
    fn pick_files(&self, many: bool, extensions: &[&str]) -> Vec<PathBuf> {
        let mut d = self.dialog();
        if !extensions.is_empty() {
            d = d.add_filter("Supported files", extensions);
        }
        if many {
            d.blocking_pick_files()
                .unwrap_or_default()
                .into_iter()
                .filter_map(path)
                .collect()
        } else {
            d.blocking_pick_file().and_then(path).into_iter().collect()
        }
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        self.dialog().blocking_pick_folder().and_then(path)
    }
    fn pick_save(&self, name: &str) -> Option<PathBuf> {
        self.dialog().set_file_name(name).blocking_save_file().and_then(path)
    }
    fn open(&self, p: &Path) -> std::io::Result<()> {
        self.0
            .opener()
            .open_path(p.to_string_lossy(), None::<&str>)
            .map_err(std::io::Error::other)
    }
    fn reveal(&self, p: &Path) -> std::io::Result<()> {
        self.0.opener().reveal_item_in_dir(p).map_err(std::io::Error::other)
    }
    #[cfg(any(target_os = "macos", windows))]
    fn manage_apps(&self, startup: bool) -> std::io::Result<()> {
        #[cfg(target_os = "macos")]
        let target = if startup {
            "x-apple.systempreferences:com.apple.LoginItems-Settings.extension"
        } else {
            return self.open(Path::new("/Applications"));
        };
        #[cfg(windows)]
        let target = if startup {
            "ms-settings:startupapps"
        } else {
            "ms-settings:appsfeatures"
        };
        self.0
            .opener()
            .open_url(target, None::<&str>)
            .map_err(std::io::Error::other)
    }
    #[cfg(any(target_os = "macos", windows))]
    fn privacy_settings(&self) -> std::io::Result<()> {
        #[cfg(target_os = "macos")]
        let target = "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension";
        #[cfg(windows)]
        let target = "ms-settings:privacy";
        self.0
            .opener()
            .open_url(target, None::<&str>)
            .map_err(std::io::Error::other)
    }
    #[cfg(windows)]
    fn storage_settings(&self) -> std::io::Result<()> {
        self.0
            .opener()
            .open_url("ms-settings:storagesense", None::<&str>)
            .map_err(std::io::Error::other)
    }
    #[cfg(target_os = "macos")]
    fn folder_settings(&self) -> std::io::Result<()> {
        self.0
            .opener()
            .open_url(
                "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders",
                None::<&str>,
            )
            .map_err(std::io::Error::other)
    }
    #[cfg(target_os = "macos")]
    fn access_settings(&self) -> std::io::Result<()> {
        self.0
            .opener()
            .open_url(
                "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
                None::<&str>,
            )
            .map_err(std::io::Error::other)
    }
    fn open_trash(&self) -> std::io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            let home = std::env::home_dir().ok_or(std::io::ErrorKind::NotFound)?;
            let trash = home.join(".Trash");
            if !std::fs::symlink_metadata(&trash)?.is_dir() {
                return Err(std::io::ErrorKind::NotFound.into());
            }
            self.open(&trash)
        }
        #[cfg(any(windows, target_os = "linux"))]
        {
            #[cfg(windows)]
            let target = "shell:RecycleBinFolder";
            #[cfg(target_os = "linux")]
            let target = "trash:///";
            self.0
                .opener()
                .open_url(target, None::<&str>)
                .map_err(std::io::Error::other)
        }
    }
    fn open_website(&self) -> std::io::Result<()> {
        self.0
            .opener()
            .open_url(ff_broker::WEBSITE, None::<&str>)
            .map_err(std::io::Error::other)
    }
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        let i = arboard::Clipboard::new().ok()?.get_image().ok()?;
        Some((
            i.width.try_into().ok()?,
            i.height.try_into().ok()?,
            i.bytes.into_owned(),
        ))
    }
    fn copy_picture(&self, width: u32, height: u32, pixels: Vec<u8>) -> std::io::Result<()> {
        copy(|c| {
            c.set_image(arboard::ImageData {
                width: width as usize,
                height: height as usize,
                bytes: pixels.into(),
            })
        })
    }
    fn copy_file(&self, path: &Path) -> std::io::Result<()> {
        copy(|c| c.set().file_list(&[path]))
    }
    /// The words stay general, because a notification can be read by anyone near the screen.
    fn remind(&self, desktop_id: i32) -> DesktopAlert {
        use tauri::plugin::PermissionState;
        use tauri_plugin_notification::NotificationExt;
        let desktop = self.0.notification();
        match desktop.permission_state() {
            Ok(PermissionState::Denied) => DesktopAlert::Disabled,
            Ok(PermissionState::Granted) => {
                // The plugin prepares the request here, but dispatches it asynchronously.
                match desktop
                    .builder()
                    .id(desktop_id)
                    .action_type_id(REMINDER)
                    .title("QuireHut")
                    .body("You have a reminder")
                    .show()
                {
                    Ok(()) => DesktopAlert::Unknown,
                    Err(_) => DesktopAlert::Unavailable,
                }
            }
            _ => DesktopAlert::Unavailable,
        }
    }
    fn care_notify(&self, words: &str) {
        use tauri_plugin_notification::NotificationExt;
        let _ = self
            .0
            .notification()
            .builder()
            .id(crate::tray::CARE_NOTICE)
            .title("QuireHut")
            .body(words)
            .show();
    }
    fn emit(&self, event: Event) {
        let _ = self.0.emit("app", event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a screen with a clipboard, so it does nothing where there is none.
    #[test]
    fn what_was_copied_can_be_pasted_after_the_command_ended() {
        let px = vec![255, 0, 0, 255, 0, 128, 255, 255];
        let picture = arboard::ImageData {
            width: 2,
            height: 1,
            bytes: px.clone().into(),
        };
        // Held to the end, because a bare X server forgets everything when its last program leaves.
        let Ok(_open) = arboard::Clipboard::new() else {
            return;
        };
        copy(|c| c.set_image(picture)).unwrap();
        let got = arboard::Clipboard::new().unwrap().get_image().unwrap();
        assert_eq!((got.width, got.height, got.bytes.to_vec()), (2, 1, px));
        let file = std::env::temp_dir().join("A result, copied.png");
        std::fs::write(&file, b"x").unwrap();
        copy(|c| c.set().file_list(&[&file])).unwrap();
        let got = arboard::Clipboard::new().unwrap().get().file_list().unwrap();
        // Windows writes one place in several ways.
        let got: Vec<_> = got.iter().map(|p| p.canonicalize().unwrap()).collect();
        assert_eq!(got, [file.canonicalize().unwrap()]);
        std::fs::remove_file(file).unwrap();
    }
}
