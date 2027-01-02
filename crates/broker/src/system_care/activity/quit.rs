//! Ask an open app to close. Only apps with windows of this person are offered, the process
//! is checked again just before the request, and force follows only after a normal request.
use super::{capture, CareProcess, Snapshot};
use ff_core::{FfError, Result};
use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex},
};

/// A process number can be used again, so its start time belongs to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Instance {
    pid: u32,
    start: u64,
}

/// Processes with windows of their own, and the program that each runs.
type Windowed = HashMap<u32, String>;

#[derive(PartialEq, Eq)]
struct App {
    program: String,
    instances: HashSet<Instance>,
}

#[derive(Default)]
struct State {
    offers: HashMap<String, (String, App)>,
    asked: HashSet<Instance>,
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

pub(super) struct Offers(HashMap<String, (String, bool)>);

/// Take tokens for the apps in this reading that can be asked to close.
pub(super) fn offers(live: &Snapshot) -> Offers {
    let windows = system::windowed();
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.offer(live, &windows)
}

impl Offers {
    pub(super) fn attach(mut self, entries: &mut [CareProcess]) {
        for entry in entries {
            if let Some((token, asked)) = self.0.remove(&entry.name) {
                entry.quit_token = Some(token);
                entry.quit_asked = asked.then_some(true);
            }
        }
    }
}

fn candidates<'a>(live: &'a Snapshot, windows: &Windowed) -> HashMap<&'a str, App> {
    let mut apps = HashMap::new();
    if live.incomplete() {
        return apps;
    }
    let mut mixed = HashSet::new();
    for p in live.items.iter().filter(|p| !ours(p.pid, &p.name)) {
        let Some(program) = windows.get(&p.pid) else { continue };
        let app = apps.entry(p.name.as_str()).or_insert_with(|| App {
            program: program.clone(),
            instances: HashSet::new(),
        });
        // Different programs can share a name. Closing one must not close the other.
        if app.program != *program {
            mixed.insert(p.name.as_str());
        }
        app.instances.insert(Instance {
            pid: p.pid,
            start: p.start,
        });
    }
    for name in &live.unmeasured {
        apps.remove(name.as_str());
    }
    apps.retain(|name, _| !mixed.contains(name));
    apps
}

impl State {
    fn offer(&mut self, live: &Snapshot, windows: &Windowed) -> Offers {
        let apps = candidates(live, windows);
        let open: HashSet<_> = apps.values().flat_map(|app| &app.instances).copied().collect();
        self.asked.retain(|one| open.contains(one));
        // A longer reading may still be on the screen, so a few earlier lists stay valid.
        if self.offers.len() > 1024 {
            self.offers.clear();
        }
        Offers(
            apps.into_iter()
                .map(|(name, app)| {
                    let token = ff_jobs::id();
                    let asked = app.instances.is_subset(&self.asked);
                    self.offers.insert(token.clone(), (name.to_owned(), app));
                    (name.to_owned(), (token, asked))
                })
                .collect(),
        )
    }

    /// Which processes may be closed now. Nothing is sent here.
    fn allow(&self, token: &str, force: bool, live: &Snapshot, windows: &Windowed) -> Result<Vec<Instance>> {
        let (name, app) = self
            .offers
            .get(token)
            .ok_or_else(|| FfError::invalid("check the running apps again"))?;
        if candidates(live, windows).get(name.as_str()) != Some(app) {
            return Err(FfError::InputChanged);
        }
        if force && !app.instances.is_subset(&self.asked) {
            return Err(FfError::invalid("ask the app to close normally first"));
        }
        Ok(app.instances.iter().copied().collect())
    }
}

fn ours(pid: u32, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    pid == std::process::id()
        || ["quirehut", "foliofern", "ff-worker"]
            .iter()
            .any(|own| name.contains(own))
}

/// Ask the app to close, or end it when `force` follows an earlier request.
/// `false` means that the app did not take the request.
pub(crate) fn quit_app(token: &str, force: bool) -> Result<bool> {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let chosen = state.allow(token, force, &capture(), &system::windowed())?;
    let mut taken = false;
    for one in chosen {
        let sent = system::close(one, force);
        if sent && !force {
            state.asked.insert(one);
        }
        taken |= sent;
    }
    Ok(taken)
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace};

    /// An ordinary app with a place in the Dock, but no part of macOS itself such as Finder.
    fn ordinary(app: &NSRunningApplication) -> bool {
        let id = app.bundleIdentifier().map(|id| id.to_string().to_ascii_lowercase());
        let place = app.bundleURL().and_then(|url| url.to_file_path());
        !app.isTerminated()
            && app.activationPolicy() == NSApplicationActivationPolicy::Regular
            && id.is_some_and(|id| !id.contains("quirehut") && !id.contains("foliofern"))
            && place.is_some_and(|p| !p.starts_with("/System/Library"))
    }

    pub(super) fn windowed() -> Windowed {
        autoreleasepool(|_| {
            NSWorkspace::sharedWorkspace()
                .runningApplications()
                .iter()
                .filter(|app| ordinary(app))
                .filter_map(|app| {
                    let pid = u32::try_from(app.processIdentifier()).ok().filter(|pid| *pid > 1)?;
                    let place = app.bundleURL()?.to_file_path()?;
                    Some((pid, place.to_str()?.to_owned()))
                })
                .collect()
        })
    }

    pub(super) fn close(one: Instance, force: bool) -> bool {
        autoreleasepool(|_| {
            // The object stays with this one process, so the start time is compared after it is held.
            let Some(app) = i32::try_from(one.pid)
                .ok()
                .and_then(NSRunningApplication::runningApplicationWithProcessIdentifier)
            else {
                return false;
            };
            let live = capture();
            let same = !live.incomplete() && live.items.iter().any(|p| p.pid == one.pid && p.start == one.start);
            same && ordinary(&app) && if force { app.forceTerminate() } else { app.terminate() }
        })
    }
}

/// There is no request that every Linux desktop turns into a question about unsaved work.
#[cfg(target_os = "linux")]
mod system {
    use super::*;
    pub(super) fn windowed() -> Windowed {
        Windowed::new()
    }
    pub(super) fn close(_: Instance, _: bool) -> bool {
        false
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME, HWND},
        System::Threading::{
            GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
            PostMessageW, GWL_EXSTYLE, GW_OWNER, WM_CLOSE, WS_EX_TOOLWINDOW,
        },
    };

    /// Main windows on this desktop and the process of each.
    fn windows() -> Vec<(HWND, u32)> {
        unsafe extern "system" fn each(window: HWND, list: isize) -> i32 {
            // SAFETY: `list` is the vector below, which lives until EnumWindows returns.
            let list = unsafe { &mut *(list as *mut Vec<(HWND, u32)>) };
            let mut pid = 0;
            // SAFETY: the window comes from the system and `pid` is writable.
            let main = unsafe {
                GetWindowThreadProcessId(window, &raw mut pid);
                IsWindowVisible(window) != 0
                    && GetWindow(window, GW_OWNER).is_null()
                    && GetWindowTextLengthW(window) > 0
                    && GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
            };
            if main && pid > 4 {
                list.push((window, pid));
            }
            1
        }
        let mut list = Vec::new();
        // SAFETY: the callback runs only during this call and gets the live vector.
        if unsafe { EnumWindows(Some(each), (&raw mut list) as isize) } == 0 {
            list.clear();
        }
        list
    }

    /// A handle that keeps the process number from being used again.
    struct Process(windows_sys::Win32::Foundation::HANDLE);
    impl Process {
        fn open(pid: u32, access: u32) -> Option<Self> {
            // SAFETY: plain values. A failed open returns null.
            let handle = unsafe { OpenProcess(access | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            (!handle.is_null()).then_some(Self(handle))
        }
        fn start(&self) -> Option<u64> {
            let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
            // SAFETY: the handle is open and every time is writable.
            let ok = unsafe { GetProcessTimes(self.0, &mut start, &mut end, &mut kernel, &mut user) } != 0;
            ok.then_some(u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime))
        }
        fn path(&self) -> Option<String> {
            let mut name = [0u16; 1024];
            let mut len = name.len() as u32;
            // SAFETY: `len` is the size of the buffer.
            let ok = unsafe { QueryFullProcessImageNameW(self.0, 0, name.as_mut_ptr(), &raw mut len) } != 0;
            ok.then(|| String::from_utf16(&name[..len as usize]).ok()).flatten()
        }
    }
    impl Drop for Process {
        fn drop(&mut self) {
            // SAFETY: this value owns the handle.
            unsafe { CloseHandle(self.0) };
        }
    }

    pub(super) fn windowed() -> Windowed {
        let root = std::env::var("SystemRoot")
            .unwrap_or_else(|_| r"C:\Windows".into())
            .to_ascii_lowercase();
        let pids: HashSet<_> = windows().into_iter().map(|(_, pid)| pid).collect();
        // Parts of Windows, such as Explorer and the hosts of Store apps, live in its own folder.
        // A process that this account may not end is not offered either.
        pids.into_iter()
            .filter_map(|pid| Some((pid, Process::open(pid, PROCESS_TERMINATE)?.path()?)))
            .filter(|(_, path)| !path.to_ascii_lowercase().starts_with(&format!("{root}\\")))
            .collect()
    }

    pub(super) fn close(one: Instance, force: bool) -> bool {
        let Some(process) = Process::open(one.pid, PROCESS_TERMINATE).filter(|p| p.start() == Some(one.start)) else {
            return false;
        };
        if force {
            // SAFETY: the handle belongs to the process whose start time was just compared.
            return unsafe { TerminateProcess(process.0, 1) } != 0;
        }
        let mut sent = false;
        for (window, _) in windows().into_iter().filter(|(_, pid)| *pid == one.pid) {
            let mut owner = 0;
            // SAFETY: the window may have disappeared or changed hands since enumeration.
            unsafe { GetWindowThreadProcessId(window, &raw mut owner) };
            if owner != one.pid {
                continue;
            }
            // SAFETY: a normal request to close, which the app may answer with a question.
            sent |= unsafe { PostMessageW(window, WM_CLOSE, 0, 0) } != 0;
        }
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::super::Reading;
    use super::*;

    fn live(items: &[(u32, u64, &str)]) -> Snapshot {
        Snapshot {
            items: items
                .iter()
                .map(|&(pid, start, name)| Reading {
                    pid,
                    start,
                    name: name.into(),
                    parent: 1,
                    time: 0,
                    memory: None,
                })
                .collect(),
            ..Default::default()
        }
    }
    fn windows(pids: &[u32]) -> Windowed {
        pids.iter().map(|pid| (*pid, "/Apps/Editor".into())).collect()
    }
    fn token(state: &mut State, now: &Snapshot, windows: &Windowed, name: &str) -> Option<(String, bool)> {
        state.offer(now, windows).0.remove(name)
    }

    #[test]
    fn only_apps_with_windows_can_be_closed_and_never_this_app_or_its_helpers() {
        let own = std::process::id();
        let now = live(&[
            (own, 1, "Test"),
            (50, 1, "Editor"),
            (51, 1, "plasmashell"),
            (52, 1, "QuireHut Browser"),
            (53, 1, "ff-worker"),
        ]);
        let mut state = State::default();
        let offers = state.offer(&now, &windows(&[own, 50, 52, 53])).0;
        assert_eq!(offers.keys().collect::<Vec<_>>(), ["Editor"]);
        assert!(state.allow("unknown", false, &now, &windows(&[50])).is_err());
    }

    #[test]
    fn different_programs_with_one_name_get_no_quit() {
        let now = live(&[
            (50, 1, "Electron"),
            (51, 1, "Electron"),
            (52, 1, "Editor"),
            (53, 1, "Editor"),
        ]);
        let mut open = windows(&[50, 51, 52, 53]);
        open.insert(51, "/Apps/Other".into());
        let offers = State::default().offer(&now, &open).0;
        assert_eq!(offers.keys().collect::<Vec<_>>(), ["Editor"]);
        // A second process of the same program is still one app.
        open.insert(51, "/Apps/Editor".into());
        assert_eq!(State::default().offer(&now, &open).0.len(), 2);
    }

    #[test]
    fn a_reused_process_number_or_a_lost_window_ends_the_offer() {
        let mut state = State::default();
        let windows = windows(&[50]);
        let now = live(&[(50, 7, "Editor")]);
        let (token, _) = token(&mut state, &now, &windows, "Editor").unwrap();
        assert_eq!(
            state.allow(&token, false, &now, &windows).unwrap(),
            [Instance { pid: 50, start: 7 }]
        );
        assert!(state
            .allow(&token, false, &live(&[(50, 8, "Editor")]), &windows)
            .is_err());
        assert!(state.allow(&token, false, &now, &Windowed::new()).is_err());
    }

    #[test]
    fn a_different_program_or_incomplete_group_ends_the_offer() {
        let mut state = State::default();
        let open = windows(&[50]);
        let now = live(&[(50, 7, "Editor")]);
        let (id, _) = token(&mut state, &now, &open, "Editor").unwrap();
        let mut partial = live(&[(50, 7, "Editor")]);
        partial.record(None);
        assert!(state.offer(&partial, &open).0.is_empty());
        for (changed, windows) in [
            (live(&[(50, 7, "Editor")]), Windowed::from([(50, "/Apps/Other".into())])),
            (live(&[(50, 7, "Editor"), (51, 9, "Editor")]), windows(&[50, 51])),
            (partial, open),
        ] {
            assert!(state.allow(&id, false, &changed, &windows).is_err());
        }
    }

    #[test]
    fn force_needs_an_earlier_request_to_the_same_process() {
        let mut state = State::default();
        let windows = windows(&[50]);
        let now = live(&[(50, 7, "Editor")]);
        let (first, asked) = token(&mut state, &now, &windows, "Editor").unwrap();
        assert!(!asked);
        assert!(state.allow(&first, true, &now, &windows).is_err());
        state.asked.insert(Instance { pid: 50, start: 7 });
        let (second, asked) = token(&mut state, &now, &windows, "Editor").unwrap();
        assert!(asked);
        assert!(state.allow(&second, true, &now, &windows).is_ok());
        // Opened again: the earlier request does not count for the new process.
        let again = live(&[(50, 9, "Editor")]);
        let (third, asked) = token(&mut state, &again, &windows, "Editor").unwrap();
        assert!(!asked);
        assert!(state.allow(&third, true, &again, &windows).is_err());
    }
}
