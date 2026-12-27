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

    pub(super) fn request(label: &str, deployment: &Deployment) -> Option<bool> {
        let active = query(&["ps", "--columns=application"])?;
        if active.lines().any(|id| id.trim() == label) {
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
    use super::{guid, standalone};
    use std::{
        ffi::OsString,
        fs,
        mem::size_of_val,
        os::windows::ffi::OsStringExt,
        path::PathBuf,
        process::Command,
        ptr::{null, null_mut},
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
        System::{ApplicationInstallationAndServicing::*, Registry::*, SystemInformation::GetSystemDirectoryW},
    };

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(super) struct Product {
        pub(super) code: String,
        pub(super) account: bool,
        pub(super) version: String,
        package: String,
        view: u32,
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
            let mut buf = [0u16; 161];
            let mut n = size_of_val(&buf) as u32;
            // SAFETY: key and value are terminated and the output byte capacity matches the buffer.
            let status = unsafe {
                RegGetValueW(
                    self.root,
                    self.key.as_ptr(),
                    wide("DisplayName").as_ptr(),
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
        fn removable(&self) -> bool {
            self.flag("WindowsInstaller") == Some(1)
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
                    key: wide(&format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{code}")),
                    view,
                };
                if reg.name().as_deref() != Some(label) {
                    continue;
                }
                if found.is_some()
                    || !reg.removable()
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
                found = Some(Product {
                    code: code.clone(),
                    account,
                    version,
                    package,
                    view,
                });
            }
        }
        found
    }

    pub(super) fn present(product: &Product) -> Option<bool> {
        let products = installed()?;
        let mut matches = products
            .iter()
            .filter(|(other, _)| other.eq_ignore_ascii_case(&product.code));
        let Some((code, scope)) = matches.next() else {
            return Some(false);
        };
        if matches.next().is_some()
            || product.account != (*scope != MSIINSTALLCONTEXT_MACHINE)
            || info(code, *scope, INSTALLPROPERTY_PACKAGECODE)? != product.package
        {
            return None;
        }
        Some(true)
    }

    pub(super) fn request(label: &str, product: &Product) -> Option<bool> {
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
            || resolve(label).as_ref() != Some(product)
        {
            return None;
        }
        // The system directory is supplied by Windows. No shell, registry command or quiet option.
        let _installer = Command::new(exe)
            .current_dir(dir)
            .args(["/x", &product.code, "/norestart"])
            .spawn()
            .ok()?;
        Some(true)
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
        self.product.account
    }
    pub(super) fn detail(&self) -> String {
        let scope = if self.product.account {
            "This account"
        } else {
            "All users"
        };
        let version = &self.product.version;
        let code = &self.product.code;
        format!("Windows Installer · {scope} · {version} · {}", &code[1..9])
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
}
