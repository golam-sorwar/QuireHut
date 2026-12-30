//! A chooser-approved download is staged next to its destination. WebKit never
//! gets the final name. A numbered suggestion still needs the chooser's approval.
use super::{library, project, reader};
use gtk::gio::{self, prelude::FileExt};
use std::ffi::CString;
use std::fs::{self, File, Metadata, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Url;

const BODY: &str = "payload";
const PARTIAL: &str = "payload.wkdownload";
const BAD: ErrorKind = ErrorKind::InvalidInput;
const CHANGED: ErrorKind = ErrorKind::InvalidData;

// Only the origin is recorded, but a sign-in must be recognised before shortening the URL.
pub(super) fn can_record_source(url: &Url) -> bool {
    reader::allowed(url) && !project::sign_in(url) && url.join("/").is_ok_and(|root| library::clean(&root).is_some())
}

fn safe(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 255 // NAME_MAX on Linux file systems
        || name.trim() != name
        || name.starts_with(['.', '-'])
        || name.ends_with('.')
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(|c| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'))
    {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    let stem = lower.split('.').next().unwrap_or_default().trim_end();
    !matches!(stem, "con" | "nul" | "aux" | "prn")
        && !matches!(
            stem.as_bytes(),
            [b'c', b'o', b'm', b'1'..=b'9'] | [b'l', b'p', b't', b'1'..=b'9']
        )
        && ![".desktop", ".directory", ".lnk", ".url"]
            .iter()
            .any(|suffix| lower.ends_with(suffix))
}

pub(super) fn suggested(raw: &str) -> String {
    if safe(raw) {
        raw.to_owned()
    } else {
        "download.bin".into()
    }
}

fn fd_path(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

// Walk from the root using the previous component's pinned descriptor. A
// renamed parent or a symlink introduced mid-walk cannot redirect a write.
fn directory(path: &Path) -> io::Result<File> {
    let open = |p: &Path| {
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(p)
    };
    let mut parts = path.components();
    if parts.next() != Some(Component::RootDir) {
        return Err(BAD.into());
    }
    let mut dir = open(Path::new("/"))?;
    for component in parts {
        let Component::Normal(name) = component else {
            return Err(BAD.into());
        };
        dir = open(&fd_path(&dir).join(name))?;
    }
    Ok(dir)
}

fn same(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev() && a.ino() == b.ino()
}

fn stable(a: &Metadata, b: &Metadata) -> bool {
    same(a, b)
        && b.nlink() == 1
        && a.mode() == b.mode()
        && a.len() == b.len()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
}

fn absent(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(_) => Err(ErrorKind::AlreadyExists.into()),
    }
}

fn selection(destination: &Path) -> io::Result<(&Path, &str)> {
    let name = destination
        .file_name()
        .and_then(|v| v.to_str())
        .filter(|n| safe(n))
        .ok_or(BAD)?;
    let base = destination.parent().ok_or(BAD)?;
    if base.join(name).as_os_str() != destination.as_os_str() {
        return Err(BAD.into());
    }
    Ok((base, name))
}

#[derive(Default)]
pub(super) struct Numbering {
    original: PathBuf,
    suggestion: PathBuf,
}

impl Numbering {
    pub(super) fn suggest(&mut self, choice: &Path) -> io::Result<String> {
        // Only continue a sequence for our own suggestion. A number typed
        // by the person choosing a name is part of the original stem.
        if choice != self.suggestion {
            self.original = choice.to_owned();
        }
        let name = numbered_copy(&self.original)?;
        self.suggestion = choice.with_file_name(&name);
        Ok(name)
    }
}

// This is a hint, not a reservation. Recheck the actual choice before staging
// and let linkat reject a competing creation during the transfer.
fn numbered_copy(destination: &Path) -> io::Result<String> {
    let (base, name) = selection(destination)?;
    let parent = directory(base)?;
    let root = fd_path(&parent);
    let (stem, extension) = name.rfind('.').map_or((name, ""), |i| name.split_at(i));
    for n in 2..=1000 {
        let candidate = format!("{stem} ({n}){extension}");
        if !safe(&candidate) {
            break;
        }
        match absent(&root.join(&candidate)) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

enum Cleanup {
    Empty,
    Receiving,
    Pinned { dev: u64, ino: u64 },
}

fn remove_scratch(path: &Path, ours: &Metadata) {
    if fs::symlink_metadata(path).is_ok_and(|entry| same(&entry, ours)) {
        let _ = fs::remove_dir(path);
    }
}

pub(super) struct Staging {
    parent: File,
    directory: File,
    path: PathBuf,
    anchored: PathBuf,
    name: CString,
    cleanup: Cleanup,
}

impl Staging {
    pub(super) fn new(destination: &Path) -> io::Result<Self> {
        let (base, name) = selection(destination)?;
        let parent = directory(base)?;
        let root = fd_path(&parent);
        absent(&root.join(name))?;
        let name = CString::new(name).map_err(|_| BAD)?;
        // Never let a temporary-directory destructor recurse into a path
        // that may have been swapped out from under the pinned parent.
        let anchored = tempfile::Builder::new()
            .prefix(".partial-")
            .permissions(Permissions::from_mode(0o700))
            .tempdir_in(&root)?
            .keep();
        let scratch = fs::symlink_metadata(&anchored)?;
        let path = base.join(anchored.file_name().ok_or(BAD)?);
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&anchored)
            .inspect_err(|_| remove_scratch(&anchored, &scratch))?;
        if !same(&scratch, &directory.metadata()?) {
            return Err(CHANGED.into());
        }
        let stage = Self {
            parent,
            directory,
            path,
            anchored,
            name,
            cleanup: Cleanup::Empty,
        };
        stage.check()?;
        Ok(stage)
    }
    fn check(&self) -> io::Result<()> {
        let scratch = self.directory.metadata()?;
        let parent = directory(self.path.parent().ok_or(BAD)?)?;
        let pinned = self.parent.metadata()?;
        if scratch.mode() & 0o077 != 0
            || scratch.dev() != pinned.dev()
            || !same(&parent.metadata()?, &pinned)
            || !same(&fs::symlink_metadata(&self.anchored)?, &scratch)
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }
    pub(super) fn uri(&mut self) -> io::Result<String> {
        if !matches!(self.cleanup, Cleanup::Empty) {
            return Err(CHANGED.into());
        }
        self.check()?;
        let root = fd_path(&self.directory);
        absent(&root.join(BODY))?;
        absent(&root.join(PARTIAL))?;
        let uri = Url::from_file_path(self.path.join(BODY)).map_err(|_| BAD)?;
        self.cleanup = Cleanup::Receiving;
        Ok(uri.into())
    }

    pub(super) fn verify(
        mut self,
        received: u64,
        expected: Option<u64>,
        origin: &str,
        cancelled: &AtomicBool,
    ) -> io::Result<Verified> {
        check_cancel(cancelled)?;
        if !matches!(self.cleanup, Cleanup::Receiving) {
            return Err(CHANGED.into());
        }
        self.check()?;
        let url = Url::parse(origin).map_err(|_| BAD)?;
        if !can_record_source(&url) {
            return Err(BAD.into());
        }
        let root = fd_path(&self.directory);
        absent(&root.join(PARTIAL))?;
        let path = root.join(BODY);
        let before = fs::symlink_metadata(&path)?;
        if !before.is_file()
            || before.uid() != self.directory.metadata()?.uid()
            || before.nlink() != 1
            || before.len() != received
            || expected.is_some_and(|n| n != received)
        {
            return Err(CHANGED.into());
        }
        let mut file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        if !stable(&before, &file.metadata()?) {
            return Err(CHANGED.into());
        }
        self.cleanup = Cleanup::Pinned {
            dev: before.dev(),
            ino: before.ino(),
        };
        // Read back bounded chunks, including the final EOF. A counter or
        // directory entry alone cannot establish that the data can be read.
        let mut buffer = vec![0; 64 * 1024];
        let mut remaining = received;
        loop {
            check_cancel(cancelled)?;
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            remaining = remaining.checked_sub(n as u64).ok_or(CHANGED)?;
        }
        self.check()?;
        if remaining != 0
            || !stable(&before, &file.metadata()?)
            || !same(&before, &fs::symlink_metadata(self.path.join(BODY))?)
        {
            return Err(CHANGED.into());
        }
        check_cancel(cancelled)?;
        file.set_permissions(Permissions::from_mode(0o600))?;
        let origin = url.origin().ascii_serialization();
        provenance(&file, &self.path.join(BODY), &origin)?;
        file.sync_all()?;
        let checked = file.metadata()?;
        check_provenance(&file, &origin)?;
        // chmod and the origin attributes change ctime, never content mtime.
        if checked.mode() & 0o7777 != 0o600
            || checked.len() != received
            || checked.nlink() != 1
            || checked.mtime() != before.mtime()
            || checked.mtime_nsec() != before.mtime_nsec()
        {
            return Err(CHANGED.into());
        }
        check_cancel(cancelled)?;
        Ok(Verified {
            stage: self,
            file,
            checked,
            origin,
        })
    }
}

fn check_cancel(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Acquire) {
        Err(ErrorKind::Interrupted.into())
    } else {
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        // Clean only the two names owned by this transfer. Never recurse
        // through a substituted directory or remove an unrelated entry.
        let Ok(ours) = self.directory.metadata() else { return };
        let root = fd_path(&self.directory);
        for name in [BODY, PARTIAL] {
            let path = root.join(name);
            let Ok(entry) = fs::symlink_metadata(&path) else {
                continue;
            };
            let owned = match self.cleanup {
                Cleanup::Empty => false,
                Cleanup::Receiving => entry.is_file() && entry.uid() == ours.uid() && entry.nlink() == 1,
                Cleanup::Pinned { dev, ino } => entry.dev() == dev && entry.ino() == ino,
            };
            if owned {
                let _ = fs::remove_file(path);
            }
        }
        remove_scratch(&self.anchored, &ours);
    }
}

fn provenance(file: &File, path: &Path, origin: &str) -> io::Result<()> {
    // Replace any desktop metadata left at the temporary path. Path-keyed
    // metadata does not follow a hard link. The origin xattr stays on the file.
    let item = gio::File::for_path(path);
    let flags = gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS;
    let cancel = None::<&gio::Cancellable>;
    let query = || {
        item.query_info("metadata::download-uri,metadata::referrer-uri", flags, cancel)
            .map_err(|_| CHANGED)
    };
    let attributes = ["metadata::download-uri", "metadata::referrer-uri"];
    let info = query()?;
    for attr in attributes {
        if info.has_attribute(attr) {
            item.set_attribute_string(attr, origin, flags, cancel)
                .map_err(|_| CHANGED)?;
        }
    }
    let after = query()?;
    for attr in attributes {
        if (info.has_attribute(attr) || after.has_attribute(attr))
            && after.attribute_string(attr).as_deref() != Some(origin)
        {
            return Err(CHANGED.into());
        }
    }
    // SAFETY: the live file, NUL-terminated keys and origin bytes remain
    // valid for each synchronous operation. No name is resolved from the URL.
    let result = unsafe {
        libc::fsetxattr(
            file.as_raw_fd(),
            c"user.xdg.origin.url".as_ptr(),
            origin.as_ptr().cast(),
            origin.len(),
            0,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor and static key are live throughout this call.
    if unsafe { libc::fremovexattr(file.as_raw_fd(), c"user.xdg.referrer.url".as_ptr()) } != 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::ENODATA) {
            return Err(e);
        }
    }
    Ok(())
}

fn check_provenance(file: &File, origin: &str) -> io::Result<()> {
    let mut value = vec![0u8; origin.len()];
    // SAFETY: both reads use the pinned file and static keys. The first
    // buffer fits exactly the origin; a size-only probe needs no buffer.
    let size = unsafe {
        libc::fgetxattr(
            file.as_raw_fd(),
            c"user.xdg.origin.url".as_ptr(),
            value.as_mut_ptr().cast(),
            value.len(),
        )
    };
    if usize::try_from(size).ok() != Some(value.len()) || value != origin.as_bytes() {
        return Err(CHANGED.into());
    }
    // Even a zero-length referrer is present. Only ENODATA means absent.
    // SAFETY: the file and key remain live during the size-only probe.
    let size = unsafe {
        libc::fgetxattr(
            file.as_raw_fd(),
            c"user.xdg.referrer.url".as_ptr(),
            std::ptr::null_mut(),
            0,
        )
    };
    if size >= 0 || io::Error::last_os_error().raw_os_error() != Some(libc::ENODATA) {
        return Err(CHANGED.into());
    }
    Ok(())
}

pub(super) struct Verified {
    stage: Staging,
    file: File,
    checked: Metadata,
    origin: String,
}

impl Verified {
    pub(super) fn publish(self) -> io::Result<()> {
        self.stage.check()?;
        let root = fd_path(&self.stage.directory);
        absent(&root.join(PARTIAL))?;
        if !stable(&self.checked, &self.file.metadata()?)
            || !same(&self.checked, &fs::symlink_metadata(root.join(BODY))?)
        {
            return Err(CHANGED.into());
        }
        // Attribute changes while waiting for the UI can share a ctime tick.
        check_provenance(&self.file, &self.origin)?;
        // Link the verified inode itself. No fallback to a copying rename or
        // a check-then-replace operation on unsupported filesystems.
        let src = CString::new(format!("/proc/self/fd/{}", self.file.as_raw_fd())).map_err(|_| BAD)?;
        // SAFETY: both descriptors and both NUL-terminated names stay live.
        // AT_SYMLINK_FOLLOW applies only to our source descriptor link. The
        // kernel fails atomically if the chosen output already exists.
        let result = unsafe {
            libc::linkat(
                libc::AT_FDCWD,
                src.as_ptr(),
                self.stage.parent.as_raw_fd(),
                self.stage.name.as_ptr(),
                libc::AT_SYMLINK_FOLLOW,
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    const ORIGIN: &str = "https://sample.example.org";
    const ADDRESS: &str = "https://sample.example.org/private/report?part=2#local";

    fn workspace() -> tempfile::TempDir {
        tempfile::Builder::new().prefix("folder বাংলা # ").tempdir().unwrap()
    }
    fn staging(destination: &Path) -> (Staging, PathBuf) {
        let mut stage = Staging::new(destination).unwrap();
        let uri = stage.uri().unwrap();
        let path = Url::parse(&uri).unwrap().to_file_path().unwrap();
        assert_eq!(path, stage.path.join(BODY));
        assert_eq!(fs::metadata(&stage.path).unwrap().mode() & 0o777, 0o700);
        assert!(!path.exists());
        (stage, path)
    }
    fn download(destination: &Path) -> Verified {
        let (stage, path) = staging(destination);
        fs::write(path, b"saved").unwrap();
        stage.verify(5, None, ORIGIN, &AtomicBool::new(false)).unwrap()
    }
    fn set_attr(file: &File, key: &std::ffi::CStr, value: &str) {
        // SAFETY: synthetic attributes on a live temporary file.
        let result = unsafe { libc::fsetxattr(file.as_raw_fd(), key.as_ptr(), value.as_ptr().cast(), value.len(), 0) };
        assert_eq!(result, 0);
    }

    #[test]
    fn suggests_only_an_unambiguous_leaf_name() {
        for unsafe_name in [
            "",
            "..",
            "/etc/config",
            "a/b",
            "a\\b",
            "-x",
            ".profile",
            "\nsecret",
            "report.pdf\u{202e}exe",
            "App.Desktop",
            "NUL.pdf",
            "a:stream",
            "A.lnk",
            "name.",
            &"x".repeat(256),
        ] {
            assert_eq!(suggested(unsafe_name), "download.bin");
        }
        let name = "ফাইল 23% #1.pdf";
        assert_eq!(suggested(name), name);
        assert!(Staging::new(Path::new("x.pdf")).is_err());
    }

    #[test]
    fn a_numbered_suggestion_writes_nothing_until_the_new_choice_is_accepted() {
        let dir = workspace();
        let original = dir.path().join("ফাইল.v2.pdf");
        fs::write(&original, b"old").unwrap();
        let second = dir.path().join("ফাইল.v2 (2).pdf");
        symlink("missing", &second).unwrap();
        fs::create_dir(dir.path().join("ফাইল.v2 (3).pdf")).unwrap();
        let mut numbering = Numbering::default();
        let suggested = numbering.suggest(&original).unwrap();
        assert_eq!(suggested, "ফাইল.v2 (4).pdf");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
        let choice = dir.path().join(suggested);
        fs::write(&choice, b"concurrent").unwrap();
        assert!(Staging::new(&choice).is_err());
        let next = numbering.suggest(&choice).unwrap();
        assert_eq!(next, "ফাইল.v2 (5).pdf");
        assert_eq!(numbering.suggest(&second).unwrap(), "ফাইল.v2 (2) (2).pdf");
        let approved = dir.path().join(next);
        download(&approved).publish().unwrap();
        assert_eq!(fs::read(approved).unwrap(), b"saved");
        assert_eq!(fs::read(original).unwrap(), b"old");
        assert_eq!(fs::read(choice).unwrap(), b"concurrent");
        assert!(second.is_symlink());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 5);
    }

    #[test]
    fn numbering_respects_name_and_folder_checks() {
        let dir = workspace();
        assert_eq!(numbered_copy(&dir.path().join("report")).unwrap(), "report (2)");
        assert!(numbered_copy(&dir.path().join("x".repeat(255))).is_err());
        assert!(numbered_copy(&dir.path().join("bad.desktop")).is_err());
        let link = dir.path().join("alias");
        symlink(dir.path(), &link).unwrap();
        assert!(numbered_copy(&link.join("report")).is_err());
    }

    #[test]
    fn provenance_requires_the_exact_origin_and_an_absent_referrer() {
        let file = tempfile::tempfile().unwrap();
        assert!(check_provenance(&file, ORIGIN).is_err());
        for wrong in [ADDRESS, "https://sample.example.com", "https://sample.example.or"] {
            set_attr(&file, c"user.xdg.origin.url", wrong);
            assert!(check_provenance(&file, ORIGIN).is_err());
        }
        set_attr(&file, c"user.xdg.origin.url", ORIGIN);
        check_provenance(&file, ORIGIN).unwrap();
        for value in ["", ADDRESS] {
            set_attr(&file, c"user.xdg.referrer.url", value);
            assert!(check_provenance(&file, ORIGIN).is_err());
        }
    }

    #[test]
    fn publication_requires_the_origin_mark_even_within_one_filesystem_clock_tick() {
        let dir = workspace();
        let destination = dir.path().join("report");
        let mut ready = download(&destination);
        set_attr(&ready.file, c"user.xdg.origin.url", "https://other.example.org");
        // Simulate indistinguishable timestamps even on finer-grained storage.
        ready.checked = ready.file.metadata().unwrap();
        assert!(ready.publish().is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_late_partial_blocks_publication_without_claiming_the_new_entry() {
        let dir = workspace();
        let destination = dir.path().join("report");
        let ready = download(&destination);
        let scratch = ready.stage.path.clone();
        fs::write(scratch.join(PARTIAL), b"unrelated").unwrap();
        assert!(ready.publish().is_err());
        assert!(!destination.exists());
        assert!(!scratch.join(BODY).exists());
        assert_eq!(fs::read(scratch.join(PARTIAL)).unwrap(), b"unrelated");
    }

    #[test]
    fn a_verified_file_moved_back_to_partial_is_discarded() {
        let dir = workspace();
        let destination = dir.path().join("report");
        let ready = download(&destination);
        let scratch = &ready.stage.path;
        fs::rename(scratch.join(BODY), scratch.join(PARTIAL)).unwrap();
        assert!(ready.publish().is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn verification_keeps_bytes_private_and_only_releases_the_reviewed_inode() {
        fn send<T: Send>() {}
        send::<Staging>();
        send::<Verified>();
        let dir = workspace();
        let destination = dir.path().join("ফাইল 23% #1.pdf");
        let (stage, path) = staging(&destination);
        let data = vec![42; 2 * 65536 + 1];
        fs::write(&path, &data).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
        let input = File::open(&path).unwrap();
        for attr in [c"user.xdg.origin.url", c"user.xdg.referrer.url"] {
            set_attr(&input, attr, ADDRESS);
        }
        let size = data.len() as u64;
        let verified = stage
            .verify(size, Some(size), ADDRESS, &AtomicBool::new(false))
            .unwrap();
        assert!(!destination.exists());
        verified.publish().unwrap();
        assert_eq!(fs::read(&destination).unwrap(), data);
        let output = File::open(&destination).unwrap();
        let metadata = output.metadata().unwrap();
        assert!(same(&input.metadata().unwrap(), &metadata));
        assert_eq!(metadata.mode() & 0o7777, 0o600);
        assert_eq!(metadata.nlink(), 1);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        let mut bytes = [0u8; 256];
        // SAFETY: the live file, keys and buffer span both calls.
        let attr = |key: &std::ffi::CStr, out: &mut [u8]| unsafe {
            libc::fgetxattr(output.as_raw_fd(), key.as_ptr(), out.as_mut_ptr().cast(), out.len())
        };
        let n = attr(c"user.xdg.origin.url", &mut bytes);
        assert_eq!(&bytes[..usize::try_from(n).unwrap()], ORIGIN.as_bytes());
        assert_eq!(attr(c"user.xdg.referrer.url", &mut bytes), -1);
        assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ENODATA));
    }

    #[test]
    fn no_partial_file_on_cancellation_failed_verification_or_revocation() {
        let dir = workspace();
        let destination = dir.path().join("report");
        for (size, expected, origin) in [
            (6, None, ORIGIN),
            (5, Some(6), ORIGIN),
            (5, None, "file:///tmp/x"),
            (5, None, "https://127.0.0.1/"),
            (5, None, "https://123456.example.org/"),
            (5, None, "https://idp.example.org/"),
            (5, None, "https://example.org/download?client_id=sample"),
            (5, None, "https://example.org/download#%73tate=sample"),
        ] {
            let (stage, path) = staging(&destination);
            fs::write(&path, b"saved").unwrap();
            assert!(stage.verify(size, expected, origin, &AtomicBool::new(false)).is_err());
        }
        let (stage, path) = staging(&destination);
        fs::write(&path, b"saved").unwrap();
        assert!(
            matches!(stage.verify(5,None,ORIGIN,&AtomicBool::new(true)),Err(e) if e.kind()==ErrorKind::Interrupted)
        );
        let (stage, path) = staging(&destination);
        fs::write(path.with_extension("wkdownload"), b"partial").unwrap();
        drop(stage);
        let (stage, path) = staging(&destination);
        fs::write(&path, b"saved").unwrap();
        fs::write(path.with_extension("wkdownload"), b"partial").unwrap();
        assert!(stage.verify(5, Some(5), ORIGIN, &AtomicBool::new(false)).is_err());
        drop(download(&destination));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn failed_staging_never_claims_existing_entries_or_substituted_files() {
        let dir = workspace();
        let destination = dir.path().join("report");
        for name in [BODY, PARTIAL] {
            let mut stage = Staging::new(&destination).unwrap();
            let path = stage.path.join(name);
            fs::write(&path, b"unrelated").unwrap();
            assert!(stage.uri().is_err());
            assert!(stage.verify(9, Some(9), ORIGIN, &AtomicBool::new(false)).is_err());
            assert_eq!(fs::read(path).unwrap(), b"unrelated");
        }
        let ready = download(&destination);
        let path = ready.stage.path.join(BODY);
        fs::remove_file(&path).unwrap();
        fs::write(&path, b"replacement").unwrap();
        assert!(ready.publish().is_err());
        assert_eq!(fs::read(path).unwrap(), b"replacement");
        assert!(!destination.exists());
    }

    #[test]
    fn scratch_replacement_never_removes_another_folder() {
        let dir = workspace();
        let (stage, path) = staging(&dir.path().join("report"));
        fs::write(&path, b"partial").unwrap();
        let previous = dir.path().join("moved");
        fs::rename(&stage.path, &previous).unwrap();
        fs::create_dir(&stage.path).unwrap();
        fs::write(&path, b"unrelated").unwrap();
        assert!(stage.verify(7, None, ORIGIN, &AtomicBool::new(false)).is_err());
        assert_eq!(fs::read(path).unwrap(), b"unrelated");
        assert_eq!(fs::read_dir(previous).unwrap().count(), 0);
    }

    #[test]
    fn competing_output_and_links_cannot_overwrite_a_file() {
        let dir = workspace();
        let original = dir.path().join("source");
        fs::write(&original, b"original").unwrap();
        let destination = dir.path().join("new");
        let ready = download(&destination);
        fs::write(&destination, b"concurrent").unwrap();
        assert_eq!(ready.publish().unwrap_err().kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&destination).unwrap(), b"concurrent");
        assert!(Staging::new(&destination).is_err());
        let target = dir.path().join("new-link");
        let ready = download(&target);
        symlink(&original, &target).unwrap();
        assert!(ready.publish().is_err());
        assert!(target.is_symlink());
        let path = dir.path().join("unsafe");
        for hard in [true, false] {
            let (stage, source) = staging(&path);
            if hard {
                fs::hard_link(&original, &source).unwrap();
            } else {
                symlink(&original, &source).unwrap();
            }
            assert!(stage.verify(8, None, ORIGIN, &AtomicBool::new(false)).is_err());
        }
        assert_eq!(fs::read(&original).unwrap(), b"original");
        assert!(!path.exists());
    }

    #[test]
    fn changed_input_and_replaced_parent_cannot_redirect_publication() {
        let dir = workspace();
        let base = dir.path().join("downloads");
        fs::create_dir(&base).unwrap();
        let target = base.join("copy");
        let ready = download(&target);
        fs::write(ready.stage.path.join(BODY), b"changed").unwrap();
        assert!(ready.publish().is_err());
        let ready = download(&target);
        let moved = dir.path().join("moved");
        fs::rename(&base, &moved).unwrap();
        symlink(&moved, &base).unwrap();
        assert!(ready.publish().is_err());
        assert!(Staging::new(&target).is_err());
        assert_eq!(fs::read_dir(moved).unwrap().count(), 0);
    }
}
