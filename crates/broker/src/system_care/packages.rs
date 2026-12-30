//! Inventory labels alone are insufficient to uninstall a program. Only the operating
//! system's own package identity, checked again at confirmation, may reach its manager.

#[cfg(any(windows, target_os = "linux"))]
use ff_core::{FfError, Result};

#[cfg(any(windows, target_os = "linux"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Package {
    label: String,
    #[cfg(windows)]
    product: windows::Product,
    #[cfg(target_os = "linux")]
    deployment: Deployment,
}

fn protected(label: &str) -> bool {
    let name = label.to_ascii_lowercase();
    name.is_empty()
        || name.len() > 160
        || name.chars().any(char::is_control)
        || [
            "quirehut",
            "foliofern",
            "antivirus",
            "endpoint protection",
            "security agent",
        ]
        .iter()
        .any(|term| name.contains(term))
}

#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
struct Deployment {
    reference: String,
    commit: String,
}

#[cfg(any(target_os = "linux", test))]
fn app_id(id: &str) -> bool {
    id.len() <= 160
        && id.split('.').count() >= 3
        && id.split('.').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        })
}

/// A second branch or architecture would make the inventory label ambiguous.
#[cfg(any(target_os = "linux", test))]
fn reference(list: &str, id: &str) -> Option<Option<String>> {
    if !app_id(id) || protected(id) {
        return None;
    }
    let mut matched = None;
    for line in list.lines() {
        let line = line.strip_prefix("app/").unwrap_or(line);
        let mut fields = line.split('/');
        let (name, arch, branch) = (fields.next()?, fields.next()?, fields.next()?);
        if fields.next().is_some() || !app_id(name) {
            return None;
        }
        if !id.eq_ignore_ascii_case(name) {
            continue;
        }
        let safe = |s: &str| {
            s.len() <= 64
                && s.starts_with(|c: char| c.is_ascii_alphanumeric())
                && !s.contains("..")
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
        };
        if id != name || matched.is_some() || !safe(branch) || !safe(arch) {
            return None;
        }
        matched = Some(format!("app/{name}/{arch}/{branch}"));
    }
    Some(matched)
}

#[cfg(any(target_os = "linux", test))]
impl Deployment {
    fn new(reference: String, commit: &str) -> Option<Self> {
        let commit = commit.trim_end();
        (commit.len() == 64 && commit.bytes().all(|c| c.is_ascii_hexdigit())).then(|| Self {
            reference,
            commit: commit.to_owned(),
        })
    }

    fn removal(&self) -> [&str; 7] {
        // Keep local objects for a possible reinstall. Never request data or runtime removal.
        [
            "uninstall",
            "--user",
            "--app",
            "--no-related",
            "--keep-ref",
            "--noninteractive",
            &self.reference,
        ]
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{reference, Deployment};
    use std::{
        env, fs,
        io::Read,
        os::unix::fs::MetadataExt,
        path::{Path, PathBuf},
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    const FLATPAK: &str = "/usr/bin/flatpak";

    fn manager() -> Option<Command> {
        // Reject overridden installations, root and sandbox proxies. Require the distribution
        // executable on a path that an unprivileged user cannot replace.
        let path = Path::new(FLATPAK);
        for p in path.ancestors() {
            let m = fs::symlink_metadata(p).ok()?;
            if m.uid() != 0
                || m.mode() & 0o6022 != 0
                || !(if p == path {
                    m.is_file() && m.mode() & 0o111 != 0
                } else {
                    m.is_dir()
                })
            {
                return None;
            }
        }
        // SAFETY: both credential queries take no arguments.
        let (uid, euid) = unsafe { (libc::getuid(), libc::geteuid()) };
        if uid == 0 || uid != euid || env::var_os("FLATPAK_USER_DIR").is_some() || env::var_os("FLATPAK_ID").is_some() {
            return None;
        }
        let home = env::home_dir()?;
        let data = home.join(".local/share");
        let apps = data.join("flatpak/app");
        if !home.is_absolute()
            || apps.canonicalize().ok()? != apps
            || env::var_os("XDG_DATA_HOME").is_some_and(|v| Path::new(&v) != data)
            || !fs::symlink_metadata(&apps).is_ok_and(|m| m.is_dir() && m.uid() == uid && m.mode() & 0o022 == 0)
        {
            return None;
        }
        let runtime = PathBuf::from(format!("/run/user/{uid}"));
        if !fs::symlink_metadata(&runtime).is_ok_and(|m| m.is_dir() && m.uid() == uid && m.mode() & 0o077 == 0)
            || env::var_os("XDG_RUNTIME_DIR").is_some_and(|v| Path::new(&v) != runtime)
        {
            return None;
        }
        let mut cmd = Command::new(path);
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LC_ALL", "C")
            .env("HOME", home)
            .env("XDG_DATA_HOME", data)
            .env("XDG_RUNTIME_DIR", runtime)
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Some(cmd)
    }

    /// Only read-only probes may be stopped on a time limit.
    fn query(args: &[&str]) -> Option<String> {
        const LIMIT: u64 = 512 * 1024;
        let mut child = manager()?.args(args).stdout(Stdio::piped()).spawn().ok()?;
        let mut out = child.stdout.take()?.take(LIMIT + 1);
        let answer = thread::Builder::new().spawn(move || {
            let mut s = String::new();
            out.read_to_string(&mut s).ok()?;
            (s.len() <= LIMIT as usize).then_some(s)
        });
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => return answer.ok()?.join().ok()?,
                Ok(Some(_)) => return None,
                Ok(None) if Instant::now() < until => thread::sleep(Duration::from_millis(10)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
    }

    pub(super) fn installed(label: &str) -> Option<Option<Deployment>> {
        let list = query(&["list", "--user", "--app", "--columns=ref"])?;
        let Some(reference) = reference(&list, label)? else {
            return Some(None);
        };
        let commit = query(&["info", "--user", "--show-commit", &reference])?;
        Deployment::new(reference, &commit).map(Some)
    }

    /// `None` means that the list of open apps could not be read.
    pub(super) fn running(label: &str) -> Option<bool> {
        let active = query(&["ps", "--columns=application"])?;
        Some(active.lines().any(|id| id.trim().eq_ignore_ascii_case(label)))
    }

    pub(super) fn request(label: &str, deployment: &Deployment) -> Option<bool> {
        if running(label)? {
            return None;
        }
        if installed(label)?.as_ref() != Some(deployment) {
            return None;
        }
        let mut cmd = manager()?;
        cmd.args(deployment.removal());
        // Reap the manager even if the user leaves this view during a long transaction.
        let (tx, rx) = std::sync::mpsc::channel();
        thread::Builder::new()
            .spawn(move || {
                let _ = tx.send(cmd.status().ok().map(|s| s.success()));
            })
            .ok()?;
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(result) => result,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Some(true),
            Err(_) => None,
        }
    }
}

/// Whether a Flatpak app is open. An unreadable list counts as open.
#[cfg(target_os = "linux")]
pub(super) fn flatpak_running(id: &str) -> bool {
    linux::running(id).unwrap_or(true)
}

#[cfg(target_os = "linux")]
impl Package {
    pub(super) fn resolve(label: &str) -> Option<Self> {
        if !app_id(label) || protected(label) {
            return None;
        }
        Some(Self {
            label: label.to_owned(),
            deployment: linux::installed(label)??,
        })
    }
    pub(super) fn detail(&self) -> String {
        let tag = self.deployment.reference.rsplit('/').next().unwrap_or_default();
        format!("Flatpak · This account · {tag} · Local package retained")
    }
    pub(super) fn remove(&self) -> Result<bool> {
        linux::request(&self.label, &self.deployment)
            .ok_or_else(|| FfError::invalid("close the app and check its installation again"))
    }
    pub(super) fn present(&self) -> Option<bool> {
        match linux::installed(&self.label)? {
            Some(current) if current != self.deployment => None,
            current => Some(current.is_some()),
        }
    }
}

#[cfg(any(windows, test))]
fn guid(s: &str) -> bool {
    s.len() == 38
        && s.bytes().enumerate().all(|(i, b)| match i {
            0 => b == b'{',
            9 | 14 | 19 | 24 => b == b'-',
            37 => b == b'}',
            _ => b.is_ascii_hexdigit(),
        })
}

/// Programs that run something else. None of them is an app's own uninstaller.
#[cfg(any(windows, test))]
const HOSTS: &[&str] = &[
    "bash",
    "bitsadmin",
    "certutil",
    "cmd",
    "conhost",
    "control",
    "cscript",
    "explorer",
    "forfiles",
    "hh",
    "installutil",
    "java",
    "javaw",
    "mshta",
    "msiexec",
    "node",
    "pcalua",
    "powershell",
    "powershell_ise",
    "pwsh",
    "python",
    "pythonw",
    "reg",
    "regasm",
    "regsvcs",
    "regsvr32",
    "rundll32",
    "runas",
    "schtasks",
    "scriptrunner",
    "sh",
    "wmic",
    "wscript",
    "wsl",
    "wt",
];

/// Folders of this computer, already resolved by the system. `programs` have a shown name.
#[cfg(any(windows, test))]
struct Places {
    programs: Vec<(&'static str, String)>,
    /// The person's own folder and the folder of Windows.
    profile: String,
    system: String,
}

/// The program named by an uninstall entry. Options are never passed on, so an entry that
/// needs any is refused.
#[cfg(any(windows, test))]
fn uninstall_program(command: &str) -> Option<&str> {
    let command = command.trim();
    let path = match command.strip_prefix('"') {
        Some(rest) => rest.strip_suffix('"')?,
        None => command,
    };
    let lower = path.to_ascii_lowercase();
    (lower.ends_with(".exe") && lower.matches(".exe").count() == 1 && !path.contains(['"', '%', '/'])).then_some(path)
}

/// Whether an app's own uninstaller may start, and how its place is shown. Every path must be
/// the final one: no link, no short name and no step up.
#[cfg(any(windows, test))]
fn uninstaller_place(exe: &str, install: Option<&str>, places: &Places) -> Option<String> {
    let inside = |dir: &str| {
        let dir = dir.trim_end_matches('\\');
        let (head, rest) = exe.split_at_checked(dir.len())?;
        (head.eq_ignore_ascii_case(dir) && !dir.is_empty())
            .then(|| rest.strip_prefix('\\'))
            .flatten()
    };
    let name = exe.rsplit('\\').next()?;
    let stem = name.to_ascii_lowercase().strip_suffix(".exe")?.to_owned();
    if exe.split('\\').any(|part| matches!(part, "" | "." | ".."))
        || exe.contains('/')
        || stem.trim() != stem
        || HOSTS.contains(&stem.as_str())
        || inside(&places.system).is_some()
    {
        return None;
    }
    let shown = |place: &str, rest: &str| Some(format!("{place} › {}", rest.replace('\\', " › ")));
    for (label, dir) in &places.programs {
        // A program directly in the shared folder belongs to no single app.
        if let Some(rest) = inside(dir).filter(|rest| rest.contains('\\')) {
            return shown(label, rest);
        }
    }
    let install = install?.trim_end_matches('\\');
    // A drive, the person's folder or anything above it is no install folder.
    let above = |place: &str| {
        let place = place.to_ascii_lowercase() + "\\";
        place.starts_with(&(install.to_ascii_lowercase() + "\\"))
    };
    if install.matches('\\').count() < 1
        || above(&places.profile)
        || above(&places.system)
        || places.programs.iter().any(|(_, dir)| above(dir))
    {
        return None;
    }
    inside(install)?;
    match inside(&places.profile) {
        Some(rest) => {
            let first = rest.split('\\').next()?.to_ascii_lowercase();
            // Files that were only downloaded or unpacked are not an installed app.
            let loose = matches!(first.as_str(), "desktop" | "documents" | "downloads")
                || rest.to_ascii_lowercase().starts_with(r"appdata\local\temp\");
            (!loose).then(|| shown("Your folder", rest)).flatten()
        }
        None => shown("This computer", exe),
    }
}

#[cfg(any(windows, test))]
fn standalone(label: &str) -> bool {
    let name = label.to_ascii_lowercase();
    !protected(label)
        && ![
            "microsoft",
            "windows ",
            "driver",
            "runtime",
            "redistributable",
            "framework",
            "security update",
            "hotfix",
            "antimalware",
            "webview",
            "shared component",
            " sdk",
            "service pack",
        ]
        .iter()
        .any(|term| name.contains(term))
}

#[cfg(windows)]
mod windows {
    use super::{guid, standalone, uninstall_program, uninstaller_place, Places};
    use ff_export::Identity;
    use std::{
        ffi::OsString,
        fs,
        mem::size_of_val,
        os::windows::ffi::OsStringExt,
        path::{Path, PathBuf},
        process::Command,
        ptr::{null, null_mut},
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
        System::{ApplicationInstallationAndServicing::*, Registry::*, SystemInformation::GetSystemDirectoryW},
    };

    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(super) enum Product {
        Msi {
            code: String,
            account: bool,
            version: String,
            package: String,
            view: u32,
        },
        OwnUninstaller {
            exe: PathBuf,
            /// The program that was reviewed. Another one in its place is not started.
            seen: Identity,
            shown: String,
            publisher: String,
            account: bool,
        },
    }

    impl Product {
        pub(super) fn account(&self) -> bool {
            match self {
                Self::Msi { account, .. } | Self::OwnUninstaller { account, .. } => *account,
            }
        }
        pub(super) fn detail(&self) -> String {
            match self {
                Self::Msi {
                    account, version, code, ..
                } => {
                    let scope = if *account { "This account" } else { "All users" };
                    format!("Windows Installer · {scope} · {version} · {}", &code[1..9])
                }
                Self::OwnUninstaller {
                    shown,
                    publisher,
                    account,
                    ..
                } => {
                    let scope = if *account { "This account" } else { "All users" };
                    let publisher = match publisher.as_str() {
                        "" => "Unknown publisher".into(),
                        name => super::super::label(name.as_ref()),
                    };
                    format!("App uninstaller · {scope} · {publisher} · {shown}")
                }
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// The null SID limits per-user rows to the caller. A product in more than one context
    /// cannot safely be addressed by a bare product code.
    fn installed() -> Option<Vec<(String, MSIINSTALLCONTEXT)>> {
        let mut products = vec![];
        let deadline = Instant::now() + Duration::from_secs(2);
        for index in 0..2048 {
            if Instant::now() >= deadline {
                return None;
            }
            let mut product = [0u16; 39];
            let mut scope = MSIINSTALLCONTEXT_NONE;
            // SAFETY: the documented product buffer is 39 wide characters. No SID is requested.
            let status = unsafe {
                MsiEnumProductsExW(
                    null(),
                    null(),
                    MSIINSTALLCONTEXT_ALL as u32,
                    index,
                    product.as_mut_ptr(),
                    &mut scope,
                    null_mut(),
                    null_mut(),
                )
            };
            match status {
                ERROR_NO_MORE_ITEMS => return Some(products),
                ERROR_SUCCESS => {
                    let code = String::from_utf16(&product[..38]).ok()?;
                    if !guid(&code) || product[38] != 0 {
                        return None;
                    }
                    products.push((code, scope));
                }
                _ => return None,
            }
        }
        None
    }

    fn info(code: &str, scope: MSIINSTALLCONTEXT, property: *const u16) -> Option<String> {
        let mut buf = [0u16; 256];
        let mut n = buf.len() as u32;
        // SAFETY: code and property have terminators and n is the live buffer capacity in wide characters.
        let status =
            unsafe { MsiGetProductInfoExW(wide(code).as_ptr(), null(), scope, property, buf.as_mut_ptr(), &mut n) };
        if status != ERROR_SUCCESS {
            return None;
        }
        String::from_utf16(buf.get(..n as usize)?).ok()
    }

    struct Registration {
        root: HKEY,
        key: Vec<u16>,
        view: u32,
    }
    impl Registration {
        fn name(&self) -> Option<String> {
            self.text("DisplayName")
        }
        fn text(&self, field: &str) -> Option<String> {
            let mut buf = [0u16; 521];
            let mut n = size_of_val(&buf) as u32;
            // SAFETY: key and value are terminated and the output byte capacity matches the buffer.
            let status = unsafe {
                RegGetValueW(
                    self.root,
                    self.key.as_ptr(),
                    wide(field).as_ptr(),
                    self.view | RRF_RT_REG_SZ | RRF_NOEXPAND,
                    null_mut(),
                    buf.as_mut_ptr().cast(),
                    &mut n,
                )
            };
            if status != ERROR_SUCCESS || !n.is_multiple_of(2) {
                return None;
            }
            String::from_utf16(buf.get(..n as usize / 2)?.strip_suffix(&[0])?).ok()
        }
        fn flag(&self, field: &str) -> Option<u32> {
            let mut value = 0u32;
            let mut n = size_of_val(&value) as u32;
            // SAFETY: both key names are terminated and the data pointer is valid for one DWORD.
            let status = unsafe {
                RegGetValueW(
                    self.root,
                    self.key.as_ptr(),
                    wide(field).as_ptr(),
                    self.view | RRF_RT_REG_DWORD,
                    null_mut(),
                    (&raw mut value).cast(),
                    &mut n,
                )
            };
            match status {
                ERROR_FILE_NOT_FOUND => Some(0),
                ERROR_SUCCESS if n == 4 => Some(value),
                _ => None,
            }
        }
        fn absent(&self, field: &str) -> bool {
            // SAFETY: the query supplies terminated names and requests only presence.
            let status = unsafe {
                RegGetValueW(
                    self.root,
                    self.key.as_ptr(),
                    wide(field).as_ptr(),
                    self.view | RRF_RT_ANY,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            status == ERROR_FILE_NOT_FOUND
        }
        fn removable(&self, installer: u32) -> bool {
            self.flag("WindowsInstaller") == Some(installer)
                && self.flag("NoRemove") == Some(0)
                && self.flag("SystemComponent") == Some(0)
                && self.absent("ParentKeyName")
                && self.absent("ReleaseType")
        }
    }

    pub(super) fn resolve(label: &str) -> Option<Product> {
        if !standalone(label) {
            return None;
        }
        let products = installed()?;
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut found = None;
        for (code, scope) in &products {
            if Instant::now() >= deadline {
                return None;
            }
            let account = *scope != MSIINSTALLCONTEXT_MACHINE;
            let views: &[u32] = if account {
                &[0]
            } else {
                &[RRF_SUBKEY_WOW6464KEY, RRF_SUBKEY_WOW6432KEY]
            };
            for &view in views {
                let reg = Registration {
                    root: if account { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE },
                    key: wide(&format!(r"{UNINSTALL}\{code}")),
                    view,
                };
                if reg.name().as_deref() != Some(label) {
                    continue;
                }
                if found.is_some()
                    || !reg.removable(1)
                    || !matches!(*scope, MSIINSTALLCONTEXT_MACHINE | MSIINSTALLCONTEXT_USERUNMANAGED)
                    || products
                        .iter()
                        .filter(|(other, _)| other.eq_ignore_ascii_case(code))
                        .count()
                        != 1
                    || info(code, *scope, INSTALLPROPERTY_INSTALLEDPRODUCTNAME)? != label
                    || info(code, *scope, INSTALLPROPERTY_PUBLISHER)?
                        .to_ascii_lowercase()
                        .contains("microsoft")
                {
                    return None;
                }
                let package = info(code, *scope, INSTALLPROPERTY_PACKAGECODE)?;
                let version = info(code, *scope, INSTALLPROPERTY_VERSIONSTRING)?;
                if !guid(&package)
                    || version.is_empty()
                    || version.len() > 40
                    || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                {
                    return None;
                }
                found = Some(Product::Msi {
                    code: code.clone(),
                    account,
                    version,
                    package,
                    view,
                });
            }
        }
        if found.is_some() {
            return found;
        }
        own_uninstaller(label)
    }

    /// Names below one uninstall key.
    fn registrations(root: HKEY, access: u32) -> Vec<String> {
        let parent = wide(UNINSTALL);
        let mut key = null_mut();
        // SAFETY: parent is terminated and key receives the opened handle.
        if unsafe { RegOpenKeyExW(root, parent.as_ptr(), 0, KEY_READ | access, &raw mut key) } != ERROR_SUCCESS {
            return Vec::new();
        }
        let mut names = Vec::new();
        for index in 0..4096 {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            // SAFETY: len is the capacity of the live buffer. No other output is requested.
            let status = unsafe {
                RegEnumKeyExW(
                    key,
                    index,
                    buf.as_mut_ptr(),
                    &raw mut len,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            match status {
                ERROR_SUCCESS => names.extend(String::from_utf16(&buf[..len as usize])),
                _ => break,
            }
        }
        // SAFETY: balances the successful open.
        unsafe { RegCloseKey(key) };
        names
    }

    /// The path without its long form, when it is already the final one on a local drive.
    /// A link, a short name or a step up gives another path and is refused.
    fn settled(path: &str) -> Option<String> {
        let path = path.trim_end_matches('\\');
        let found = fs::canonicalize(path).ok()?;
        let found = found.to_str()?.strip_prefix(r"\\?\")?.to_owned();
        (found.eq_ignore_ascii_case(path) && super::super::apps::fixed_drive(Path::new(&found))).then_some(found)
    }

    fn places() -> Option<Places> {
        use ::windows::Win32::{
            System::Com::CoTaskMemFree,
            UI::Shell::{
                FOLDERID_Profile, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, FOLDERID_UserProgramFiles,
                FOLDERID_Windows, SHGetKnownFolderPath, KF_FLAG_DONT_VERIFY,
            },
        };
        let folder = |id: &_| {
            // SAFETY: the id is a constant. The returned text is copied and then freed once.
            unsafe {
                let text = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
                let path = text.to_string().ok();
                CoTaskMemFree(Some(text.0 as *const _));
                path
            }
        };
        let shared = folder(&FOLDERID_ProgramFiles)?;
        let mut programs = vec![("Program Files", shared)];
        programs.extend(folder(&FOLDERID_ProgramFilesX86).map(|p| ("Program Files (x86)", p)));
        programs.extend(folder(&FOLDERID_UserProgramFiles).map(|p| ("Your programs", p)));
        Some(Places {
            programs,
            profile: folder(&FOLDERID_Profile)?,
            system: folder(&FOLDERID_Windows)?,
        })
    }

    fn own_uninstaller(label: &str) -> Option<Product> {
        let bases = [
            (HKEY_CURRENT_USER, 0, 0, true),
            (HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6464KEY, KEY_WOW64_64KEY, false),
            (HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6432KEY, KEY_WOW64_32KEY, false),
        ];
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut found = None;
        for (root, view, access, account) in bases {
            for name in registrations(root, access) {
                if Instant::now() >= deadline {
                    return None;
                }
                let reg = Registration {
                    root,
                    key: wide(&format!(r"{UNINSTALL}\{name}")),
                    view,
                };
                if reg.name().as_deref() != Some(label) {
                    continue;
                }
                // Two entries with one name cannot be told apart by the person.
                if found.replace((reg, account)).is_some() {
                    return None;
                }
            }
        }
        let (reg, account) = found?;
        let publisher = reg.text("Publisher").unwrap_or_default();
        if !reg.removable(0) || publisher.to_ascii_lowercase().contains("microsoft") {
            return None;
        }
        let exe = settled(uninstall_program(&reg.text("UninstallString")?)?)?;
        let install = reg
            .text("InstallLocation")
            .and_then(|dir| settled(dir.trim().trim_matches('"')));
        let shown = uninstaller_place(&exe, install.as_deref(), &places()?)?;
        let seen = Identity::of_file(&hold(exe.as_ref())?).ok()?;
        seen.file_key()?;
        Some(Product::OwnUninstaller {
            exe: exe.into(),
            seen,
            shown,
            publisher,
            account,
        })
    }

    /// Open a program so that nobody can write, replace or delete it while it is held.
    fn hold(exe: &Path) -> Option<fs::File> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
        let file = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(exe)
            .ok()?;
        let meta = file.metadata().ok()?;
        (meta.is_file() && super::super::ordinary(&meta)).then_some(file)
    }

    pub(super) fn present(product: &Product) -> Option<bool> {
        match product {
            Product::Msi {
                code: target_code,
                account,
                package,
                ..
            } => {
                let products = installed()?;
                let mut matches = products
                    .iter()
                    .filter(|(other, _)| other.eq_ignore_ascii_case(target_code));
                let Some((code, scope)) = matches.next() else {
                    return Some(false);
                };
                if matches.next().is_some()
                    || *account != (*scope != MSIINSTALLCONTEXT_MACHINE)
                    || info(code, *scope, INSTALLPROPERTY_PACKAGECODE)? != *package
                {
                    return None;
                }
                Some(true)
            }
            Product::OwnUninstaller { exe, .. } => Some(fs::symlink_metadata(exe).is_ok()),
        }
    }

    pub(super) fn request(label: &str, product: &Product) -> Option<bool> {
        if resolve(label).as_ref() != Some(product) {
            return None;
        }
        match product {
            Product::Msi { code, .. } => {
                let mut buf = [0u16; 512];
                // SAFETY: the output buffer is live and its capacity is supplied in wide characters.
                let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
                if n == 0 || n >= buf.len() {
                    return None;
                }
                let dir = PathBuf::from(OsString::from_wide(&buf[..n]));
                let exe = dir.join("msiexec.exe");
                if !dir.is_absolute()
                    || !super::super::apps::fixed_drive(&dir)
                    || !fs::symlink_metadata(&exe).is_ok_and(|m| m.is_file() && super::super::ordinary(&m))
                {
                    return None;
                }
                let _installer = Command::new(exe)
                    .current_dir(dir)
                    .args(["/x", code, "/norestart"])
                    .spawn()
                    .ok()?;
                Some(true)
            }
            Product::OwnUninstaller { exe, seen, .. } => {
                let program = hold(exe)?;
                if Identity::of_file(&program).ok()? != *seen {
                    return None;
                }
                // Started directly, with no option added and no shell. A program that needs an
                // administrator does not start this way, and the person continues in Settings.
                let started = Command::new(exe).current_dir(exe.parent()?).spawn().is_ok();
                drop(program);
                Some(started)
            }
        }
    }
}

#[cfg(windows)]
impl Package {
    pub(super) fn resolve(label: &str) -> Option<Self> {
        Some(Self {
            label: label.to_owned(),
            product: windows::resolve(label)?,
        })
    }
    pub(super) fn account(&self) -> bool {
        self.product.account()
    }
    pub(super) fn method(&self) -> &'static str {
        match self.product {
            windows::Product::Msi { .. } => "msi",
            windows::Product::OwnUninstaller { .. } => "uninstaller",
        }
    }
    pub(super) fn detail(&self) -> String {
        self.product.detail()
    }
    pub(super) fn remove(&self) -> Result<bool> {
        windows::request(&self.label, &self.product).ok_or_else(|| FfError::invalid("check the installation again"))
    }
    pub(super) fn present(&self) -> Option<bool> {
        windows::present(&self.product)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_whole_product_guid_can_name_an_installer_target() {
        let product = "{1BCBF52C-CD1B-454D-AEF7-852F73967318}";
        assert!(guid(product));
        for value in [
            product.to_owned() + "/quiet",
            product.replace('-', "_"),
            product.replace('B', "Z"),
            product.trim_matches(['{', '}']).to_string(),
        ] {
            assert!(!guid(&value));
        }
    }

    #[test]
    fn shared_components_and_the_running_app_are_out_of_scope() {
        assert!(standalone("Example Editor 2"));
        for name in [
            "QuireHut Desktop",
            "FolioFern",
            "Shared Component",
            "Driver Package",
            "Example Runtime",
            "Microsoft Update",
            "Example\nEditor",
        ] {
            assert!(!standalone(name));
        }
    }

    #[test]
    fn only_an_exact_single_flatpak_deployment_can_be_requested() {
        let id = "org.example.Editor";
        let line = "org.example.Editor/x86_64/stable";
        assert_eq!(reference(line, id), Some(Some(format!("app/{line}"))));
        assert_eq!(reference(&format!("app/{line}"), id), Some(Some(format!("app/{line}"))));
        assert_eq!(reference("org.example.EditorPlus/x86_64/stable", id), Some(None));
        for list in [
            format!("{line}\norg.example.Editor/aarch64/stable"),
            format!("{line}\norg.example.Editor/x86_64/beta"),
            format!("runtime/{line}"),
            format!("{line}/extra"),
            line.replace("stable", "--all"),
            line.replace("stable", ".."),
            line.to_lowercase(),
        ] {
            assert_eq!(reference(&list, id), None);
        }
        for label in [
            "org.example.QuireHut",
            "studio.foliofern.desktop",
            "--all",
            "a.b.c/d",
            "org.example.Editor\n",
        ] {
            assert_eq!(reference(line, label), None);
        }
    }

    #[test]
    fn removing_one_app_keeps_local_objects_and_never_asks_to_drop_data() {
        let reference = "app/org.example.Editor/x86_64/stable".to_owned();
        assert!(Deployment::new(reference.clone(), "abcd").is_none());
        let installed = Deployment::new(reference.clone(), &"a".repeat(64)).unwrap();
        let upgraded = Deployment::new(reference, &"b".repeat(64)).unwrap();
        assert_ne!(installed, upgraded);
        assert_eq!(
            installed.removal(),
            [
                "uninstall",
                "--user",
                "--app",
                "--no-related",
                "--keep-ref",
                "--noninteractive",
                "app/org.example.Editor/x86_64/stable"
            ]
        );
    }

    fn places() -> Places {
        Places {
            programs: vec![
                ("Program Files", r"C:\Program Files".into()),
                ("Your programs", r"C:\Users\Sample\AppData\Local\Programs".into()),
            ],
            profile: r"C:\Users\Sample".into(),
            system: r"C:\Windows".into(),
        }
    }

    #[test]
    fn only_a_plain_program_in_a_real_install_folder_can_start_as_an_uninstaller() {
        let place = |exe, install| uninstaller_place(exe, install, &places());
        assert_eq!(
            place(r"c:\program files\Example\uninstall.exe", None).as_deref(),
            Some("Program Files › Example › uninstall.exe")
        );
        assert_eq!(
            place(r"C:\Users\Sample\AppData\Local\Programs\Example\unins000.exe", None).as_deref(),
            Some("Your programs › Example › unins000.exe")
        );
        assert_eq!(
            place(r"D:\Games\Example\remove.exe", Some(r"D:\Games\Example\")).as_deref(),
            Some("This computer › D: › Games › Example › remove.exe")
        );
        // The person's own name is never part of what is shown.
        assert_eq!(
            place(
                r"C:\Users\Sample\AppData\Roaming\Example\u.exe",
                Some(r"C:\Users\Sample\AppData\Roaming\Example")
            )
            .as_deref(),
            Some("Your folder › AppData › Roaming › Example › u.exe")
        );
        for (exe, install) in [
            (r"C:\Users\Sample\Downloads\Program Files\a.exe", None),
            (
                r"C:\Users\Sample\Downloads\App\a.exe",
                Some(r"C:\Users\Sample\Downloads\App"),
            ),
            (
                r"C:\Users\Sample\AppData\Local\Temp\App\a.exe",
                Some(r"C:\Users\Sample\AppData\Local\Temp\App"),
            ),
            (r"C:\Program Files\..\Temp\a.exe", None),
            (r"C:\Program Files\a.exe", None),
            (r"C:\Program FilesX\App\a.exe", None),
            (r"C:\Tools\a.exe", Some(r"C:\")),
            (r"C:\Users\Sample\a.exe", Some(r"C:\Users\Sample")),
            (r"C:\Users\Sample\App\a.exe", Some(r"C:\Users")),
            (r"C:\Windows\System32\App\a.exe", Some(r"C:\Windows\System32\App")),
            (r"D:\Games\Other\a.exe", Some(r"D:\Games\Example")),
            (r"D:\Games\Example\a.exe", None),
            (r"\\server\share\App\a.exe", Some(r"\\server\share\App")),
            (r"C:\Program Files\Example\a.bat", None),
            (r"C:\Program Files\Example\cmd.exe", None),
            (r"C:\Program Files\Example\PowerShell.exe", None),
            (r"C:\Program Files\Example\rundll32.exe", None),
            (r"C:\Program Files\Example\mshta.exe", None),
            (r"C:\Program Files\Example\wscript.exe", None),
        ] {
            assert_eq!(place(exe, install), None, "{exe}");
        }
    }

    #[test]
    fn an_uninstall_entry_with_options_is_not_started() {
        for command in [
            r#""C:\Program Files\Example\u.exe""#,
            r" C:\Program Files\Example\u.exe ",
        ] {
            assert_eq!(uninstall_program(command), Some(r"C:\Program Files\Example\u.exe"));
        }
        for command in [
            r#""C:\Program Files\Example\u.exe" /S"#,
            r"C:\Program Files\Example\u.exe /silent",
            r"cmd.exe /c C:\Example\u.exe",
            r#"rundll32.exe C:\Example\a.dll,Remove"#,
            r"C:\a.exe C:\Example\u.exe",
            r"%TEMP%\u.exe",
            r"C:\Example\u.msi",
        ] {
            assert_eq!(uninstall_program(command), None, "{command}");
        }
    }
}
