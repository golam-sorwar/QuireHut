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
mod writing;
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
/// Files handed over before the interface was listening; `None` once it is.
struct Waiting(Mutex<Option<Pending>>);
#[derive(Default)]
struct Pending {
    files: Vec<PathBuf>,
    downloads: Vec<(PathBuf, ff_broker::Identity)>,
}
#[derive(Default)]
struct Leaving(AtomicBool);
#[derive(Default)]
struct CheckingWindow(AtomicBool);

impl Waiting {
    fn take(&self) -> Pending {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .unwrap_or_default()
    }
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.files.is_empty() && self.downloads.is_empty()
    }

    fn open<R: tauri::Runtime>(self, broker: &Broker, app: &tauri::AppHandle<R>) {
        if !self.files.is_empty() {
            broker.opened(self.files);
        }
        for (path, saved) in self.downloads {
            if broker.open_download(path, saved).is_err() {
                browser_process::unverified(app);
            }
        }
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
        let ask = &command["ask"];
        let transfer = match (command["do"].as_str(), ask["act"].as_str()) {
            (Some("markdown"), Some("new")) => ask.get("transfer").map(|t| {
                // Only the broker can confirm a recovery copy.
                serde_json::json!({"id":t["id"], "revision":t["revision"]})
            }),
            (Some("markdown"), Some("close")) => {
                let b = broker.clone();
                let session = ask["session"].as_str().unwrap_or_default().to_owned();
                tauri::async_runtime::spawn_blocking(move || b.markdown_session_transfer(&session))
                    .await
                    .map_err(|_| FfError::WorkerCrashed)?
                    .map(|t| serde_json::json!(t))
            }
            _ => None,
        };
        let result = run(broker, command).await;
        let receipt = match &result {
            Ok(Reply::Json(v)) => v.get("receipt").cloned().or(transfer),
            _ => transfer,
        };
        if let Some(receipt) = receipt {
            // Keep the async runtime free while a native close question holds the pipe.
            // Do not expose a new tab for disposal before returning its receipt.
            let browser = features.inner().clone();
            let broker = app.inner().clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                browser.receipt(&receipt, generation, |id| broker.markdown_transfer_closed(id))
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
async fn take(window: tauri::AppHandle, app: App<'_>, request: ipc::Request<'_>) -> Result<serde_json::Value, FfError> {
    let invalid = || FfError::invalid("command");
    let ask = request.headers().get("x-take").and_then(|v| v.to_str().ok());
    let ask = ask.ok_or_else(invalid)?.to_owned();
    let bytes = match request.body() {
        ipc::InvokeBody::Raw(b) => b.clone(),
        // Where the web view cannot send bytes, it sends a list of numbers.
        ipc::InvokeBody::Json(v) => serde_json::from_value(v.clone()).map_err(|_| invalid())?,
    };
    let b = app.inner().clone();
    let marked = capture::marked_take(&ask);
    let done = tauri::async_runtime::spawn_blocking(move || b.take(&ask, &bytes))
        .await
        .map_err(|_| FfError::WorkerCrashed)?;
    if let (Some(take), Ok(_)) = (marked, &done) {
        capture::tell_marked(&window, &take);
    }
    done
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
    let broker = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || files.open(&broker, window.app_handle()))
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

fn hand_over<R: tauri::Runtime>(app: &tauri::AppHandle<R>, add: impl FnOnce(&mut Pending)) {
    let waiting = app.state::<Waiting>();
    if let Some(list) = waiting.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        add(list);
        return;
    }
    let mut files = Pending::default();
    add(&mut files);
    if !files.is_empty() {
        // Only ready can drain the queue, and it already holds the broker.
        let broker = app.state::<Arc<Broker>>().inner().clone();
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || files.open(&broker, &app));
    }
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
        .manage(Waiting(Mutex::new(Some(Pending {
            files,
            ..Pending::default()
        }))))
        .manage(Leaving::default())
        .manage(CheckingWindow::default())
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
    // Website view transitions need WebKit's compositor even without a graphics device.
    if browser_process::dispatch() {
        return;
    }
    // Without a graphics device the web view would emulate one, which costs about 170 MiB and is slower.
    #[cfg(target_os = "linux")]
    if !std::path::Path::new("/dev/dri").exists() && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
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
            let files = arguments(args.into_iter(), folder.into());
            hand_over(app, |pending| pending.files.extend(files));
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
            if let Some(main) = app.get_webview_window("main") {
                placement::restore(&main, &places.config);
            }
            // The broker can send a message, so what a click on it does is set first.
            tray::follow_notices(app.handle());
            app.manage(Broker::new(Arc::new(Desktop(app.handle().clone())), places)?);
            tray::start(app.handle());
            tray::refresh_browser(app.handle());
            quick::restore_interrupted(app.handle());
            capture::keys::start(app.handle());
            shell::reminder_actions(app.handle());
            // A hidden webview can throttle its own timers. Never replay missed ticks after sleep.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                    let _ = handle.emit_to("main", "reminder-tick", ());
                }
            });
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
                check_window(w.app_handle());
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
            capture::capture_state,
            capture::capture_sync_state,
            capture::capture_control,
            capture::capture_controller,
            capture::capture_window_visibility,
            capture::capture_native_shot,
            capture::overlay_open,
            capture::overlay_done,
            capture::card_act,
            capture::pin_open,
            capture::pin_act
        ])
        .build(tauri::generate_context!())
        .expect("the application could not start");
    // A drag can send hundreds of events. Keep only the last normal bounds and write once on exit.
    let mut normal = None;
    app.run(move |app, event| match event {
        tauri::RunEvent::WindowEvent {
            label,
            event: WindowEvent::Moved(_) | WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
            ..
        } if label == "main" => {
            normal = app.get_webview_window("main").and_then(placement::capture).or(normal);
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Opened { urls } => {
            tray::show(app);
            hand_over(app, |pending| {
                pending.files.extend(urls.into_iter().filter_map(local_file))
            })
        }
        // Menu, Dock and keyboard Quit must ask just like the window. An approved
        // exit or updater restart has an explicit code and must not ask twice.
        tauri::RunEvent::ExitRequested { code: None, api, .. } => {
            api.prevent_exit();
            check_window(app);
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
            if let (Some(bounds), Ok(config)) = (normal, app.path().app_config_dir()) {
                let _ = bounds.save(&config);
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

// Probe before sending the close request. Otherwise Cancel would leave a queued Quit
// waiting for the page as soon as it recovers.
fn check_window(app: &tauri::AppHandle) {
    if updates::installing(app) || app.state::<Leaving>().0.load(Ordering::Acquire) {
        return;
    }
    let Some(main) = app.get_webview_window("main") else {
        return;
    };
    if app.state::<CheckingWindow>().0.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let (tx, mut answer) = tokio::sync::mpsc::channel(1);
        let _ = main.eval_with_callback("true", move |_| {
            let _ = tx.try_send(());
        });
        let action = window_choice(&mut answer, std::time::Duration::from_secs(8), || async {
            use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
            let (tx, rx) = tokio::sync::oneshot::channel();
            main.dialog()
                .message("The main window hasn’t answered. Forcing QuireHut to quit stops running work and may lose unsaved changes. Only existing recovery copies can be restored.")
                .title("QuireHut is not responding")
                .parent(&main)
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::YesNoCancelCustom("Wait".into(), FORCE_QUIT.into(), "Cancel".into()))
                .show_with_result(move |result| { let _ = tx.send(result); });
            rx.await.unwrap_or_default()
        }).await;
        match action {
            WindowChoice::Ask => request_quit(&app),
            WindowChoice::Force if !updates::installing(&app) && quick::finish(&app).await => {
                let browser = app.state::<Arc<browser_process::DesktopFeatures>>().inner().clone();
                let close = browser.clone();
                if matches!(
                    tauri::async_runtime::spawn_blocking(move || close.close()).await,
                    Ok(Ok(()))
                ) {
                    if answer.try_recv().is_ok()
                        || updates::installing(&app)
                        || app.get_webview_window(quick::LABEL).is_some()
                    {
                        browser.resume();
                    } else {
                        // Leave the clean-exit flag unset so the broker retains recovery copies.
                        app.exit(1);
                    }
                }
            }
            _ => {}
        }
        app.state::<CheckingWindow>().0.store(false, Ordering::Release);
    });
}

const FORCE_QUIT: &str = "Force quit";
#[derive(Debug, PartialEq)]
enum WindowChoice {
    Ask,
    Cancel,
    Force,
}

async fn window_choice<F: std::future::Future<Output = tauri_plugin_dialog::MessageDialogResult>>(
    answer: &mut tokio::sync::mpsc::Receiver<()>,
    delay: std::time::Duration,
    ask: impl Fn() -> F,
) -> WindowChoice {
    use tauri_plugin_dialog::MessageDialogResult::Custom;
    loop {
        if matches!(tokio::time::timeout(delay, answer.recv()).await, Ok(Some(()))) {
            return WindowChoice::Ask;
        }
        match ask().await {
            Custom(choice) if choice == "Wait" => continue,
            Custom(choice) if choice == FORCE_QUIT && answer.try_recv().is_err() => return WindowChoice::Force,
            _ => return WindowChoice::Cancel,
        }
    }
}

mod placement {
    use std::{
        fs::{self, File},
        io::{self, Read, Seek, Write},
        path::Path,
    };
    use tauri::{LogicalSize, PhysicalPosition, PhysicalRect, PhysicalSize, WebviewWindow};

    const FILE: &str = "main-window-v1.json";
    const MAX_RECORD: u64 = 1024;
    const MINIMUM: LogicalSize<f64> = LogicalSize::new(900.0, 600.0);

    #[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    pub(super) struct Bounds {
        position: PhysicalPosition<i32>,
        size: PhysicalSize<u32>,
        frame: PhysicalSize<u32>,
        scale: f64,
    }

    pub(super) fn capture(main: WebviewWindow) -> Option<Bounds> {
        if !main.is_visible().ok()?
            || main.is_minimized().ok()?
            || main.is_maximized().ok()?
            || main.is_fullscreen().ok()?
        {
            return None;
        }
        let size = main.inner_size().ok()?;
        let outer = main.outer_size().ok()?;
        let bounds = Bounds {
            position: main.outer_position().ok()?,
            size,
            frame: PhysicalSize::new(
                outer.width.saturating_sub(size.width),
                outer.height.saturating_sub(size.height),
            ),
            scale: main.scale_factor().ok()?,
        };
        bounds.valid().then_some(bounds)
    }

    impl Bounds {
        fn valid(&self) -> bool {
            (0.5..=8.0).contains(&self.scale)
                && (1..=65536).contains(&self.size.width)
                && (1..=65536).contains(&self.size.height)
                && self.frame.width <= 1024
                && self.frame.height <= 1024
        }

        fn fit(self, displays: impl Iterator<Item = (PhysicalRect<i32, u32>, f64)>) -> Option<Self> {
            if !self.valid() {
                return None;
            }
            let overlap = |a: i32, width: u32, b: i32, span: u32| {
                let end = (i64::from(a) + i64::from(width)).min(i64::from(b) + i64::from(span));
                (end - i64::from(a.max(b))).max(0)
            };
            let (area, scale) = displays
                .filter(|(r, s)| r.size.width > 0 && r.size.height > 0 && (0.5..=8.0).contains(s))
                .max_by_key(|(r, scale)| {
                    let pixels = overlap(self.position.x, self.size.width, r.position.x, r.size.width)
                        * overlap(self.position.y, self.size.height, r.position.y, r.size.height);
                    (pixels, pixels > 0 && *scale == self.scale)
                })?;
            let scaled = |n: u32| (f64::from(n) * scale / self.scale).round() as u32;
            let frame = PhysicalSize::new(scaled(self.frame.width), scaled(self.frame.height));
            // Tauri sets the inner size but positions the outer frame. Ignore implausible
            // decorations rather than shrink the window to a sliver on a damaged record.
            if frame.width > area.size.width / 2 || frame.height > area.size.height / 2 {
                return None;
            }
            let width = area.size.width.saturating_sub(frame.width);
            let height = area.size.height.saturating_sub(frame.height);
            let min = MINIMUM.to_physical::<u32>(scale);
            let size = PhysicalSize::new(
                scaled(self.size.width).max(min.width).min(width),
                scaled(self.size.height).max(min.height).min(height),
            );
            let PhysicalPosition { x, y } = area.position;
            let position = PhysicalPosition::new(
                self.position.x.clamp(x, x.saturating_add_unsigned(width - size.width)),
                self.position
                    .y
                    .clamp(y, y.saturating_add_unsigned(height - size.height)),
            );
            Some(Self {
                position,
                size,
                frame,
                scale,
            })
        }

        pub(super) fn save(self, config: &Path) -> io::Result<()> {
            fs::create_dir_all(config)?;
            if !fs::symlink_metadata(config)?.is_dir() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let bytes = serde_json::to_vec(&self)?;
            let mut stage = tempfile::NamedTempFile::new_in(config)?;
            stage.write_all(&bytes)?;
            stage.as_file().sync_all()?;
            stage.rewind()?;
            let mut check = Vec::new();
            stage.as_file().take(bytes.len() as u64 + 1).read_to_end(&mut check)?;
            if check != bytes {
                return Err(io::ErrorKind::InvalidData.into());
            }
            stage.persist(config.join(FILE))?;
            Ok(())
        }
    }

    fn read(config: &Path) -> Option<Bounds> {
        let path = config.join(FILE);
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > MAX_RECORD {
            return None;
        }
        let mut bytes = Vec::new();
        File::open(path)
            .ok()?
            .take(MAX_RECORD + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_RECORD {
            return None;
        }
        serde_json::from_slice(&bytes).ok()
    }

    pub(super) fn restore(main: &WebviewWindow, config: &Path) {
        let Some(saved) = read(config) else { return };
        // max_by_key prefers the last equal match. Use the primary display when the old one is gone.
        let displays = main
            .available_monitors()
            .unwrap_or_default()
            .into_iter()
            .chain(main.primary_monitor().ok().flatten())
            .map(|m| (*m.work_area(), m.scale_factor()));
        let Some(bounds) = saved.fit(displays) else { return };
        let size = bounds.size.to_logical::<f64>(bounds.scale);
        // A small display may not have room for the configured minimum at its new scale.
        if size.width < MINIMUM.width || size.height < MINIMUM.height {
            let _ = main.set_min_size(Some(LogicalSize::new(
                size.width.min(MINIMUM.width),
                size.height.min(MINIMUM.height),
            )));
        }
        let _ = main.set_size(size);
        #[cfg(windows)]
        let _ = main.set_position(bounds.position);
        // GTK and macOS use logical desktop coordinates even when moving between different scales.
        #[cfg(not(windows))]
        let _ = main.set_position(bounds.position.to_logical::<f64>(bounds.scale));
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn window() -> Bounds {
            Bounds {
                position: (-1300, 40).into(),
                size: (1100, 700).into(),
                frame: (16, 40).into(),
                scale: 1.0,
            }
        }

        fn area(x: i32, y: i32, width: u32, height: u32) -> PhysicalRect<i32, u32> {
            PhysicalRect {
                position: (x, y).into(),
                size: (width, height).into(),
            }
        }

        #[test]
        fn a_window_left_of_the_primary_display_keeps_its_place() {
            let screens = [(area(-1440, 24, 1440, 876), 1.0), (area(0, 0, 1920, 1040), 1.0)];
            assert_eq!(window().fit(screens.into_iter()), Some(window()));
        }

        #[test]
        fn overlapping_pixel_coordinates_favour_the_original_scale() {
            let screens = [(area(1440, 0, 1920, 1040), 1.0), (area(0, 0, 2880, 1800), 2.0)];
            let mut saved = window();
            saved.position.x = 1536;
            assert_eq!(saved.fit(screens.into_iter()), Some(saved));
        }

        #[test]
        fn a_removed_display_leaves_the_whole_frame_inside_the_new_work_area() {
            let restored = window().fit([(area(36, 60, 2048, 1340), 2.0)].into_iter()).unwrap();
            assert_eq!(restored.position, (36, 60).into());
            assert_eq!(restored.size, (2016, 1260).into());
            assert_eq!(restored.frame, (32, 80).into());
        }

        #[test]
        fn the_title_bar_and_edges_fit_even_if_the_display_is_smaller_than_the_minimum() {
            let restored = window().fit([(area(0, 20, 1280, 700), 1.5)].into_iter()).unwrap();
            assert_eq!(restored.position, (0, 20).into());
            assert_eq!(restored.size, (1256, 640).into());
        }

        #[test]
        fn a_scale_change_preserves_logical_size_and_keeps_the_title_bar_reachable() {
            let mut saved = window();
            saved.position = (i32::MAX, i32::MAX).into();
            let restored = saved.fit([(area(0, 25, 1920, 1200), 1.5)].into_iter()).unwrap();
            assert_eq!(restored.size, (1650, 1050).into());
            assert_eq!(restored.position, (246, 115).into());
        }

        #[test]
        fn invalid_geometry_does_not_override_the_default() {
            assert!(window().fit(std::iter::empty()).is_none());
            let screen = [(area(0, 0, 1280, 800), 1.0)];
            let mut saved = window();
            saved.scale = 0.0;
            assert!(saved.fit(screen.into_iter()).is_none());
            saved.scale = 1.0;
            saved.size.width = 0;
            assert!(saved.fit(screen.into_iter()).is_none());
        }

        #[test]
        fn only_a_complete_bounded_window_record_is_restored() {
            let dir = tempfile::tempdir().unwrap();
            let config = dir.path().join("profile");
            assert_eq!(read(&config), None);
            window().save(&config).unwrap();
            assert_eq!(read(&config), Some(window()));
            let path = config.join(FILE);
            std::fs::write(&path, b"{").unwrap();
            assert_eq!(read(&config), None);
            let mut bytes = serde_json::to_vec(&window()).unwrap();
            bytes.resize(4096, b' ');
            std::fs::write(path, bytes).unwrap();
            assert_eq!(read(&config), None);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_an_explicit_choice_while_the_window_is_still_frozen_can_force_quit() {
        use super::*;
        use std::time::Duration;
        use tauri_plugin_dialog::MessageDialogResult::{Cancel, Custom};
        tauri::async_runtime::block_on(async {
            let (tx, mut rx) = tokio::sync::mpsc::channel(1);
            assert_eq!(
                window_choice(&mut rx, Duration::ZERO, || async { Cancel }).await,
                WindowChoice::Cancel
            );
            for (button, expected) in [(FORCE_QUIT, WindowChoice::Cancel), ("Wait", WindowChoice::Ask)] {
                let action = window_choice(&mut rx, Duration::ZERO, || async {
                    tx.try_send(()).unwrap();
                    Custom(button.into())
                })
                .await;
                assert_eq!(action, expected);
            }
            let action = window_choice(&mut rx, Duration::ZERO, || async { Custom(FORCE_QUIT.into()) }).await;
            assert_eq!(action, WindowChoice::Force);
        });
    }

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
            include_str!("../capabilities/capture-pin.json"),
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
                "allow-overlay-done",
            ),
            (
                include_str!("../capabilities/capture-card.json"),
                "capture-card",
                "allow-card-act",
            ),
            (
                include_str!("../capabilities/capture-pin.json"),
                "capture-pin",
                "allow-pin-act",
            ),
        ];
        let mut own: Vec<(&str, Vec<String>)> = Vec::new();
        for (text, window, command) in small {
            let perms: Vec<String> = listed(text, "\"permissions\": [")
                .into_iter()
                .filter(|p| p.starts_with("allow-"))
                .collect();
            assert_eq!(perms, [command.to_owned()], "{window} has only its own command");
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
        hand_over(app.handle(), |pending| pending.files.extend_from_slice(&files[1..3]));
        hand_over(app.handle(), |pending| pending.files.push("Third.png".into()));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("download.pdf");
        std::fs::write(&path, "download").unwrap();
        let saved = ff_broker::Identity::of(&path).unwrap();
        hand_over(app.handle(), |pending| {
            pending.downloads.push((path.clone(), saved.clone()))
        });
        std::fs::write(&path, "changed").unwrap();

        let waiting = app.state::<Waiting>();
        let pending = waiting.take();
        assert_eq!(pending.files, files);
        assert_eq!(pending.downloads, [(path, saved)]);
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
