//! An exclusive same-volume rename preserves file identity, permissions and extended attributes.
//! There is deliberately no copy, replace or recursive-delete fallback.
use super::{changed, invalid, File, Identity, Locked, Path, Result, Target};
use std::fs;

// Restore remains possible if a project has appeared since the move. Preview
// and confirmation both need the stronger test for choosing a new copy.
pub(super) fn selectable(t: &Target) -> bool {
    if !user_file(t)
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
    if to.open().is_err() || Identity::of_file(&source)? != from.identity {
        // A different object may now own the name. Preserve it for review without another rename.
        return Err(changed());
    }
    Ok(())
}

/// Move a verified cache folder atomically as one unit without overwriting.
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
    let moved = to.path();
    if !fs::symlink_metadata(&moved).is_ok_and(|m| super::ordinary(&m) && m.is_dir())
        || from.identity.check(&moved.join("index")).is_err()
    {
        return Err(changed());
    }
    Ok(())
}

/// Remove a verified Chromium block-file cache folder from Recovery file by file.
/// Never falls back to blind recursive removal.
pub(super) fn discard_block_dir(held: &Target) -> Result<()> {
    if !plain(held) || !super::valid_id(&held.leaf) || held.identity.file_key().is_none() {
        return Err(invalid());
    }
    held.open_dir()?;
    let dir = held.path();
    if super::catalog::blockfile_cache(&dir).is_none() {
        return Err(changed());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        files.push(Target::new(&entry.path())?);
    }
    for file in &files {
        remove_verified(file)?;
    }
    fs::remove_dir(&dir)?;
    if !matches!(fs::symlink_metadata(&dir), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        return Err(changed());
    }
    Ok(())
}

/// Move a verified Chromium block-file leftover folder from Recovery to the system Trash.
pub(super) fn trash_block_dir(held: &Target, original: &Target) -> Result<()> {
    if !plain(held) || !leaf_safe(&original.leaf) || held.identity.file_key().is_none() {
        return Err(invalid());
    }
    held.open_dir()?;
    if super::catalog::blockfile_cache(&held.path()).is_none() {
        return Err(changed());
    }
    trash_dir_verified(held, original)?;
    if !matches!(fs::symlink_metadata(held.path()), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        return Err(changed());
    }
    Ok(())
}

/// Move a verified held project build folder from Recovery to the system Trash as one unit.
pub(super) fn trash_any_dir(held: &Target, original: &Target) -> Result<()> {
    if !plain(held) || !leaf_safe(&original.leaf) || held.identity.file_key().is_none() {
        return Err(invalid());
    }
    held.open_dir()?;
    trash_dir_verified(held, original)?;
    if !matches!(fs::symlink_metadata(held.path()), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        return Err(changed());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn trash_dir_verified(held: &Target, original: &Target) -> Result<()> {
    use objc2::rc::autoreleasepool;
    use objc2_foundation::{NSFileManager, NSURL};

    let stage_path = held.parent.path.join(format!("trash-{}", held.leaf));
    let stage_root = super::new_directory(&stage_path)?;
    let staged = Target {
        parent: stage_root.clone(),
        leaf: original.leaf.clone(),
        identity: held.identity.clone(),
        dir: None,
        bytes: held.bytes,
    };
    if let Err(err) = move_dir(held, &staged) {
        let _ = fs::remove_dir(&stage_root.path);
        return Err(err);
    }
    let staged_path = staged.path();
    let result: Result<Option<std::path::PathBuf>> = autoreleasepool(|_| {
        let url = NSURL::from_directory_path(&staged_path).ok_or_else(changed)?;
        if url.to_file_path().as_deref() != Some(staged_path.as_path()) {
            return Err(changed());
        }
        let reference = url
            .fileReferenceURL()
            .filter(|r| r.isFileReferenceURL())
            .ok_or_else(changed)?;
        staged.identity.check(&staged_path.join("index"))?;
        let mut resulting = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&reference, Some(&mut resulting))
            .map_err(|_| changed())?;
        Ok(resulting.and_then(|u| u.to_file_path()))
    });
    match result {
        Ok(dest) => {
            #[cfg(test)]
            if let Some(path) = dest {
                TEST_TRASHED.with(|list| list.borrow_mut().push(path));
            }
            let _ = dest;
            let _ = fs::remove_dir(&stage_root.path);
            Ok(())
        }
        Err(err) => {
            let _ = move_dir(&staged, held);
            let _ = fs::remove_dir(&stage_root.path);
            Err(err)
        }
    }
}

#[cfg(target_os = "linux")]
fn trash_dir_verified(held: &Target, original: &Target) -> Result<()> {
    use std::{
        io::Write,
        os::unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        },
        path::PathBuf,
    };

    let trash_root = {
        #[cfg(test)]
        let custom = TEST_TRASH_ROOT.with(|slot| slot.borrow().clone());
        #[cfg(not(test))]
        let custom: Option<PathBuf> = None;
        match custom {
            Some(path) => path,
            None => {
                let home = super::catalog::home()?;
                let data = std::env::var_os("XDG_DATA_HOME")
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join(".local/share"));
                if !data.starts_with(&home) {
                    return Err(changed());
                }
                data.join("Trash")
            }
        }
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
    let root = ensure_dir(&trash_root)?;
    let files_root = ensure_dir(&root.path.join("files"))?;
    let info_root = ensure_dir(&root.path.join("info"))?;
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
    let info_body = format!("[Trash Info]\nPath={encoded_path}\nDeletionDate=1970-01-01T00:00:00\n");
    let mut chosen = None;
    for attempt in 0..100u32 {
        let candidate = if attempt == 0 {
            original.leaf.clone()
        } else {
            format!("{} ({attempt})", original.leaf)
        };
        if !leaf_safe(&candidate) {
            return Err(invalid());
        }
        let info_path = info_root.path.join(format!("{candidate}.trashinfo"));
        if !matches!(fs::symlink_metadata(files_root.path.join(&candidate)), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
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
    let dest = Target {
        parent: files_root,
        leaf: candidate,
        identity: held.identity.clone(),
        dir: None,
        bytes: held.bytes,
    };
    if let Err(err) = move_dir(held, &dest) {
        let _ = fs::remove_file(&info_path);
        return Err(err);
    }
    #[cfg(test)]
    TEST_TRASHED.with(|list| list.borrow_mut().push(dest.path()));
    let _ = sync(&info_root.path);
    Ok(())
}

#[cfg(windows)]
fn trash_dir_verified(held: &Target, original: &Target) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::{
            System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED},
            UI::Shell::{
                FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName, FOFX_RECYCLEONDELETE,
                FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_NO_CONNECTED_ELEMENTS, FOF_SILENT,
            },
        },
    };
    let stage_path = held.parent.path.join(format!("trash-{}", held.leaf));
    let stage_root = super::new_directory(&stage_path)?;
    let staged = Target {
        parent: stage_root.clone(),
        leaf: original.leaf.clone(),
        identity: held.identity.clone(),
        dir: None,
        bytes: held.bytes,
    };
    if let Err(err) = move_dir(held, &staged) {
        let _ = fs::remove_dir(&stage_root.path);
        return Err(err);
    }
    let staged_path = staged.path();
    let plain_path = staged_path
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| staged_path.clone());
    if !super::super::apps::fixed_drive(&plain_path) || staged.identity.check(&plain_path.join("index")).is_err() {
        let _ = move_dir(&staged, held);
        let _ = fs::remove_dir(&stage_root.path);
        return Err(changed());
    }
    let wide: Vec<u16> = plain_path.as_os_str().encode_wide().chain([0]).collect();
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
            op.DeleteItem(&item, None).map_err(|_| changed())?;
            op.PerformOperations().map_err(|_| changed())?;
            if op.GetAnyOperationsAborted().map_err(|_| changed())?.as_bool() {
                return Err(changed());
            }
            Ok(())
        }
    })
    .join()
    .map_err(|_| changed())?;

    if result.is_ok()
        && matches!(fs::symlink_metadata(&staged_path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    {
        let _ = fs::remove_dir(&stage_root.path);
        Ok(())
    } else {
        let _ = move_dir(&staged, held);
        let _ = fs::remove_dir(&stage_root.path);
        Err(changed())
    }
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
    let staged = Target {
        parent: stage_root,
        leaf: original_leaf.to_owned(),
        identity: held.identity.clone(),
        dir: None,
        bytes: held.bytes,
    };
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

#[cfg(all(test, target_os = "linux"))]
pub(super) fn set_test_trash_root(root: Option<std::path::PathBuf>) {
    TEST_TRASH_ROOT.with(|slot| *slot.borrow_mut() = root);
}

#[cfg(any(target_os = "macos", windows))]
fn stage_for_trash(held: &Target, original_leaf: &str) -> Result<(ff_export::transfer::Root, Target)> {
    let stage_path = held.parent.path.join(format!("trash-{}", held.leaf));
    let stage_root = super::new_directory(&stage_path)?;
    let staged = Target {
        parent: stage_root.clone(),
        leaf: original_leaf.to_owned(),
        identity: held.identity.clone(),
        dir: None,
        bytes: held.bytes,
    };
    if let Err(err) = move_one(held, &staged) {
        let _ = fs::remove_dir(&stage_root.path);
        return Err(err);
    }
    Ok((stage_root, staged))
}

#[cfg(any(target_os = "macos", windows))]
fn unstage_trash(stage_root: &ff_export::transfer::Root, staged: &Target, held: &Target) {
    let _ = move_one(staged, held);
    let _ = fs::remove_dir(&stage_root.path);
}

/// Move a verified local file or folder directly to the operating system's Trash.
/// Never falls back to permanent deletion.
pub(crate) fn trash_direct(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path).map_err(|_| changed())?;
    if !super::ordinary(&meta) {
        return Err(changed());
    }
    let real = path.canonicalize().map_err(|_| changed())?;
    if real != path {
        return Err(changed());
    }
    #[cfg(target_os = "macos")]
    {
        use objc2::rc::autoreleasepool;
        use objc2_foundation::{NSFileManager, NSURL};
        autoreleasepool(|_| {
            let url = NSURL::from_file_path(&real).ok_or_else(changed)?;
            if url.to_file_path().as_deref() != Some(real.as_path()) {
                return Err(changed());
            }
            let reference = url
                .fileReferenceURL()
                .filter(|r| r.isFileReferenceURL())
                .ok_or_else(changed)?;
            let mut resulting = None;
            NSFileManager::defaultManager()
                .trashItemAtURL_resultingItemURL_error(&reference, Some(&mut resulting))
                .map_err(|_| changed())?;
            #[cfg(test)]
            if let Some(dest) = resulting.and_then(|u| u.to_file_path()) {
                TEST_TRASHED.with(|list| list.borrow_mut().push(dest));
            }
            Ok(())
        })
    }
    #[cfg(target_os = "linux")]
    {
        use std::{
            io::Write,
            os::unix::{
                ffi::OsStrExt,
                fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
            },
            path::PathBuf,
        };
        let parent = real.parent().ok_or_else(invalid)?;
        let leaf = real
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(invalid)?
            .to_string();
        if !leaf_safe(&leaf) {
            return Err(invalid());
        }
        let trash_root = {
            #[cfg(test)]
            let custom = TEST_TRASH_ROOT.with(|slot| slot.borrow().clone());
            #[cfg(not(test))]
            let custom: Option<PathBuf> = None;
            match custom {
                Some(p) => p,
                None => {
                    let home = super::catalog::home()?;
                    let data = std::env::var_os("XDG_DATA_HOME")
                        .filter(|p| !p.is_empty())
                        .map(PathBuf::from)
                        .unwrap_or_else(|| home.join(".local/share"));
                    if !data.starts_with(&home) {
                        return Err(changed());
                    }
                    data.join("Trash")
                }
            }
        };
        let ensure = |dir: &Path| -> Result<ff_export::transfer::Root> {
            if matches!(fs::symlink_metadata(dir), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
                fs::DirBuilder::new().mode(0o700).create(dir)?;
            }
            let m = fs::symlink_metadata(dir)?;
            // SAFETY: geteuid has no arguments.
            if !super::ordinary(&m) || !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o022 != 0 {
                return Err(changed());
            }
            ff_export::transfer::Root::new(dir)
        };
        let root = ensure(&trash_root)?;
        let files_root = ensure(&root.path.join("files"))?;
        let info_root = ensure(&root.path.join("info"))?;
        if fs::symlink_metadata(&files_root.path)?.dev() != fs::symlink_metadata(parent)?.dev() {
            return Err(changed());
        }
        let encoded_path = {
            let mut out = String::new();
            for &b in real.as_os_str().as_bytes() {
                if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
                    out.push(char::from(b));
                } else {
                    use std::fmt::Write as _;
                    let _ = write!(out, "%{b:02X}");
                }
            }
            out
        };
        let info_body = format!("[Trash Info]\nPath={encoded_path}\nDeletionDate=1970-01-01T00:00:00\n");
        for attempt in 0..100u32 {
            let candidate = if attempt == 0 {
                leaf.clone()
            } else {
                format!("{leaf} ({attempt})")
            };
            if !leaf_safe(&candidate) {
                return Err(invalid());
            }
            let info_path = info_root.path.join(format!("{candidate}.trashinfo"));
            let dest_path = files_root.path.join(&candidate);
            if !matches!(fs::symlink_metadata(&dest_path), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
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
                    let src_root = ff_export::transfer::Root::new(parent)?;
                    let from_dir = directory(&src_root)?;
                    let to_dir = directory(&files_root)?;
                    let a = std::ffi::CString::new(leaf.as_bytes()).map_err(|_| invalid())?;
                    let b = std::ffi::CString::new(candidate.as_bytes()).map_err(|_| invalid())?;
                    use std::os::fd::AsRawFd;
                    // SAFETY: both verified directories stay open and both names are single terminated components.
                    let status = unsafe {
                        libc::syscall(
                            libc::SYS_renameat2,
                            from_dir.as_raw_fd(),
                            a.as_ptr(),
                            to_dir.as_raw_fd(),
                            b.as_ptr(),
                            libc::RENAME_NOREPLACE,
                        )
                    };
                    if status != 0 {
                        let _ = fs::remove_file(&info_path);
                        return Err(changed());
                    }
                    #[cfg(test)]
                    TEST_TRASHED.with(|list| list.borrow_mut().push(dest_path));
                    let _ = sync(&info_root.path);
                    return Ok(());
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(changed()),
            }
        }
        Err(changed())
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::{
            core::PCWSTR,
            Win32::{
                System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED},
                UI::Shell::{
                    FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName, FOFX_RECYCLEONDELETE,
                    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_NO_CONNECTED_ELEMENTS, FOF_SILENT,
                },
            },
        };
        let plain_path = real
            .to_str()
            .and_then(|s| s.strip_prefix(r"\\?\"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| real.clone());
        if !super::super::apps::fixed_drive(&plain_path) {
            return Err(changed());
        }
        let wide: Vec<u16> = plain_path.as_os_str().encode_wide().chain([0]).collect();
        std::thread::spawn(move || -> Result<()> {
            // SAFETY: STA apartment initialized and uninitialized on this dedicated thread.
            unsafe {
                if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                    return Err(changed());
                }
                struct Guard;
                impl Drop for Guard {
                    fn drop(&mut self) {
                        // SAFETY: balances successful CoInitializeEx on this thread.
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
                op.DeleteItem(&item, None).map_err(|_| changed())?;
                op.PerformOperations().map_err(|_| changed())?;
                if op.GetAnyOperationsAborted().map_err(|_| changed())?.as_bool() {
                    return Err(changed());
                }
                Ok(())
            }
        })
        .join()
        .map_err(|_| changed())??;
        Ok(())
    }
}

/// Move a verified held file from Recovery to the operating system's Trash.
/// Never falls back to permanent deletion.
pub(super) fn trash(held: &Target, original: &Target) -> Result<()> {
    if !plain(held) || !leaf_safe(&original.leaf) || held.identity.file_key().is_none() {
        return Err(invalid());
    }
    // Verify file identity and single-link ownership before releasing the handle for OS Trash.
    {
        let file = held.open()?;
        if Identity::of_file(&file)? != held.identity {
            return Err(changed());
        }
    }
    trash_verified(held, original)?;
    if !matches!(fs::symlink_metadata(held.path()), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        return Err(changed());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn trash_verified(held: &Target, original: &Target) -> Result<()> {
    use objc2::rc::autoreleasepool;
    use objc2_foundation::{NSFileManager, NSURL};

    let (stage_root, staged) = stage_for_trash(held, &original.leaf)?;
    let staged_path = staged.path();
    let result: Result<Option<std::path::PathBuf>> = autoreleasepool(|_| {
        let url = NSURL::from_file_path(&staged_path).ok_or_else(changed)?;
        if url.to_file_path().as_deref() != Some(staged_path.as_path()) {
            return Err(changed());
        }
        let reference = url
            .fileReferenceURL()
            .filter(|r| r.isFileReferenceURL())
            .ok_or_else(changed)?;
        staged.identity.check(&staged_path)?;
        if reference.filePathURL().and_then(|u| u.to_file_path()).as_deref() != Some(staged_path.as_path()) {
            return Err(changed());
        }
        let mut resulting = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&reference, Some(&mut resulting))
            .map_err(|_| changed())?;
        Ok(resulting.and_then(|u| u.to_file_path()))
    });
    match result {
        Ok(dest) => {
            #[cfg(test)]
            if let Some(path) = dest {
                TEST_TRASHED.with(|list| list.borrow_mut().push(path));
            }
            let _ = dest;
            let _ = fs::remove_dir(&stage_root.path);
            Ok(())
        }
        Err(err) => {
            unstage_trash(&stage_root, &staged, held);
            Err(err)
        }
    }
}

#[cfg(target_os = "linux")]
fn trash_verified(held: &Target, original: &Target) -> Result<()> {
    use std::{
        io::Write,
        os::unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        },
        path::PathBuf,
    };

    let trash_root = {
        #[cfg(test)]
        let custom = TEST_TRASH_ROOT.with(|slot| slot.borrow().clone());
        #[cfg(not(test))]
        let custom: Option<PathBuf> = None;
        match custom {
            Some(path) => path,
            None => {
                let home = super::catalog::home()?;
                let data = std::env::var_os("XDG_DATA_HOME")
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join(".local/share"));
                if !data.starts_with(&home) {
                    return Err(changed());
                }
                data.join("Trash")
            }
        }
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
    let root = ensure_dir(&trash_root)?;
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
    let deletion_date = {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as libc::time_t;
        let mut tm = std::mem::MaybeUninit::<libc::tm>::zeroed();
        // SAFETY: both pointers refer to local values live for the call.
        let ok = unsafe { !libc::localtime_r(&secs, tm.as_mut_ptr()).is_null() };
        if ok {
            // SAFETY: localtime_r returned non-null and initialised tm.
            let tm = unsafe { tm.assume_init() };
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                tm.tm_year + 1900,
                tm.tm_mon + 1,
                tm.tm_mday,
                tm.tm_hour,
                tm.tm_min,
                tm.tm_sec
            )
        } else {
            "1970-01-01T00:00:00".to_owned()
        }
    };
    let info_body = format!("[Trash Info]\nPath={encoded_path}\nDeletionDate={deletion_date}\n");

    let (stem, ext) = match original.leaf.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() => (s, Some(e)),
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
        if !leaf_safe(&candidate) {
            return Err(invalid());
        }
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
    let dest = Target {
        parent: files_root,
        leaf: candidate,
        identity: held.identity.clone(),
        dir: None,
        bytes: held.bytes,
    };
    if let Err(err) = move_one(held, &dest) {
        let _ = fs::remove_file(&info_path);
        return Err(err);
    }
    #[cfg(test)]
    TEST_TRASHED.with(|list| list.borrow_mut().push(dest.path()));
    let _ = sync(&info_root.path);
    Ok(())
}

#[cfg(windows)]
fn trash_verified(held: &Target, original: &Target) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::{
            System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED},
            UI::Shell::{
                FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName, FOFX_RECYCLEONDELETE,
                FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_NORECURSION, FOF_NO_CONNECTED_ELEMENTS,
                FOF_SILENT,
            },
        },
    };

    let (stage_root, staged) = stage_for_trash(held, &original.leaf)?;
    let staged_path = staged.path();
    let plain_path = staged_path
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| staged_path.clone());
    if !super::super::apps::fixed_drive(&plain_path) || staged.identity.check(&plain_path).is_err() {
        unstage_trash(&stage_root, &staged, held);
        return Err(changed());
    }
    let wide: Vec<u16> = plain_path.as_os_str().encode_wide().chain([0]).collect();
    // Run IFileOperation on a dedicated STA thread so COM apartment mode never conflicts.
    let result = std::thread::spawn(move || -> Result<()> {
        // SAFETY: STA apartment initialized and uninitialized on this dedicated thread.
        unsafe {
            let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if init.is_err() {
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
            // FOFX_RECYCLEONDELETE refuses permanent deletion if Recycle Bin is unavailable.
            op.SetOperationFlags(
                FOF_ALLOWUNDO
                    | FOF_SILENT
                    | FOF_NOCONFIRMATION
                    | FOF_NOERRORUI
                    | FOF_NORECURSION
                    | FOF_NO_CONNECTED_ELEMENTS
                    | FOFX_RECYCLEONDELETE,
            )
            .map_err(|_| changed())?;
            let item: IShellItem =
                SHCreateItemFromParsingName(PCWSTR::from_raw(wide.as_ptr()), None).map_err(|_| changed())?;
            op.DeleteItem(&item, None).map_err(|_| changed())?;
            op.PerformOperations().map_err(|_| changed())?;
            if op.GetAnyOperationsAborted().map_err(|_| changed())?.as_bool() {
                return Err(changed());
            }
            Ok(())
        }
    })
    .join()
    .map_err(|_| changed())?;

    if result.is_ok()
        && matches!(fs::symlink_metadata(&staged_path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    {
        let _ = fs::remove_dir(&stage_root.path);
        Ok(())
    } else {
        unstage_trash(&stage_root, &staged, held);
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
