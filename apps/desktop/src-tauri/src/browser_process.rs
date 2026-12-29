//! Browser uses the installed executable with a different entry point. The child
//! receives no document paths, app state, Tauri plugins or network control port.
use crate::features::{Registry, Snapshot};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use tauri::Emitter;

const SWITCH: &str = "--offline-browser";
const HELLO: &[u8] = b"quirehut-browser-v1\n";
const STUDIO_PREFIX: &str = "studio:";
// A page of 1 MiB at most, with room for Markdown signs and JSON escapes.
pub const MAX_STUDIO_HANDOFF_BYTES: usize = 8 * 1024 * 1024;
const NOTHING: &str = "Nothing to send to Markdown Studio.";
const TOO_LONG: &str = "This is too long for Markdown Studio. Nothing was sent.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StudioHandoff {
    pub title: String,
    pub markdown: String,
}

fn clean_text(input: &str) -> String {
    let shown = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
    input.trim().chars().filter(shown).collect()
}

/// MarkdownAsk::New accepts at most 200 UTF-8 bytes, including the suffix.
/// Apply the same rule at each end of the pipe, even for an incoming frame.
fn clean_title(input: &str) -> String {
    let name = clean_text(input)
        .replace(['\n', '\t'], " ")
        .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_")
        .replace(['\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}'], "");
    let stem = name.strip_suffix(".md").unwrap_or(&name).trim_start_matches(['.', ' ']);
    let stem = stem[..stem.floor_char_boundary(197)].trim_end_matches(['.', ' ']);
    if stem.is_empty() {
        "Browser article.md".to_owned()
    } else {
        format!("{stem}.md")
    }
}

/// The whole text, or the reason why nothing was sent. Never a part of it.
pub(crate) fn encode_studio_handoff(title: &str, markdown: &str) -> Result<String, &'static str> {
    let md = clean_text(markdown);
    if md.is_empty() {
        return Err(NOTHING);
    }
    let title = clean_title(title);
    let payload = serde_json::to_string(&StudioHandoff { title, markdown: md }).map_err(|_| NOTHING)?;
    if payload.len() + STUDIO_PREFIX.len() + 1 > MAX_STUDIO_HANDOFF_BYTES {
        return Err(TOO_LONG);
    }
    Ok(format!("{STUDIO_PREFIX}{payload}\n"))
}

pub(crate) fn parse_studio_handoff(line: &str) -> Option<StudioHandoff> {
    if line.len() > MAX_STUDIO_HANDOFF_BYTES {
        return None;
    }
    let json = line.strip_suffix('\n')?.strip_prefix(STUDIO_PREFIX)?;
    let parsed: StudioHandoff = serde_json::from_str(json).ok()?;
    let markdown = clean_text(&parsed.markdown);
    if markdown.is_empty() {
        return None;
    }
    Some(StudioHandoff {
        title: clean_title(&parsed.title),
        markdown,
    })
}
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

type Helper = Arc<Mutex<Starting>>;

/// Waits without keeping the lock, so that a hung helper can still be stopped.
fn wait_for(child: &Helper) {
    while child.lock().is_ok_and(|mut c| matches!(c.0.try_wait(), Ok(None))) {
        std::thread::sleep(Duration::from_millis(20));
    }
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
    child: Helper,
}
impl Session {
    fn launch(
        writing: bool,
        theme: Option<&str>,
        root: &std::path::Path,
        app: Option<tauri::AppHandle>,
    ) -> Result<Self, &'static str> {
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
        let output = child.0.stdout.take().ok_or(START_ERROR)?;
        let (start, ready) = mpsc::sync_channel(1);
        let (handover, running) = mpsc::sync_channel::<Helper>(1);
        let (end, exited) = mpsc::sync_channel(1);
        // Keep ownership here until the window signals readiness. If the
        // engine stalls, dropping Starting closes the process and its pipes.
        std::thread::Builder::new()
            .name("browser-lifetime".into())
            .spawn(move || {
                let mut reader = BufReader::new(output);
                let mut answer = [0; 6];
                if reader.read_exact(&mut answer).is_ok() && &answer == b"ready\n" && start.send(()).is_ok() {
                    if let Ok(child) = running.recv() {
                        let mut line = String::new();
                        loop {
                            line.clear();
                            match reader
                                .by_ref()
                                .take(MAX_STUDIO_HANDOFF_BYTES as u64 + 2)
                                .read_line(&mut line)
                            {
                                Ok(0) | Err(_) => break,
                                // Never interpret the tail of an oversized frame as a new transfer.
                                Ok(_) if !line.ends_with('\n') => {
                                    if reader.skip_until(b'\n').is_err() {
                                        break;
                                    }
                                }
                                Ok(_) => {
                                    if let Some(handoff) = parse_studio_handoff(&line) {
                                        if let Some(handle) = &app {
                                            let _ = handle.emit_to("main", "browser-studio-handoff", handoff);
                                        }
                                    }
                                }
                            }
                        }
                        wait_for(&child);
                        let _ = end.send(());
                    }
                }
            })
            .map_err(|_| START_ERROR)?;
        input.write_all(HELLO).map_err(|_| START_ERROR)?;
        ready.recv_timeout(Duration::from_secs(12)).map_err(|_| START_ERROR)?;
        let child = Arc::new(Mutex::new(child));
        handover.send(child.clone()).map_err(|_| START_ERROR)?;
        let mut session = Self { input, exited, child };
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
    fn open(&self, theme: Option<&str>, app: Option<tauri::AppHandle>) -> Result<(), String> {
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
        *session = Some(Session::launch(self.registry.writing_ready(), theme, &self.root, app)?);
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
        // A helper that ignores the request hangs, and its window can't be closed by hand either.
        if let Err(mpsc::RecvTimeoutError::Timeout) = live.exited.recv_timeout(Duration::from_secs(3)) {
            live.child
                .lock()
                .map_err(|_| STOP_ERROR)?
                .0
                .kill()
                .map_err(|_| STOP_ERROR)?;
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
pub async fn rewrite_offline(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Arc<DesktopFeatures>>,
    text: String,
    action: String,
) -> Result<String, String> {
    if window.label() != "main" || !state.registry.writing_ready() {
        return Err("Writing Assistant is unavailable.".into());
    }
    crate::browser::writing::offline(text, action).map_err(str::to_owned)
}

#[tauri::command]
pub async fn open_browser(
    app: tauri::AppHandle,
    state: tauri::State<'_, std::sync::Arc<DesktopFeatures>>,
    theme: Option<String>,
) -> Result<(), String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.open(theme.as_deref(), Some(app)))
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
        assert!(state.open(None, None).is_err());
        assert!(state.manage(None, Some("enable")).is_err());
        assert!(state.manage(Some("browser"), None).is_err());
        assert!(state.session.lock().unwrap().is_none());
    }

    #[test]
    fn stop_returns_immediately_for_already_exited_child() {
        let mut child = Command::new(if cfg!(windows) { "cmd" } else { "true" })
            .args(if cfg!(windows) {
                &["/C", "exit", "0"][..]
            } else {
                &[][..]
            })
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let _ = child.wait();
        let child = Arc::new(Mutex::new(Starting(child)));
        let (end, exited) = mpsc::sync_channel(1);
        end.send(()).unwrap();
        let mut session = Some(Session { input, exited, child });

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
        let mut child = Command::new(if cfg!(windows) { "cmd" } else { "true" })
            .args(if cfg!(windows) {
                &["/C", "exit", "0"][..]
            } else {
                &[][..]
            })
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let _ = child.wait();
        let child = Arc::new(Mutex::new(Starting(child)));
        let (end, exited) = mpsc::sync_channel(1);
        drop(end);
        let mut session = Some(Session { input, exited, child });

        let started = std::time::Instant::now();
        assert!(stop(&mut session).is_ok());
        assert!(session.is_none());
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[cfg(unix)]
    #[test]
    fn a_helper_that_ignores_the_request_to_close_is_ended() {
        let mut child = Command::new("/bin/sleep")
            .arg("60")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let child = Arc::new(Mutex::new(Starting(child)));
        let (end, exited) = mpsc::sync_channel(1);
        let watched = child.clone();
        let watcher = std::thread::spawn(move || {
            wait_for(&watched);
            let _ = end.send(());
        });
        let mut session = Some(Session { input, exited, child });
        assert!(stop(&mut session).is_ok());
        assert!(session.is_none());
        watcher.join().unwrap();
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

    #[test]
    fn studio_titles_fit_the_broker_and_keep_the_markdown_extension_after_transport() {
        for title in [
            "一".repeat(70),
            "ক".repeat(70),
            "🌿".repeat(60),
            "a".repeat(120),
            "b".repeat(197),
            "../folder\\file: name.md".into(),
            " ".into(),
        ] {
            let frame = encode_studio_handoff(&title, "Review me").unwrap();
            let received = parse_studio_handoff(&frame).unwrap();
            assert_eq!(received.title, clean_title(&title));
            assert!(received.title.len() <= 200);
            assert!(received.title.ends_with(".md"));
            assert!(!received.title.contains(['/', '\\', ':']));
            assert!(!received.title.starts_with('.'));
            assert_eq!(encode_studio_handoff(&received.title, "Review me").unwrap(), frame);
        }
        assert_eq!(clean_title(&"一".repeat(70)), format!("{}.md", "一".repeat(65)));
        assert_eq!(clean_title(&"a".repeat(120)), format!("{}.md", "a".repeat(120)));
    }

    #[test]
    fn studio_handoff_round_trips_sanitizes_and_enforces_bounds() {
        let frame = encode_studio_handoff("Docs\x07\nTitle", "# Hello\x00\nWorld").unwrap();
        assert!(frame.starts_with("studio:"));
        assert!(frame.ends_with('\n'));
        assert!(parse_studio_handoff(frame.trim_end()).is_none());
        assert!(parse_studio_handoff(concat!(
            r#"studio:{"title":"Test","markdown":"Hello","path":"/tmp"}"#,
            "\n"
        ))
        .is_none());
        let parsed = parse_studio_handoff(&frame).unwrap();
        assert_eq!(parsed.title, "Docs Title.md");
        assert_eq!(parsed.markdown, "# Hello\nWorld");

        assert_eq!(encode_studio_handoff("Empty", "   "), Err(NOTHING));
        // Quotes double in size on the way. Everything still arrives.
        let long = "\"line\"\n".repeat(200_000);
        let sent = encode_studio_handoff("Long", &long).unwrap();
        assert_eq!(parse_studio_handoff(&sent).unwrap().markdown, long.trim());
        let too_long = "x".repeat(MAX_STUDIO_HANDOFF_BYTES);
        assert_eq!(encode_studio_handoff("Long", &too_long), Err(TOO_LONG));
        let huge = format!(
            "studio:{{\"title\":\"a.md\",\"markdown\":\"{}\"}}\n",
            "x".repeat(MAX_STUDIO_HANDOFF_BYTES + 10)
        );
        assert!(parse_studio_handoff(&huge).is_none());
        assert!(parse_studio_handoff("not-studio:{}\n").is_none());
    }
}
