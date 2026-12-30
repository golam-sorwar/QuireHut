//! Safe temporary staging, filename cleanup, and platform drag-out hooks for captures.
use ff_core::FfError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Folder name holding private staged drag copies.
pub const DRAG_DIR: &str = "drag-staging";
/// Staged drag copies older than one hour are removed during cleanup.
pub const MAX_STAGE_AGE: Duration = Duration::from_secs(60 * 60);
/// Largest single file copied for dragging (256 MiB).
pub const MAX_STAGE_BYTES: u64 = 256 << 20;
/// Maximum number of staged drag folders kept at once.
pub const MAX_STAGE_FILES: usize = 64;

const MAX_DRAG_NAME_CHARS: usize = 120;
const MAX_EXT_CHARS: usize = 24;
const MAX_REMOVE_DEPTH: usize = 4;
const FALLBACK_STEM: &str = "capture";
const TEMP_FILE_NAME: &str = ".staging.tmp";
const COPY_BUF_BYTES: usize = 64 * 1024;
const TOKEN_BYTES: usize = 16;
const TOKEN_HEX_LEN: usize = TOKEN_BYTES * 2;
const MAX_SLOT_ATTEMPTS: usize = 8;

/// Opaque ticket returned to the page for a staged drag copy. Never holds a file path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DragTicket {
    pub id: String,
    pub file_name: String,
    pub supports_native_drag: bool,
}

/// Cleans a raw filename so it keeps its real stem and extension without paths or unsafe characters.
pub fn sanitize_drag_name(raw: &str, fallback_ext: &str) -> String {
    let ext_fallback = sanitize_ext(fallback_ext);
    let leaf = raw.split(['/', '\\']).rev().find(|part| !part.is_empty()).unwrap_or("");
    let filtered: String = leaf.chars().filter(|&ch| is_allowed_name_char(ch)).collect();
    let trimmed = filtered.trim_end_matches([' ', '.']).trim_start_matches(' ');

    let (raw_stem, raw_ext) = split_stem_and_ext(trimmed, &ext_fallback);
    let mut stem = raw_stem.trim_matches([' ', '.']).to_owned();
    let ext = sanitize_ext(raw_ext);

    if stem.is_empty() {
        stem = FALLBACK_STEM.to_owned();
    }
    if is_windows_reserved_stem(&stem) {
        stem.insert(0, '_');
    }

    let ext_cost = if ext.is_empty() { 0 } else { 1 + ext.chars().count() };
    let max_stem = MAX_DRAG_NAME_CHARS.saturating_sub(ext_cost);
    stem = truncate_chars(&stem, max_stem);
    stem = stem.trim_end_matches([' ', '.']).to_owned();

    if stem.is_empty() {
        stem = truncate_chars(FALLBACK_STEM, max_stem);
    }
    if is_windows_reserved_stem(&stem) {
        stem.insert(0, '_');
        stem = truncate_chars(&stem, max_stem);
    }

    if ext.is_empty() {
        stem
    } else {
        format!("{stem}.{ext}")
    }
}

/// Copies `source` into a private unique folder under `staging_root` using a safe real filename.
/// The original file is never modified or removed, and the returned ticket carries no path.
pub fn stage_copy(source: &Path, staging_root: &Path, preferred_name: &str) -> Result<(DragTicket, PathBuf), FfError> {
    reject_parent_dir(source, "the source file path is not allowed")?;
    reject_parent_dir(staging_root, "the drag staging folder is not allowed")?;

    let src_meta = fs::symlink_metadata(source)?;
    if src_meta.file_type().is_symlink() {
        return Err(FfError::invalid("a symbolic link cannot be staged for dragging"));
    }
    if !src_meta.is_file() {
        return Err(FfError::invalid("only a regular file can be staged for dragging"));
    }
    if src_meta.len() > MAX_STAGE_BYTES {
        return Err(FfError::invalid("this file is too large to stage for dragging"));
    }

    let fallback_ext = source.extension().and_then(|ext| ext.to_str()).unwrap_or("");
    let file_name = sanitize_drag_name(preferred_name, fallback_ext);
    if !is_single_normal_name(&file_name) {
        return Err(FfError::invalid("the drag file name is not safe"));
    }

    ensure_private_dir(staging_root)?;
    ensure_slot_capacity(staging_root)?;

    let mut src_file = File::open(source)?;
    let opened_meta = src_file.metadata()?;
    if !opened_meta.is_file() {
        return Err(FfError::invalid("only a regular file can be staged for dragging"));
    }
    if opened_meta.len() > MAX_STAGE_BYTES {
        return Err(FfError::invalid("this file is too large to stage for dragging"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Guard against the source path being swapped between metadata lookup and open.
        if opened_meta.dev() != src_meta.dev() || opened_meta.ino() != src_meta.ino() {
            return Err(FfError::invalid("the source file changed before it could be staged"));
        }
    }

    let (id, slot_dir) = create_unique_slot(staging_root)?;
    let mut guard = SlotGuard {
        dir: Some(slot_dir.clone()),
    };

    let tmp_path = slot_dir.join(TEMP_FILE_NAME);
    let staged_path = slot_dir.join(&file_name);

    {
        let mut out = open_private_new_file(&tmp_path)?;
        copy_bounded(&mut src_file, &mut out, MAX_STAGE_BYTES)?;
        out.sync_all()?;
    }

    fs::rename(&tmp_path, &staged_path)?;
    guard.keep();

    let ticket = DragTicket {
        id,
        file_name,
        supports_native_drag: platform_drag_supported(),
    };
    Ok((ticket, staged_path))
}

/// Removes staged subdirectories inside `staging_root` older than `max_age` without following symlinks.
pub fn purge_old_copies(staging_root: &Path, now: SystemTime, max_age: Duration) -> Result<usize, FfError> {
    reject_parent_dir(staging_root, "the drag staging folder is not allowed")?;

    let root_meta = match fs::symlink_metadata(staging_root) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(err) => return Err(FfError::from(err)),
    };
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(FfError::invalid("the drag staging folder is not a real folder"));
    }

    let mut removed = 0usize;
    for entry in fs::read_dir(staging_root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !is_valid_token(name_str) {
            continue;
        }
        let slot_path = entry.path();
        let meta = match fs::symlink_metadata(&slot_path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => return Err(FfError::from(err)),
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let modified = match meta.modified() {
            Ok(time) => time,
            Err(_) => continue,
        };
        let Ok(age) = now.duration_since(modified) else {
            continue;
        };
        if age > max_age {
            remove_dir_no_follow(&slot_path, MAX_REMOVE_DEPTH)?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// Reports honestly whether native file drag-out is implemented on this platform and build.
pub fn platform_drag_supported() -> bool {
    platform::drag_supported()
}

/// Starts a native drag for a staged file path, returning `Ok(false)` when no live adapter exists.
pub fn start_native_drag(path: &Path) -> Result<bool, FfError> {
    platform::start_drag(path)
}

/// In-memory map from opaque ticket IDs to staged paths kept strictly inside Rust.
#[derive(Debug, Default)]
pub struct DragStore {
    staged: HashMap<String, PathBuf>,
}

impl DragStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.staged.len()
    }

    pub fn is_empty(&self) -> bool {
        self.staged.is_empty()
    }

    /// Stores a staged path under its opaque ticket ID.
    pub fn insert(&mut self, ticket: DragTicket, path: PathBuf) -> Result<DragTicket, FfError> {
        if !is_valid_token(&ticket.id) {
            return Err(FfError::invalid("the drag ticket is not valid"));
        }
        if self.staged.len() >= MAX_STAGE_FILES && !self.staged.contains_key(&ticket.id) {
            return Err(FfError::invalid("too many drag copies are staged"));
        }
        self.staged.insert(ticket.id.clone(), path);
        Ok(ticket)
    }

    /// Stages `source` under `staging_root` and keeps its private path behind the returned ticket.
    pub fn stage(&mut self, source: &Path, staging_root: &Path, preferred_name: &str) -> Result<DragTicket, FfError> {
        self.prune_missing();
        if self.staged.len() >= MAX_STAGE_FILES {
            return Err(FfError::invalid("too many drag copies are staged"));
        }
        let (ticket, path) = stage_copy(source, staging_root, preferred_name)?;
        if let Err(err) = self.insert(ticket.clone(), path.clone()) {
            remove_slot_for_file(&path, staging_root);
            return Err(err);
        }
        Ok(ticket)
    }

    /// Resolves an opaque ticket ID to its private staged path.
    pub fn resolve(&self, ticket_id: &str) -> Option<&Path> {
        if !is_valid_token(ticket_id) {
            return None;
        }
        self.staged.get(ticket_id).map(PathBuf::as_path)
    }

    /// Starts a native drag for a previously staged ticket ID without exposing its path.
    pub fn start_drag(&self, ticket_id: &str) -> Result<bool, FfError> {
        let path = self
            .resolve(ticket_id)
            .ok_or_else(|| FfError::invalid("that drag copy is no longer available"))?;
        start_native_drag(path)
    }

    /// Removes a ticket entry from memory and returns its staged path, if known.
    pub fn remove(&mut self, ticket_id: &str) -> Option<PathBuf> {
        if !is_valid_token(ticket_id) {
            return None;
        }
        self.staged.remove(ticket_id)
    }

    /// Drops entries whose staged files are missing or no longer regular files.
    pub fn prune_missing(&mut self) {
        self.staged.retain(|_, path| {
            fs::symlink_metadata(path).is_ok_and(|meta| !meta.file_type().is_symlink() && meta.is_file())
        });
    }
}

fn is_allowed_name_char(ch: char) -> bool {
    !ch.is_control() && !matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

fn sanitize_ext(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .trim_matches([' ', '.'])
        .chars()
        .filter(|&ch| is_allowed_name_char(ch) && !ch.is_whitespace())
        .take(MAX_EXT_CHARS)
        .collect();
    cleaned.trim_matches('.').to_owned()
}

fn is_reasonable_ext(candidate: &str) -> bool {
    !candidate.is_empty() && candidate.chars().count() <= MAX_EXT_CHARS && !candidate.chars().any(char::is_whitespace)
}

fn split_stem_and_ext<'a>(trimmed: &'a str, fallback_ext: &'a str) -> (&'a str, &'a str) {
    if trimmed.is_empty() {
        return ("", fallback_ext);
    }
    if let Some(rest) = trimmed.strip_prefix('.') {
        if !rest.contains('.') && is_reasonable_ext(rest) {
            return ("", rest);
        }
    }
    if let Some(dot) = trimmed.rfind('.') {
        if dot > 0 {
            let candidate_ext = &trimmed[dot + 1..];
            if is_reasonable_ext(candidate_ext) {
                return (&trimmed[..dot], candidate_ext);
            }
        }
    }
    (trimmed, fallback_ext)
}

fn is_windows_reserved_stem(stem: &str) -> bool {
    let first = stem.split('.').next().unwrap_or(stem).trim_end_matches([' ', '.']);
    let upper = first.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn is_single_normal_name(name: &str) -> bool {
    let mut components = Path::new(name).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

fn reject_parent_dir(path: &Path, message: &str) -> Result<(), FfError> {
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(FfError::invalid(message));
    }
    Ok(())
}

fn is_valid_token(token: &str) -> bool {
    token.len() == TOKEN_HEX_LEN && token.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn make_token() -> Result<String, FfError> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut raw = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut raw).map_err(|_| FfError::invalid("a drag token could not be made"))?;
    let mut token = String::with_capacity(TOKEN_HEX_LEN);
    for byte in raw {
        token.push(HEX[(byte >> 4) as usize] as char);
        token.push(HEX[(byte & 15) as usize] as char);
    }
    Ok(token)
}

fn ensure_private_dir(dir: &Path) -> Result<(), FfError> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(FfError::invalid("the drag staging folder is not a real folder"));
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            let mut builder = DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(dir)?;
        }
        Err(err) => return Err(FfError::from(err)),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Enforce 0o700 even if the folder already existed or the process umask differed.
        let meta = fs::symlink_metadata(dir)?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(FfError::invalid("the drag staging folder is not a real folder"));
        }
        if meta.permissions().mode() & 0o777 != 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

fn count_staged_slots(staging_root: &Path) -> Result<usize, FfError> {
    let mut count = 0usize;
    for entry in fs::read_dir(staging_root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !is_valid_token(name_str) {
            continue;
        }
        let meta = match fs::symlink_metadata(entry.path()) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => return Err(FfError::from(err)),
        };
        if !meta.file_type().is_symlink() && meta.is_dir() {
            count += 1;
        }
    }
    Ok(count)
}

fn ensure_slot_capacity(staging_root: &Path) -> Result<(), FfError> {
    if count_staged_slots(staging_root)? < MAX_STAGE_FILES {
        return Ok(());
    }
    let _ = purge_old_copies(staging_root, SystemTime::now(), MAX_STAGE_AGE)?;
    if count_staged_slots(staging_root)? >= MAX_STAGE_FILES {
        return Err(FfError::invalid("too many drag copies are staged right now"));
    }
    Ok(())
}

fn create_unique_slot(staging_root: &Path) -> Result<(String, PathBuf), FfError> {
    for _ in 0..MAX_SLOT_ATTEMPTS {
        let id = make_token()?;
        let slot_dir = staging_root.join(&id);
        let mut builder = DirBuilder::new();
        builder.recursive(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&slot_dir) {
            Ok(()) => return Ok((id, slot_dir)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(FfError::from(err)),
        }
    }
    Err(FfError::invalid("a private drag folder could not be created"))
}

fn open_private_new_file(path: &Path) -> Result<File, FfError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map_err(FfError::from)
}

fn copy_bounded(reader: &mut File, writer: &mut File, limit: u64) -> Result<u64, FfError> {
    let mut buf = [0u8; COPY_BUF_BYTES];
    let mut total = 0u64;
    loop {
        let read = reader.read(&mut buf)?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .ok_or_else(|| FfError::invalid("this file is too large to stage for dragging"))?;
        if total > limit {
            return Err(FfError::invalid("this file is too large to stage for dragging"));
        }
        writer.write_all(&buf[..read])?;
    }
    Ok(total)
}

fn remove_dir_no_follow(dir: &Path, depth: usize) -> io::Result<()> {
    if depth == 0 {
        return Err(io::Error::other("drag staging folder is nested too deeply"));
    }
    let meta = fs::symlink_metadata(dir)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let child = entry.path();
        let child_meta = fs::symlink_metadata(&child)?;
        let file_type = child_meta.file_type();
        if file_type.is_symlink() {
            #[cfg(windows)]
            {
                use std::os::windows::fs::FileTypeExt;
                if file_type.is_symlink_dir() {
                    fs::remove_dir(&child)?;
                } else {
                    fs::remove_file(&child)?;
                }
            }
            #[cfg(not(windows))]
            {
                fs::remove_file(&child)?;
            }
        } else if file_type.is_dir() {
            remove_dir_no_follow(&child, depth - 1)?;
        } else {
            fs::remove_file(&child)?;
        }
    }
    fs::remove_dir(dir)
}

fn remove_slot_for_file(staged_path: &Path, staging_root: &Path) {
    if let Some(slot_dir) = staged_path.parent() {
        if slot_dir.parent() == Some(staging_root) {
            if let Some(name) = slot_dir.file_name().and_then(|n| n.to_str()) {
                if is_valid_token(name) {
                    let _ = remove_dir_no_follow(slot_dir, MAX_REMOVE_DEPTH);
                }
            }
        }
    }
}

struct SlotGuard {
    dir: Option<PathBuf>,
}

impl SlotGuard {
    fn keep(&mut self) {
        self.dir = None;
    }
}

impl Drop for SlotGuard {
    fn drop(&mut self) {
        if let Some(dir) = self.dir.take() {
            let _ = remove_dir_no_follow(&dir, MAX_REMOVE_DEPTH);
        }
    }
}

#[cfg(any(all(not(target_os = "macos"), not(target_os = "windows")), test))]
fn linux_session_allows_x11_drag(wayland: Option<&str>, display: Option<&str>, session: Option<&str>) -> bool {
    let present = |value: Option<&str>| value.is_some_and(|text| !text.trim().is_empty());
    let wayland_session = session.is_some_and(|text| text.trim().eq_ignore_ascii_case("wayland"));
    !present(wayland) && !wayland_session && present(display)
}

#[cfg(target_os = "macos")]
mod platform {
    use ff_core::FfError;
    use std::path::Path;

    // `objc2-app-kit` (`NSDraggingSource`, `NSDraggingItem`, `NSPasteboard`) and `NSURL` in
    // `objc2-foundation` are not in Cargo.toml. Report false honestly rather than adding a
    // dependency or pretending a drag started.
    pub(super) fn drag_supported() -> bool {
        false
    }

    pub(super) fn start_drag(_path: &Path) -> Result<bool, FfError> {
        Ok(false)
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use ff_core::FfError;
    use std::path::Path;

    // `windows` is built without `Win32_System_Ole`, `Win32_System_Com`, or `CF_HDROP` shell
    // features in Cargo.toml. Report false honestly until those features are enabled and wired.
    pub(super) fn drag_supported() -> bool {
        false
    }

    pub(super) fn start_drag(_path: &Path) -> Result<bool, FfError> {
        Ok(false)
    }
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
mod platform {
    use ff_core::FfError;
    use std::path::Path;

    // `gtk = "0.19"` is available on Linux for `text/uri-list`, but starting a GTK drag needs the
    // originating widget and pointer event; Wayland and headless sessions cannot start one from
    // a bare file path either. Report false honestly until a widget-bound adapter exists.
    pub(super) fn drag_supported() -> bool {
        false
    }

    pub(super) fn start_drag(_path: &Path) -> Result<bool, FfError> {
        let wayland = std::env::var("WAYLAND_DISPLAY").ok();
        let display = std::env::var("DISPLAY").ok();
        let session = std::env::var("XDG_SESSION_TYPE").ok();
        let _x11_ready =
            super::linux_session_allows_x11_drag(wayland.as_deref(), display.as_deref(), session.as_deref());
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn sanitize_drag_name_strips_paths_and_unsafe_characters() {
        assert_eq!(sanitize_drag_name("/Users/alice/Desktop/shot.png", "jpg"), "shot.png");
        assert_eq!(sanitize_drag_name(r"C:\Users\alice\shot.png", "jpg"), "shot.png");
        assert_eq!(
            sanitize_drag_name("my<shot>:2026|final?.png", "png"),
            "myshot2026final.png"
        );
        assert_eq!(sanitize_drag_name("a\nb\rc\0d.png", "png"), "abcd.png");
        assert_eq!(sanitize_drag_name("trailing. . .", "png"), "trailing.png");
        assert_eq!(sanitize_drag_name("shot.png. . ", "jpg"), "shot.png");
        assert_eq!(sanitize_drag_name("foo/bar/", "png"), "bar.png");
    }

    #[test]
    fn sanitize_drag_name_handles_reserved_names_empty_inputs_and_length_cap() {
        assert_eq!(sanitize_drag_name("CON.png", "png"), "_CON.png");
        assert_eq!(sanitize_drag_name("nul", "png"), "_nul.png");
        assert_eq!(sanitize_drag_name("LPT9.txt. ", "png"), "_LPT9.txt");
        assert_eq!(sanitize_drag_name("COM1", ""), "_COM1");
        assert_eq!(sanitize_drag_name("CON.tar.gz", "gz"), "_CON.tar.gz");
        assert_eq!(sanitize_drag_name(".", "png"), "capture.png");
        assert_eq!(sanitize_drag_name("..", "png"), "capture.png");
        assert_eq!(sanitize_drag_name("../../..", "png"), "capture.png");
        assert_eq!(sanitize_drag_name("", "png"), "capture.png");
        assert_eq!(sanitize_drag_name(".png", "jpg"), "capture.png");

        let long_raw = format!("{}.png", "a".repeat(200));
        let capped = sanitize_drag_name(&long_raw, "png");
        assert_eq!(capped.chars().count(), MAX_DRAG_NAME_CHARS);
        assert!(capped.ends_with(".png"));

        for sample in ["", ".", "..", "CON.png", "nul", "/secret/path/"] {
            let cleaned = sanitize_drag_name(sample, "png");
            assert!(!cleaned.to_ascii_lowercase().contains("quirehut"));
            assert!(!cleaned.contains('/'));
            assert!(!cleaned.contains('\\'));
        }
    }

    #[test]
    fn stage_copy_preserves_bytes_and_name_without_touching_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.png");
        let bytes = b"\x89PNG\r\n\x1a\nfake-capture-bytes";
        fs::write(&source, bytes).unwrap();
        let staging_root = dir.path().join(DRAG_DIR);

        let (ticket, staged_path) = stage_copy(&source, &staging_root, "/private/home/Holiday Photo.png").unwrap();

        assert_eq!(ticket.file_name, "Holiday Photo.png");
        assert!(!ticket.id.is_empty());
        assert!(is_valid_token(&ticket.id));
        assert!(!ticket.file_name.contains('/'));
        assert!(!ticket.file_name.contains('\\'));
        assert!(!ticket.file_name.contains(DRAG_DIR));
        assert!(!ticket.id.contains('/'));
        assert!(!ticket.id.contains('\\'));
        assert_eq!(ticket.supports_native_drag, platform_drag_supported());

        assert_eq!(fs::read(&staged_path).unwrap(), bytes);
        assert_eq!(fs::read(&source).unwrap(), bytes);
        assert_eq!(
            staged_path.file_name().and_then(|n| n.to_str()),
            Some("Holiday Photo.png")
        );
        assert_ne!(staged_path, source);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&staging_root).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(
                fs::metadata(staged_path.parent().unwrap())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            assert_eq!(fs::metadata(&staged_path).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn stage_copy_rejects_non_files_traversal_symlinks_and_oversized_files() {
        let dir = tempfile::tempdir().unwrap();
        let staging_root = dir.path().join(DRAG_DIR);

        assert!(stage_copy(dir.path(), &staging_root, "folder.png").is_err());

        let traversal = dir.path().join("..").join("secret.png");
        assert!(stage_copy(&traversal, &staging_root, "secret.png").is_err());

        let oversized = dir.path().join("huge.png");
        let file = File::create(&oversized).unwrap();
        file.set_len(MAX_STAGE_BYTES + 1).unwrap();
        drop(file);
        assert!(stage_copy(&oversized, &staging_root, "huge.png").is_err());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let real = dir.path().join("real.png");
            fs::write(&real, b"real").unwrap();
            let link = dir.path().join("link.png");
            symlink(&real, &link).unwrap();
            assert!(stage_copy(&link, &staging_root, "link.png").is_err());
        }
    }

    #[test]
    fn purge_old_copies_removes_only_expired_staged_folders() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("keep-me.png");
        fs::write(&outside, b"outside").unwrap();
        let source = dir.path().join("shot.png");
        fs::write(&source, b"shot").unwrap();
        let staging_root = dir.path().join(DRAG_DIR);

        let (_old_ticket, old_path) = stage_copy(&source, &staging_root, "old.png").unwrap();
        let old_slot = old_path.parent().unwrap().to_path_buf();
        let old_mtime = fs::metadata(&old_slot).unwrap().modified().unwrap();

        let (_fresh_ticket, fresh_path) = stage_copy(&source, &staging_root, "fresh.png").unwrap();
        let fresh_slot = fresh_path.parent().unwrap().to_path_buf();
        let mut fresh_mtime = fs::metadata(&fresh_slot).unwrap().modified().unwrap();

        for _ in 0..75 {
            if fresh_mtime > old_mtime {
                break;
            }
            thread::sleep(Duration::from_millis(20));
            let bump = fresh_slot.join(".bump");
            fs::write(&bump, b"x").unwrap();
            fs::remove_file(&bump).unwrap();
            fresh_mtime = fs::metadata(&fresh_slot).unwrap().modified().unwrap();
        }
        assert!(fresh_mtime > old_mtime);

        let now = fresh_mtime + Duration::from_secs(10);
        let max_age = Duration::from_secs(10);
        let removed = purge_old_copies(&staging_root, now, max_age).unwrap();

        assert_eq!(removed, 1);
        assert!(!old_slot.exists());
        assert!(fresh_path.exists());
        assert_eq!(fs::read(&outside).unwrap(), b"outside");
        assert_eq!(fs::read(&source).unwrap(), b"shot");
    }

    #[cfg(unix)]
    #[test]
    fn purge_old_copies_never_follows_a_symlink_inside_staging_root() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let outside_dir = dir.path().join("outside");
        fs::create_dir(&outside_dir).unwrap();
        let outside_file = outside_dir.join("important.png");
        fs::write(&outside_file, b"keep").unwrap();

        let staging_root = dir.path().join(DRAG_DIR);
        ensure_private_dir(&staging_root).unwrap();
        let symlink_name = "0123456789abcdef0123456789abcdef";
        symlink(&outside_dir, staging_root.join(symlink_name)).unwrap();

        let removed = purge_old_copies(&staging_root, SystemTime::now() + MAX_STAGE_AGE, Duration::ZERO).unwrap();
        assert_eq!(removed, 0);
        assert_eq!(fs::read(&outside_file).unwrap(), b"keep");
    }

    #[test]
    fn drag_ticket_serializes_without_any_path_field() {
        let ticket = DragTicket {
            id: "0123456789abcdef0123456789abcdef".to_owned(),
            file_name: "shot.png".to_owned(),
            supports_native_drag: false,
        };
        let value = serde_json::to_value(&ticket).unwrap();
        let map = value.as_object().unwrap();

        assert_eq!(map.len(), 3);
        assert_eq!(map.get("id").and_then(|v| v.as_str()), Some(ticket.id.as_str()));
        assert_eq!(map.get("fileName").and_then(|v| v.as_str()), Some("shot.png"));
        assert_eq!(map.get("supportsNativeDrag").and_then(|v| v.as_bool()), Some(false));
        assert!(!map.contains_key("path"));
        assert!(!map.contains_key("stagedPath"));
        assert!(!map.contains_key("sourcePath"));
    }

    #[test]
    fn drag_store_resolves_only_known_opaque_tokens() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("frame.png");
        fs::write(&source, b"pixels").unwrap();
        let staging_root = dir.path().join(DRAG_DIR);

        let mut store = DragStore::new();
        assert!(store.is_empty());

        let ticket = store.stage(&source, &staging_root, "frame.png").unwrap();
        assert_eq!(store.len(), 1);
        assert!(store.resolve(&ticket.id).is_some());
        assert_eq!(store.resolve("not-a-valid-token"), None);
        assert_eq!(store.resolve("../frame.png"), None);
        assert_eq!(store.resolve("fedcba9876543210fedcba9876543210"), None);
        assert!(store.start_drag("fedcba9876543210fedcba9876543210").is_err());

        let started = store.start_drag(&ticket.id).unwrap();
        assert_eq!(started, platform_drag_supported());

        let removed = store.remove(&ticket.id);
        assert!(removed.is_some());
        assert!(store.is_empty());
        assert_eq!(store.resolve(&ticket.id), None);
    }

    #[test]
    fn linux_drag_session_check_hides_wayland_and_headless() {
        assert!(linux_session_allows_x11_drag(None, Some(":0"), Some("x11")));
        assert!(!linux_session_allows_x11_drag(
            Some("wayland-0"),
            Some(":0"),
            Some("wayland")
        ));
        assert!(!linux_session_allows_x11_drag(None, Some(":0"), Some("Wayland")));
        assert!(!linux_session_allows_x11_drag(None, None, Some("x11")));
        assert!(!linux_session_allows_x11_drag(None, Some("   "), None));
    }
}
