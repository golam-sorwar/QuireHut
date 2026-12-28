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
    fn launch(writing: bool, theme: Option<&str>, root: &std::path::Path) -> Result<Self, &'static str> {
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
        if let Some(theme) = sanitize_theme(theme) {
            session.set_theme(theme).map_err(|_| START_ERROR)?;
        }
        if writing {
            session.set_writing(true).map_err(|_| START_ERROR)?;
        }
        Ok(session)
    }

    fn set_writing(&mut self, enabled: bool) -> std::io::Result<()> {
        self.input
            .write_all(if enabled { b"writing-on\n" } else { b"writing-off\n" })
    }

    fn set_theme(&mut self, theme: &str) -> std::io::Result<()> {
        self.input.write_all(format!("theme:{theme}\n").as_bytes())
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
    fn open(&self, theme: Option<&str>) -> Result<(), String> {
        let mut session = self.session.lock().map_err(|_| START_ERROR)?;
        if !self.registry.browser_ready() {
            return Err("Browser is disabled or needs repair.".into());
        }
        if let Some(live) = session.as_mut() {
            match live.exited.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    if let Some(theme) = sanitize_theme(theme) {
                        let _ = live.set_theme(theme);
                    }
                    if live.input.write_all(b"focus\n").is_ok() {
                        return Ok(());
                    }
                    *session = None;
                }
                Ok(()) | Err(mpsc::TryRecvError::Disconnected) => {
                    *session = None;
                }
            }
        }
        *session = Some(Session::launch(self.registry.writing_ready(), theme, &self.root)?);
        Ok(())
    }
    fn manage(&self, id: Option<&str>, action: Option<&str>) -> Result<Snapshot, String> {
        match (id, action) {
            (None, None) => self.registry.status(),
            (None, Some("reset")) => {
                let mut session = self.session.lock().map_err(|_| STOP_ERROR)?;
                stop(&mut session)?;
                self.registry.reset_feature_settings()
            }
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

fn sanitize_theme(theme: Option<&str>) -> Option<&'static str> {
    match theme {
        Some("light") => Some("light"),
        Some("dark") => Some("dark"),
        Some("contrast") => Some("contrast"),
        Some("system") => Some("system"),
        _ => None,
    }
}

fn stop(session: &mut Option<Session>) -> Result<(), String> {
    if let Some(live) = session.as_mut() {
        match live.exited.try_recv() {
            Ok(()) | Err(mpsc::TryRecvError::Disconnected) => {
                *session = None;
                return Ok(());
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if live.input.write_all(b"close\n").is_err()
            && !matches!(live.exited.try_recv(), Err(mpsc::TryRecvError::Empty))
        {
            *session = None;
            return Ok(());
        }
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
pub async fn open_browser(
    state: tauri::State<'_, std::sync::Arc<DesktopFeatures>>,
    theme: Option<String>,
) -> Result<(), String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.open(theme.as_deref()))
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
        assert!(state.open(None).is_err());
        assert!(state.manage(None, Some("enable")).is_err());
        assert!(state.manage(Some("browser"), None).is_err());
        assert!(state.session.lock().unwrap().is_none());
    }

    #[test]
    fn stop_returns_immediately_for_already_exited_child() {
        let mut child = Command::new(if cfg!(windows) { "cmd" } else { "/bin/true" })
            .args(if cfg!(windows) { &["/C", "exit", "0"][..] } else { &[][..] })
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let _ = child.wait();
        let (end, exited) = mpsc::sync_channel(1);
        end.send(()).unwrap();
        let mut session = Some(Session { input, exited });

        let started = std::time::Instant::now();
        assert!(stop(&mut session).is_ok());
        assert!(session.is_none());
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "stop() stalled for {:?} on an already-exited child",
            started.elapsed()
        );
    }

    #[test]
    fn stop_returns_immediately_when_exit_channel_is_disconnected() {
        let mut child = Command::new(if cfg!(windows) { "cmd" } else { "/bin/true" })
            .args(if cfg!(windows) { &["/C", "exit", "0"][..] } else { &[][..] })
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let _ = child.wait();
        let (end, exited) = mpsc::sync_channel(1);
        drop(end);
        let mut session = Some(Session { input, exited });

        let started = std::time::Instant::now();
        assert!(stop(&mut session).is_ok());
        assert!(session.is_none());
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn manage_reset_recovers_damaged_registry() {
        let root = tempfile::tempdir().unwrap();
        let state = DesktopFeatures::new(root.path().to_owned());
        state.manage(None, None).unwrap();
        std::fs::write(root.path().join("features").join("registry"), b"{").unwrap();
        assert!(state.manage(None, None).is_err());
        let reset = serde_json::to_value(state.manage(None, Some("reset")).unwrap()).unwrap();
        assert_eq!(reset["browser"], "ready");
        assert_eq!(reset["writing"], "setup");
        assert!(state.manage(None, Some("enable")).is_err());
    }
}
