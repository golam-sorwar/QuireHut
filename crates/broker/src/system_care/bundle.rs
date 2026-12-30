//! Move only reviewed, user-owned application bundles to Finder's Trash.
//! The broker checks filesystem metadata, never reads a plist or starts app code.

use super::{apps::displayable, key, ordinary};
use ff_core::{FfError, Result};
use ff_export::Identity;
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSFileManager, NSURL};
use std::{
    env,
    ffi::CString,
    fs::{self, Metadata},
    io::ErrorKind,
    os::{
        macos::fs::MetadataExt as _,
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Path, PathBuf},
    time::SystemTime,
};

type FileKey = (u64, u64);
type Directory = (FileKey, SystemTime);

#[derive(Clone, Debug, Eq, PartialEq)]
struct Root {
    path: PathBuf,
    key: FileKey,
    uid: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Package {
    root: Root,
    account: bool,
    name: String,
    bundle: Directory,
    contents: Directory,
    binaries: Directory,
    info: Identity,
    executable: Identity,
}

fn eligible(name: &str) -> bool {
    if !displayable(name) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    let compact: String = lower.chars().filter(char::is_ascii_alphanumeric).collect();
    ![
        "quirehut",
        "foliofern",
        "uninstall",
        "installer",
        "installmacos",
        "apple",
        "antivirus",
        "antimalware",
        "endpoint",
        "securityagent",
        "defender",
        "crowdstrike",
        "sentinelone",
        "jamf",
        "littlesnitch",
        "malwarebytes",
    ]
    .iter()
    .any(|s| compact.contains(s))
        && !matches!(
            lower.as_str(),
            "safari"
                | "xcode"
                | "testflight"
                | "pages"
                | "numbers"
                | "keynote"
                | "garageband"
                | "imovie"
                | "logic pro"
                | "final cut pro"
                | "finder"
                | "launchpad"
                | "terminal"
                | "mail"
                | "system settings"
                | "system preferences"
                | "disk utility"
                | "time machine"
                | "preview"
                | "quicktime player"
                | "messages"
                | "photos"
                | "music"
                | "maps"
                | "facetime"
                | "calendar"
                | "notes"
                | "books"
                | "utilities"
                | "app store"
                | "console"
                | "automator"
        )
}

fn writable_local(path: &Path) -> bool {
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: path is terminated and the output structure contains only integer fields and arrays.
    unsafe {
        let mut volume: libc::statfs = std::mem::zeroed();
        libc::statfs(path.as_ptr(), &raw mut volume) == 0
            && volume.f_flags & (libc::MNT_LOCAL | libc::MNT_RDONLY) as u32 == libc::MNT_LOCAL as u32
            && libc::access(path.as_ptr(), libc::W_OK | libc::X_OK) == 0
    }
}

impl Root {
    fn applications(account: bool) -> Option<Self> {
        // SAFETY: these credential queries take no arguments.
        let (uid, effective) = unsafe { (libc::getuid(), libc::geteuid()) };
        if uid == 0 || uid != effective {
            return None;
        }
        let path = if account {
            let home = env::home_dir()?;
            if home.parent()? != Path::new("/Users") {
                return None;
            }
            home.join("Applications")
        } else {
            PathBuf::from("/Applications")
        };
        // Walk from the filesystem root. Only the standard, root-owned Applications folder
        // may allow writes to the local admin group (gid 80).
        let mut current = PathBuf::new();
        for part in path.components() {
            current.push(part);
            let m = fs::symlink_metadata(&current).ok()?;
            let personal = account && (current == path || Some(current.as_path()) == path.parent());
            let admin = !account && current == path && m.gid() == 80;
            if !m.is_dir()
                || !ordinary(&m)
                || m.uid() != if personal { uid } else { 0 }
                || m.mode() & (if admin { 0o002 } else { 0o022 }) != 0
            {
                return None;
            }
        }
        if path.canonicalize().ok()? != path || !writable_local(&path) {
            return None;
        }
        let key = key(&fs::symlink_metadata(&path).ok()?)?;
        Some(Self { path, key, uid })
    }

    fn metadata(&self, path: &Path) -> Option<Metadata> {
        let m = fs::symlink_metadata(path).ok()?;
        // Reject links, placeholders, immutable or SIP-protected items and set-ID bits.
        const SF_RESTRICTED: u32 = 0x0008_0000;
        const BLOCKED: u32 =
            libc::UF_IMMUTABLE | libc::SF_IMMUTABLE | libc::UF_APPEND | libc::SF_APPEND | SF_RESTRICTED;
        (ordinary(&m)
            && m.dev() == self.key.0
            && m.uid() == self.uid
            && m.st_flags() & BLOCKED == 0
            && m.mode() & 0o6022 == 0)
            .then_some(m)
    }

    fn directory(&self, path: &Path) -> Option<Directory> {
        let m = self.metadata(path)?;
        if !m.is_dir() || path.canonicalize().ok()? != path {
            return None;
        }
        Some((key(&m)?, m.modified().ok()?))
    }

    fn file(&self, path: &Path, max: u64) -> Option<Identity> {
        let m = self.metadata(path)?;
        if !m.is_file() || m.nlink() != 1 || !(1..=max).contains(&m.len()) {
            return None;
        }
        let file = Identity::of(path).ok()?;
        (file.file_key()? == key(&m)? && file.len == m.len() && file.modified()? == m.modified().ok()?).then_some(file)
    }

    // Some applications have a different executable name. Allow a single unambiguous binary or
    // the app's own name alongside helpers. Never follow links or descend into nested directories.
    fn executable(&self, dir: &Path, name: &str) -> Option<Identity> {
        let mut candidate = None;
        let mut exact = None;
        let mut count = 0;
        for (index, item) in fs::read_dir(dir).ok()?.enumerate() {
            if index >= 64 {
                return None;
            }
            let path = item.ok()?.path();
            let m = self.metadata(&path)?;
            if m.is_dir() || m.mode() & 0o100 == 0 {
                continue;
            }
            let binary = path.file_name()?.to_str()?;
            if !eligible(binary) {
                return None;
            }
            let file = self.file(&path, u64::MAX)?;
            if name.eq_ignore_ascii_case(binary) && exact.replace(file.clone()).is_some() {
                return None;
            }
            candidate = Some(file);
            count += 1;
        }
        if count == 1 {
            candidate
        } else {
            exact
        }
    }
}

fn absent(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|e| e.kind() == ErrorKind::NotFound)
}

// Cocoa may report the same location through the Data volume's firmlink.
fn inside(bundle: &Path, running: &Path) -> bool {
    let path = running
        .strip_prefix("/System/Volumes/Data")
        .map(|p| Path::new("/").join(p));
    let path = path.as_deref().unwrap_or(running);
    path.starts_with(bundle)
        || match (bundle.to_str(), path.to_str()) {
            (Some(base), Some(path)) => Path::new(&path.to_lowercase()).starts_with(base.to_lowercase()),
            _ => false,
        }
}

fn running(path: &Path) -> bool {
    let apps = NSWorkspace::sharedWorkspace().runningApplications();
    if apps.is_empty() {
        return true;
    }
    for app in apps.iter() {
        for url in [app.bundleURL(), app.executableURL()].into_iter().flatten() {
            if url.to_file_path().is_none_or(|p| inside(path, &p)) {
                return true;
            }
        }
    }
    false
}

impl Package {
    fn path(&self) -> PathBuf {
        self.root.path.join(format!("{}.app", self.name))
    }

    fn inspect(root: Root, name: &str, account: bool) -> Option<Self> {
        if !eligible(name) {
            return None;
        }
        let path = root.path.join(format!("{name}.app"));
        let bundle = root.directory(&path)?;
        let current = env::current_exe().ok()?.canonicalize().ok()?;
        if inside(&path, &current) {
            return None;
        }
        let contents_dir = path.join("Contents");
        let contents = root.directory(&contents_dir)?;
        // App Store receipts need their own managed workflow.
        // Allow user-scoped Contents/Library/LoginItems while still blocking privileged helpers.
        if !absent(&contents_dir.join("_MASReceipt")) {
            return None;
        }
        let lib_dir = contents_dir.join("Library");
        if !absent(&lib_dir) {
            for blocked in [
                "LaunchDaemons",
                "LaunchServices",
                "SystemExtensions",
                "PrivilegedHelperTools",
            ] {
                if !absent(&lib_dir.join(blocked)) {
                    return None;
                }
            }
        }
        let info = root.file(&contents_dir.join("Info.plist"), 2 * 1024 * 1024)?;
        let bin_dir = contents_dir.join("MacOS");
        let binaries = root.directory(&bin_dir)?;
        let executable = root.executable(&bin_dir, name)?;
        if executable.same_file(&Identity::of(&current).ok()?) || root.directory(&path)? != bundle {
            return None;
        }
        Some(Self {
            root,
            account,
            name: name.to_owned(),
            bundle,
            contents,
            binaries,
            info,
            executable,
        })
    }

    pub(super) fn resolve(name: &str, account: bool) -> Option<Self> {
        let app = Self::inspect(Root::applications(account)?, name, account)?;
        autoreleasepool(|_| (!running(&app.path())).then_some(app))
    }

    pub(super) fn detail(&self) -> String {
        let scope = if self.account { "This account" } else { "Shared" };
        format!("macOS app · {scope} · Move to Trash")
    }

    pub(super) fn remove(&self) -> Result<bool> {
        autoreleasepool(|_| {
            let path = self.path();
            let url = NSURL::from_directory_path(&path).ok_or(FfError::InputChanged)?;
            if url.to_file_path().as_deref() != Some(path.as_path()) || running(&path) {
                return Err(FfError::invalid("close the app and check its installation again"));
            }
            // Hold a short-lived reference to the filesystem object while revalidating.
            // A replacement at the original path must not become the Trash target.
            let target = url
                .fileReferenceURL()
                .filter(|reference| reference.isFileReferenceURL())
                .ok_or(FfError::InputChanged)?;
            let root = Root::applications(self.account).ok_or(FfError::InputChanged)?;
            if Self::inspect(root, &self.name, self.account).as_ref() != Some(self)
                || target.filePathURL().and_then(|u| u.to_file_path()).as_deref() != Some(path.as_path())
                || self.root.directory(&path) != Some(self.bundle)
            {
                return Err(FfError::InputChanged);
            }
            // No fallback to deletion, privileged helper, shell or vendor uninstall program.
            NSFileManager::defaultManager()
                .trashItemAtURL_resultingItemURL_error(&target, None)
                .map_err(|_| FfError::invalid("the app could not be moved to Trash"))?;
            Ok(true)
        })
    }

    pub(super) fn present(&self) -> Option<bool> {
        let root = Root::applications(self.account)?;
        if root != self.root {
            return None;
        }
        if absent(&self.path()) {
            return Some(false);
        }
        (Self::inspect(root, &self.name, self.account).as_ref() == Some(self)).then_some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn fixture() -> (tempfile::TempDir, Root, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().canonicalize().unwrap();
        let m = fs::symlink_metadata(&path).unwrap();
        let root = Root {
            path,
            key: key(&m).unwrap(),
            uid: m.uid(),
        };
        let app = root.path.join("Example.app");
        let contents = app.join("Contents");
        let bin = contents.join("MacOS");
        for dir in [&app, &contents, &bin] {
            fs::create_dir(dir).unwrap();
            fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let info = contents.join("Info.plist");
        fs::write(&info, b"fixture only").unwrap();
        fs::set_permissions(info, fs::Permissions::from_mode(0o644)).unwrap();
        let exe = bin.join("Example");
        fs::write(&exe, b"fixture only").unwrap();
        fs::set_permissions(exe, fs::Permissions::from_mode(0o755)).unwrap();
        (temp, root, contents)
    }

    #[test]
    fn only_a_direct_unprotected_label_can_reach_a_bundle() {
        assert!(eligible("Example Editor"));
        for name in [
            "",
            "../Example",
            "Apps/Example",
            "x\n",
            "Quire Hut",
            "FolioFern",
            "Installer",
            "Uninstall Example",
            "Apple Music",
            "Safari",
            "Jamf Agent",
        ] {
            assert!(!eligible(name));
        }
    }

    #[test]
    fn running_helpers_and_renamed_bundles_match_only_a_whole_ancestor() {
        let path = Path::new("/Applications/Renamed.app");
        assert!(inside(path, path));
        assert!(inside(
            path,
            Path::new("/System/Volumes/Data/Applications/RENAMED.app/Contents/MacOS/Worker")
        ));
        assert!(!inside(
            path,
            Path::new("/Applications/Renamed.app.backup/Contents/MacOS/Worker")
        ));
    }

    #[test]
    fn preview_binds_file_and_directory_identity_without_reading_or_launching_the_app() {
        let (_temp, root, contents) = fixture();
        let inspect = || Package::inspect(root.clone(), "Example", true);
        let before = inspect().unwrap();
        assert_eq!(inspect().unwrap(), before);
        assert!(!before.detail().contains('/'));
        let bin = contents.join("MacOS");
        fs::create_dir(bin.join("Resources")).unwrap();
        fs::set_permissions(bin.join("Resources"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::rename(bin.join("Example"), root.path.join("Previous")).unwrap();
        fs::copy(root.path.join("Previous"), bin.join("Example")).unwrap();
        assert_ne!(before.executable, inspect().unwrap().executable);
        fs::set_permissions(bin.join("Example"), fs::Permissions::from_mode(0o644)).unwrap();
        assert!(inspect().is_none());
    }

    #[test]
    fn unsafe_modes_links_and_managed_bundles_never_qualify() {
        let (_temp, root, contents) = fixture();
        let inspect = || Package::inspect(root.clone(), "Example", true);
        let info = contents.join("Info.plist");
        fs::set_permissions(&info, fs::Permissions::from_mode(0o664)).unwrap();
        assert!(inspect().is_none());
        let target = root.path.join("Other");
        fs::rename(&info, &target).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();
        symlink(&target, &info).unwrap();
        assert!(inspect().is_none());
        fs::rename(&info, root.path.join("Link")).unwrap();
        fs::rename(&target, &info).unwrap();
        assert!(inspect().is_some());
        fs::create_dir(contents.join("_MASReceipt")).unwrap();
        assert!(inspect().is_none());
    }

    #[test]
    fn bundles_with_login_items_qualify_while_privileged_helpers_stay_blocked() {
        let (_temp, root, contents) = fixture();
        let inspect = || Package::inspect(root.clone(), "Example", true);
        let login_items = contents.join("Library/LoginItems");
        fs::create_dir_all(&login_items).unwrap();
        fs::set_permissions(contents.join("Library"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&login_items, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            inspect().is_some(),
            "apps with Contents/Library/LoginItems must qualify"
        );
        for blocked in [
            "LaunchDaemons",
            "LaunchServices",
            "PrivilegedHelperTools",
            "SystemExtensions",
        ] {
            let dir = contents.join("Library").join(blocked);
            fs::create_dir(&dir).unwrap();
            assert!(inspect().is_none(), "{blocked} needs the app's own uninstaller");
            fs::remove_dir(dir).unwrap();
        }
    }
}
