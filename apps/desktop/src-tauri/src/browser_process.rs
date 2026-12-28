//! Browser uses the installed executable with a different entry point. The child
//! receives no document paths, app state, Tauri plugins or network control port.
use crate::features::{Registry, Snapshot};
use std::io::{Read, Write};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

const SWITCH: &str = "--offline-browser";
const HELLO: &[u8] = b"quirehut-browser-v1\n";
const START_ERROR: &str = "Browser could not start. Check the system web engine and try again.";
const STOP_ERROR: &str = "Close the Browser window and try again.";

pub fn dispatch() -> bool {
    if std::env::args_os().skip(1).ne([std::ffi::OsStr::new(SWITCH)]) {
        return false;
    }
    let mut hello = [0; HELLO.len()];
    if std::io::stdin().read_exact(&mut hello).is_ok() && hello == HELLO {
        let root = std::env::var_os("QUIREHUT_BROWSER_HOME").map(std::path::PathBuf::from);
        std::env::remove_var("QUIREHUT_BROWSER_HOME");
        let _ = crate::browser::run(root);
    }
    true
}

struct Starting(std::process::Child);
impl Drop for Starting {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

struct Session {
    input: ChildStdin,
    exited: mpsc::Receiver<()>,
}
impl Session {
    fn launch(writing: bool, root: &std::path::Path) -> Result<Self, &'static str> {
        let mut cmd = Command::new(std::env::current_exe().map_err(|_| START_ERROR)?);
        cmd.env_clear()
            .arg(SWITCH)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for key in [
            "HOME",
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
            "SystemRoot",
            "WINDIR",
            "TEMP",
            "TMP",
            "TMPDIR",
            "LANG",
            "LC_ALL",
            "DISPLAY",
            "XAUTHORITY",
            "WAYLAND_DISPLAY",
            "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
            "XDG_DATA_DIRS",
            "WEBKIT_DISABLE_DMABUF_RENDERER",
        ] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        #[cfg(unix)]
        cmd.env("PATH", "/usr/bin:/bin");
        #[cfg(target_os = "linux")]
        if std::env::var_os("APPIMAGE").is_some() {
            for key in [
                "LD_LIBRARY_PATH",
                "WEBKIT_EXEC_PATH",
                "GIO_MODULE_DIR",
                "GSETTINGS_SCHEMA_DIR",
            ] {
                if let Some(value) = std::env::var_os(key) {
                    cmd.env(key, value);
                }
            }
        }
        if let Ok(parent) = root.canonicalize() {
            cmd.env("QUIREHUT_BROWSER_HOME", parent.join("browser"));
        }
        let mut child = Starting(cmd.spawn().map_err(|_| START_ERROR)?);
        let mut input = child.0.stdin.take().ok_or(START_ERROR)?;
        let mut output = child.0.stdout.take().ok_or(START_ERROR)?;
        let (start, ready) = mpsc::sync_channel(1);
        let (handover, running) = mpsc::sync_channel::<Starting>(1);
        let (end, exited) = mpsc::sync_channel(1);
        // Keep ownership here until the window signals readiness. If the
        // engine stalls, dropping Starting closes the process and its pipes.
        std::thread::Builder::new()
            .name("browser-lifetime".into())
            .spawn(move || {
                let mut answer = [0; 6];
                if output.read_exact(&mut answer).is_ok() && &answer == b"ready\n" && start.send(()).is_ok() {
                    if let Ok(mut child) = running.recv() {
                        let _ = child.0.wait();
                        let _ = end.send(());
                    }
                }
            })
            .map_err(|_| START_ERROR)?;
        input.write_all(HELLO).map_err(|_| START_ERROR)?;
        ready.recv_timeout(Duration::from_secs(12)).map_err(|_| START_ERROR)?;
        handover.send(child).map_err(|_| START_ERROR)?;
        let mut session = Self { input, exited };
        if writing {
            session.set_writing(true).map_err(|_| START_ERROR)?;
        }
        Ok(session)
    }

    fn set_writing(&mut self, enabled: bool) -> std::io::Result<()> {
        self.input
            .write_all(if enabled { b"writing-on\n" } else { b"writing-off\n" })
    }
}

pub struct DesktopFeatures {
    registry: Registry,
    root: std::path::PathBuf,
    session: Mutex<Option<Session>>,
}
impl DesktopFeatures {
    pub fn new(root: std::path::PathBuf) -> Self {
        Self {
            registry: Registry::new(root.clone()),
            root,
            session: Mutex::default(),
        }
    }
    fn open(&self) -> Result<(), String> {
        let mut session = self.session.lock().map_err(|_| START_ERROR)?;
        if !self.registry.browser_ready() {
            return Err("Browser is disabled or needs repair.".into());
        }
        if let Some(live) = session.as_mut() {
            if matches!(live.exited.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                return live.input.write_all(b"focus\n").map_err(|_| START_ERROR.to_string());
            }
        }
        *session = Some(Session::launch(self.registry.writing_ready(), &self.root)?);
        Ok(())
    }
    fn manage(&self, id: Option<&str>, action: Option<&str>) -> Result<Snapshot, String> {
        match (id, action) {
            (None, None) => self.registry.status(),
            (Some("browser"), Some("disable")) => {
                let mut session = self.session.lock().map_err(|_| STOP_ERROR)?;
                stop(&mut session)?;
                self.registry.change("browser", "disable")
            }
            (Some("writing-assistant"), Some(action)) => {
                let mut session = self.session.lock().map_err(|_| STOP_ERROR)?;
                let status = self.registry.change("writing-assistant", action)?;
                if let Some(live) = session.as_mut() {
                    if live.set_writing(self.registry.writing_ready()).is_err() {
                        stop(&mut session)?;
                    }
                }
                Ok(status)
            }
            (Some(id), Some(action)) => self.registry.change(id, action),
            _ => Err("Choose a feature and an action.".into()),
        }
    }

    pub fn close(&self) {
        if let Ok(mut session) = self.session.lock() {
            let _ = stop(&mut session);
        }
    }
}

fn stop(session: &mut Option<Session>) -> Result<(), String> {
    if let Some(live) = session.as_mut() {
        let _ = live.input.write_all(b"close\n");
        if let Err(mpsc::RecvTimeoutError::Timeout) = live.exited.recv_timeout(Duration::from_secs(3)) {
            return Err(STOP_ERROR.into());
        }
    }
    *session = None;
    Ok(())
}

#[tauri::command]
pub async fn manage_features(
    state: tauri::State<'_, std::sync::Arc<DesktopFeatures>>,
    id: Option<String>,
    action: Option<String>,
) -> Result<Snapshot, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.manage(id.as_deref(), action.as_deref()))
        .await
        .map_err(|_| STOP_ERROR)?
}
#[tauri::command]
pub async fn open_browser(state: tauri::State<'_, std::sync::Arc<DesktopFeatures>>) -> Result<(), String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.open())
        .await
        .map_err(|_| START_ERROR)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_browser_rejects_direct_launch_and_partial_changes() {
        let root = tempfile::tempdir().unwrap();
        let state = DesktopFeatures::new(root.path().to_owned());
        state.manage(Some("browser"), Some("disable")).unwrap();
        assert!(state.open().is_err());
        assert!(state.manage(None, Some("enable")).is_err());
        assert!(state.manage(Some("browser"), None).is_err());
        assert!(state.session.lock().unwrap().is_none());
    }
}
