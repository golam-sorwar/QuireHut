#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! The desktop window. Everything it can do goes through the broker's typed commands.
mod api_send;
mod browser;
mod browser_process;
mod capture;
mod features;
mod preview;
mod quick;
mod shell;
mod start_quiet;
mod tray;
mod updates;
use ff_broker::{Broker, Command, Places, Reply};
use ff_core::FfError;
use shell::Desktop;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
#[cfg(target_os = "linux")]
use tauri::webview::{PermissionKind, PermissionResponse};
use tauri::{ipc, Emitter, Manager, State, WebviewWindow, WindowEvent};

type App<'a> = State<'a, Arc<Broker>>;
/// Files handed over by the system before the interface was listening; `None` once it is.
struct Waiting(Mutex<Option<Vec<PathBuf>>>);
#[derive(Default)]
struct Leaving(AtomicBool);

impl Waiting {
    fn take(&self) -> Vec<PathBuf> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .unwrap_or_default()
    }
}

async fn run(b: Arc<Broker>, command: serde_json::Value) -> Result<Reply, FfError> {
    let c: Command = serde_json::from_value(command).map_err(|_| FfError::invalid("command"))?;
    tauri::async_runtime::spawn_blocking(move || b.run(c))
        .await
        .map_err(|_| FfError::WorkerCrashed)?
}
#[tauri::command]
async fn call(
    app: App<'_>,
    features: State<'_, Arc<browser_process::DesktopFeatures>>,
    updates: State<'_, updates::Updates>,
    command: serde_json::Value,
) -> Result<serde_json::Value, FfError> {
    if updates.installing.load(std::sync::atomic::Ordering::Acquire) {
        return Err(FfError::invalid("installing update"));
    }
    let broker = app.inner().clone();
    let generation = features.recovery_generation();
    let result = if command["do"] == "setSettings" {
        let browser = features.inner().clone();
        let settings = serde_json::from_value(command).map_err(|_| FfError::invalid("command"))?;
        tauri::async_runtime::spawn_blocking(move || browser.settings(&broker, settings))
            .await
            .map_err(|_| FfError::WorkerCrashed)?
    } else {
        let transfer = (command["do"] == "markdown" && command["ask"]["act"] == "new")
            .then(|| command["ask"].get("transfer").cloned())
            .flatten();
        let result = run(broker, command).await;
        let receipt = match &result {
            Ok(Reply::Json(v)) => v
                .get("receipt")
                .map(|r| (r.clone(), v["session"].as_str().map(str::to_owned))),
            Err(_) => transfer.map(|r| (r, None)),
            _ => None,
        };
        if let Some((receipt, session)) = receipt {
            // Keep the async runtime free while a native close question holds the pipe.
            // Do not expose a new tab for disposal before returning its receipt.
            let browser = features.inner().clone();
            let broker = app.inner().clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                browser.receipt(&receipt, generation, || {
                    session.is_some_and(|id| broker.markdown_open(&id))
                })
            })
            .await;
        }
        result
    };
    match result? {
        Reply::Json(v) => Ok(v),
        Reply::Pixels(_) => Err(FfError::invalid("command")),
    }
}
/// One step of receiving a screen picture or recording. The bytes are the body and the step is a header.
#[tauri::command]
async fn take(app: App<'_>, request: ipc::Request<'_>) -> Result<serde_json::Value, FfError> {
    let invalid = || FfError::invalid("command");
    let ask = request.headers().get("x-take").and_then(|v| v.to_str().ok());
    let ask = ask.ok_or_else(invalid)?.to_owned();
    let bytes = match request.body() {
        ipc::InvokeBody::Raw(b) => b.clone(),
        // Where the web view cannot send bytes, it sends a list of numbers.
        ipc::InvokeBody::Json(v) => serde_json::from_value(v.clone()).map_err(|_| invalid())?,
    };
    let b = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || b.take(&ask, &bytes))
        .await
        .map_err(|_| FfError::WorkerCrashed)?
}
/// WebKitGTK refuses every request that the application does not answer. Only what recording needs is
/// allowed, and the system still asks the person what to share.
#[cfg(target_os = "linux")]
fn may_record(kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::DisplayCapture | PermissionKind::Microphone => PermissionResponse::Allow,
        _ => PermissionResponse::Default,
    }
}
#[tauri::command]
async fn pixels(app: App<'_>, command: serde_json::Value) -> Result<ipc::Response, FfError> {
    match run(app.inner().clone(), command).await? {
        Reply::Pixels(p) => Ok(ipc::Response::new(p)),
        Reply::Json(_) => Err(FfError::invalid("command")),
    }
}
/// The interface is drawn and listening.
#[tauri::command]
async fn ready(app: App<'_>, waiting: State<'_, Waiting>, window: WebviewWindow) -> Result<(), FfError> {
    let files = waiting.take();
    if !start_quiet::at_login(window.app_handle(), files.is_empty()) {
        let _ = window.show();
    }
    let b = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || b.opened(files))
        .await
        .map_err(|_| FfError::WorkerCrashed)
}
/// The person agreed to close, or nothing was unsaved.
#[tauri::command]
async fn leave(app: tauri::AppHandle) -> Result<(), &'static str> {
    finish_leave(&app, quick::finish(&app)).await
}

async fn finish_leave<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    note: impl std::future::Future<Output = bool>,
) -> Result<(), &'static str> {
    if !note.await {
        return Err("note");
    }
    if updates::installing(app) {
        return Err("An update is being installed.");
    }
    let browser = app.state::<Arc<browser_process::DesktopFeatures>>().inner().clone();
    let broker = app.state::<Arc<Broker>>();
    let unsaved = broker.unsaved();
    tauri::async_runtime::spawn_blocking(move || browser.close())
        .await
        .map_err(|_| "Browser could not close.")??;
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.eval_with_callback("window.quireHutLeaveReady?.() === true", move |value| {
            let _ = tx.try_send(value == "true");
        });
    }
    let approved = tokio::time::timeout(std::time::Duration::from_secs(3), rx.recv()).await;
    if !matches!(approved, Ok(Some(true)))
        || broker.unsaved() > unsaved
        || app.get_webview_window(quick::LABEL).is_some()
    {
        app.state::<Arc<browser_process::DesktopFeatures>>().resume();
        return Err("New work arrived. Check it before closing.");
    }
    app.state::<Leaving>().0.store(true, Ordering::Release);
    app.exit(0);
    Ok(())
}

fn quit(app: &tauri::AppHandle) {
    match app.get_webview_window("main") {
        Some(w) => drop(w.close()),
        None => drop(tauri::async_runtime::spawn(leave(app.clone()))),
    }
}

/// The interface is asking the person first. Answers whether work could go on without the window.
#[tauri::command]
fn stay(app: tauri::AppHandle) -> bool {
    tray::show(&app);
    tray::here(&app)
}
/// Work goes on without the window, which the symbol beside the clock brings back.
#[tauri::command]
fn hide(app: tauri::AppHandle, window: WebviewWindow) {
    if tray::here(&app) {
        let _ = window.hide();
    }
}
#[tauri::command]
fn print(window: WebviewWindow) -> Result<(), FfError> {
    window.print().map_err(|_| FfError::invalid("printing"))
}

fn stays_here(to: &tauri::Url) -> bool {
    match to.host_str() {
        Some("tauri.localhost") => true,
        Some("localhost") => to.scheme() == "tauri" || cfg!(debug_assertions),
        _ => to.scheme() == "about",
    }
}

fn hand_over<R: tauri::Runtime>(app: &tauri::AppHandle<R>, files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    let waiting = app.state::<Waiting>();
    if let Some(list) = waiting.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        list.extend(files);
        return;
    }
    // Only ready can drain the queue, and it already holds the broker.
    let b = app.state::<Arc<Broker>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || b.opened(files));
}
fn local_file(url: tauri::Url) -> Option<PathBuf> {
    if url.scheme() != "file" || url.has_host() {
        return None;
    }
    url.to_file_path().ok()
}

fn arguments(list: impl Iterator<Item = impl AsRef<std::ffi::OsStr>>, folder: PathBuf) -> Vec<PathBuf> {
    list.skip(1)
        .filter_map(|arg| {
            let arg = arg.as_ref();
            if arg.as_encoded_bytes().starts_with(b"-") {
                return None;
            }
            // Decode only file URLs. A percent sign in an ordinary filename is literal.
            if let Some(s) = arg
                .to_str()
                .filter(|s| s.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("file:/")))
            {
                return local_file(tauri::Url::parse(s).ok()?);
            }
            Some(folder.join(arg))
        })
        .filter(|p| p.is_file())
        .collect()
}

// Finder and a second launch can both send files before setup runs.
fn initial_state<R: tauri::Runtime>(builder: tauri::Builder<R>, files: Vec<PathBuf>) -> tauri::Builder<R> {
    builder
        .manage(Waiting(Mutex::new(Some(files))))
        .manage(Leaving::default())
        .manage(quick::Answers::default())
        .manage(api_send::Session::default())
        .manage(updates::Updates::default())
        .manage(capture::CaptureSession::default())
        .manage(capture::overlay::OverlayState::default())
        .manage(capture::card::CardState::default())
        .manage(capture::pins::PinState::new())
        .manage(preview::Stills::default())
}

fn main() {
    // Without a graphics device the web view would emulate one, which costs about 170 MiB and is slower.
    #[cfg(target_os = "linux")]
    if !std::path::Path::new("/dev/dri").exists() && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    if browser_process::dispatch() {
        return;
    }
    let files = arguments(std::env::args_os(), std::env::current_dir().unwrap_or_default());
    let builder = initial_state(tauri::Builder::default(), files);
    #[cfg(target_os = "linux")]
    let builder = builder.on_permission_request(|_, kind| may_record(kind));
    let app = builder
        .register_asynchronous_uri_scheme_protocol("ffmedia", |ctx, req, responder| {
            let broker = ctx.app_handle().state::<Arc<Broker>>().inner().clone();
            let stills = ctx.app_handle().state::<preview::Stills>().inner().clone();
            tauri::async_runtime::spawn_blocking(move || responder.respond(preview::serve(&broker, &stills, req)));
        })
        .plugin(tauri_plugin_single_instance::init(|app, args, folder| {
            tray::show(app);
            hand_over(app, arguments(args.into_iter(), folder.into()));
        }))
        .menu(updates::menu)
        .on_menu_event(updates::menu_event)
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            // The window shows this application and nothing else, whatever link or script asks for it.
            tauri::plugin::Builder::<_, ()>::new("stay-here")
                .on_navigation(|_, to| stays_here(to))
                .build(),
        )
        .setup(|app| {
            let paths = app.path();
            let worker =
                std::env::current_exe()?.with_file_name(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
            app.manage(Arc::new(browser_process::DesktopFeatures::new(paths.app_config_dir()?)));
            let places = Places {
                worker,
                config: paths.app_config_dir()?,
                cache: paths.app_cache_dir()?,
                version: app.package_info().version.to_string(),
            };
            app.manage(Broker::new(Arc::new(Desktop(app.handle().clone())), places)?);
            tray::start(app.handle());
            tray::refresh_browser(app.handle());
            capture::keys::start(app.handle());
            Ok(())
        })
        .on_window_event(|w, e| match e {
            // The small window keeps its words before it goes, and takes no files.
            WindowEvent::CloseRequested { api, .. } if w.label() == quick::LABEL => {
                api.prevent_close();
                let _ = w.emit_to(quick::LABEL, "quick-close", ());
            }
            WindowEvent::DragDrop(_) if w.label() == quick::LABEL => {}
            WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) => {
                let b = w.state::<Arc<Broker>>().inner().clone();
                let files = paths.clone();
                tauri::async_runtime::spawn_blocking(move || b.dropped(files));
            }
            WindowEvent::CloseRequested { api, .. } if w.label() == "main" => {
                api.prevent_close();
                request_quit(w.app_handle());
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            browser_process::manage_features,
            browser_process::rewrite_offline,
            browser_process::open_browser,
            start_quiet::quiet_start,
            quick::quick_key,
            quick::quick_note,
            capture::keys::global_key,
            capture::keys::global_keys_taken,
            capture::keys::global_shortcut_info,
            api_send::oauth::api_sign_in,
            api_send::live::api_live,
            api_send::api_settings,
            api_send::api_send,
            api_send::api_confirm_local,
            call,
            pixels,
            take,
            ready,
            leave,
            stay,
            hide,
            print,
            updates::check_update,
            updates::download_update,
            updates::cancel_update,
            updates::install_update,
            capture::capture_capabilities,
            capture::capture_monitors,
            capture::capture_engine_abilities,
            capture::capture_engine_sources,
            capture::capture_engine_microphones,
            capture::capture_engine_stills,
            capture::capture_record_start,
            capture::capture_record_state,
            capture::capture_record_stop,
            capture::capture_state,
            capture::capture_sync_state,
            capture::capture_control,
            capture::capture_controller,
            capture::capture_window_visibility,
            capture::capture_native_shot,
            capture::capture_sources,
            capture::capture_microphones,
            capture::capture_level,
            capture::capture_start,
            capture::capture_keys,
            capture::overlay_open,
            capture::overlay_done,
            capture::card_open,
            capture::card_act,
            capture::pin_open,
            capture::pin_act,
            capture::side_window,
            capture::scroll_act,
            capture::guide_act
        ])
        .build(tauri::generate_context!())
        .expect("the application could not start");
    app.run(|app, event| match event {
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Opened { urls } => {
            tray::show(app);
            hand_over(app, urls.into_iter().filter_map(local_file).collect())
        }
        // Menu, Dock and keyboard Quit must ask just like the window. An approved
        // exit or updater restart has an explicit code and must not ask twice.
        tauri::RunEvent::ExitRequested { code: None, api, .. } => {
            api.prevent_exit();
            request_quit(app);
        }
        tauri::RunEvent::Exit => {
            app.state::<preview::Stills>().forget_all();
            app.state::<capture::pins::PinState>().close_all(app);
            let broker = app.state::<Arc<Broker>>();
            if app.state::<Leaving>().0.load(Ordering::Acquire) {
                broker.close_cleanly();
            } else {
                broker.close();
            }
        }
        _ => {}
    });
}

fn request_quit<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if !updates::installing(app) && !app.state::<Leaving>().0.load(Ordering::Acquire) {
        let _ = app.emit_to("main", "leave", ());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn repeated_quit_requests_ask_the_main_window_and_never_approve_discard() {
        use super::*;
        use tauri::{
            test::{mock_builder, mock_context, noop_assets},
            Listener,
        };
        let app = initial_state(mock_builder(), vec![])
            .build(mock_context(noop_assets()))
            .unwrap();
        let main = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        main.listen("leave", move |_| tx.send(()).unwrap());
        request_quit(app.handle());
        request_quit(app.handle());
        assert_eq!(rx.try_iter().count(), 2);
        // A second Quit while a note is saving or after it failed must ask again.
        let result = tauri::async_runtime::block_on(finish_leave(app.handle(), async {
            request_quit(app.handle());
            assert!(rx.try_recv().is_ok());
            false
        }));
        assert!(result.is_err());
        request_quit(app.handle());
        assert!(rx.try_recv().is_ok());
        assert!(!app.state::<Leaving>().0.load(Ordering::Acquire));
        app.state::<updates::Updates>()
            .installing
            .store(true, Ordering::Release);
        request_quit(app.handle());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn closing_goes_through_the_one_decision() {
        let main = include_str!("main.rs");
        let command = main.split_once("\nasync fn leave(").unwrap().1;
        let body = command.split_once("\n}\n").unwrap().0;
        assert!(body.contains("finish_leave(&app, quick::finish(&app)).await"), "{body}");
        assert_eq!(body.matches("quick::finish").count(), 1, "{body}");
        assert!(!body.contains("app.exit("), "{body}");
    }

    /// The tests in a browser reach the commands without the window, so they can't see one that is refused there.
    #[test]
    fn the_windows_may_use_every_command() {
        let listed = |text: &str, from: &str| -> Vec<String> {
            let list = text.split_once(from).unwrap().1.split_once(']').unwrap().0;
            let words = list.split(',').map(|w| w.trim().trim_matches('"'));
            words.filter(|w| !w.is_empty()).map(str::to_owned).collect()
        };
        let main = include_str!("main.rs");
        let commands = listed(main, "tauri::generate_handler![");
        let built = listed(include_str!("../build.rs"), ".commands(&[");
        // Each small window has a list of its own.
        let windows = [
            include_str!("../capabilities/main.json"),
            include_str!("../capabilities/quick-note.json"),
            include_str!("../capabilities/controller.json"),
            include_str!("../capabilities/capture-overlay.json"),
            include_str!("../capabilities/capture-card.json"),
            include_str!("../capabilities/capture-camera.json"),
            include_str!("../capabilities/capture-pin.json"),
            include_str!("../capabilities/capture-draw.json"),
            include_str!("../capabilities/capture-notes.json"),
        ];
        let allowed = windows.map(|w| listed(w, "\"permissions\": [")).concat();
        assert!(commands.len() > 20);
        for command in commands {
            let name = command.rsplit("::").next().unwrap();
            assert!(built.iter().any(|b| b == name), "{name} is missing in build.rs");
            let allow = format!("allow-{}", name.replace('_', "-"));
            assert!(allowed.contains(&allow), "{allow} is missing in capabilities");
        }
    }

    #[test]
    fn a_capture_window_cannot_use_another_windows_command() {
        let listed = |text: &str, from: &str| -> Vec<String> {
            let list = text.split_once(from).unwrap().1.split_once(']').unwrap().0;
            let words = list.split(',').map(|w| w.trim().trim_matches('"'));
            words.filter(|w| !w.is_empty()).map(str::to_owned).collect()
        };
        let small = [
            (
                include_str!("../capabilities/capture-overlay.json"),
                "capture-overlay",
                Some("allow-overlay-done"),
            ),
            (
                include_str!("../capabilities/capture-card.json"),
                "capture-card",
                Some("allow-card-act"),
            ),
            (
                include_str!("../capabilities/capture-camera.json"),
                "capture-camera",
                None,
            ),
            (
                include_str!("../capabilities/capture-pin.json"),
                "capture-pin",
                Some("allow-pin-act"),
            ),
            (include_str!("../capabilities/capture-draw.json"), "capture-draw", None),
            (
                include_str!("../capabilities/capture-notes.json"),
                "capture-notes",
                Some("allow-guide-act"),
            ),
        ];
        let mut own: Vec<(&str, Vec<String>)> = Vec::new();
        for (text, window, command) in small {
            let perms: Vec<String> = listed(text, "\"permissions\": [")
                .into_iter()
                .filter(|p| p.starts_with("allow-"))
                .collect();
            if let Some(command) = command {
                assert!(perms.contains(&command.to_owned()), "{window} cannot use {command}");
            } else {
                assert!(perms.is_empty(), "{window} needs no command");
            }
            assert!(
                text.contains(&format!("\"windows\": [\"{window}\"]"))
                    || text.contains(&format!("\"windows\": [\"{window}\", \"{window}-*\"]"))
                    || text.contains(&format!("\"windows\": [\"{window}\", \"{window}-1\", \"{window}-2\"]")),
                "{window} has unexpected window targets"
            );
            own.push((window, perms));
        }
        for (window, perms) in &own {
            for (other, theirs) in &own {
                if window == other {
                    continue;
                }
                for command in theirs {
                    assert!(!perms.contains(command), "{window} must not use {other}'s {command}");
                }
            }
        }
    }

    #[test]
    fn a_remote_address_never_becomes_a_file_path() {
        for url in [
            "file://server/share/note.md",
            "https://example.org/note.md",
            "custom:///tmp/note.md",
        ] {
            assert!(super::local_file(url.parse().unwrap()).is_none());
        }
    }

    #[test]
    fn a_launcher_can_pass_local_paths_and_file_urls_together() {
        let dir = tempfile::tempdir().unwrap();
        let names = ["notes #1.md", "Résumé 100%.pdf", "image%20one.png"];
        let files = names.map(|name| dir.path().join(name));
        for path in &files {
            std::fs::write(path, []).unwrap();
        }
        let args = [
            "QuireHut".to_owned(),
            files[0].to_str().unwrap().to_owned(),
            tauri::Url::from_file_path(&files[1]).unwrap().into(),
            names[2].to_owned(),
            "--flag".to_owned(),
            ".".to_owned(),
            "https://example.org/remote.pdf".to_owned(),
        ];
        assert_eq!(super::arguments(args.into_iter(), dir.path().into()), files);
    }

    #[test]
    fn picture_associations_list_their_own_media_types() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let types = config["bundle"]["fileAssociations"].as_array().unwrap();
        for (ext, mime) in [
            ("jpg", "image/jpeg"),
            ("jpeg", "image/jpeg"),
            ("png", "image/png"),
            ("webp", "image/webp"),
            ("tif", "image/tiff"),
            ("tiff", "image/tiff"),
            ("bmp", "image/bmp"),
            ("gif", "image/gif"),
            ("heic", "image/heic"),
            ("heif", "image/heif"),
            ("avif", "image/avif"),
            ("svg", "image/svg+xml"),
        ] {
            let entry = types
                .iter()
                .find(|t| t["ext"].as_array().unwrap().iter().any(|e| e == ext))
                .unwrap();
            assert_eq!(entry["mimeType"], mime, "{ext}");
        }
    }

    #[test]
    fn files_received_before_setup_wait_for_the_window() {
        use super::*;
        use tauri::test::{mock_builder, mock_context, noop_assets};

        let files = ["Argument.pdf", "First note #1.md", "Second.pdf", "Third.png"].map(PathBuf::from);
        let app = initial_state(mock_builder(), files[..1].to_vec())
            .build(mock_context(noop_assets()))
            .unwrap();
        hand_over(app.handle(), files[1..3].to_vec());
        hand_over(app.handle(), vec!["Third.png".into()]);

        let waiting = app.state::<Waiting>();
        assert_eq!(waiting.take(), files);
        assert!(waiting.take().is_empty());
    }

    #[test]
    fn markdown_is_an_alternate_open_with_choice() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let types = config["bundle"]["fileAssociations"].as_array().unwrap();
        let markdown = types.iter().find(|t| t["mimeType"] == "text/markdown").unwrap();
        assert_eq!(markdown["rank"], "Alternate");
        for ext in ["md", "markdown", "mdown"] {
            assert!(markdown["ext"].as_array().unwrap().iter().any(|e| e == ext));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_screen_and_microphone_are_allowed_by_the_window() {
        use tauri::webview::{PermissionKind as Kind, PermissionResponse as Answer};
        for kind in [Kind::DisplayCapture, Kind::Microphone] {
            assert_eq!(super::may_record(kind), Answer::Allow);
        }
        for kind in [
            Kind::Camera,
            Kind::Geolocation,
            Kind::Notifications,
            Kind::ClipboardRead,
        ] {
            assert_eq!(super::may_record(kind), Answer::Default);
        }
    }

    #[test]
    fn the_window_never_leaves_the_application() {
        let at = |s: &str| super::stays_here(&s.parse().unwrap());
        assert!(at("tauri://localhost/index.html") && at("http://tauri.localhost/") && at("https://tauri.localhost/"));
        for s in [
            ff_broker::WEBSITE,
            "file:///etc/passwd",
            "data:text/html,x",
            "http://localhost.example.com/",
        ] {
            assert!(!at(s), "{s}");
        }
    }
}

#[test]
fn the_desktop_executable_matches_the_product_name() {
    let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    assert_eq!(env!("CARGO_BIN_NAME"), "QuireHut");
    assert_eq!(config["productName"], env!("CARGO_BIN_NAME"));
    assert_eq!(config["mainBinaryName"], env!("CARGO_BIN_NAME"));
    // Settings, history and unsaved work stand in folders of this name. A new name would leave them behind.
    assert_eq!(config["identifier"], "studio.foliofern.desktop");
}

#[test]
fn the_clock_of_reminders_runs_in_a_hidden_window() {
    let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    // macOS stops a hidden page completely unless it is told not to.
    assert_eq!(config["app"]["windows"][0]["backgroundThrottling"], "throttle");
}
