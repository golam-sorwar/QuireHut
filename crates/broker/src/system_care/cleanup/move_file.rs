//! An exclusive same-volume rename preserves file identity, permissions and extended attributes.
//! There is deliberately no copy, replace or recursive-delete fallback.
use super::{changed, invalid, File, Identity, Path, Result, Target};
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
    let _ = source.sync_all();
    let _ = dest.sync_all();
    Ok(())
}

#[cfg(windows)]
fn exclusive(from: &Target, to: &Target) -> Result<()> {
    use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
        MOVEFILE_WRITE_THROUGH,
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
    if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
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
    let source = from.open()?;
    source.try_lock().map_err(|_| changed())?;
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
        Ok(_) => move_one(&isolated, held),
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
    let original = held.open()?;
    original.try_lock().map_err(|_| changed())?;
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
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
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
    #[cfg(unix)]
    File::open(_path)?.sync_all()?;
    Ok(())
}
