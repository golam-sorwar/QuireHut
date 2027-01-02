//! Browser uses the installed executable with a different entry point. The child
//! receives no document paths, app state, Tauri plugins or network control port.
use crate::features::{Registry, Snapshot};
use ff_broker::Identity;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc, Arc, LazyLock, Mutex,
};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult};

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
    transfer: Transfer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transfer {
    id: String,
    revision: u64,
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

pub(crate) fn transfer_id() -> Result<String, &'static str> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "Could not prepare the transfer. Try again.")?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

/// The whole text, or the reason why nothing was sent. Never a part of it.
pub(crate) fn encode_studio_handoff(
    title: &str,
    markdown: &str,
    id: &str,
    revision: u64,
) -> Result<String, &'static str> {
    encode(clean_title(title), clean_text(markdown), id, revision)
}

pub(crate) fn encode_draft(text: &str, id: &str, revision: u64) -> Result<String, &'static str> {
    encode("Browser draft.md".into(), text.to_owned(), id, revision)
}

fn encode(title: String, markdown: String, id: &str, revision: u64) -> Result<String, &'static str> {
    if markdown.trim().is_empty() {
        return Err(NOTHING);
    }
    let handoff = StudioHandoff {
        title,
        markdown,
        transfer: Transfer {
            id: id.to_owned(),
            revision,
        },
    };
    let payload = serde_json::to_string(&handoff).map_err(|_| NOTHING)?;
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
    let t = &parsed.transfer;
    if t.id.len() != 32
        || !t.id.bytes().all(|b| b.is_ascii_hexdigit())
        || !(1..1 << 53).contains(&t.revision)
        || parsed.markdown.trim().is_empty()
    {
        return None;
    }
    Some(StudioHandoff {
        title: clean_title(&parsed.title),
        ..parsed
    })
}

const FILE_PREFIX: &str = "open-file:";
const MAX_FILE_LINE: usize = 8 * 1024;
pub(crate) const UNVERIFIED: &str = "QuireHut couldn’t verify this download. Check the file in Downloads.";

/// Whether QuireHut opens this kind of file. The list is the one that the system gets, so there is no second one.
pub(crate) fn opens(path: &Path) -> bool {
    static ENDINGS: LazyLock<Vec<String>> = LazyLock::new(|| {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap_or_default();
        let kinds = config["bundle"]["fileAssociations"].as_array().into_iter().flatten();
        let endings = kinds.filter_map(|kind| kind["ext"].as_array()).flatten();
        endings
            .filter_map(|ending| ending.as_str().map(str::to_owned))
            .collect()
    });
    let ending = path.extension().and_then(|ending| ending.to_str());
    ending.is_some_and(|ending| ENDINGS.iter().any(|known| known.eq_ignore_ascii_case(ending)))
}

/// A replacement may have the same size and time. Never follow a link, even to the original.
pub(crate) fn unchanged(path: &Path, saved: &Identity) -> bool {
    saved.file_key().is_some()
        && saved.modified().is_some()
        && path
            .parent()
            .is_some_and(|folder| folder.canonicalize().is_ok_and(|real| real == folder))
        && path.symlink_metadata().is_ok_and(|meta| meta.is_file())
        && saved.check(path).is_ok()
}

/// Send the identity recorded at completion, not one read from the name at click time.
#[cfg(any(test, feature = "project-preview"))]
pub(crate) fn encode_file(path: &Path, saved: &Identity) -> Option<String> {
    let line = format!("{FILE_PREFIX}{}\n", serde_json::to_string(&(path, saved)).ok()?);
    (line.len() <= MAX_FILE_LINE).then_some(line)
}

/// Websites run beside the program that sends this, so its word counts no more than that of a stranger.
/// It can only name a file that lies in `downloads`, where the Browser saves.
fn parse_file(line: &str, downloads: &Path) -> Option<(PathBuf, Identity)> {
    if line.len() > MAX_FILE_LINE {
        return None;
    }
    let json = line.strip_suffix('\n')?.strip_prefix(FILE_PREFIX)?;
    let (path, saved): (PathBuf, Identity) = serde_json::from_str(json).ok()?;
    let folder = path.parent().filter(|_| path.is_absolute())?;
    let file = folder.join(path.file_name()?);
    // A Windows verbatim name can gain separators when joined back onto its folder.
    let ours = file.as_os_str() == path.as_os_str() && downloads.canonicalize().ok()? == folder;
    (ours && opens(&file) && unchanged(&file, &saved)).then_some((file, saved))
}

pub(super) fn unverified<R: tauri::Runtime>(handle: &tauri::AppHandle<R>) {
    handle
        .dialog()
        .message(UNVERIFIED)
        .title("QuireHut Browser")
        .show(|_| {});
}

const START_ERROR: &str = "Browser could not start. Check the system web engine and try again.";
const STOP_ERROR: &str = "Browser is not responding. Wait and try again. Forcing it to close may lose unsaved writing.";
const STAY: &str = "Browser stayed open. Nothing was closed.";
const ORPHAN: &str = "Could not confirm Browser is closed. Save your work before closing Browser, then try again.";
const FORCED: &str = "Browser closed. Check your work before trying again.";
const WAIT: &str = "Wait";
const FORCE: &str = "Force close Browser";
const SILENCE: Duration = Duration::from_secs(3);

/// Held while a helper runs or its files change. A program that is being started can briefly
/// hold a copy of the open file, so closing it alone would not always end the lock at once.
pub struct Lifetime(std::fs::File);

impl Drop for Lifetime {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

// The helper can outlive its parent, even when recovery is off. Never replace
// the executable or open another writer while that helper is still running.
fn lifetime(root: &std::path::Path) -> Result<Lifetime, &'static str> {
    let mut options = std::fs::File::options();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(3);
    }
    let file = options.open(root.join("browser.lock")).map_err(|_| STOP_ERROR)?;
    file.try_lock().map_err(|_| STOP_ERROR)?;
    Ok(Lifetime(file))
}

// An empty session after a restart does not prove the previous helper exited.
// Off builds can change offline Writing without opening any Browser files.
pub(super) fn idle_browser(root: &std::path::Path) -> Result<Option<Lifetime>, &'static str> {
    cfg!(feature = "browser-reader")
        .then(|| lifetime(root).map_err(|_| ORPHAN))
        .transpose()
}

pub fn dispatch() -> bool {
    if std::env::args_os()
        .skip(1)
        .eq([std::ffi::OsStr::new("--browser-build-info")])
    {
        let info = serde_json::json!({"os": std::env::consts::OS, "mode": env!("QUIREHUT_BROWSER_MODE"),
            "features": {"browser-reader": cfg!(feature = "browser-reader"),
                "browser-fixtures": cfg!(feature = "browser-fixtures"), "project-preview": cfg!(feature = "project-preview")}});
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{info}").and_then(|()| out.flush());
        return true;
    }
    if std::env::args_os().skip(1).ne([std::ffi::OsStr::new(SWITCH)]) {
        return false;
    }
    if !crate::browser::available() {
        return true;
    }
    let Some(root) = std::env::var_os("QUIREHUT_BROWSER_HOME").map(std::path::PathBuf::from) else {
        return true;
    };
    std::env::remove_var("QUIREHUT_BROWSER_HOME");
    let Some(parent) = root.parent() else { return true };
    let registry = Registry::new(parent.to_owned());
    if !root.is_absolute() || root != parent.join("browser") || !registry.browser_ready() {
        return true;
    }
    let mut hello = [0; HELLO.len()];
    if std::io::stdin().read_exact(&mut hello).is_ok() && hello == HELLO {
        let Ok(_lifetime) = lifetime(parent) else { return true };
        // Consent may have changed while the helper waited for its parent.
        if registry.browser_ready() {
            let _ = crate::browser::run(Some(root));
        }
    }
    true
}

fn frames(mut reader: impl BufRead, mut receive: impl FnMut(&str)) {
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match reader
            .by_ref()
            .take(MAX_STUDIO_HANDOFF_BYTES as u64 + 1)
            .read_until(b'\n', &mut bytes)
        {
            Ok(0) | Err(_) => return,
            Ok(_) if !bytes.ends_with(b"\n") => {
                // Never interpret the tail of a rejected frame as a second command.
                if reader.skip_until(b'\n').is_err() {
                    return;
                }
            }
            Ok(n) if n <= MAX_STUDIO_HANDOFF_BYTES => {
                if let Ok(line) = std::str::from_utf8(&bytes) {
                    receive(line);
                }
            }
            _ => {}
        }
    }
}

/// Where this computer keeps its own WebKitGTK. The copy inside an AppImage cannot start the sandbox for websites,
/// because it looks for the helpers and its own programs at relative paths.
#[cfg(target_os = "linux")]
fn system_engine() -> Option<&'static str> {
    let folders = ["/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib"];
    folders.into_iter().find(|folder| {
        cfg!(feature = "project-preview") && std::path::Path::new(folder).join("libwebkit2gtk-4.1.so.0").exists()
    })
}

/// The folders of this computer without those inside the AppImage. Browsers from Flatpak and Snap register in some
/// of them, and "Open in default browser" has to find those.
#[cfg(target_os = "linux")]
fn system_data() -> std::ffi::OsString {
    let inside = std::env::var_os("APPDIR").filter(|folder| !folder.is_empty());
    let given = std::env::var_os("XDG_DATA_DIRS").unwrap_or_default();
    let mut folders: Vec<_> = std::env::split_paths(&given)
        .filter(|folder| folder.is_absolute() && !inside.as_ref().is_some_and(|inside| folder.starts_with(inside)))
        .collect();
    for usual in ["/usr/local/share", "/usr/share"] {
        if !folders.iter().any(|folder| folder == std::path::Path::new(usual)) {
            folders.push(usual.into());
        }
    }
    std::env::join_paths(folders).unwrap_or_else(|_| "/usr/local/share:/usr/share".into())
}

struct Session {
    input: ChildStdin,
    child: Arc<Mutex<std::process::Child>>,
    ask: Box<dyn FnMut() -> MessageDialogResult + Send>,
    exited: mpsc::Receiver<bool>,
    replies: mpsc::Receiver<String>,
    attempt: u64,
}
impl Session {
    fn launch(
        writing: bool,
        root: &std::path::Path,
        app: Option<tauri::AppHandle>,
    ) -> Result<(Self, mpsc::Receiver<()>), &'static str> {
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
            // Names the Downloads folder. Both programs have to mean the same one.
            "XDG_CONFIG_HOME",
        ] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        #[cfg(unix)]
        cmd.env("PATH", "/usr/bin:/bin");
        #[cfg(target_os = "linux")]
        if std::env::var_os("APPIMAGE").is_some() {
            if let Some(folder) = system_engine() {
                cmd.env("LD_LIBRARY_PATH", folder)
                    .env("XDG_DATA_DIRS", system_data())
                    .current_dir("/");
            } else {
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
        }
        if let Ok(parent) = root.canonicalize() {
            cmd.env("QUIREHUT_BROWSER_HOME", parent.join("browser"));
        }
        Self::connect(cmd.spawn().map_err(|_| START_ERROR)?, writing, app)
    }

    fn connect(
        mut child: std::process::Child,
        writing: bool,
        app: Option<tauri::AppHandle>,
    ) -> Result<(Self, mpsc::Receiver<()>), &'static str> {
        let mut input = child.stdin.take().ok_or(START_ERROR)?;
        let output = child.stdout.take().ok_or(START_ERROR)?;
        let child = Arc::new(Mutex::new(child));
        let process = child.clone();
        let owner = app.clone();
        let (start, ready) = mpsc::sync_channel(1);
        let (reply, replies) = mpsc::sync_channel(8);
        let (end, exited) = mpsc::sync_channel(1);
        let broker = app
            .as_ref()
            .map(|a| a.state::<Arc<ff_broker::Broker>>().inner().clone());
        std::thread::Builder::new()
            .name("browser-lifetime".into())
            .spawn(move || {
                frames(BufReader::new(output), |line| {
                    if line == "ready\n" {
                        // A slow launch can recover while the force question is open.
                        // This invalidates force but never counts as a close approval.
                        let _ = reply.try_send("ready".into());
                        let _ = start.try_send(());
                    } else if line == "return-to-app\n" {
                        if let Some(handle) = &app {
                            crate::tray::show(handle);
                        }
                    } else if line.starts_with(FILE_PREFIX) {
                        if let Some(handle) = &app {
                            crate::tray::show(handle);
                            let folder = crate::browser::downloads_folder();
                            let file = folder.and_then(|folder| parse_file(line, &folder));
                            if let Some(file) = file {
                                crate::hand_over(handle, |pending| pending.downloads.push(file));
                            } else {
                                unverified(handle);
                            }
                        }
                    } else if line.starts_with("close:") && line.len() < 64 {
                        // Only heartbeats can be dropped while the native dialog is open.
                        let answer = line.trim_end().to_owned();
                        if answer.ends_with(":asking") {
                            let _ = reply.try_send(answer);
                        } else {
                            let _ = reply.send(answer);
                        }
                    } else if let (Some(handle), Some(handoff)) = (&app, parse_studio_handoff(line)) {
                        let _ = handle.emit_to("main", "browser-studio-handoff", handoff);
                    }
                });
                // Pipe EOF is not proof that a Windows installer can replace the executable.
                let Ok(mut child) = process.lock() else { return };
                if let Ok(status) = child.wait() {
                    let _ = end.send(status.success());
                }
            })
            .map_err(|_| START_ERROR)?;
        input.write_all(HELLO).map_err(|_| START_ERROR)?;
        let mut session = Self {
            input,
            child,
            ask: Box::new(move || {
                let Some(main) = owner.as_ref().and_then(|app| app.get_webview_window("main")) else {
                    return MessageDialogResult::Cancel;
                };
                main.dialog()
                    .message("Browser hasn’t answered yet.\n\nForcing it to close stops downloads and loses unsaved website edits. Only the last saved draft, if any, can be recovered. QuireHut will stay open.")
                    .title("QuireHut Browser")
                    .parent(&main)
                    .kind(MessageDialogKind::Warning)
                    .buttons(MessageDialogButtons::YesNoCancelCustom(WAIT.into(), FORCE.into(), "Cancel".into()))
                    .blocking_show_with_result()
            }),
            exited,
            replies,
            attempt: 0,
        };
        if let Some(broker) = &broker {
            session.set_appearance(broker).map_err(|_| START_ERROR)?;
        }
        if writing {
            session.input.write_all(b"writing-on\n").map_err(|_| START_ERROR)?;
        }
        if broker.is_some_and(|b| b.keeps_unsaved()) {
            session.input.write_all(b"recovery-on\n").map_err(|_| START_ERROR)?;
        }
        Ok((session, ready))
    }

    fn set_appearance(&mut self, broker: &ff_broker::Broker) -> std::io::Result<()> {
        writeln!(
            self.input,
            "appearance:{}",
            serde_json::to_string(&broker.appearance())?
        )
    }

    fn confirm_setting(&mut self, change: &str, rollback: &str) -> Result<(), &'static str> {
        self.attempt += 1;
        let id = self.attempt;
        writeln!(self.input, "{change}:{id}").map_err(|_| STOP_ERROR)?;
        let expected = format!("close:{id}:applied");
        let deadline = Instant::now() + SILENCE;
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            match self.replies.recv_timeout(remaining) {
                Ok(answer) if answer == expected => return Ok(()),
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        // If the event loop resumes late, it must apply the rollback last.
        let _ = writeln!(self.input, "{rollback}");
        Err(STOP_ERROR)
    }

    fn prepare(&mut self, exited: &mut bool) -> Result<(), &'static str> {
        self.attempt += 1;
        let id = self.attempt;
        writeln!(self.input, "prepare:{id}").map_err(|_| STOP_ERROR)?;
        let prefix = format!("close:{id}:");
        let mut deadline = Instant::now() + SILENCE;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let answer = match self.replies.recv_timeout(remaining) {
                Ok(answer) => answer,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(STOP_ERROR),
                Err(mpsc::RecvTimeoutError::Timeout) => match (self.ask)() {
                    MessageDialogResult::Custom(choice) if choice == WAIT => {
                        deadline = Instant::now() + SILENCE;
                        continue;
                    }
                    MessageDialogResult::Custom(choice) if choice == FORCE => {
                        // Allow a heartbeat already on its way from a recovered prompt.
                        match self.replies.recv_timeout(Duration::from_millis(1250)) {
                            Ok(_) => return Err(STAY),
                            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(STOP_ERROR),
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                        }
                        // Never wait on the reaper or target a recycled process id.
                        let mut child = self.child.try_lock().map_err(|_| STOP_ERROR)?;
                        if child.try_wait().map_err(|_| STOP_ERROR)?.is_some() {
                            return Err(STOP_ERROR);
                        }
                        child.kill().map_err(|_| STOP_ERROR)?;
                        drop(child);
                        self.exited.recv_timeout(SILENCE).map_err(|_| STOP_ERROR)?;
                        *exited = true;
                        return Err(FORCED);
                    }
                    _ => return Err(STAY),
                },
            };
            match answer.strip_prefix(&prefix) {
                Some("clear") => return Ok(()),
                Some("stay") => return Err(STAY),
                Some("asking") => deadline = Instant::now() + SILENCE,
                _ => continue,
            }
        }
    }
}

pub struct DesktopFeatures {
    registry: Registry,
    root: std::path::PathBuf,
    session: Mutex<Option<Session>>,
    closing: AtomicBool,
    recovery_generation: AtomicU64,
}
impl DesktopFeatures {
    pub fn new(root: std::path::PathBuf) -> Self {
        Self {
            registry: Registry::new(root.clone()),
            root,
            session: Mutex::default(),
            closing: AtomicBool::new(false),
            recovery_generation: AtomicU64::new(0),
        }
    }
    pub fn browser_ready(&self) -> bool {
        self.registry.browser_ready()
    }
    fn open(&self, app: Option<tauri::AppHandle>) -> Result<(), String> {
        let mut session = self.session.try_lock().map_err(|_| STAY)?;
        if self.closing.load(Ordering::Acquire) || !self.browser_ready() {
            return Err("Browser is disabled or needs repair.".into());
        }
        if let Some(live) = session.as_mut() {
            match live.exited.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    return live.input.write_all(b"focus\n").map_err(|_| STOP_ERROR.to_owned());
                }
                Err(mpsc::TryRecvError::Disconnected) => return Err(STOP_ERROR.into()),
                Ok(_) => {
                    *session = None;
                }
            }
        }
        let (live, ready) = Session::launch(self.registry.writing_ready(), &self.root, app)?;
        *session = Some(live);
        drop(session);
        ready.recv_timeout(SILENCE).map_err(|_| STOP_ERROR.to_owned())
    }
    fn manage(&self, id: Option<&str>, action: Option<&str>) -> Result<Snapshot, String> {
        match (id, action) {
            (None, None) => self.registry.status(),
            (None, Some("reset")) | (Some("browser"), Some("disable")) => self.stop(|commit| match commit {
                Some(commit) => self.registry.change_with_browser(id.zip(action), commit),
                None if id.is_none() => self.registry.reset_feature_settings(),
                None => self.registry.change("browser", "disable"),
            }),
            (Some("writing-assistant"), Some(action)) => {
                let mut session = self.session.try_lock().map_err(|_| STAY)?;
                if session.as_ref().is_some_and(|live| live.exited.try_recv().is_ok()) {
                    *session = None;
                }
                let Some(live) = session.as_mut() else {
                    return self.registry.change("writing-assistant", action);
                };
                let before = if self.registry.writing_ready() {
                    "writing-on"
                } else {
                    "writing-off"
                };
                self.registry
                    .change_with_browser(Some(("writing-assistant", action)), || {
                        live.confirm_setting(
                            if action == "enable" {
                                "writing-on"
                            } else {
                                "writing-off"
                            },
                            before,
                        )
                    })
            }
            (Some(id), Some(action)) => self.registry.change(id, action),
            _ => Err("Choose a feature and an action.".into()),
        }
    }

    fn stop<T>(
        &self,
        finish: impl FnOnce(Option<&mut dyn FnMut() -> Result<(), &'static str>>) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut slot = self.session.try_lock().map_err(|_| STAY)?;
        let Some(live) = slot.as_mut() else { return finish(None) };
        if live.exited.try_recv().is_ok() {
            *slot = None;
            return finish(None);
        }
        let mut exited = false;
        let result = live.prepare(&mut exited).map_err(String::from).and_then(|()| {
            finish(Some(&mut || {
                writeln!(live.input, "commit:{}", live.attempt).map_err(|_| STOP_ERROR)?;
                let reply = live.replies.recv_timeout(SILENCE).map_err(|_| STOP_ERROR)?;
                if reply != format!("close:{}:leaving", live.attempt) {
                    return Err(STOP_ERROR);
                }
                let success = live.exited.recv_timeout(SILENCE).map_err(|_| STOP_ERROR)?;
                exited = true;
                success.then_some(()).ok_or(STOP_ERROR)
            }))
        });
        if exited {
            *slot = None;
        } else {
            let _ = writeln!(live.input, "cancel:{}", live.attempt);
            while live.replies.try_recv().is_ok() {}
        }
        // A Studio tab can be discarded during the question. A receipt that had
        // to wait for this pipe can report opening, but cannot clear Browser's copy.
        self.recovery_generation.fetch_add(1, Ordering::AcqRel);
        result
    }

    pub fn close(&self) -> Result<(), &'static str> {
        if self.closing.swap(true, Ordering::AcqRel) {
            return Err(STAY);
        }
        self.stop(|commit| commit.map_or(Ok(()), |close| close().map_err(String::from)))
            .map_err(|why| {
                self.resume();
                match why.as_str() {
                    STAY => STAY,
                    FORCED => FORCED,
                    _ => STOP_ERROR,
                }
            })
    }

    pub fn resume(&self) {
        self.closing.store(false, Ordering::Release);
    }

    pub fn installation_lock(&self) -> Result<Lifetime, &'static str> {
        lifetime(&self.root)
    }

    pub fn recovery_generation(&self) -> u64 {
        self.recovery_generation.load(Ordering::Acquire)
    }

    pub fn receipt(&self, receipt: &serde_json::Value, generation: u64, closed: impl FnOnce(&str) -> bool) {
        let (Some(id), Some(revision)) = (receipt["id"].as_str(), receipt["revision"].as_u64()) else {
            return;
        };
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return;
        }
        let Ok(mut slot) = self.session.lock() else { return };
        if let Some(live) = slot.as_mut() {
            let kind = match (closed(id), receipt["durable"].as_bool()) {
                (true, _) => "closed",
                (_, Some(true)) if generation == self.recovery_generation() => "durable",
                (_, Some(_)) => "opened",
                (_, None) => "refused",
            };
            let _ = writeln!(live.input, "{kind}:{id}:{revision}");
        }
    }

    pub fn settings(
        &self,
        broker: &ff_broker::Broker,
        command: ff_broker::Command,
    ) -> Result<ff_broker::Reply, ff_core::FfError> {
        use ff_core::FfError;
        // Launch reads the same preference under this lock. Pause writes before
        // clearing recovery and restore them if the settings change failed.
        let mut slot = self.session.try_lock().map_err(|_| FfError::invalid(STAY))?;
        if slot.as_ref().is_some_and(|live| live.exited.try_recv().is_ok()) {
            *slot = None;
        }
        let before = broker.keeps_unsaved();
        let appearance = broker.appearance();
        let disabling =
            before && matches!(&command, ff_broker::Command::SetSettings { settings, .. } if !settings.keep_unsaved);
        // A helper from a previous desktop may still be finishing a checkpoint.
        let _idle = if disabling && slot.is_none() {
            idle_browser(&self.root).map_err(FfError::invalid)?
        } else {
            None
        };
        if let Some(live) = slot.as_mut().filter(|_| disabling) {
            live.confirm_setting("recovery-off", "recovery-on")
                .map_err(FfError::invalid)?;
        }
        let result = broker.run(command);
        // Even a failed disable can have removed a checkpoint, including
        // between closing a helper and retrying its transfer in a new one.
        if disabling || before != broker.keeps_unsaved() {
            self.recovery_generation.fetch_add(1, Ordering::Release);
        }
        let Some(live) = slot.as_mut() else { return result };
        if broker.keeps_unsaved() && (!before || disabling) {
            live.input
                .write_all(b"recovery-on\n")
                .map_err(|_| FfError::invalid(STOP_ERROR))?;
        }
        if appearance != broker.appearance() {
            live.set_appearance(broker).map_err(|_| FfError::invalid(STOP_ERROR))?;
        }
        result
    }
}

#[tauri::command]
pub async fn manage_features(
    app: tauri::AppHandle,
    state: tauri::State<'_, std::sync::Arc<DesktopFeatures>>,
    id: Option<String>,
    action: Option<String>,
) -> Result<Snapshot, String> {
    let state = state.inner().clone();
    let status = tauri::async_runtime::spawn_blocking(move || state.manage(id.as_deref(), action.as_deref()))
        .await
        .map_err(|_| STOP_ERROR)??;
    crate::tray::refresh_browser(&app);
    Ok(status)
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
    crate::writing::offline(text, action).map_err(str::to_owned)
}

#[tauri::command]
pub async fn open_browser(
    app: tauri::AppHandle,
    state: tauri::State<'_, std::sync::Arc<DesktopFeatures>>,
) -> Result<(), String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.open(Some(app)))
        .await
        .map_err(|_| START_ERROR)?
}

#[cfg(test)]
mod tests {
    use super::*;
    fn article(title: &str, text: &str) -> Result<String, &'static str> {
        encode_studio_handoff(title, text, "0123456789abcdef0123456789abcdef", 7)
    }

    #[test]
    fn disabled_browser_rejects_direct_launch_and_partial_changes() {
        let root = tempfile::tempdir().unwrap();
        let state = DesktopFeatures::new(root.path().to_owned());
        assert!(state.open(None).is_err());
        let folder = root.path().join("browser");
        assert!(!folder.exists());
        std::fs::create_dir(&folder).unwrap();
        let saved = folder.join("session");
        std::fs::write(&saved, b"keep").unwrap();
        state.manage(None, Some("reset")).unwrap();
        assert!(state.open(None).is_err());
        assert_eq!(std::fs::read(saved).unwrap(), b"keep");
        assert!(state.manage(None, Some("enable")).is_err());
        assert!(state.manage(Some("browser"), None).is_err());
        assert!(state.session.lock().unwrap().is_none());
    }

    fn closed_pipe(exited: mpsc::Receiver<bool>) -> Session {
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
        child.wait().unwrap();
        Session {
            input,
            child: Arc::new(Mutex::new(child)),
            ask: Box::new(|| panic!("already exited")),
            exited,
            replies: mpsc::channel().1,
            attempt: 0,
        }
    }

    #[test]
    fn writing_changes_roll_back_on_a_broken_pipe_and_succeed_after_confirmed_exit() {
        let root = tempfile::tempdir().unwrap();
        let state = DesktopFeatures::new(root.path().to_owned());
        state.manage(None, None).unwrap();
        let file = root.path().join("features/registry");
        for (action, expected) in [("enable", "ready"), ("disable", "disabled")] {
            let before = std::fs::read(&file).unwrap();
            let (end, exited) = mpsc::channel();
            *state.session.lock().unwrap() = Some(closed_pipe(exited));
            let change = || state.manage(Some("writing-assistant"), Some(action));
            assert_eq!(change().err().as_deref(), Some(STOP_ERROR));
            assert_eq!(std::fs::read(&file).unwrap(), before);

            end.send(true).unwrap();
            let status = serde_json::to_value(change().unwrap()).unwrap();
            assert!(state.session.lock().unwrap().is_none());
            assert_eq!(status["writing"], expected);
            let restarted = DesktopFeatures::new(root.path().to_owned());
            assert_eq!(
                serde_json::to_value(restarted.manage(None, None).unwrap()).unwrap(),
                status
            );
        }
    }

    #[test]
    fn stop_returns_immediately_for_already_exited_child() {
        let (end, exited) = mpsc::sync_channel(1);
        end.send(true).unwrap();
        let state = DesktopFeatures::new(Default::default());
        *state.session.lock().unwrap() = Some(closed_pipe(exited));

        let started = std::time::Instant::now();
        assert!(state.close().is_ok());
        assert!(state.session.lock().unwrap().is_none());
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "stop() stalled for {:?} on an already-exited child",
            started.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_finished_helper_frees_its_lock_while_another_program_has_a_copy_of_the_file() {
        let root = tempfile::tempdir().unwrap();
        let helper = lifetime(root.path()).unwrap();
        let copy = helper.0.try_clone().unwrap();
        assert!(lifetime(root.path()).is_err());
        drop(helper);
        assert!(lifetime(root.path()).is_ok());
        drop(copy);
    }

    #[test]
    fn an_orphan_helper_blocks_replacement_even_without_a_draft() {
        let root = tempfile::tempdir().unwrap();
        let helper = lifetime(root.path()).unwrap();
        let restarted = DesktopFeatures::new(root.path().to_owned());
        restarted.close().unwrap();
        assert!(restarted.installation_lock().is_err());
        assert!(!root.path().join("browser").exists());
        drop(helper);
        let installing = restarted.installation_lock().unwrap();
        assert!(lifetime(root.path()).is_err());
        drop(installing);
        assert!(lifetime(root.path()).is_ok());
    }

    #[test]
    fn an_orphan_helper_blocks_only_recovery_opt_out_until_it_closes() {
        use ff_broker::{Broker, Event, Places, Settings, Shell, Theme};
        use std::path::{Path, PathBuf};

        struct Desk(PathBuf);
        impl Shell for Desk {
            fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
                vec![]
            }
            fn pick_folder(&self) -> Option<PathBuf> {
                None
            }
            fn pick_save(&self, _: &str) -> Option<PathBuf> {
                None
            }
            fn open(&self, _: &Path) -> std::io::Result<()> {
                Ok(())
            }
            fn reveal(&self, _: &Path) -> std::io::Result<()> {
                Ok(())
            }
            fn open_website(&self) -> std::io::Result<()> {
                Ok(())
            }
            fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
                None
            }
            fn emit(&self, event: Event) {
                // The broker publishes the change before returning to the desktop.
                if cfg!(feature = "browser-reader") && matches!(event, Event::SettingsChanged(s) if !s.keep_unsaved) {
                    assert!(lifetime(&self.0).is_err());
                }
            }
        }

        let root = tempfile::tempdir().unwrap();
        let places = Places {
            worker: root.path().join("unused"),
            config: root.path().to_owned(),
            cache: root.path().join("cache"),
            version: "test".into(),
        };
        let broker = Broker::new(Arc::new(Desk(places.config.clone())), places).unwrap();
        let restarted = DesktopFeatures::new(root.path().to_owned());
        let change = |keep_unsaved| {
            let settings = Settings {
                theme: Theme::Dark,
                keep_unsaved,
                ..Settings::default()
            };
            restarted.settings(
                &broker,
                ff_broker::Command::SetSettings {
                    settings: Box::new(settings),
                    review: None,
                },
            )
        };
        if cfg!(feature = "browser-reader") {
            let helper = lifetime(root.path()).unwrap();
            change(true).unwrap();
            assert_eq!(broker.appearance().0, Theme::Dark);
            assert_eq!(change(false).err(), Some(ff_core::FfError::invalid(ORPHAN)));
            assert!(broker.keeps_unsaved());
            drop(helper);
        }
        change(false).unwrap();
        assert!(!broker.keeps_unsaved());
        if cfg!(feature = "browser-reader") {
            assert!(lifetime(root.path()).is_ok());
        } else {
            assert!(!root.path().join("browser.lock").exists());
        }
        assert!(!root.path().join("browser").exists());
    }

    #[cfg(feature = "browser-reader")]
    #[test]
    fn an_orphan_helper_blocks_feature_changes_until_it_closes() {
        let root = tempfile::tempdir().unwrap();
        let state = DesktopFeatures::new(root.path().to_owned());
        state.manage(None, None).unwrap();
        if crate::browser::available() {
            state.manage(Some("browser"), Some("enable")).unwrap();
        }
        let file = root.path().join("features/registry");
        for action in ["enable", "disable"] {
            let helper = lifetime(root.path()).unwrap();
            let restarted = DesktopFeatures::new(root.path().to_owned());
            let before = std::fs::read(&file).unwrap();
            for (id, change) in [
                (Some("browser"), "disable"),
                (None, "reset"),
                (Some("writing-assistant"), action),
            ] {
                assert_eq!(restarted.manage(id, Some(change)).err().as_deref(), Some(ORPHAN));
                assert_eq!(std::fs::read(&file).unwrap(), before);
            }
            drop(helper);
            restarted.manage(Some("writing-assistant"), Some(action)).unwrap();
        }
        if state.browser_ready() {
            state.manage(Some("browser"), Some("disable")).unwrap();
        }
        state.manage(None, Some("reset")).unwrap();
        assert!(!root.path().join("browser").exists());
    }

    #[cfg(not(feature = "browser-reader"))]
    #[test]
    fn off_builds_change_writing_and_reset_without_browser_storage() {
        let root = tempfile::tempdir().unwrap();
        let state = DesktopFeatures::new(root.path().to_owned());
        state.manage(Some("writing-assistant"), Some("enable")).unwrap();
        state.manage(Some("writing-assistant"), Some("disable")).unwrap();
        state.manage(None, Some("reset")).unwrap();
        assert!(!root.path().join("browser.lock").exists());
        assert!(!root.path().join("browser").exists());
    }

    #[test]
    fn stop_returns_immediately_when_exit_channel_is_disconnected() {
        let (end, exited) = mpsc::sync_channel(1);
        drop(end);
        let state = DesktopFeatures::new(Default::default());
        *state.session.lock().unwrap() = Some(closed_pipe(exited));

        let started = std::time::Instant::now();
        assert_eq!(state.close(), Err(STOP_ERROR));
        assert!(state.session.lock().unwrap().is_some());
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[cfg(unix)]
    #[test]
    fn recovery_can_only_be_disabled_after_the_current_writer_has_paused() {
        let child = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (reply, replies) = mpsc::channel();
        let child = Arc::new(Mutex::new(child));
        let input = child.lock().unwrap().stdin.take().unwrap();
        let mut session = Session {
            input,
            child: child.clone(),
            ask: Box::new(|| panic!("a settings change cannot force close")),
            exited: mpsc::channel().1,
            replies,
            attempt: 0,
        };
        reply.send("close:1:applied".into()).unwrap();
        session.confirm_setting("writing-off", "writing-on").unwrap();
        reply.send("close:1:applied".into()).unwrap();
        reply.send("close:2:clear".into()).unwrap();
        drop(reply);
        assert_eq!(session.confirm_setting("recovery-off", "recovery-on"), Err(STOP_ERROR));
        drop(session);
        let child = Arc::into_inner(child).unwrap().into_inner().unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.stdout, b"writing-off:1\nrecovery-off:2\nrecovery-on\n");
    }

    #[cfg(unix)]
    #[test]
    fn silence_or_a_failed_save_never_approves_discard() {
        let mut child = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let (_end, exited) = mpsc::sync_channel(1);
        let (reply, replies) = mpsc::channel();
        reply.send("close:1:asking".into()).unwrap();
        let state = Arc::new(DesktopFeatures::new(Default::default()));
        let receiving = state.clone();
        let (ask, asked) = mpsc::channel();
        let (done, delivered) = mpsc::channel();
        let recovered = reply.clone();
        let studio = std::thread::spawn(move || {
            asked.recv().unwrap();
            recovered.send("close:1:stay".into()).unwrap();
            let receipt = serde_json::json!({"id":"0123456789abcdef0123456789abcdef", "revision":7, "durable":true});
            receiving.receipt(&receipt, 0, |_| false);
            let _ = done.send(());
        });
        let child = Arc::new(Mutex::new(child));
        *state.session.lock().unwrap() = Some(Session {
            input,
            child: child.clone(),
            ask: Box::new(move || {
                // Browser came back and sent a draft while the native question was still open.
                ask.send(()).unwrap();
                let _ = delivered.recv_timeout(Duration::from_millis(200));
                MessageDialogResult::Cancel
            }),
            exited,
            replies,
            attempt: 0,
        });
        assert_eq!(state.close(), Err(STAY));
        studio.join().unwrap();
        assert!(child.lock().unwrap().try_wait().unwrap().is_none());
        // A delayed answer cannot clear the draft: its Studio tab could already be gone.
        // A fresh transfer with no question in its way can still confirm recovery.
        state.receipt(
            &serde_json::json!({"id":"a".repeat(32), "revision":8, "durable":true}),
            state.recovery_generation(),
            |_| false,
        );
        // A retry can refer to an existing tab discarded before delivery, even without Quit.
        state.receipt(
            &serde_json::json!({"id":"b".repeat(32), "revision":9, "durable":true}),
            state.recovery_generation(),
            |_| true,
        );
        state.receipt(
            &serde_json::json!({"id":"c".repeat(32), "revision":10}),
            state.recovery_generation(),
            |_| false,
        );
        reply.send("close:1:clear".into()).unwrap();
        reply.send("close:2:asking".into()).unwrap();
        reply.send("close:2:stay".into()).unwrap();
        assert_eq!(state.close(), Err(STAY));
        reply.send("close:3:clear".into()).unwrap();
        assert_eq!(state.stop::<()>(|_| Err("disk full".into())), Err("disk full".into()));
        drop(state);
        let child = Arc::into_inner(child).unwrap().into_inner().unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            "prepare:1\ncancel:1\nopened:0123456789abcdef0123456789abcdef:7\ndurable:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:8\nclosed:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb:9\nrefused:cccccccccccccccccccccccccccccccc:10\nprepare:2\ncancel:2\nprepare:3\ncancel:3\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn readiness_during_the_force_question_cancels_close_and_spares_the_launch() {
        use std::os::fd::AsFd;
        // Hold readiness until the question opens. Do not answer the first prepare:
        // only the startup frame can invalidate the stale force decision.
        let child = Command::new("sh")
            .args([
                "-c",
                r#"
                expect() { read -r line && [ "$line" = "$1" ] || exit 1; }
                expect quirehut-browser-v1
                expect prepare:1
                expect release
                echo ready
                expect cancel:1
                expect prepare:2
                echo close:2:clear
                expect commit:2
                echo close:2:leaving
            "#,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (mut live, ready) = Session::connect(child, false, None).unwrap();
        let mut gate = std::fs::File::from(live.input.as_fd().try_clone_to_owned().unwrap());
        live.ask = Box::new(move || {
            writeln!(gate, "release").unwrap();
            ready.recv_timeout(SILENCE).unwrap();
            MessageDialogResult::Custom(FORCE.into())
        });
        let state = DesktopFeatures::new(Default::default());
        *state.session.lock().unwrap() = Some(live);
        assert_eq!(state.close(), Err(STAY));
        assert_eq!(state.recovery_generation(), 1);
        state.close().unwrap();
        assert!(state.session.lock().unwrap().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn forcing_close_cancels_reset_and_spares_a_recovered_browser() {
        let root = tempfile::tempdir().unwrap();
        let state = DesktopFeatures::new(root.path().to_owned());
        state.manage(Some("writing-assistant"), Some("enable")).unwrap();
        let mut child = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let child = Arc::new(Mutex::new(child));
        let (end, exited) = mpsc::channel();
        let (reply, replies) = mpsc::channel();
        let mut recovered = true;
        *state.session.lock().unwrap() = Some(Session {
            input,
            child: child.clone(),
            ask: Box::new(move || {
                if recovered {
                    reply.send("close:1:asking".into()).unwrap();
                    recovered = false;
                }
                MessageDialogResult::Custom(FORCE.into())
            }),
            exited,
            replies,
            attempt: 0,
        });
        assert_eq!(state.close(), Err(STAY));
        assert!(child.lock().unwrap().try_wait().unwrap().is_none());
        let helper = std::thread::spawn(move || {
            let mut commands = String::new();
            output.read_to_string(&mut commands).unwrap();
            let success = child.lock().unwrap().wait().unwrap().success();
            end.send(success).unwrap();
            assert!(!success);
            assert_eq!(commands, "prepare:1\ncancel:1\nprepare:2\n");
        });
        assert_eq!(state.manage(None, Some("reset")).err().as_deref(), Some(FORCED));
        assert!(state.registry.writing_ready());
        helper.join().unwrap();
        state.close().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn reset_requires_the_same_close_reply_and_a_successful_exit() {
        for (ack, success) in [(None, true), (Some(9), true), (Some(1), false), (Some(1), true)] {
            let root = tempfile::tempdir().unwrap();
            let state = DesktopFeatures::new(root.path().to_owned());
            state.manage(Some("writing-assistant"), Some("enable")).unwrap();
            let mut child = Command::new("cat")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let input = child.stdin.take().unwrap();
            let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
            let (end, exited) = mpsc::channel();
            let (reply, replies) = mpsc::channel();
            let child = Arc::new(Mutex::new(child));
            *state.session.lock().unwrap() = Some(Session {
                input,
                child: child.clone(),
                ask: Box::new(|| panic!("responsive")),
                exited,
                replies,
                attempt: 0,
            });
            let helper = std::thread::spawn(move || {
                assert_eq!(output.next().unwrap().unwrap(), "prepare:1");
                reply.send("close:1:clear".into()).unwrap();
                assert_eq!(output.next().unwrap().unwrap(), "commit:1");
                if let Some(id) = ack {
                    reply.send(format!("close:{id}:leaving")).unwrap();
                }
                end.send(success).unwrap();
            });
            let confirmed = ack == Some(1) && success;
            assert_eq!(state.manage(None, Some("reset")).is_ok(), confirmed);
            assert_eq!(state.registry.writing_ready(), !confirmed);
            helper.join().unwrap();
            drop(state);
            let _ = child.lock().unwrap().wait().unwrap();
        }
    }

    #[test]
    fn the_pipe_accepts_eight_mib_and_recovers_after_an_oversized_message() {
        #[cfg(unix)]
        let mut child = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        #[cfg(unix)]
        let (output, mut input) = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
        #[cfg(windows)]
        let (output, mut input) = std::io::pipe().unwrap();
        let writer = std::thread::spawn(move || {
            let overhead = article("a", "x").unwrap().len() - 1;
            let mut text = "y".repeat(8 * 1024 * 1024 - overhead);
            let mut frame = article("a", &text).unwrap();
            input.write_all(frame.as_bytes()).unwrap();
            text.push('z');
            assert_eq!(article("a", &text), Err(TOO_LONG));
            // Valid JSON one byte over the limit, including its final newline.
            frame.insert(frame.len() - 1, ' ');
            input.write_all(frame.as_bytes()).unwrap();
            input.write_all(article("Next", "東京").unwrap().as_bytes()).unwrap();
            input.write_all(&vec![b'a'; MAX_STUDIO_HANDOFF_BYTES + 1]).unwrap();
            input.write_all(b"close:1:clear\nclose:1:stay\n").unwrap();
        });
        let mut count = 0;
        frames(BufReader::new(output), |line| {
            match count {
                0 => {
                    assert_eq!(line.len(), 8 * 1024 * 1024);
                    assert!(parse_studio_handoff(line).is_some());
                }
                1 => assert_eq!(parse_studio_handoff(line).unwrap().markdown, "東京"),
                _ => assert_eq!(line, "close:1:stay\n"),
            }
            count += 1;
        });
        writer.join().unwrap();
        #[cfg(unix)]
        assert!(child.wait().unwrap().success());
        assert_eq!(count, 3);
    }

    #[test]
    fn only_an_ordinary_file_that_quirehut_opens_is_taken_from_the_browser() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().canonicalize().unwrap().join("Downloads");
        std::fs::create_dir_all(folder.join("folder.pdf")).unwrap();
        for name in ["ফাইল 1.PDF", "tool.sh", "tool.pdf.exe", "no ending"] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        let good = folder.join("ফাইল 1.PDF");
        let saved = Identity::of(&good).unwrap();
        let take = |path: &Path| {
            let identity = Identity::of(path).unwrap_or_else(|_| saved.clone());
            parse_file(&encode_file(path, &identity).unwrap(), &folder)
        };
        let line = encode_file(&good, &saved).unwrap();
        assert_eq!(take(&good), Some((good.clone(), saved.clone())));
        for bad in [
            "tool.sh",
            "tool.pdf.exe",
            "no ending",
            "folder.pdf",
            "gone.pdf",
            "../Downloads/ফাইল 1.PDF",
            "..",
        ] {
            // Joining onto a canonical Windows path would remove the very `..` we want to send.
            let mut path = folder.as_os_str().to_owned();
            path.push(std::path::MAIN_SEPARATOR_STR);
            path.push(bad.replace('/', std::path::MAIN_SEPARATOR_STR));
            assert_eq!(take(Path::new(&path)), None, "{bad}");
        }
        assert_eq!(take(Path::new("Downloads/file.pdf")), None);
        // Files that the Browser did not save there, beside the folder and below it.
        std::fs::create_dir(folder.join("more")).unwrap();
        for elsewhere in ["../letter.pdf", "more/letter.pdf"] {
            std::fs::write(folder.join(elsewhere), "x").unwrap();
            let path = folder.join(elsewhere).canonicalize().unwrap();
            assert_eq!(take(&path), None, "{elsewhere}");
            // A forward slash in a verbatim Windows filename must not change the destination.
            let mixed = format!("{}{}{elsewhere}", folder.display(), std::path::MAIN_SEPARATOR);
            let line = encode_file(Path::new(&mixed), &Identity::of(&path).unwrap()).unwrap();
            assert_eq!(parse_file(&line, &folder), None, "{mixed}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&good, folder.join("link.pdf")).unwrap();
            symlink(&folder, home.path().join("way")).unwrap();
            assert_eq!(take(&folder.join("link.pdf")), None);
            let way = home.path().canonicalize().unwrap().join("way");
            assert_eq!(take(&way.join("ফাইল 1.PDF")), None);
            // The folder itself may be a link to another disk. The Browser names the real place then.
            assert_eq!(parse_file(&line, &way), Some((good.clone(), saved.clone())));
        }
        assert_eq!(encode_file(&folder.join("a".repeat(MAX_FILE_LINE)), &saved), None);
        // Too long, cut off or missing the identity.
        let long = line.replace('\n', &format!("{}\n", " ".repeat(MAX_FILE_LINE)));
        for bad in [
            long.as_str(),
            line.trim_end(),
            &format!("open-file:{}\n", serde_json::to_string(&good).unwrap()),
            "open-file:[\"/a.pdf\"]\n",
            "open-file:\n",
        ] {
            assert_eq!(parse_file(bad, &folder), None);
        }

        // The request is already in the pipe when a different file takes the same name.
        std::fs::rename(&good, folder.join("moved.pdf")).unwrap();
        assert_eq!(parse_file(&line, &folder), None);
        std::fs::write(&good, "y").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&good)
            .unwrap()
            .set_modified(saved.modified().unwrap())
            .unwrap();
        assert!(saved.looks_like(&Identity::of(&good).unwrap()));
        assert_eq!(parse_file(&line, &folder), None);
        let replacement = Identity::of(&good).unwrap();
        assert_eq!(take(&good), Some((good.clone(), replacement.clone())));
        let edited = encode_file(&good, &replacement).unwrap();
        std::fs::write(&good, "changed in place").unwrap();
        assert_eq!(parse_file(&edited, &folder), None);
    }

    #[test]
    fn manage_reset_recovers_damaged_registry() {
        let root = tempfile::tempdir().unwrap();
        let state = DesktopFeatures::new(root.path().to_owned());
        state.manage(None, None).unwrap();
        std::fs::write(root.path().join("features").join("registry"), b"{").unwrap();
        assert!(state.manage(None, None).is_err());
        let reset = serde_json::to_value(state.manage(None, Some("reset")).unwrap()).unwrap();
        assert_ne!(reset["browser"], "ready");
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
            let frame = article(&title, "Review me").unwrap();
            let received = parse_studio_handoff(&frame).unwrap();
            assert_eq!(received.title, clean_title(&title));
            assert!(received.title.len() <= 200);
            assert!(received.title.ends_with(".md"));
            assert!(!received.title.contains(['/', '\\', ':']));
            assert!(!received.title.starts_with('.'));
            assert_eq!(article(&received.title, "Review me").unwrap(), frame);
        }
        assert_eq!(clean_title(&"一".repeat(70)), format!("{}.md", "一".repeat(65)));
        assert_eq!(clean_title(&"a".repeat(120)), format!("{}.md", "a".repeat(120)));
    }

    #[test]
    fn studio_handoff_round_trips_sanitizes_and_enforces_bounds() {
        let frame = article("Docs\x07\nTitle", "# Hello\x00\nWorld").unwrap();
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

        assert_eq!(article("Empty", "   "), Err(NOTHING));
        // Quotes double in size on the way. Everything still arrives.
        let long = "\"line\"\n".repeat(200_000);
        let sent = article("Long", &long).unwrap();
        assert_eq!(parse_studio_handoff(&sent).unwrap().markdown, long.trim());
        let too_long = "x".repeat(MAX_STUDIO_HANDOFF_BYTES);
        assert_eq!(article("Long", &too_long), Err(TOO_LONG));
        let huge = format!(
            "studio:{{\"title\":\"a.md\",\"markdown\":\"{}\"}}\n",
            "x".repeat(MAX_STUDIO_HANDOFF_BYTES + 10)
        );
        assert!(parse_studio_handoff(&huge).is_none());
        assert!(parse_studio_handoff("not-studio:{}\n").is_none());
    }
}
