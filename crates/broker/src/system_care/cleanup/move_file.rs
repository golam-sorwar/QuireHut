//! An exclusive same-volume rename preserves file identity, permissions and extended attributes.
//! There is deliberately no copy, replace or recursive-delete fallback.
use super::{changed, invalid, FfError, File, Identity, Locked, Path, Permit, Result, Target};
use std::{
    fs,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

// Restore remains possible if a project has appeared since the move. Preview
// and confirmation both need the stronger test for choosing a new copy.
pub(super) fn selectable(t: &Target) -> bool {
    // Moving a file out of iCloud Drive would take it from other devices too.
    if !user_file(t)
        || super::super::space::synced(&t.path())
        || t.leaf.to_ascii_lowercase().ends_with(".ts")
        || t.path().iter().any(|part| {
            let name = part.to_string_lossy().to_ascii_lowercase();
            super::super::duplicates::managed(part)
                || name.ends_with(".backupbundle")
                || name.ends_with(".sparsebundle")
                || name.starts_with("dropbox (")
                || matches!(name.as_str(), "backup" | "backups" | "backups.backupdb")
        })
    {
        return false;
    }
    let root = [std::env::home_dir(), Some(std::env::temp_dir())]
        .into_iter()
        .flatten()
        .filter_map(|dir| dir.canonicalize().ok())
        .filter(|dir| t.parent.path.starts_with(dir))
        .max_by_key(|dir| dir.components().count());
    let Some(root) = root else { return false };
    t.parent
        .path
        .ancestors()
        .take_while(|dir| dir.starts_with(&root))
        .all(|dir| {
            [
                ".git",
                ".hg",
                ".svn",
                "Cargo.toml",
                "package.json",
                "go.mod",
                "composer.json",
                "pyproject.toml",
                "pubspec.yaml",
            ]
            .iter()
            .all(|n| matches!(fs::symlink_metadata(dir.join(n)),Err(e) if e.kind()==std::io::ErrorKind::NotFound))
        })
}

pub(super) fn user_file(t: &Target) -> bool {
    let path = t.path();
    // Never accept a program, profile, system store or a hidden file as a document duplicate.
    let allowed = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| crate::history::CONTENT.contains(&ext.to_ascii_lowercase().as_str()));
    let roots = [std::env::home_dir(), Some(std::env::temp_dir())];
    allowed
        && roots
            .into_iter()
            .flatten()
            .filter_map(|p| p.canonicalize().ok())
            .any(|p| {
                path.strip_prefix(p).is_ok_and(|rel| {
                    rel.components().all(|c| {
                        let name = c.as_os_str().to_string_lossy().to_lowercase();
                        !name.starts_with('.')
                            && !name.ends_with(".app")
                            && !name.ends_with(".photoslibrary")
                            && !matches!(
                                name.as_str(),
                                "library"
                                    | "appdata"
                                    | "system-care"
                                    | "node_modules"
                                    | "windows"
                                    | "program files"
                                    | "onedrive"
                                    | "dropbox"
                                    | "icloud drive"
                            )
                    })
                })
            })
}

#[cfg(unix)]
pub(super) fn owned_single(_: &File, m: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid has no arguments or preconditions.
    m.nlink() == 1 && m.mode() & 0o7111 == 0 && m.uid() == unsafe { libc::geteuid() }
}
#[cfg(windows)]
pub(super) fn owned_single(f: &File, m: &fs::Metadata) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the live file handle and the writable information buffer outlive the call.
    let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) };
    ok != 0 && info.nNumberOfLinks == 1 && !m.permissions().readonly()
}

#[cfg(unix)]
pub(super) fn directory(root: &ff_export::transfer::Root) -> Result<File> {
    use std::{
        os::fd::{AsRawFd, FromRawFd},
        os::unix::fs::{MetadataExt, OpenOptionsExt},
        path::Component,
    };
    root.check()?;
    if !root.path.is_absolute() {
        return Err(invalid());
    }
    let mut handle = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open("/")?;
    for c in root.path.components() {
        if c == Component::RootDir {
            continue;
        }
        let Component::Normal(name) = c else {
            return Err(invalid());
        };
        let name = std::ffi::CString::new(name.as_encoded_bytes()).map_err(|_| invalid())?;
        // SAFETY: each step uses an open parent descriptor and a single terminated component.
        let fd = unsafe {
            libc::openat(
                handle.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(changed());
        }
        // SAFETY: openat returned a new descriptor owned solely by this File.
        handle = unsafe { File::from_raw_fd(fd) };
    }
    let m = handle.metadata()?;
    let at = fs::symlink_metadata(&root.path)?;
    root.check()?;
    if (m.dev(), m.ino()) != (at.dev(), at.ino()) {
        return Err(changed());
    }
    Ok(handle)
}

/// Lets a test hold this process still at one exact step, to kill it there. `QH_CARE_HALT` names the step and
/// how often it is passed first.
#[cfg(test)]
pub(super) fn pass(step: &str) {
    static PASSED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let Some(wanted) = std::env::var_os("QH_CARE_HALT") else {
        return;
    };
    let wanted = wanted.to_str().unwrap();
    let (name, count) = wanted.split_once(':').unwrap_or((wanted, "0"));
    if name == step && PASSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == count.parse::<usize>().unwrap() {
        fs::write(std::env::var_os("QH_CARE_HALTED").unwrap(), step).unwrap();
        loop {
            std::thread::park();
        }
    }
}

#[cfg(test)]
thread_local! {
    static DIR_SYNCS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(super) fn dir_sync_count() -> usize {
    DIR_SYNCS.with(std::cell::Cell::get)
}

#[cfg(unix)]
fn exclusive(from: &Target, to: &Target) -> Result<()> {
    use std::{ffi::CString, os::fd::AsRawFd};
    let source = directory(&from.parent)?;
    let dest = directory(&to.parent)?;
    let a = CString::new(from.leaf.as_bytes()).map_err(|_| invalid())?;
    let b = CString::new(to.leaf.as_bytes()).map_err(|_| invalid())?;
    // SAFETY: both verified directories stay open and both names are single terminated components.
    #[cfg(target_os = "macos")]
    let status = unsafe {
        libc::renameatx_np(
            source.as_raw_fd(),
            a.as_ptr(),
            dest.as_raw_fd(),
            b.as_ptr(),
            libc::RENAME_EXCL,
        )
    };
    #[cfg(target_os = "linux")]
    let status = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            source.as_raw_fd(),
            a.as_ptr(),
            dest.as_raw_fd(),
            b.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if status != 0 {
        return Err(changed());
    }
    Ok(())
}

#[cfg(windows)]
fn exclusive(from: &Target, to: &Target) -> Result<()> {
    use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let dir = |path: &Path| {
        fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    };
    let (_source, _dest) = (dir(&from.parent.path)?, dir(&to.parent.path)?);
    from.parent.check()?;
    to.parent.check()?;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (a, b) = (wide(&from.path()), wide(&to.path()));
    // SAFETY: both allocated, terminated buffers outlive the call. No replace or copy flags.
    // The batch journal is already synced before moves begin; callers sync directories once at the end.
    if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 0) } == 0 {
        return Err(changed());
    }
    Ok(())
}

pub(super) fn leaf_safe(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':', '\0']) && !matches!(name, "." | "..")
}
fn plain(t: &Target) -> bool {
    leaf_safe(&t.leaf)
        && t.parent.path.is_absolute()
        && t.parent.path.canonicalize().ok().as_ref() == Some(&t.parent.path)
}

pub(super) fn move_one(from: &Target, to: &Target) -> Result<()> {
    if !plain(from) || !plain(to) || from.identity != to.identity {
        return Err(invalid());
    }
    let source = Locked::exclusive(from.open()?).ok_or_else(changed)?;
    to.parent.check()?;
    if !matches!(fs::symlink_metadata(to.path()),Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
        return Err(changed());
    }
    from.identity.check(&from.path())?;
    exclusive(from, to)?;
    #[cfg(test)]
    pass("moved");
    if to.open().is_err() || Identity::of_file(&source)? != from.identity {
        // A different object may now own the name. Preserve it for review without another rename.
        return Err(changed());
    }
    Ok(())
}

/// Move a verified folder atomically as one unit without overwriting. Its contents are never opened,
/// so links inside it stay links.
pub(super) fn move_dir(from: &Target, to: &Target) -> Result<()> {
    if !plain(from) || !plain(to) || from.identity != to.identity {
        return Err(invalid());
    }
    from.open_dir()?;
    to.parent.check()?;
    if !matches!(fs::symlink_metadata(to.path()), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        return Err(changed());
    }
    exclusive(from, to)?;
    // The number of the folder itself proves that this folder arrived, whatever it holds.
    to.open_dir()
}

fn relocate(from: &Target, to: &Target, folder: bool) -> Result<()> {
    if folder {
        move_dir(from, to)
    } else {
        move_one(from, to)
    }
}

/// Finder leaves a note about the view in every folder it shows. It holds nothing of the cache.
pub(super) fn drop_view_note(dir: &Path) {
    let note = dir.join(super::VIEW_NOTE);
    if fs::symlink_metadata(&note).is_ok_and(|m| super::ordinary(&m) && m.is_file()) {
        let _ = fs::remove_file(note);
    }
}

/// Pin the exact files before verifying the address table. A later directory listing
/// must never authorise an extra file, even one with a plausible cache name.
pub(super) fn block_files(held: &Target, stop: &AtomicBool) -> Result<Vec<Target>> {
    if !plain(held) || !super::valid_id(&held.leaf) || held.identity.file_key().is_none() {
        return Err(invalid());
    }
    held.open_block()?;
    let dir = held.path();
    let mut files = Vec::new();
    let mut index = None;
    for entry in fs::read_dir(&dir)? {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        let entry = entry?;
        let name = entry.file_name().into_string().map_err(|_| changed())?;
        if !super::catalog::block_name(&name) || files.len() >= 50_000 {
            return Err(changed());
        }
        let file = Target::new(&entry.path())?;
        if name != "index" {
            files.push(file);
        } else if index.replace(file).is_some() {
            return Err(changed());
        }
    }
    let index = index.ok_or_else(changed)?;
    if index.identity != held.identity
        || super::catalog::blockfile_cache(&dir, stop).ok_or_else(changed)? != held.size()
    {
        return Err(changed());
    }
    files.push(index);
    Ok(files)
}

/// Keep the identifying index until last. An interrupted, incomplete set whose
/// address table can no longer be verified stays in Recovery for manual review.
pub(super) fn discard_block_dir(
    held: &Target,
    files: &[Target],
    grant: Permit<'_>,
    running: impl Fn() -> bool,
) -> Result<()> {
    held.open_block()?;
    let dir = held.path();
    let mut entries = fs::read_dir(&dir)?;
    for file in files {
        if !running() {
            return Err(FfError::Cancelled);
        }
        entries.next().ok_or_else(changed)??;
        file.identity.check(&file.path())?;
    }
    if entries.next().is_some() {
        return Err(changed());
    }
    drop(entries);
    for (at, file) in files.iter().enumerate() {
        // Only a stop before the first unlink leaves a known complete cache.
        if !running() {
            return Err(if at == 0 { FfError::Cancelled } else { changed() });
        }
        grant
            .run(|| remove_verified(file))
            .map_err(|e| if at == 0 { e } else { changed() })?;
    }
    fs::remove_dir(&dir)?;
    if !matches!(fs::symlink_metadata(&dir), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        return Err(changed());
    }
    Ok(())
}

fn pending(held: &Target) -> Target {
    Target {
        leaf: format!("pending-{}", held.leaf),
        ..held.clone()
    }
}

/// A stopped discard can only be rolled back. It never authorises another deletion.
pub(super) fn reconcile(held: &Target) -> Result<()> {
    if cfg!(windows) || !super::valid_id(&held.leaf) {
        return Ok(());
    }
    let isolated = pending(held);
    held.parent.check()?;
    match fs::symlink_metadata(isolated.path()) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
        Ok(_) => {
            move_one(&isolated, held)?;
            let _ = sync(&held.parent.path);
            Ok(())
        }
    }
}

/// Roll back a held copy, leftover or project file if a crash stopped Trash staging.
pub(super) fn reconcile_staged_trash(held: &Target, original_leaf: &str) -> Result<()> {
    if !leaf_safe(&held.leaf) || !leaf_safe(original_leaf) {
        return Ok(());
    }
    held.parent.check()?;
    let stage_dir = held.parent.path.join(format!("trash-{}", held.leaf));
    match fs::symlink_metadata(&stage_dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
        Ok(m) if !super::ordinary(&m) || !m.is_dir() => return Err(changed()),
        Ok(_) => {}
    }
    let stage_root = ff_export::transfer::Root::new(&stage_dir)?;
    let staged = held.placed(&stage_root, original_leaf.to_owned());
    if let Ok(m) = fs::symlink_metadata(staged.path()) {
        if m.is_dir() {
            move_dir(&staged, held)?;
        } else {
            move_one(&staged, held)?;
        }
    }
    let _ = fs::remove_dir(&stage_dir);
    Ok(())
}

#[cfg(test)]
thread_local! {
    static TEST_TRASHED: std::cell::RefCell<Vec<std::path::PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
    #[cfg(target_os = "linux")]
    static TEST_TRASH_ROOT: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(super) fn take_test_trashed() -> Vec<std::path::PathBuf> {
    TEST_TRASHED.with(|list| std::mem::take(&mut *list.borrow_mut()))
}

#[cfg(all(test, not(target_os = "linux")))]
thread_local! {
    static TRASH_ORIGINS: std::cell::RefCell<Vec<std::path::PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(all(test, not(target_os = "linux")))]
pub(super) fn take_trash_origins() -> Vec<std::path::PathBuf> {
    TRASH_ORIGINS.with(|list| std::mem::take(&mut *list.borrow_mut()))
}

#[cfg(all(test, target_os = "linux"))]
pub(super) fn set_test_trash_root(root: Option<std::path::PathBuf>) {
    TEST_TRASH_ROOT.with(|slot| *slot.borrow_mut() = root);
}

/// Where an item waits while the system moves it to the Trash.
#[cfg(any(target_os = "macos", windows))]
struct Staged {
    at: Target,
    folder: bool,
    holder: Option<ff_export::transfer::Root>,
}

#[cfg(any(target_os = "macos", windows))]
impl Staged {
    /// The Trash remembers where an item came from. Return it there first, so that
    /// Put Back or Restore works. If that place is taken or gone, use a private folder.
    fn new(held: &Target, original: &Target, folder: bool) -> Result<Self> {
        if held.path() == original.path() {
            return Ok(Self {
                at: held.clone(),
                folder,
                holder: None,
            });
        }
        if original.identity == held.identity && relocate(held, original, folder).is_ok() {
            return Ok(Self {
                at: original.clone(),
                folder,
                holder: None,
            });
        }
        let holder = super::new_directory(&held.parent.path.join(format!("trash-{}", held.leaf)))?;
        let at = held.placed(&holder, original.leaf.clone());
        if let Err(err) = relocate(held, &at, folder) {
            let _ = fs::remove_dir(&holder.path);
            return Err(err);
        }
        Ok(Self {
            at,
            folder,
            holder: Some(holder),
        })
    }

    fn check(&self) -> Result<()> {
        if self.folder {
            self.at.open_dir()
        } else {
            self.at.open().map(drop)
        }
    }

    fn clear(&self) {
        #[cfg(test)]
        TRASH_ORIGINS.with(|list| list.borrow_mut().push(self.at.path()));
        if let Some(holder) = &self.holder {
            let _ = fs::remove_dir(&holder.path);
        }
    }

    fn undo(&self, held: &Target) {
        if self.at.path() != held.path() {
            let _ = relocate(&self.at, held, self.folder);
        }
        self.clear();
    }
}

/// Move an item from its own place to the operating system's Trash, without a stop in Recovery.
/// The caller has just checked that it still is the item the person saw.
pub(super) fn trash_in_place(item: &Target) -> Result<()> {
    if !plain(item) || !leaf_safe(&item.leaf) || item.identity.file_key().is_none() {
        return Err(invalid());
    }
    let folder = item.dir.is_some();
    if folder {
        item.open_dir()?;
    } else {
        drop(item.open()?);
    }
    trash_verified(item, item, folder)
}

/// Move a verified held file from Recovery to the operating system's Trash.
/// Never falls back to permanent deletion.
pub(super) fn trash(held: &Target, original: &Target) -> Result<()> {
    if !plain(held) || !leaf_safe(&original.leaf) || held.identity.file_key().is_none() {
        return Err(invalid());
    }
    drop(held.open()?);
    trash_verified(held, original, false)
}

/// The same for a verified folder, moved as one unit. A browser cache must still have its layout.
pub(super) fn trash_dir(held: &Target, original: &Target, block: bool, stop: &AtomicBool) -> Result<()> {
    if !plain(held) || !leaf_safe(&original.leaf) || held.identity.file_key().is_none() {
        return Err(invalid());
    }
    if block {
        held.open_block()?;
        drop_view_note(&held.path());
        if super::catalog::blockfile_cache(&held.path(), stop).is_none() {
            return Err(changed());
        }
    } else {
        held.open_dir()?;
    }
    if stop.load(Relaxed) {
        return Err(FfError::Cancelled);
    }
    trash_verified(held, original, true)
}

#[cfg(target_os = "macos")]
fn trash_verified(held: &Target, original: &Target, folder: bool) -> Result<()> {
    use objc2::rc::autoreleasepool;
    use objc2_foundation::{NSFileManager, NSURL};

    let staged = Staged::new(held, original, folder)?;
    let path = staged.at.path();
    let result: Result<Option<std::path::PathBuf>> = autoreleasepool(|_| {
        let url = if folder {
            NSURL::from_directory_path(&path)
        } else {
            NSURL::from_file_path(&path)
        }
        .ok_or_else(changed)?;
        // A file reference keeps naming the checked object, even if its name is reused.
        let reference = url
            .fileReferenceURL()
            .filter(|r| r.isFileReferenceURL())
            .ok_or_else(changed)?;
        staged.check()?;
        if reference.filePathURL().and_then(|u| u.to_file_path()).as_deref() != Some(path.as_path()) {
            return Err(changed());
        }
        let mut resulting = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&reference, Some(&mut resulting))
            .map_err(|_| changed())?;
        Ok(resulting.and_then(|u| u.to_file_path()))
    });
    match result {
        Ok(_dest) => {
            #[cfg(test)]
            if let Some(path) = _dest {
                TEST_TRASHED.with(|list| list.borrow_mut().push(path));
            }
            staged.clear();
            Ok(())
        }
        Err(err) => {
            staged.undo(held);
            Err(err)
        }
    }
}

/// Local time in the form the Trash specification asks for. Some desktops empty old
/// items by themselves, so a made-up date could remove an item the same day.
#[cfg(target_os = "linux")]
fn deletion_date() -> Result<String> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| changed())?
        .as_secs() as libc::time_t;
    let mut tm = std::mem::MaybeUninit::<libc::tm>::zeroed();
    // SAFETY: both pointers refer to local values live for the call.
    if unsafe { libc::localtime_r(&secs, tm.as_mut_ptr()) }.is_null() {
        return Err(changed());
    }
    // SAFETY: localtime_r returned non-null and initialised tm.
    let tm = unsafe { tm.assume_init() };
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    ))
}

#[cfg(target_os = "linux")]
fn trash_root() -> Result<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(path) = TEST_TRASH_ROOT.with(|slot| slot.borrow().clone()) {
        return Ok(path);
    }
    let home = super::catalog::home()?;
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    if !data.starts_with(&home) {
        return Err(changed());
    }
    Ok(data.join("Trash"))
}

#[cfg(target_os = "linux")]
fn trash_verified(held: &Target, original: &Target, folder: bool) -> Result<()> {
    use std::{
        io::Write,
        os::unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        },
    };

    let ensure_dir = |dir: &Path| -> Result<ff_export::transfer::Root> {
        if matches!(fs::symlink_metadata(dir), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            if let Some(parent) = dir.parent() {
                if !super::catalog::local(parent) {
                    return Err(changed());
                }
            }
            fs::DirBuilder::new().mode(0o700).create(dir)?;
        }
        let m = fs::symlink_metadata(dir)?;
        // SAFETY: geteuid has no arguments or preconditions.
        if !super::ordinary(&m) || !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o022 != 0 {
            return Err(changed());
        }
        ff_export::transfer::Root::new(dir)
    };
    let root = ensure_dir(&trash_root()?)?;
    let files_root = ensure_dir(&root.path.join("files"))?;
    let info_root = ensure_dir(&root.path.join("info"))?;
    // Require the same filesystem so the move stays atomic without copy/delete fallback.
    if fs::symlink_metadata(&files_root.path)?.dev() != fs::symlink_metadata(&held.parent.path)?.dev() {
        return Err(changed());
    }

    let encoded_path = {
        let mut out = String::new();
        for &b in original.path().as_os_str().as_bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
                out.push(char::from(b));
            } else {
                use std::fmt::Write as _;
                let _ = write!(out, "%{b:02X}");
            }
        }
        out
    };
    let info_body = format!("[Trash Info]\nPath={encoded_path}\nDeletionDate={}\n", deletion_date()?);

    let (stem, ext) = match original.leaf.rsplit_once('.') {
        Some((s, e)) if !folder && !s.is_empty() && !e.is_empty() => (s, Some(e)),
        _ => (original.leaf.as_str(), None),
    };
    let mut chosen = None;
    for attempt in 0..100u32 {
        let candidate = if attempt == 0 {
            original.leaf.clone()
        } else if let Some(ext) = ext {
            format!("{stem} ({attempt}).{ext}")
        } else {
            format!("{stem} ({attempt})")
        };
        let info_path = info_root.path.join(format!("{candidate}.trashinfo"));
        let file_path = files_root.path.join(&candidate);
        if !matches!(fs::symlink_metadata(&file_path), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            continue;
        }
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&info_path)
        {
            Ok(mut f) => {
                if f.write_all(info_body.as_bytes()).is_err() || f.sync_all().is_err() {
                    let _ = fs::remove_file(&info_path);
                    return Err(changed());
                }
                chosen = Some((candidate, info_path));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(changed()),
        }
    }
    let Some((candidate, info_path)) = chosen else {
        return Err(changed());
    };
    let dest = held.placed(&files_root, candidate);
    if let Err(err) = relocate(held, &dest, folder) {
        // Keep the record if the item did arrive. Without it the Trash could not say where it came from.
        if matches!(fs::symlink_metadata(dest.path()), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            let _ = fs::remove_file(&info_path);
        }
        return Err(err);
    }
    #[cfg(test)]
    TEST_TRASHED.with(|list| list.borrow_mut().push(dest.path()));
    let _ = sync(&info_root.path);
    Ok(())
}

#[cfg(windows)]
mod recycle {
    use windows::{
        core::{Ref, Result, HRESULT, PCWSTR},
        Win32::{
            Foundation::E_ABORT,
            UI::Shell::{
                IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, TSF_DELETE_RECYCLE_IF_POSSIBLE,
            },
        },
    };

    /// Windows leaves out the recycle flag when it is about to delete an item for good,
    /// for example because the bin is off or the item is too large. Stop it then.
    #[windows_core::implement(IFileOperationProgressSink)]
    pub(super) struct Only;

    impl IFileOperationProgressSink_Impl for Only_Impl {
        fn StartOperations(&self) -> Result<()> {
            Ok(())
        }
        fn FinishOperations(&self, _: HRESULT) -> Result<()> {
            Ok(())
        }
        fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
            Ok(())
        }
        fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
                return Err(E_ABORT.into());
            }
            Ok(())
        }
        fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostNewItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: &PCWSTR,
            _: u32,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> Result<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> Result<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> Result<()> {
            Ok(())
        }
    }
}

#[cfg(windows)]
fn trash_verified(held: &Target, original: &Target, folder: bool) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::{
            System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED},
            UI::Shell::{
                FileOperation, IFileOperation, IFileOperationProgressSink, IShellItem, SHCreateItemFromParsingName,
                FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_NO_CONNECTED_ELEMENTS,
                FOF_SILENT,
            },
        },
    };

    let staged = Staged::new(held, original, folder)?;
    let path = staged.at.path();
    let plain_path = path
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| path.clone());
    if !super::super::apps::fixed_drive(&plain_path) || staged.check().is_err() {
        staged.undo(held);
        return Err(changed());
    }
    let wide: Vec<u16> = plain_path.as_os_str().encode_wide().chain([0]).collect();
    // Run IFileOperation on a dedicated STA thread so COM apartment mode never conflicts.
    let result = std::thread::spawn(move || -> Result<()> {
        // SAFETY: STA apartment initialized and uninitialized on this dedicated thread.
        unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                return Err(changed());
            }
            struct Guard;
            impl Drop for Guard {
                fn drop(&mut self) {
                    // SAFETY: balances the matching successful CoInitializeEx on this thread.
                    unsafe { CoUninitialize() };
                }
            }
            let _guard = Guard;
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(|_| changed())?;
            op.SetOperationFlags(
                FOF_ALLOWUNDO
                    | FOF_SILENT
                    | FOF_NOCONFIRMATION
                    | FOF_NOERRORUI
                    | FOF_NO_CONNECTED_ELEMENTS
                    | FOFX_RECYCLEONDELETE,
            )
            .map_err(|_| changed())?;
            let item: IShellItem =
                SHCreateItemFromParsingName(PCWSTR::from_raw(wide.as_ptr()), None).map_err(|_| changed())?;
            let sink: IFileOperationProgressSink = recycle::Only.into();
            op.DeleteItem(&item, &sink).map_err(|_| changed())?;
            op.PerformOperations().map_err(|_| changed())?;
            if op.GetAnyOperationsAborted().map_err(|_| changed())?.as_bool() {
                return Err(changed());
            }
            Ok(())
        }
    })
    .join()
    .unwrap_or_else(|_| Err(changed()));

    if result.is_ok() && matches!(fs::symlink_metadata(&path), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        staged.clear();
        Ok(())
    } else {
        staged.undo(held);
        Err(changed())
    }
}

pub(super) fn discard(held: &Target) -> Result<()> {
    if !plain(held) || !super::valid_id(&held.leaf) || held.identity.file_key().is_none() {
        return Err(invalid());
    }
    remove_verified(held)?;
    if !matches!(fs::symlink_metadata(held.path()),Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
        return Err(changed());
    }
    Ok(())
}

#[cfg(unix)]
fn remove_verified(held: &Target) -> Result<()> {
    use std::{os::fd::AsRawFd, os::unix::fs::MetadataExt};
    let original = Locked::exclusive(held.open()?).ok_or_else(changed)?;
    let isolated = pending(held);
    let name = std::ffi::CString::new(isolated.leaf.as_bytes()).map_err(|_| invalid())?;
    held.identity.check(&held.path())?;
    exclusive(held, &isolated)?;
    #[cfg(test)]
    pass("isolated");

    // Verify the new name through the same directory descriptor used for unlink.
    let parent = directory(&held.parent)?;
    let (dir, file) = super::open_inside(&held.parent.path, Path::new(&isolated.leaf))?;
    let verified = parent.metadata()?;
    let actual = dir.metadata()?;
    let meta = file.metadata()?;
    if (verified.dev(), verified.ino()) != (actual.dev(), actual.ino())
        || !meta.is_file()
        || !super::ordinary(&meta)
        || !owned_single(&file, &meta)
        || Identity::of_file(&original)? != held.identity
        || Identity::of_file(&file)? != held.identity
    {
        return Err(changed());
    }
    // SAFETY: the directory is open and the private name is a single terminated component.
    if unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) } != 0 || original.metadata()?.nlink() != 0 {
        return Err(changed());
    }
    dir.sync_all()?;
    Ok(())
}

#[cfg(windows)]
fn remove_verified(held: &Target) -> Result<()> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FileDispositionInfo, SetFileInformationByHandle, DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_NO_RECALL,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_SHARE_NONE,
    };
    held.parent.check()?;
    let file = fs::OpenOptions::new()
        .read(true)
        .access_mode(FILE_GENERIC_READ | DELETE)
        .share_mode(FILE_SHARE_NONE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL)
        .open(held.path())?;
    held.parent.check()?;
    let meta = file.metadata()?;
    if !meta.is_file()
        || !super::ordinary(&meta)
        || !owned_single(&file, &meta)
        || Identity::of_file(&file)? != held.identity
    {
        return Err(changed());
    }
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    // SAFETY: the exclusive verified handle and the matching disposition structure are live for the call.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            std::ptr::from_ref(&disposition).cast(),
            std::mem::size_of_val(&disposition) as u32,
        )
    };
    if ok == 0 {
        return Err(changed());
    }
    Ok(())
}

pub(super) fn sync(_path: &Path) -> Result<()> {
    #[cfg(test)]
    DIR_SYNCS.with(|c| c.set(c.get() + 1));
    #[cfg(unix)]
    File::open(_path)?.sync_all()?;
    Ok(())
}
