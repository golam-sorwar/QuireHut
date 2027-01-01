//! One WebView2 environment for each profile. The arguments of the engine belong to the whole environment, so
//! each profile has its own environment, its own data folder and its own guard, and its tabs share them.
//! Nothing here waits: views queue while their environment is made, or while the old one closes.
use super::{util::later, view::View, Shared};
use crate::{Guard, Profile};
use std::{
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use webview2_com::{
    BrowserProcessExitedEventHandler, ClearBrowsingDataCompletedHandler, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2EnvironmentCompletedHandler, Microsoft::Web::WebView2::Win32::*,
};
use windows::core::{Interface, HSTRING, PCWSTR};

pub(super) type Done = Box<dyn FnOnce(bool)>;

pub(super) struct Env {
    generation: u64,
    state: State,
    /// Views that use this environment, pop-ups included.
    views: Vec<Weak<View>>,
    /// Views that arrived while the old environment closed. They get a new one after it has.
    queued: Vec<Weak<View>>,
    root: PathBuf,
    folder: PathBuf,
    private: bool,
    /// The registration of the handler that hears the end of the engine's process.
    watch: i64,
    /// Erasing that waits for a view or for the end of the engine's process.
    erases: Vec<Done>,
}

enum State {
    Creating,
    Ready(ICoreWebView2Environment),
    /// The last view closed. Kept until the engine's process has ended, because a new environment on the same
    /// folder fails while it runs, and the folder of Private can only be removed after it.
    Closing(ICoreWebView2Environment),
}

/// How long the engine's process may take to end after the last view.
const CLOSE_WITHIN: Duration = Duration::from_secs(10);

fn live(view: &Weak<View>) -> bool {
    view.upgrade().is_some_and(|view| !view.closed.get())
}

fn folders(root: &Path) -> PathBuf {
    root.join("webview2")
}

pub(super) fn kept_folder(root: &Path, id: &[u8; 16]) -> PathBuf {
    let name: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
    folders(root).join("profiles").join(name)
}

/// Removes what Private profiles and erasing left behind when the app ended too early. Folders of Private that
/// this process made carry its number and stay.
pub(super) fn clean_leftovers(root: &Path) {
    let root = folders(root);
    let own = format!("{}-", std::process::id());
    std::thread::spawn(move || {
        let _ = std::fs::remove_dir_all(root.join("trash"));
        let Ok(entries) = std::fs::read_dir(root.join("private")) else {
            return;
        };
        for entry in entries.flatten() {
            if !entry.file_name().to_string_lossy().starts_with(&own) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    });
}

/// Moves a folder out of the way at once and removes it on another thread, so a large cache never holds up
/// the window. True when the folder is gone from its place.
pub(super) fn trash(root: &Path, folder: &Path) -> bool {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if !folder.exists() {
        return true;
    }
    let bin = folders(root).join("trash");
    let to = bin.join(format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    if std::fs::create_dir_all(&bin).is_err() || std::fs::rename(folder, &to).is_err() {
        return false;
    }
    std::thread::spawn(move || {
        let _ = std::fs::remove_dir_all(to);
    });
    true
}

/// Joins a view to the environment of its profile, and starts the view when the environment is ready.
pub(super) fn attach(shared: &Rc<Shared>, view: &Rc<View>, root: &Path) {
    enum Next {
        Wait,
        Start(ICoreWebView2Environment),
        Create(Guard, u64, PathBuf),
    }
    let next = {
        let mut envs = shared.envs.borrow_mut();
        match envs.get_mut(&view.profile) {
            Some(env) => match &env.state {
                State::Creating => {
                    env.views.push(Rc::downgrade(view));
                    view.generation.set(env.generation);
                    Next::Wait
                }
                State::Ready(ready) => {
                    env.views.push(Rc::downgrade(view));
                    view.generation.set(env.generation);
                    Next::Start(ready.clone())
                }
                State::Closing(_) => {
                    env.queued.push(Rc::downgrade(view));
                    Next::Wait
                }
            },
            None => {
                let generation = shared.generation.get() + 1;
                shared.generation.set(generation);
                let folder = match view.profile {
                    Profile::Kept(id) => kept_folder(root, &id),
                    Profile::Private(number) => folders(root)
                        .join("private")
                        .join(format!("{}-{number}-{generation}", std::process::id())),
                };
                view.generation.set(generation);
                envs.insert(
                    view.profile,
                    Env {
                        generation,
                        state: State::Creating,
                        views: vec![Rc::downgrade(view)],
                        queued: Vec::new(),
                        root: root.to_owned(),
                        folder: folder.clone(),
                        private: matches!(view.profile, Profile::Private(_)),
                        watch: 0,
                        erases: Vec::new(),
                    },
                );
                Next::Create(view.guard.clone(), generation, folder)
            }
        }
    };
    match next {
        Next::Wait => {}
        Next::Start(env) => view.start(&env),
        Next::Create(guard, generation, folder) => create(shared, view.profile, &guard, generation, &folder),
    }
}

/// Joins a pop-up to the environment of its opener, which is ready because the opener runs in it.
pub(super) fn join(shared: &Shared, view: &Rc<View>) -> Option<ICoreWebView2Environment> {
    let mut envs = shared.envs.borrow_mut();
    let env = envs.get_mut(&view.profile)?;
    let State::Ready(ready) = &env.state else { return None };
    env.views.push(Rc::downgrade(view));
    view.generation.set(env.generation);
    Some(ready.clone())
}

/// A view closed. After the last one the environment waits for the engine's process to end.
pub(super) fn leave(shared: &Rc<Shared>, view: &View) {
    let mut envs = shared.envs.borrow_mut();
    let Some(env) = envs.get_mut(&view.profile) else { return };
    let this = |other: &Weak<View>| std::ptr::eq(other.as_ptr(), view);
    env.queued.retain(|other| !this(other) && live(other));
    if env.generation != view.generation.get() {
        return;
    }
    env.views.retain(|other| !this(other) && live(other));
    if env.views.is_empty() {
        if let State::Ready(ready) = &env.state {
            env.state = State::Closing(ready.clone());
            // Without a controller the engine never had a process, and then nothing says that it ended.
            let (weak, profile, generation) = (Rc::downgrade(shared), view.profile, env.generation);
            later(CLOSE_WITHIN, move || {
                let Some(shared) = weak.upgrade() else { return };
                let waits = |env: &Env| env.generation == generation && matches!(env.state, State::Closing(_));
                let still = shared.envs.borrow().get(&profile).is_some_and(waits);
                if still {
                    exited(&shared, profile, generation);
                }
            });
        }
    }
}

fn arguments(guard: &Guard) -> String {
    // `<-loopback>` removes Chromium's own exception for this computer, so even `localhost` goes to the guard,
    // which refuses it. The WebRTC policy keeps UDP that does not pass the proxy from leaving the engine. Chromium
    // and its web view read it under two names, and ignore one they do not know.
    const UDP: &str = "disable_non_proxied_udp";
    format!(
        "--proxy-server=http://127.0.0.1:{} --proxy-bypass-list=<-loopback> \
         --webrtc-ip-handling-policy={UDP} --force-webrtc-ip-handling-policy={UDP}",
        guard.port
    )
}

fn create(shared: &Rc<Shared>, profile: Profile, guard: &Guard, generation: u64, folder: &Path) {
    let options = CoreWebView2EnvironmentOptions::default();
    // SAFETY: the options object is new and not yet shared with the engine, so nothing reads it meanwhile.
    unsafe {
        options.set_additional_browser_arguments(arguments(guard));
        // Crash reports stay on this computer instead of going to Microsoft.
        options.set_is_custom_crash_reporting_enabled(true);
    }
    let weak = Rc::downgrade(shared);
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, env| {
        if let Some(shared) = weak.upgrade() {
            created(&shared, profile, generation, result.ok().and(env));
        }
        Ok(())
    }));
    // SAFETY: a call on the UI thread with strings and objects that live until it returns; the engine answers
    // through `handler` from the window loop.
    let started = unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &HSTRING::from(folder),
            &ICoreWebView2EnvironmentOptions::from(options),
            &handler,
        )
    };
    if started.is_err() {
        // Reported from the window loop, so `open` returns its view before the view hears that it failed.
        let weak = Rc::downgrade(shared);
        later(Duration::ZERO, move || {
            if let Some(shared) = weak.upgrade() {
                created(&shared, profile, generation, None);
            }
        });
    }
}

fn created(shared: &Rc<Shared>, profile: Profile, generation: u64, made: Option<ICoreWebView2Environment>) {
    let watched = made.and_then(|env| watch(shared, profile, generation, &env).ok().map(|token| (env, token)));
    let mut envs = shared.envs.borrow_mut();
    let Some(env) = envs.get_mut(&profile).filter(|env| env.generation == generation) else {
        return;
    };
    let views: Vec<Rc<View>> = env
        .views
        .iter()
        .filter_map(Weak::upgrade)
        .filter(|view| !view.closed.get())
        .collect();
    match watched {
        Some((ready, token)) if !views.is_empty() => {
            env.state = State::Ready(ready.clone());
            env.watch = token;
            drop(envs);
            for view in views {
                view.start(&ready);
            }
        }
        made => {
            let Some(env) = envs.remove(&profile) else { return };
            drop(envs);
            // Without views the engine's process may never end, so the environment is let go here. A folder of
            // Private that is still in use is removed at the next start.
            drop(made);
            finish(env);
            for view in views {
                view.broken();
            }
        }
    }
}

fn watch(
    shared: &Rc<Shared>,
    profile: Profile,
    generation: u64,
    env: &ICoreWebView2Environment,
) -> windows::core::Result<i64> {
    let weak = Rc::downgrade(shared);
    let handler = BrowserProcessExitedEventHandler::create(Box::new(move |_, _| {
        if let Some(shared) = weak.upgrade() {
            exited(&shared, profile, generation);
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: COM calls on the UI thread; `token` is a local that the engine writes once.
    unsafe {
        env.cast::<ICoreWebView2Environment5>()?
            .add_BrowserProcessExited(&handler, &mut token)?;
    }
    Ok(token)
}

/// The engine's process of a profile ended, after its last view or because it failed.
fn exited(shared: &Rc<Shared>, profile: Profile, generation: u64) {
    let env = {
        let mut envs = shared.envs.borrow_mut();
        if envs.get(&profile).map(|env| env.generation) != Some(generation) {
            return;
        }
        envs.remove(&profile)
    };
    let Some(mut env) = env else { return };
    // Views of a process that failed have heard it through `Stopped`. They stay with the old environment, and
    // the next view gets a new one.
    if let State::Ready(engine) | State::Closing(engine) = &env.state {
        // The handler holds the Browser's state weakly; removing it lets the environment go completely.
        // SAFETY: a COM call on the UI thread with the token that `watch` received for this environment.
        let _ = unsafe {
            engine
                .cast::<ICoreWebView2Environment5>()
                .and_then(|engine| engine.remove_BrowserProcessExited(env.watch))
        };
    }
    let (root, queued) = (env.root.clone(), std::mem::take(&mut env.queued));
    finish(env);
    for view in queued
        .iter()
        .filter_map(Weak::upgrade)
        .filter(|view| !view.closed.get())
    {
        attach(shared, &view, &root);
    }
}

/// Ends an environment that is gone: removes the folder of Private and answers erasing that waited.
fn finish(env: Env) {
    let trashed = (env.private || !env.erases.is_empty()) && trash(&env.root, &env.folder);
    for done in env.erases {
        // Private keeps nothing once its process has ended, even when its folder waits for the next start.
        done(env.private || trashed);
    }
}

/// Removes cookies, storage and cache of a profile, now or as soon as that is possible.
pub(super) fn erase(shared: &Shared, profile: Profile, done: Done) {
    let mut envs = shared.envs.borrow_mut();
    let Some(env) = envs.get_mut(&profile) else {
        drop(envs);
        return done(match profile {
            Profile::Kept(id) => trash(&shared.data, &kept_folder(&shared.data, &id)),
            // A Private profile without views has nothing left.
            Profile::Private(_) => true,
        });
    };
    let webview = match env.state {
        State::Ready(_) => env
            .views
            .iter()
            .filter_map(Weak::upgrade)
            .find_map(|view| view.webview()),
        State::Creating | State::Closing(_) => None,
    };
    match webview {
        Some(webview) => {
            drop(envs);
            clear(&webview, done);
        }
        None => env.erases.push(done),
    }
}

/// Runs erasing that waited for a view of this profile.
pub(super) fn erase_waiting(shared: &Shared, profile: Profile, webview: &ICoreWebView2) {
    let waiting = match shared.envs.borrow_mut().get_mut(&profile) {
        Some(env) => std::mem::take(&mut env.erases),
        None => return,
    };
    for done in waiting {
        clear(webview, done);
    }
}

fn clear(webview: &ICoreWebView2, done: Done) {
    let slot = Rc::new(std::cell::Cell::new(Some(done)));
    let answer = slot.clone();
    let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
        if let Some(done) = answer.take() {
            done(result.is_ok());
        }
        Ok(())
    }));
    // SAFETY: COM calls on the UI thread on a view of this profile; the engine answers through `handler`.
    let started = unsafe {
        webview
            .cast::<ICoreWebView2_13>()
            .and_then(|webview| webview.Profile())
            .and_then(|profile| profile.cast::<ICoreWebView2Profile2>())
            .and_then(|profile| profile.ClearBrowsingDataAll(&handler))
    };
    if started.is_err() {
        if let Some(done) = slot.take() {
            done(false);
        }
    }
}
