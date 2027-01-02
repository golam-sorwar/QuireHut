//! Only recognise disposable, versioned cache layouts in the current account.
//! Preferences, cookies, site storage, session files and databases are outside these rules.
mod downloads;
mod extra;
mod markers;
mod profiles;
mod project;
pub(crate) mod rules;
use super::{
    super::activity::{Processes, ToolActivity},
    invalid, leftovers, ordinary, CacheWait, CareDecision, CareDestination, CareGroup, CareProgram, CareSource, Pick,
    Root, Target, MAX_ITEMS,
};
pub(crate) use extra::extra_sources;
use ff_core::{FfError, Result};
use markers::Marker;
pub(super) use profiles::chromium_receipt;
pub(super) use project::{project_lease, project_restore};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, SystemTime},
};

/// A cache was found, and something that it needs to be recognised was not.
const UNVERIFIED: &str = "Unverified cache layout";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Kind {
    Copy,
    Project,
    ProjectFolder,
    Leftover,
    LeftoverBlock,
    OldInstaller,
    Thumbnail,
    Script,
    SafeCache,
    CacheFolder,
    Chromium,
    ChromiumBlock,
    Firefox,
    Npm,
    Pip,
    Brew,
    Cargo,
    Composer,
    Go,
}

impl Kind {
    pub(super) fn discardable(self) -> bool {
        matches!(
            self,
            Self::Thumbnail
                | Self::Script
                | Self::SafeCache
                | Self::Chromium
                | Self::ChromiumBlock
                | Self::Firefox
                | Self::Npm
                | Self::Pip
                | Self::Brew
                | Self::Cargo
                | Self::Composer
                | Self::Go
        )
    }
    pub(super) fn trashable(self) -> bool {
        matches!(
            self,
            Self::Copy
                | Self::Leftover
                | Self::LeftoverBlock
                | Self::Project
                | Self::ProjectFolder
                | Self::CacheFolder
                | Self::OldInstaller
        )
    }
    /// Downloads of a tool that installs packages.
    pub(super) fn package(self) -> bool {
        matches!(
            self,
            Self::Npm | Self::Pip | Self::Brew | Self::Cargo | Self::Composer | Self::Go
        )
    }
    pub(super) fn needs_typed_delete(self) -> bool {
        self.package()
    }
    /// Whether the app simply makes it again. A rule can still say that it comes back at a cost.
    fn rebuilds(self) -> bool {
        matches!(
            self,
            Self::Script | Self::SafeCache | Self::Chromium | Self::ChromiumBlock | Self::Firefox
        )
    }
    pub(super) fn is_block(self) -> bool {
        matches!(self, Self::ChromiumBlock | Self::LeftoverBlock)
    }
    pub(super) fn is_folder(self) -> bool {
        matches!(
            self,
            Self::ChromiumBlock | Self::LeftoverBlock | Self::ProjectFolder | Self::CacheFolder
        )
    }
    fn days(self) -> u64 {
        match self {
            Self::Chromium | Self::ChromiumBlock | Self::Firefox => 7,
            Self::SafeCache | Self::CacheFolder => 14,
            _ => 30,
        }
    }
    fn simple(self) -> bool {
        matches!(self, Self::Chromium | Self::Script | Self::Leftover)
    }
    fn matches(self, name: &str) -> bool {
        let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
        match self {
            Self::Thumbnail => name.strip_suffix(".png").is_some_and(|s| hex(s, 32)),
            Self::Script => name.strip_suffix("_0").is_some_and(|s| hex(s, 16)),
            Self::Chromium | Self::Leftover => name
                .split_once('_')
                .is_some_and(|(s, part)| hex(s, 16) && matches!(part, "0" | "1" | "s")),
            Self::Firefox => hex(name, 40),
            Self::Npm => hex(name, 124),
            Self::Pip => name.strip_suffix(".body").is_some_and(|s| hex(s, 56)),
            Self::Brew => name
                .split_once("--")
                .is_some_and(|(s, suffix)| hex(s, 64) && !suffix.is_empty() && !suffix.ends_with(".incomplete")),
            Self::Cargo | Self::Composer | Self::Go => self.archive_name(name),
            Self::SafeCache => rules::pattern_accepts(rules::Pattern::SafeCacheFiles, name),
            Self::OldInstaller => rules::pattern_accepts(rules::Pattern::OldInstallers, name),
            Self::Copy
            | Self::Project
            | Self::ProjectFolder
            | Self::ChromiumBlock
            | Self::LeftoverBlock
            | Self::CacheFolder => false,
        }
    }
}

const BLOCKFILE_INDEX_MAGIC: [u8; 4] = 0xC103_CAC3_u32.to_le_bytes();
const BLOCKFILE_DATA_MAGIC: [u8; 4] = 0xC104_CAC3_u32.to_le_bytes();
const SIMPLE_MAGIC: [u8; 8] = 0xfcfb_6d1b_a772_5c30_u64.to_le_bytes();
const SIMPLE_EOF: [u8; 8] = 0xf4fa_6f45_970d_41d8_u64.to_le_bytes();

/// Only call on a checked directory. Check both the name and the opened object before reading.
fn cache_file(dir: &Path, name: &str) -> Option<(fs::File, u64)> {
    let meta = fs::symlink_metadata(dir.join(name)).ok()?;
    if !ordinary(&meta) || !meta.is_file() {
        return None;
    }
    let (_, file) = super::open_inside(dir, Path::new(name)).ok()?;
    let meta = file.metadata().ok()?;
    (ordinary(&meta) && meta.is_file() && super::move_file::owned_single(&file, &meta)).then_some((file, meta.len()))
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    // All callers use fixed-size records and constant offsets within those records.
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("four-byte field"))
}

/// A name that only the packed cache of Chromium uses.
pub(super) fn block_name(name: &str) -> bool {
    matches!(name, "index" | "data_0" | "data_1" | "data_2" | "data_3")
        || name
            .strip_prefix("f_")
            .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Recognise a Chromium packed block-file cache directory (`index`, `data_0`..`data_3`,
/// optional `f_xxxxxx` external entry files) and reject any directory containing
/// unexpected files, subdirectories, symlinks or Simple Cache entries.
pub(super) fn blockfile_cache(dir: &Path, stop: &AtomicBool) -> Option<u64> {
    block_bytes(dir, &rules::Limit::unless(stop), BlockCheck::Scan)
}

enum BlockCheck<'a> {
    Scan,
    Restore,
    Reconcile(&'a Target),
}

/// A complete legacy set can be restored but must not be advertised for release.
/// Incomplete sets have no trustworthy held size.
pub(super) fn held_block(held: &Target) -> Option<bool> {
    held.open_block().ok()?;
    let limit = rules::Limit::whole();
    let dir = held.path();
    let size = held.bytes?;
    if block_bytes(&dir, &limit, BlockCheck::Reconcile(held)) == Some(size) {
        // A Finder note isn't a cache member and must not authorise deletion.
        return Some(matches!(dir.join(super::VIEW_NOTE).try_exists(), Ok(false)));
    }
    (block_bytes(&dir, &limit, BlockCheck::Restore) == Some(size)).then_some(false)
}

fn block_bytes(dir: &Path, limit: &rules::Limit, check: BlockCheck<'_>) -> Option<u64> {
    if !local(dir) {
        return None;
    }
    let restoring = matches!(check, BlockCheck::Restore);
    let mut pending = None;
    let mut index = None;
    let mut records = None;
    let mut external = HashMap::new();
    let mut has_data = [false; 4];
    let mut total: u64 = 0;
    let mut entries = 0usize;
    for entry in fs::read_dir(dir).ok()? {
        entries += 1;
        if entries > 50_000 || limit.ended() {
            return None;
        }
        let entry = entry.ok()?;
        let name = entry.file_name();
        let leaf = name.to_str()?;
        if !matches!(check, BlockCheck::Scan) && leaf == super::VIEW_NOTE {
            cache_file(dir, leaf)?;
            continue;
        }
        let name = match (&check, leaf.strip_prefix("pending-")) {
            (BlockCheck::Reconcile(_), Some(name)) if cfg!(unix) && pending.is_none() && block_name(name) => {
                let from = Target::new(&entry.path()).ok()?;
                let to = from.placed(&from.parent, name.to_owned());
                if !matches!(fs::symlink_metadata(to.path()), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
                    return None;
                }
                pending = Some((from, to));
                name
            }
            _ => leaf,
        };
        if !block_name(name) {
            return None;
        }
        let (mut file, len) = cache_file(dir, leaf)?;
        total = total.checked_add(len).filter(|n| *n <= super::MAX_BYTES)?;
        // Older receipts required the four data files and their signatures, not a
        // readable address table. Only returning the same folder can use that rule.
        if restoring {
            if !name.starts_with("f_") {
                let mut magic = [0; 4];
                file.read_exact(&mut magic).ok()?;
                if name == "index" && magic == BLOCKFILE_INDEX_MAGIC {
                    index = Some((file, 0, 0));
                } else if magic == BLOCKFILE_DATA_MAGIC {
                    let slot = name.strip_prefix("data_")?.parse::<usize>().ok()?;
                    *has_data.get_mut(slot)? = true;
                } else {
                    return None;
                }
            }
            continue;
        }
        // Chromium blockfile/disk_format.h and disk_format_base.h. A magic number alone
        // does not distinguish a truncated header or a block file in the wrong slot.
        if name == "index" {
            let mut header = [0; 60];
            file.read_exact(&mut header).ok()?;
            let slots = word(&header, 28);
            let version = word(&header, 4);
            if header[..4] != BLOCKFILE_INDEX_MAGIC
                || !matches!(version, 0x20000 | 0x20001 | 0x30000)
                || word(&header, 8) > i32::MAX as u32
                || word(&header, if version == 0x30000 { 52 } else { 12 }) > i32::MAX as u32
                || !slots.is_power_of_two()
                || !(65536..=1048576).contains(&slots)
                || len != 368 + 4 * u64::from(slots)
                || word(&header, 56) != 0
            {
                return None;
            }
            index = Some((file, slots, word(&header, 8)));
        } else if let Some(slot) = name.strip_prefix("data_") {
            let slot: usize = slot.parse().ok()?;
            let size = [36, 256, 1024, 4096].get(slot).copied()?;
            let mut header = [0; 60];
            file.read_exact(&mut header).ok()?;
            let blocks = word(&header, 20);
            if header[..4] != BLOCKFILE_DATA_MAGIC
                || word(&header, 4) != 0x20000
                || word(&header, 8) != slot as u32
                || word(&header, 12) != size
                || blocks > (8192 - 80) * 8
                || word(&header, 16) > blocks
                || word(&header, 56) != 0
                || len != 8192 + u64::from(size) * u64::from(blocks)
            {
                return None;
            }
            has_data[slot] = true;
            if slot == 1 {
                records = Some((file, blocks));
            }
        } else {
            let number = u32::from_str_radix(name.strip_prefix("f_")?, 16).ok()?;
            if number == 0 || external.insert(0x8000_0000 | number, len).is_some() {
                return None;
            }
        }
    }
    let (mut index, slots, count) = index?;
    if !has_data.iter().all(|present| *present) {
        return None;
    }
    if restoring {
        return Some(total);
    }
    let (mut records, blocks) = records?;
    if count > blocks {
        return None;
    }
    // External files have no magic. Require their exact addresses and sizes in reachable
    // EntryStore records. Follow only BLOCK_256 addresses in data_1 (blockfile/addr.h).
    index.seek(SeekFrom::Start(368)).ok()?;
    let mut seen = vec![false; blocks as usize];
    let mut visited = 0;
    let mut table = [0; 4096];
    for _ in 0..slots / 1024 {
        if limit.ended() {
            return None;
        }
        index.read_exact(&mut table).ok()?;
        for &slot in table.as_chunks::<4>().0 {
            let mut address = u32::from_le_bytes(slot);
            while address != 0 {
                let block = address & 0xffff;
                if limit.ended() || address & 0xfcff_0000 != 0xa001_0000 || *seen.get(block as usize)? {
                    return None;
                }
                seen[block as usize] = true;
                visited += 1;
                let mut entry = [0; 72];
                records.seek(SeekFrom::Start(8192 + 256 * u64::from(block))).ok()?;
                records.read_exact(&mut entry).ok()?;
                let key = word(&entry, 32);
                if !(1..=i32::MAX as u32).contains(&key) || word(&entry, 8) == 0 {
                    return None;
                }
                // Long keys include a trailing zero. The other four streams don't.
                for (len, addr) in std::iter::once((key + 1, word(&entry, 36)))
                    .chain((0..4).map(|i| (word(&entry, 40 + 4 * i), word(&entry, 56 + 4 * i))))
                {
                    let separate = addr >> 28 == 8;
                    if len > i32::MAX as u32
                        || separate != (len > 16384)
                        || separate && external.remove(&addr)? != u64::from(len)
                    {
                        return None;
                    }
                }
                address = word(&entry, 4);
            }
        }
    }
    if visited != count || !external.is_empty() {
        return None;
    }
    // An interruption between isolation and unlink can leave one intact member.
    // Return its name only after the complete set matches. Never resume deletion.
    if let (BlockCheck::Reconcile(held), Some((from, to))) = (check, pending) {
        if held.bytes != Some(total) || held.open_block().is_err() {
            return None;
        }
        super::move_file::move_one(&from, &to).ok()?;
        let _ = super::move_file::sync(dir);
    }
    Some(total)
}

/// Locate an isolated profile or recognise the two indexes required by older receipts.
/// This is never enough to approve a new move or permanent release.
pub(super) fn indexed(dir: &Path) -> bool {
    local(&dir.join("index-dir"))
        && cache_file(dir, "index").is_some_and(|(_, len)| len != 0)
        && cache_file(&dir.join("index-dir"), "the-real-index").is_some_and(|(_, len)| len != 0)
}

/// Chromium Simple Cache: the 24-byte marker is not the real index. Only the unencrypted
/// versions that Chromium can read are recognised. Mode 3 is the shader-cache marker.
fn simple_index(dir: &Path) -> bool {
    let subdir = dir.join("index-dir");
    if !local(&subdir) {
        return false;
    }
    let Some((mut file, 24)) = cache_file(dir, "index") else {
        return false;
    };
    let mut marker = [0; 24];
    file.read_exact(&mut marker).is_ok()
        && marker[..8] == SIMPLE_MAGIC
        && matches!(word(&marker, 8), 8 | 9)
        && (word(&marker, 12) == 0 || word(&marker, 12) == 3 && dir.ends_with("GPUCache"))
        && marker[16..] == [0; 8]
        && real_index(&subdir, None).is_some()
}

/// The index is a pickle: length and CRC followed by metadata, 24 bytes per entry and
/// a timestamp. A move changes the set of files, not this snapshot. Never use the count
/// as authority to move a file. Check the full CRC once per walk, not for each move.
fn real_index(dir: &Path, limit: Option<&rules::Limit>) -> Option<()> {
    let (mut file, len) = cache_file(dir, "the-real-index")?;
    let mut header = [0; 40];
    file.read_exact(&mut header).ok()?;
    let count = word(&header, 20);
    if u64::from(word(&header, 0)) + 8 != len
        || header[8..16] != 0x656e_7465_7220_796f_u64.to_le_bytes()
        || !matches!(word(&header, 16), 8 | 9)
        || word(&header, 24) != 0
        || count > 1_000_000
        || len != 48 + u64::from(count) * 24
        || word(&header, 36) >= 4
    {
        return None;
    }
    let Some(limit) = limit else { return Some(()) };
    let mut crc = !0u32;
    let mut update = |bytes: &[u8]| {
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ if crc & 1 == 0 { 0 } else { 0xedb8_8320 };
            }
        }
    };
    update(&header[8..]);
    let mut bytes = [0; 256 * 24];
    let mut left = count;
    while left > 0 {
        if limit.ended() {
            return None;
        }
        let entries = left.min(256);
        let chunk = &mut bytes[..entries as usize * 24];
        file.read_exact(chunk).ok()?;
        // EntryMetadata::Deserialize accepts only 38 bits of packed size and flags.
        if chunk.as_chunks::<24>().0.iter().any(|entry| word(entry, 20) >= 64) {
            return None;
        }
        update(chunk);
        left -= entries;
    }
    file.read_exact(&mut bytes[..8]).ok()?;
    update(&bytes[..8]);
    (!crc == word(&header, 4)).then_some(())
}

/// Only inspect framing from simple_entry_format.h. Never read keys, URLs or response bodies.
fn simple_entry(mut file: fs::File, len: u64, name: &str, limit: &rules::Limit) -> Option<()> {
    let mut header = [0; 24];
    file.read_exact(&mut header).ok()?;
    let mut start = 24 + u64::from(word(&header, 12));
    if header[..8] != SIMPLE_MAGIC || word(&header, 20) != 0 || start <= 24 || start > len || len > super::MAX_BYTES {
        return None;
    }
    if name.ends_with("_s") {
        if word(&header, 8) != 9 {
            return None;
        }
        for _ in 0..100_000 {
            if limit.ended() {
                return None;
            }
            let mut range = [0; 32];
            file.seek(SeekFrom::Start(start)).ok()?;
            file.read_exact(&mut range).ok()?;
            let offset = u64::from_le_bytes(range[8..16].try_into().ok()?);
            let size = u64::from_le_bytes(range[16..24].try_into().ok()?);
            if range[..8] != 0xeb97_bf01_6553_676b_u64.to_le_bytes()
                || word(&range, 28) != 0
                || size == 0
                || offset.checked_add(size).is_none()
            {
                return None;
            }
            start = start.checked_add(32)?.checked_add(size)?;
            if start == len {
                return Some(());
            }
            if start > len {
                return None;
            }
        }
        return None;
    }
    if word(&header, 8) != 5 {
        return None;
    }
    // File 0 has two streams. A key digest may precede the last footer only.
    let mut end = len;
    for stream in 0..if name.ends_with("_0") { 2 } else { 1 } {
        let mut footer = [0; 24];
        end = end.checked_sub(24).filter(|end| *end >= start)?;
        file.seek(SeekFrom::Start(end)).ok()?;
        file.read_exact(&mut footer).ok()?;
        let flags = word(&footer, 8);
        let size = word(&footer, 16);
        if footer[..8] != SIMPLE_EOF || flags > 3 || size > i32::MAX as u32 || word(&footer, 20) != 0 {
            return None;
        }
        if stream == 0 && name.ends_with("_0") {
            end = end.checked_sub(u64::from(size) + if flags & 2 == 0 { 0 } else { 32 })?;
        } else if size != 0 || flags & 2 != 0 {
            return None;
        }
    }
    Some(())
}

/// A split index can survive a change of format. Any unknown, damaged or linked neighbour
/// vetoes the store, including files too recent to be offered and files inside index-dir.
fn unmixed(dir: &Path, limit: &rules::Limit) -> bool {
    let subdir = dir.join("index-dir");
    if !local(&subdir) || real_index(&subdir, Some(limit)).is_none() {
        return false;
    }
    let Ok(mut indexes) = fs::read_dir(subdir) else {
        return false;
    };
    if !matches!(indexes.next(), Some(Ok(entry)) if entry.file_name() == "the-real-index") || indexes.next().is_some() {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else { return false };
    entries.enumerate().all(|(at, entry)| {
        if at >= 100_000 || limit.ended() {
            return false;
        }
        let Ok(entry) = entry else { return false };
        let name = entry.file_name();
        let Some(name) = name.to_str() else { return false };
        if matches!(name, "index" | "index-dir") {
            return true;
        }
        Kind::Chromium.matches(name)
            && cache_file(dir, name)
                .and_then(|(file, len)| simple_entry(file, len, name, limit))
                .is_some()
    })
}

/// Recovery renames files to receipt IDs. The original leaf determines the stream format.
pub(super) fn held_entry(item: &Pick, held: &Target, stop: &AtomicBool) -> bool {
    !item.kind.simple()
        || item.kind.matches(&item.target.leaf)
            && held.identity == item.target.identity
            && held.open().is_ok_and(|file| {
                simple_entry(file, held.identity.len, &item.target.leaf, &rules::Limit::unless(stop)).is_some()
            })
}

/// A previously held file may predate today's checks. Never put it into a store
/// that has switched to a packed or SQL backend, even if the old indexes survived.
fn compatible(dir: &Path, limit: &rules::Limit) -> bool {
    let Ok(entries) = fs::read_dir(dir) else { return false };
    entries.enumerate().all(|(at, entry)| {
        if at >= 100_000 || limit.ended() {
            return false;
        }
        let Ok(entry) = entry else { return false };
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name == "index" {
            let Some((mut file, len)) = cache_file(dir, "index") else {
                return false;
            };
            let mut head = [0; 24];
            return file.read_exact(&mut head[..len.min(24) as usize]).is_ok()
                && head[..4] != BLOCKFILE_INDEX_MAGIC
                && !head.starts_with(b"SQLCache")
                && (head[..8] != SIMPLE_MAGIC || word(&head, 8) <= 9 && word(&head, 20) == 0);
        }
        !name.starts_with("sqldb") && !name.starts_with("data_") && !block_name(&name)
    })
}

pub(super) struct Source {
    pub home: PathBuf,
    pub label: String,
    pub dir: PathBuf,
    pub kind: Kind,
    pub locks: Vec<PathBuf>,
}
impl Source {
    /// The strongest sign that the lock files give.
    fn marker(&self) -> std::result::Result<Marker, &'static str> {
        let browser = matches!(self.kind, Kind::Chromium | Kind::Firefox) && !self.in_table();
        if browser && self.locks.is_empty() {
            return Err(UNVERIFIED);
        }
        let mut found = Marker::Free;
        for path in &self.locks {
            if browser {
                // Without the folder of the locks, a missing lock says nothing.
                path.parent().map_or(Err("Missing"), directory).map_err(|status| {
                    if status == "Missing" {
                        UNVERIFIED
                    } else {
                        status
                    }
                })?;
            }
            match markers::read(path, browser)? {
                Marker::Free => {}
                Marker::Left if found == Marker::Held => {}
                sign => found = sign,
            }
        }
        Ok(found)
    }

    fn locked(&self) -> bool {
        !matches!(self.marker(), Ok(Marker::Free | Marker::Left))
    }
    // Supporting evidence can disappear after review. Recheck the index, user
    // profile and lock files on every operation, not just during discovery.
    fn verified(&self) -> bool {
        self.profile_present() && (!self.kind.simple() || simple_index(&self.dir))
    }

    fn profile_present(&self) -> bool {
        self.kind != Kind::Script
            || self
                .dir
                .parent()
                .and_then(Path::parent)
                .is_some_and(|profile| local(&profile.join("User")))
    }

    fn app_busy(&self) -> bool {
        let names: &[&str] = match self.kind {
            Kind::Script => match self.label.as_str() {
                "VS Code · compiled scripts" => &["code", "code helper", "visual studio code", "electron"],
                "VSCodium · compiled scripts" => &["codium", "codium helper", "vscodium", "electron"],
                "Cursor · compiled scripts" => &["cursor", "cursor helper", "electron"],
                "Windsurf · compiled scripts" => &["windsurf", "windsurf helper", "electron"],
                _ => return true,
            },
            Kind::Chromium | Kind::ChromiumBlock => {
                if self.label.starts_with("Chrome · ") {
                    &["chrome", "google chrome"]
                } else if self.label.starts_with("Chromium · ") {
                    // The Snap, the Flatpak and the Windows version run as `chrome`.
                    &["chromium", "chromium-browse", "chrome"]
                } else if self.label.starts_with("Edge · ") {
                    &["msedge", "microsoft edge"]
                } else if self.label.starts_with("Brave · ") {
                    &["brave", "brave browser"]
                } else if self.label.starts_with("Vivaldi · ") {
                    &["vivaldi", "vivaldi-bin"]
                } else {
                    match rules::rule_by_name(&self.label) {
                        Some(rule) if !rule.app_processes.is_empty() => rule.app_processes,
                        _ => return true,
                    }
                }
            }
            // Each channel has an ending of its own, such as `firefox-bin` or `firefox-esr`.
            Kind::Firefox => &["firefox*"],
            Kind::Leftover | Kind::LeftoverBlock => {
                let lower = self.label.to_ascii_lowercase();
                if lower.contains("discord") {
                    &["discord", "electron"]
                } else if lower.contains("slack") {
                    &["slack", "electron"]
                } else if lower.contains("obsidian") {
                    &["obsidian", "electron"]
                } else if lower.contains("vscodium") || lower == "codium" {
                    &["codium", "codium helper", "vscodium", "electron"]
                } else if lower.contains("cursor") {
                    &["cursor", "cursor helper", "electron"]
                } else if lower.contains("windsurf") {
                    &["windsurf", "windsurf helper", "electron"]
                } else if lower.contains("visual studio code") || lower.starts_with("code") {
                    &["code", "code helper", "visual studio code", "electron"]
                } else {
                    &["electron"]
                }
            }
            Kind::SafeCache => match rules::rule_by_name(&self.label) {
                Some(rule) if rule.app_processes.is_empty() => return false,
                Some(rule) => rule.app_processes,
                None => return true,
            },
            _ => return false,
        };
        super::super::activity::may_be_running(names)
    }

    fn in_table(&self) -> bool {
        rules::rule_by_name(&self.label).is_some_and(|rule| !rules::built_in(rule))
    }

    /// A missing or stale marker alone never establishes that a browser is closed.
    fn needs_closed_app(&self) -> bool {
        matches!(
            self.kind,
            Kind::Script | Kind::SafeCache | Kind::Chromium | Kind::Firefox | Kind::Leftover
        ) && rules::tool(&self.label).is_none()
    }

    fn in_use(&self) -> bool {
        self.locked()
            || match rules::tool(&self.label) {
                Some(tool) => tool.activity() == ToolActivity::Open,
                None => self.needs_closed_app() && self.app_busy(),
            }
    }

    fn accepts(&self, p: &Path) -> bool {
        self.accepts_record(p)
            && p.strip_prefix(&self.dir)
                .is_ok_and(|rel| self.kind.companions(&self.home, &self.dir, rel))
    }

    // Companion files in the original folder may have gone since the move.
    pub(super) fn accepts_record(&self, p: &Path) -> bool {
        if rules::is_trap_path(p) {
            return false;
        }
        if matches!(self.kind, Kind::SafeCache | Kind::OldInstaller) {
            if let Some(rule) = rules::rule_by_name(&self.label) {
                return rules::rule_accepts_file(rule, &self.dir, p);
            }
        }
        p.strip_prefix(&self.dir).ok().is_some_and(|rel| {
            let parts = rel.components().count();
            let n = self.kind.depth();
            parts == n + 1
                && rel
                    .components()
                    .take(n)
                    .enumerate()
                    .all(|(level, c)| c.as_os_str().to_str().is_some_and(|s| self.kind.cache_dir(level, s)))
                && p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| self.kind.matches(s))
        })
    }
}
pub(super) fn local(dir: &Path) -> bool {
    directory(dir).is_ok()
}

// Check each parent before addressing its children. Only an absent entry
// under readable, local parents counts as a missing source.
fn directory(dir: &Path) -> std::result::Result<(), &'static str> {
    use std::path::Component;

    if !dir.is_absolute() || dir.components().any(|c| c == Component::ParentDir) {
        return Err("Missing or unavailable");
    }
    #[cfg(windows)]
    if !matches!(dir.components().nth(1), Some(Component::RootDir)) || !super::super::apps::fixed_drive(dir) {
        return Err("Missing or unavailable");
    }
    // A canonical Windows path starts with a verbatim prefix. The bare prefix
    // (\\?\C:) can already be absolute in Rust, but only \\?\C:\ is a directory
    // root. Borrow the real ancestors so we never probe a drive device or
    // normalise an intermediate path before checking it for redirection.
    let ancestors: Vec<_> = dir.ancestors().collect();
    for parent in ancestors.into_iter().rev() {
        match fs::symlink_metadata(parent) {
            Ok(m) if m.is_dir() && ordinary(&m) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err("Missing"),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Err("Not allowed"),
            _ => return Err("Missing or unavailable"),
        }
    }
    Ok(())
}

fn sources(home: &Path, browser: bool) -> Vec<Source> {
    let mut list = Vec::new();
    #[cfg(target_os = "macos")]
    let cache = home.join("Library/Caches");
    #[cfg(windows)]
    let cache = home.join("AppData/Local");
    #[cfg(target_os = "linux")]
    let cache = home.join(".cache");
    if !browser {
        let mut add = |name: &str, dir: PathBuf, kind: Kind| {
            list.push(Source {
                home: home.to_path_buf(),
                label: name.into(),
                dir,
                kind,
                locks: vec![],
            })
        };
        if cfg!(target_os = "linux") {
            for size in ["normal", "large", "x-large", "xx-large"] {
                add(
                    &format!("Thumbnail cache · {size}"),
                    cache.join("thumbnails").join(size),
                    Kind::Thumbnail,
                );
            }
        }
        if cfg!(target_os = "macos") {
            add("Homebrew downloads", cache.join("Homebrew/downloads"), Kind::Brew);
        }
        let npm = if cfg!(windows) {
            cache.join("npm-cache")
        } else {
            home.join(".npm")
        };
        add("npm downloads", npm.join("_cacache/content-v2/sha512"), Kind::Npm);
        let pip = if cfg!(windows) {
            cache.join("pip/Cache")
        } else {
            cache.join("pip")
        };
        add("pip downloads", pip.join("http-v2"), Kind::Pip);
        add("Cargo downloads", home.join(".cargo/registry/cache"), Kind::Cargo);
        let composer = if cfg!(windows) {
            "Composer/files"
        } else {
            "composer/files"
        };
        add("Composer downloads", cache.join(composer), Kind::Composer);
        add("Go module downloads", home.join("go/pkg/mod/cache/download"), Kind::Go);
        // Compiled JavaScript has its own Chromium store, separate from remote
        // page content, settings, source, extensions, chat and editor backups.
        let config = home.join(if cfg!(target_os = "macos") {
            "Library/Application Support"
        } else if cfg!(windows) {
            "AppData/Roaming"
        } else {
            ".config"
        });
        for (app, folder) in [
            ("VS Code", "Code"),
            ("VSCodium", "VSCodium"),
            ("Cursor", "Cursor"),
            ("Windsurf", "Windsurf"),
        ] {
            let profile = config.join(folder);
            let dir = profile.join("Code Cache/js");
            let locks = [
                "SingletonLock",
                "SingletonSocket",
                "SingletonCookie",
                "lockfile",
                "LOCK",
            ]
            .into_iter()
            .map(|name| profile.join(name))
            .chain([dir.join("LOCK")])
            .collect();
            list.push(Source {
                home: home.to_path_buf(),
                label: format!("{app} · compiled scripts"),
                kind: Kind::Script,
                dir,
                locks,
            });
        }
        list.extend(rules::extra_rule_sources(home, false));
        return list;
    }
    profiles::find(home).sources
}

pub(super) struct Scan {
    pub picks: Vec<Pick>,
    pub sources: Vec<CareSource>,
    pub skipped: usize,
    pub limited: bool,
}

fn old_enough(target: &Target, kind: Kind) -> bool {
    target.identity.len > 0
        && target
            .identity
            .modified()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|t| t >= Duration::from_secs(kind.days() * 86400))
}
pub(super) fn home() -> Result<PathBuf> {
    let h = std::env::home_dir().ok_or_else(invalid)?;
    if !local(&h) {
        return Err(invalid());
    }
    h.canonicalize().map_err(|_| invalid())
}

#[derive(PartialEq, Eq)]
struct DirectoryStamp {
    modified: SystemTime,
    len: u64,
    #[cfg(unix)]
    changed: (i64, i64),
}

impl DirectoryStamp {
    fn read(path: &Path) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(path).ok()?;
        if !meta.is_dir() || !ordinary(&meta) {
            return None;
        }
        Some(Self {
            modified: meta.modified().ok()?,
            len: meta.len(),
            #[cfg(unix)]
            changed: (meta.ctime(), meta.ctime_nsec()),
        })
    }
}

#[derive(PartialEq, Eq)]
struct StoreStamp {
    folder: DirectoryStamp,
    indexes: Option<DirectoryStamp>,
    marker: Option<super::Identity>,
    index: Option<super::Identity>,
    restoring: bool,
}

impl StoreStamp {
    fn read(dir: &Path, restoring: bool) -> Option<Self> {
        let sub = dir.join("index-dir");
        let absent = |path: &Path| {
            restoring && matches!(fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        };
        let identity = |parent: &Path, name: &str| {
            if absent(&parent.join(name)) {
                return Some(None);
            }
            let (file, _) = cache_file(parent, name)?;
            Some(Some(super::Identity::of_file(&file).ok()?))
        };
        let indexes = if absent(&sub) {
            None
        } else {
            Some(DirectoryStamp::read(&sub)?)
        };
        Some(Self {
            folder: DirectoryStamp::read(dir)?,
            indexes,
            marker: identity(dir, "index")?,
            index: identity(&sub, "the-real-index")?,
            restoring,
        })
    }
}

struct CheckedStore {
    stamp: StoreStamp,
    valid: bool,
    #[cfg(target_os = "linux")]
    changes: Option<(fs::File, i32)>,
}

impl CheckedStore {
    // Linux can give a rename and the next file creation identical directory timestamps.
    // Watch both directions: another rename can arrive alongside our own, including during Undo.
    #[cfg(target_os = "linux")]
    fn watch(dir: &Path, stamp: &StoreStamp) -> Option<(fs::File, i32)> {
        use std::os::{fd::FromRawFd, unix::ffi::OsStrExt};
        // SAFETY: the descriptor, if valid, is owned only by this File.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        // SAFETY: checked above; dropping the file removes both watches.
        let file = unsafe { fs::File::from_raw_fd(fd) };
        let add = |path: &Path| {
            let mask = libc::IN_ONLYDIR
                | libc::IN_DONT_FOLLOW
                | libc::IN_CREATE
                | libc::IN_DELETE
                | libc::IN_MODIFY
                | libc::IN_ATTRIB
                | libc::IN_MOVE_SELF
                | libc::IN_MOVED_TO
                | libc::IN_MOVED_FROM;
            let name = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
            // SAFETY: the open descriptor and terminated path outlive the call.
            let wd = unsafe { libc::inotify_add_watch(fd, name.as_ptr(), mask) };
            (wd >= 0).then_some(wd)
        };
        let folder = add(dir)?;
        if stamp.indexes.is_some() {
            add(&dir.join("index-dir"))?;
        }
        Some((file, folder))
    }

    #[cfg(target_os = "linux")]
    fn only_move(&mut self, leaf: &str) -> bool {
        let Some((file, folder)) = &mut self.changes else {
            return false;
        };
        let mut events = [0; 4096];
        let Ok(n) = file.read(&mut events) else { return false };
        // inotify_event has four native 32-bit fields: watch, mask, cookie and padded name length.
        // The first record must fill the read. A second record invalidates the whole check.
        let Some((header, name)) = events[..n].split_first_chunk::<16>() else {
            return false;
        };
        let expected = if self.stamp.restoring {
            libc::IN_MOVED_TO
        } else {
            libc::IN_MOVED_FROM
        };
        header[..4] == folder.to_ne_bytes()
            && header[4..8] == expected.to_ne_bytes()
            && header[12..] == (name.len() as u32).to_ne_bytes()
            && std::ffi::CStr::from_bytes_until_nul(name).is_ok_and(|s| s.to_bytes() == leaf.as_bytes())
    }

    fn unchanged(&self, stamp: &StoreStamp) -> bool {
        let unchanged = self.stamp == *stamp;
        #[cfg(target_os = "linux")]
        let unchanged = unchanged
            && self.changes.as_ref().is_some_and(|watch| {
                (&watch.0)
                    .read(&mut [0; 4096])
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock)
            });
        unchanged
    }
}

// Resolve the catalogue once per operation rather than enumerating every
// other browser profile for each of thousands of selected entries.
#[derive(Default)]
pub(super) struct Rules<'a> {
    sources: Vec<Source>,
    /// Ends the look into a large folder, which can take seconds.
    stop: Option<&'a AtomicBool>,
    /// An operation starts with fresh walks. Moving entries changes directory times, so
    /// check the chosen file, indexes and locks again without rewalking all its neighbours.
    checked_stores: HashMap<PathBuf, CheckedStore>,
    idle: Idle,
}

/// The processes that were open when the person said that nothing is installing.
pub(super) type Idle = HashMap<CareProgram, Processes>;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum ToolUse {
    Free,
    /// Only the person can say whether these open programs are installing or building something.
    Ask(Vec<CareProgram>),
    Busy,
}

/// Keep the distinction between an open tool and a shared program that needs an answer.
pub(super) fn tool_use(source: &str) -> ToolUse {
    match rules::tool(source).map(|tool| tool.activity()) {
        Some(ToolActivity::Shared(open)) => ToolUse::Ask(sorted(open.into_keys())),
        Some(ToolActivity::Open) => ToolUse::Busy,
        _ => ToolUse::Free,
    }
}

fn sorted(programs: impl Iterator<Item = CareProgram>) -> Vec<CareProgram> {
    let mut programs: Vec<_> = programs.collect();
    programs.sort();
    programs
}

impl<'a> Rules<'a> {
    pub(super) fn for_picks(items: &[Pick], idle: Idle, stop: &'a AtomicBool) -> Self {
        let sources = items
            .first()
            .zip(home().ok())
            .map(|(item, home)| Self::resolve(&home, item))
            .unwrap_or_default();
        Self {
            sources,
            stop: Some(stop),
            idle,
            ..Self::default()
        }
    }

    fn resolve(home: &Path, item: &Pick) -> Vec<Source> {
        match item.kind {
            Kind::Leftover | Kind::LeftoverBlock => leftovers::source(home, &item.source).into_iter().collect(),
            Kind::Copy | Kind::Project | Kind::ProjectFolder | Kind::CacheFolder => vec![],
            Kind::OldInstaller => rules::installer_source(home).into_iter().collect(),
            kind => sources(
                home,
                rules::rule_by_name(&item.source).map_or(
                    matches!(kind, Kind::Firefox | Kind::Chromium | Kind::ChromiumBlock),
                    |rule| rule.browser,
                ),
            ),
        }
    }

    /// For a question before anything changes. It can't approve a move.
    pub(super) fn for_tools(idle: Idle) -> Self {
        Self {
            idle,
            ..Self::default()
        }
    }

    /// Whether the package or build tool that owns this cache may be working with it.
    pub(super) fn tool_use(&mut self, item: &Pick) -> ToolUse {
        let Some(tool) = rules::tool(&item.source) else {
            return ToolUse::Free;
        };
        match tool.activity() {
            ToolActivity::Closed => ToolUse::Free,
            ToolActivity::Open => ToolUse::Busy,
            // A process that started after the answer needs a new answer.
            ToolActivity::Shared(mut now) => {
                now.retain(|program, open| !self.idle.get(program).is_some_and(|seen| open.is_subset(seen)));
                if now.is_empty() {
                    ToolUse::Free
                } else {
                    ToolUse::Ask(sorted(now.into_keys()))
                }
            }
        }
    }

    /// A successful move changes only the parent of the selected file. Never accept
    /// an index change here: it must trigger a fresh walk before another move.
    pub(super) fn moved(&mut self, item: &Pick) {
        if !item.kind.simple() {
            return;
        }
        let dir = &item.target.parent.path;
        // Read the stamp first so the watch also accounts for changes up to that read.
        #[cfg(target_os = "linux")]
        if let Some(store) = self.checked_stores.get_mut(dir) {
            if let Some(folder) =
                DirectoryStamp::read(dir).filter(|_| store.valid && store.only_move(&item.target.leaf))
            {
                store.stamp.folder = folder;
                return;
            }
        }
        self.checked_stores.remove(dir);
    }

    /// Whether a held item may go back to its own place.
    pub(super) fn restorable(&mut self, item: &Pick, held: &Target) -> bool {
        match item.kind {
            Kind::ProjectFolder | Kind::CacheFolder => held.open_dir().is_ok(),
            _ => self.known(item, Some(held)),
        }
    }

    pub(super) fn eligible(&mut self, item: &Pick) -> bool {
        let limit = self.stop.map_or_else(rules::Limit::whole, rules::Limit::unless);
        self.known(item, None)
            && (!item.kind.simple() || item.target.open().is_ok_and(|file| {
                simple_entry(file, item.target.identity.len, &item.target.leaf, &limit).is_some()
            }))
            && rules::rule_by_name(&item.source)
                .is_none_or(|rule| rules::matches_content(rule, &item.target.path(), &item.target))
            // Reading a large folder takes time, so this comes last.
            && self.tool_use(item) == ToolUse::Free
    }

    fn known(&mut self, item: &Pick, held: Option<&Target>) -> bool {
        if !local(&item.target.parent.path)
            || (item.kind.simple() || item.kind.is_block()) && item.target.parent.check().is_err()
        {
            return false;
        }
        let whole = self.stop.map_or_else(rules::Limit::whole, rules::Limit::unless);
        if item.kind == Kind::ProjectFolder {
            let path = item.target.path();
            return rules::eligible_project_build_dir(&path, &whole).is_ok() && item.target.open_dir().is_ok();
        }
        if item.kind == Kind::CacheFolder {
            let (Some(rule), Ok(home)) = (rules::rule_by_name(&item.source), home()) else {
                return false;
            };
            return !super::super::activity::may_be_running(rule.app_processes)
                && rules::eligible_cache_folder(rule, &home.join(rule.place), &item.target.path(), &whole).is_ok()
                && item.target.open_dir().is_ok();
        }
        if item.kind.is_folder() {
            let path = item.target.path();
            let base_kind = match item.kind {
                Kind::ChromiumBlock => Kind::Chromium,
                Kind::LeftoverBlock => Kind::Leftover,
                _ => return false,
            };
            if let Some(held) = held {
                if held.identity != item.target.identity
                    || held.open_block().is_err()
                    || !block_bytes(&held.path(), &whole, BlockCheck::Restore)
                        .is_some_and(|size| item.target.bytes == Some(size))
                {
                    return false;
                }
                // A packaged installation can disappear from discovery when its only
                // cache moves. Check the original profile and its locks directly.
                let mut source = if let Some(owner) = self
                    .sources
                    .iter()
                    .find(|s| s.kind == base_kind && s.dir == path && s.label == item.source)
                {
                    Source {
                        home: owner.home.clone(),
                        dir: path,
                        kind: base_kind,
                        label: item.source.clone(),
                        locks: owner.locks.clone(),
                    }
                } else {
                    if base_kind != Kind::Chromium {
                        return false;
                    }
                    let Some(home) = self.sources.first().map(|s| s.home.clone()).or_else(|| home().ok()) else {
                        return false;
                    };
                    let Some(source) = chromium_receipt(&home, &path, &item.source, true) else {
                        return false;
                    };
                    source
                };
                // The cache itself is in Recovery. Only the installation locks remain.
                source.locks.retain(|p| p.parent() != Some(&source.dir));
                return !source.locked() && !source.app_busy();
            }
            let Some(source) = self
                .sources
                .iter()
                .find(|s| s.kind == base_kind && s.label == item.source && s.dir == path)
            else {
                return false;
            };
            if source.locked() {
                return false;
            }
            return block_bytes(&path, &whole, BlockCheck::Scan).is_some_and(|size| item.target.bytes == Some(size))
                && item.target.open_block().is_ok()
                && !source.locked()
                && !source.app_busy();
        }
        let min_days = rules::rule_by_name(&item.source)
            .map(|r| r.min_days)
            .unwrap_or_else(|| item.kind.days());
        if !rules::older_than_days(&item.target, min_days) {
            return false;
        }
        if item.kind == Kind::Project {
            return project::eligible(item);
        }
        let path = item.target.path();
        let Some(source) = self.sources.iter().find(|s| {
            // The number or name shown for a profile can change after the move. Its folder decides.
            let profile = matches!(item.kind, Kind::Firefox | Kind::Chromium);
            s.kind == item.kind && (profile || s.label == item.source) && s.accepts(&path)
        }) else {
            return false;
        };
        if source.locked() {
            return false;
        }
        if source.kind.simple() {
            if let Some(held) = held {
                let needs_indexes =
                    source.kind != Kind::Chromium || source.in_table() || source.label.starts_with("Vivaldi · ");
                if held.identity != item.target.identity
                    || held.open().is_err()
                    || !source.profile_present()
                    || needs_indexes && !indexed(&source.dir)
                {
                    return false;
                }
            } else if !source.verified() {
                return false;
            }
            let restoring = held.is_some();
            let Some(stamp) = StoreStamp::read(&source.dir, restoring) else {
                return false;
            };
            let valid = match self.checked_stores.get(&source.dir) {
                Some(previous) if previous.unchanged(&stamp) => previous.valid,
                _ => {
                    #[cfg(target_os = "linux")]
                    let changes = CheckedStore::watch(&source.dir, &stamp);
                    let valid = if restoring {
                        compatible(&source.dir, &whole)
                    } else {
                        unmixed(&source.dir, &whole)
                    };
                    if StoreStamp::read(&source.dir, restoring).as_ref() != Some(&stamp) || source.locked() {
                        self.checked_stores.remove(&source.dir);
                        return false;
                    }
                    // Windows can report the same directory time and length before and after
                    // a neighbour appears or disappears. Never reuse either verdict there.
                    if !cfg!(windows) {
                        self.checked_stores.insert(
                            source.dir.clone(),
                            CheckedStore {
                                stamp,
                                valid,
                                #[cfg(target_os = "linux")]
                                changes,
                            },
                        );
                    }
                    valid
                }
            };
            if !valid {
                return false;
            }
        }
        !source.needs_closed_app() || !source.app_busy()
    }
}

pub(super) fn first_file(dir: &Path) -> Option<PathBuf> {
    rules::first_regular_file(dir)
}

pub(super) fn what_comes_back(source: &str) -> Option<&'static str> {
    rules::rule_by_name(source).map(|rule| rule.what_comes_back)
}

/// Suggestions are narrower than automatic release. A browser download or an editor the person
/// must choose explicitly can still be released later if they choose to move it now.
pub(super) fn decision(item: &Pick, blocked: Option<&'static str>, usage: &ToolUse, checked: bool) -> CareDecision {
    let rule = rules::rule_by_name(&item.source);
    let browser = rule.map_or(
        matches!(item.kind, Kind::Chromium | Kind::ChromiumBlock | Kind::Firefox),
        |r| r.browser,
    );
    let group = if browser {
        CareGroup::Browser
    } else if item.kind.package() || item.kind != Kind::ProjectFolder && rules::tool(&item.source).is_some() {
        CareGroup::Packages
    } else if item.kind.rebuilds() && rule.is_some_and(|r| r.risk == rules::Risk::Rebuilds) {
        CareGroup::Cache
    } else {
        CareGroup::Other
    };
    let eligible = blocked.is_none() && *usage != ToolUse::Busy && item.kind != Kind::Thumbnail;
    let discardable = eligible && item.kind.discardable() && item.keeper.is_none();
    let suggested = discardable
        && checked
        && *usage == ToolUse::Free
        && item.releases()
        && rule.is_some_and(|r| {
            r.kind == item.kind
                && r.system.matches(rules::System::current())
                && !r.browser
                && match r.pattern {
                    rules::Pattern::EditorScripts => {
                        matches!(r.name, "VS Code · compiled scripts" | "VSCodium · compiled scripts")
                    }
                    rules::Pattern::ChromiumCache => r.name == "VS Code · GPU cache",
                    rules::Pattern::VerifiedThumbnails | rules::Pattern::HashedBuildFiles => true,
                    _ => false,
                }
        });
    let reason = blocked.unwrap_or_else(|| match usage {
        ToolUse::Busy => "The tool may be in use. Close it and check again.",
        ToolUse::Ask(_) => "Check that nothing is building or installing first.",
        ToolUse::Free if !checked && item.kind.rebuilds() => "The check was incomplete. Review this item first.",
        ToolUse::Free if browser => "Your browser may need to download pages again.",
        ToolUse::Free if item.kind.package() => "Offline installs may need this download.",
        ToolUse::Free => match item.kind {
            Kind::Copy => "The matching copy you chose to keep stays in place.",
            Kind::Leftover | Kind::LeftoverBlock => "Review this cache from a removed app.",
            Kind::Project | Kind::ProjectFolder => "Check that you can rebuild these project files.",
            _ => rule.map_or("Review this item first.", |r| r.what_comes_back),
        },
    });
    CareDecision {
        eligible,
        suggested,
        destination: if item.kind.trashable() {
            CareDestination::Trash
        } else {
            CareDestination::Recovery
        },
        reversible: eligible,
        reason,
        group,
        area: None,
        discardable,
        typed: item.typed(),
    }
}

/// Only these may be freed later without another question.
pub(super) fn released_later(item: &Pick) -> bool {
    item.kind.rebuilds()
        && rules::rule_by_name(&item.source).map_or(item.kind != Kind::SafeCache, |rule| {
            rule.risk == rules::Risk::Rebuilds && rule.disposal == rules::Disposal::OneClickDelete
        })
}

#[cfg(test)]
pub(super) fn rules_at(home: &Path, item: &Pick) -> Rules<'static> {
    Rules {
        sources: Rules::resolve(home, item),
        ..Rules::default()
    }
}

#[cfg(test)]
pub(super) fn eligible_at(home: &Path, item: &Pick) -> bool {
    rules_at(home, item).eligible(item)
}

pub(super) fn discover(browser: bool, protected: bool, personal: bool, stop: &AtomicBool) -> Result<Scan> {
    // Browser profile discovery itself can trigger an OS prompt.
    if browser && protected {
        let found = profiles::find(&home()?);
        let mut result = scan(found.sources, stop)?;
        result
            .sources
            .extend(found.gaps.into_iter().map(|(name, status)| unread(name, status)));
        return Ok(result);
    }
    let mut result = if browser {
        scan(Vec::new(), stop)?
    } else {
        scan(
            sources(&home()?, false)
                .into_iter()
                .filter(|s| {
                    let rule = rules::rule_by_name(&s.label);
                    (protected || s.kind != Kind::Script && !rule.is_some_and(|r| r.needs_protected))
                        && (personal || !rule.is_some_and(|r| r.pattern == rules::Pattern::VerifiedThumbnails))
                })
                .collect(),
            stop,
        )?
    };
    if !protected {
        let name = if browser { "Browser profiles" } else { "Editor caches" };
        result.sources.push(unread(name.into(), "Permission needed"));
    }
    Ok(result)
}

/// A place that gave nothing, with the reason as its status.
fn unread(name: String, status: &str) -> CareSource {
    CareSource {
        name,
        status: status.into(),
        count: 0,
        waiting: None,
        returns: None,
        excluded: vec![],
    }
}

/// Whole build folders, whole tool caches and old installers. They all go to the system Trash,
/// so they are never in one group with caches that can be freed at once.
pub(super) fn folders(protected: bool, personal: bool, stop: &AtomicBool) -> Result<Scan> {
    let home = home()?;
    let installers = personal.then(|| rules::installer_source(&home)).flatten();
    let mut result = scan(installers.into_iter().collect(), stop)?;
    let (picks, sources) = rules::discover_cache_folders(&home, protected, stop);
    result.picks.extend(picks);
    result.sources.extend(sources);
    if personal {
        let (picks, source) = rules::discover_project_build_dirs(&home, stop);
        result.picks.extend(picks);
        result.sources.push(source);
    } else {
        result.sources.push(CareSource {
            name: "Projects and installers".into(),
            status: "Permission needed".into(),
            count: 0,
            waiting: None,
            returns: None,
            excluded: vec![],
        });
    }
    if stop.load(Relaxed) {
        return Err(FfError::Cancelled);
    }
    Ok(result)
}

// Keep a single directory reader per active source. Alternating entries lets a smaller
// cache or a later browser profile appear even when the first cache fills a whole batch.
struct Walk {
    source: Source,
    rule: Option<&'static rules::Rule>,
    simple_root: Option<Root>,
    pending: Vec<(PathBuf, usize)>,
    current: Option<(fs::ReadDir, usize)>,
    status: &'static str,
    locked: bool,
    waiting: CacheWait,
    picks: Vec<Pick>,
}

impl Walk {
    fn new(source: Source, limit: &rules::Limit) -> Self {
        let mut pending = vec![];
        let mut picks = vec![];
        let mut waiting = CacheWait::default();
        let status = if let Err(status) = directory(&source.dir) {
            status
        } else if let Err(status) = source.marker() {
            status
        } else if matches!(source.kind, Kind::Chromium | Kind::Leftover) {
            if let Some(bytes) = block_bytes(&source.dir, limit, BlockCheck::Scan) {
                if source.locked() || source.app_busy() {
                    waiting.locked = bytes;
                    "In use or locked"
                } else if let Ok(target) = Target::new_dir(&source.dir, bytes) {
                    let kind = if source.kind == Kind::Chromium {
                        Kind::ChromiumBlock
                    } else {
                        Kind::LeftoverBlock
                    };
                    picks.push(Pick {
                        id: ff_jobs::id(),
                        source: source.label.clone(),
                        kind,
                        target,
                        keeper: None,
                    });
                    "Checked"
                } else {
                    "Partial"
                }
            } else if source.in_use() {
                if source.verified() {
                    pending.push((source.dir.clone(), 0));
                }
                "In use or locked"
            } else if !source.verified() || !unmixed(&source.dir, limit) {
                UNVERIFIED
            } else {
                pending.push((source.dir.clone(), 0));
                "Checked"
            }
        } else if source.in_use() {
            // Metadata only. A locked walk never creates a selectable item, even
            // when a later read error changes its display status to Partial.
            if source.verified() {
                pending.push((source.dir.clone(), 0));
            }
            "In use or locked"
        } else if !source.verified() || source.kind.simple() && !unmixed(&source.dir, limit) {
            UNVERIFIED
        } else {
            pending.push((source.dir.clone(), 0));
            "Checked"
        };
        Self {
            rule: rules::rule_by_name(&source.label),
            simple_root: None,
            source,
            pending,
            current: None,
            status,
            locked: status == "In use or locked",
            waiting,
            picks,
        }
    }

    fn active(&self) -> bool {
        self.current.is_some() || !self.pending.is_empty()
    }

    // Simple stores are flat. Bind their parent once, but still validate each name and
    // opened file independently. Target::open rechecks the canonical path and parent key.
    fn simple_target(parent: &Root, name: std::ffi::OsString) -> Result<Target> {
        if !local(&parent.path) {
            return Err(invalid());
        }
        Target::from_parent(parent.clone(), name.into_string().map_err(|_| invalid())?)
    }

    fn step(&mut self, count: &mut usize, skipped: &mut usize) {
        if self.current.is_none() {
            let Some((dir, level)) = self.pending.pop() else {
                return;
            };
            if !local(&dir) {
                *skipped += 1;
                self.status = "Partial";
                return;
            }
            if self.source.kind.simple() {
                self.simple_root = Root::new(&dir).ok().filter(|root| root.path == dir);
            }
            let reader = match fs::read_dir(dir) {
                Ok(reader) => reader,
                Err(e) => {
                    *skipped += 1;
                    self.status = if e.kind() == std::io::ErrorKind::PermissionDenied {
                        "Not allowed"
                    } else {
                        "Partial"
                    };
                    return;
                }
            };
            self.current = Some((reader, level));
        }
        let Some((reader, level)) = self.current.as_mut() else {
            return;
        };
        let Some(entry) = reader.next() else {
            self.current = None;
            return;
        };
        *count += 1;
        let Ok(e) = entry else {
            self.status = "Partial";
            *skipped += 1;
            return;
        };
        let name = e.file_name();
        let n = name.to_string_lossy();
        if matches!(self.source.kind, Kind::SafeCache | Kind::OldInstaller) {
            let path = e.path();
            if rules::is_trap_path(&path) {
                return;
            }
            if let Ok(m) = fs::symlink_metadata(&path) {
                if m.is_dir() && ordinary(&m) {
                    let max_depth = self.rule.map_or(0, rules::walk_depth);
                    if *level < max_depth {
                        self.pending.push((path, *level + 1));
                    }
                    return;
                }
            }
        }
        if *level < self.source.kind.depth() {
            if self.source.kind.cache_dir(*level, &n) {
                if e.metadata().is_ok_and(|m| ordinary(&m) && m.is_dir()) {
                    self.pending.push((e.path(), *level + 1));
                } else {
                    self.status = "Partial";
                    *skipped += 1;
                }
            }
            return;
        }
        if !matches!(self.source.kind, Kind::SafeCache | Kind::OldInstaller) && !self.source.kind.matches(&n) {
            return;
        }
        if matches!(self.source.kind, Kind::SafeCache | Kind::OldInstaller) && !self.source.accepts(&e.path()) {
            return;
        }
        let target = match &self.simple_root {
            Some(parent) => Self::simple_target(parent, name),
            None => Target::new(&e.path()),
        };
        let Ok(mut target) = target else {
            self.status = "Partial";
            *skipped += 1;
            return;
        };
        if !self.source.accepts(&target.path())
            || self.rule.is_some_and(|rule| !rules::review_content(rule, &mut target))
        {
            self.status = "Partial";
            *skipped += 1;
            return;
        }
        let min_days = self.rule.map_or_else(|| self.source.kind.days(), |r| r.min_days);
        let recent = !rules::older_than_days(&target, min_days);
        if recent || self.locked {
            *skipped += 1;
            let bucket = if recent {
                &mut self.waiting.recent
            } else {
                &mut self.waiting.locked
            };
            if let Some(size) = bucket
                .checked_add(target.identity.len)
                .filter(|s| *s <= super::super::MAX_BYTES)
            {
                *bucket = size;
            } else {
                self.status = "Partial";
            }
            return;
        }
        self.picks.push(Pick {
            id: ff_jobs::id(),
            source: self.source.label.clone(),
            kind: self.source.kind,
            target,
            keeper: None,
        });
    }
}

pub(super) fn scan(sources: Vec<Source>, stop: &AtomicBool) -> Result<Scan> {
    scan_up_to(sources, stop, MAX_ITEMS)
}

fn scan_up_to(sources: Vec<Source>, stop: &AtomicBool, item_limit: usize) -> Result<Scan> {
    let mut scan = Scan {
        picks: vec![],
        sources: vec![],
        skipped: 0,
        limited: false,
    };
    let mut count = 0;
    let mut found = 0;
    let mut receipt_size = 128;
    let mut encoded = Vec::new();
    let limit = rules::Limit::new(stop, Duration::from_secs(15));
    let mut walks = Vec::new();
    let mut unseen = Vec::new();
    for source in sources {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        if limit.ended() {
            // Opening the earlier ones took all the time. Say so instead of leaving this one out.
            scan.limited = true;
            unseen.push(unread(source.label, "Partial"));
            continue;
        }
        walks.push(Walk::new(source, &limit));
    }
    'review: while walks.iter().any(Walk::active) {
        for walk in walks.iter_mut().filter(|walk| walk.active()) {
            if stop.load(Relaxed) {
                return Err(FfError::Cancelled);
            }
            if count >= 100_000 || limit.ended() || found >= item_limit {
                scan.limited = true;
                break 'review;
            }
            let before = walk.picks.len();
            walk.step(&mut count, &mut scan.skipped);
            if walk.picks.len() > before {
                // A very long account path may fill the record before the item
                // count does. Never offer a group that cannot be journalled.
                encoded.clear();
                serde_json::to_writer(&mut encoded, &walk.picks[before]).map_err(|_| invalid())?;
                receipt_size += encoded.len() + 1;
                if receipt_size > super::MAX_RECEIPT {
                    walk.picks.pop();
                    scan.limited = true;
                    break 'review;
                }
                found += 1;
            }
        }
    }
    for mut walk in walks {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        // The first source may have been checked seconds ago. Do not offer its items if an app
        // opened while other sources were being read. Shared tools are checked when publishing.
        let status = if !walk.picks.is_empty() && walk.source.needs_closed_app() && walk.source.in_use() {
            scan.skipped += walk.picks.len();
            walk.picks.clear();
            "In use or locked"
        } else if walk.active() {
            "Partial"
        } else {
            walk.status
        };
        scan.sources.push(CareSource {
            returns: None,
            excluded: vec![],
            waiting: (walk.waiting.recent != 0 || walk.waiting.locked != 0).then_some(walk.waiting),
            name: walk.source.label,
            status: status.into(),
            count: walk.picks.len(),
        });
        scan.picks.extend(walk.picks);
    }
    scan.sources.extend(unseen);
    if stop.load(Relaxed) {
        return Err(FfError::Cancelled);
    }
    Ok(scan)
}

/// A version 9 startup snapshot, before the first entry. CRC independently computed
/// over the 40-byte payload including its zero timestamp.
#[cfg(test)]
pub(super) fn split_index(dir: &Path) {
    fs::create_dir_all(dir.join("index-dir")).unwrap();
    let mut marker = [0; 24];
    marker[..8].copy_from_slice(&SIMPLE_MAGIC);
    marker[8] = 9;
    fs::write(dir.join("index"), marker).unwrap();
    let mut index = [0; 48];
    index[0] = 40;
    index[4..8].copy_from_slice(&0x73e9_d75d_u32.to_le_bytes());
    index[8..16].copy_from_slice(b"oy retne");
    index[16] = 9;
    index[36] = 1;
    fs::write(dir.join("index-dir/the-real-index"), index).unwrap();
}

/// Version 5, key "0", a response body and two committed footers with no optional hashes.
#[cfg(test)]
pub(super) fn record(body: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 25];
    bytes[..8].copy_from_slice(&SIMPLE_MAGIC);
    bytes[8] = 5;
    bytes[12] = 1;
    bytes[16..20].copy_from_slice(&0xf247_5372_u32.to_le_bytes());
    bytes[24] = b'0';
    bytes.extend_from_slice(body);
    for _ in 0..2 {
        bytes.extend_from_slice(&SIMPLE_EOF);
        bytes.extend_from_slice(&[0; 16]);
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_directory_checks_distinguish_absence_and_blocked_ancestors() {
        let home = tempfile::tempdir().unwrap();
        let base = home.path().canonicalize().unwrap();
        let profile = base.join("Cache #1").join("Local");
        fs::create_dir_all(&profile).unwrap();
        assert_eq!(directory(&profile), Ok(()));
        assert_eq!(directory(&profile.join("missing")), Err("Missing"));
        fs::write(profile.join("file"), b"keep").unwrap();
        assert_eq!(
            directory(&profile.join("file").join("nested")),
            Err("Missing or unavailable")
        );
        // PathBuf::join normalises ".." for verbatim paths, so preserve the original spelling here.
        let mut upward = profile.as_os_str().to_owned();
        upward.push(std::path::MAIN_SEPARATOR_STR);
        upward.push("..");
        assert!(!local(Path::new(&upward)));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&profile, base.join("redirect")).unwrap();
            assert_eq!(directory(&base.join("redirect/missing")), Err("Missing or unavailable"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_drive_root_is_checked_without_probing_the_bare_device_prefix() {
        use std::path::{Component, Prefix};

        let home = tempfile::Builder::new().prefix("care-home-").tempdir().unwrap();
        let raw = home.path().join("Downloads");
        fs::create_dir(&raw).unwrap();
        let canonical = raw.canonicalize().unwrap();
        let Some(Component::Prefix(prefix)) = canonical.components().next() else {
            panic!("a canonical Windows path has a drive prefix");
        };
        assert!(matches!(prefix.kind(), Prefix::VerbatimDisk(_)));
        assert!(!local(Path::new(prefix.as_os_str())));
        assert!(local(canonical.ancestors().last().unwrap()));
        assert!(local(&raw));
        assert!(local(&canonical));

        let file = raw.join("fixture.txt");
        fs::write(&file, b"local").unwrap();
        let selected = Target::new(&file).unwrap();
        assert_eq!(selected.parent.path, canonical);
        assert!(local(&selected.parent.path));
        assert!(Target::new(&selected.path()).is_ok());
    }

    #[test]
    fn one_large_cache_cannot_fill_the_batch_before_the_next_profile_is_seen() {
        crate::system_care::activity::set_test_programs(&[]);
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let profile = |name: &str, count: usize| {
            let dir = home.join(name);
            split_index(&dir);
            for index in 0..count {
                let target = dir.join(format!("{index:016x}_0"));
                fs::write(&target, record(b"synthetic")).unwrap();
                fs::File::options()
                    .write(true)
                    .open(&target)
                    .unwrap()
                    .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(100000))
                    .unwrap();
            }
            Source {
                home: home.clone(),
                dir,
                kind: Kind::Chromium,
                label: format!("Chrome · {name}"),
                locks: vec![home.join("SingletonLock")],
            }
        };
        let limit = 128;
        let sources = vec![profile("Large", limit + 1), profile("Small", 1)];
        let result = scan_up_to(sources, &AtomicBool::new(false), limit).unwrap();
        assert!(result.limited);
        assert_eq!(result.picks.len(), limit);
        assert_eq!(result.sources[0].status, "Partial");
        assert_eq!(result.sources[0].count, limit - 1);
        assert_eq!(result.sources[1].status, "Checked");
        assert_eq!(result.sources[1].count, 1);
        assert_eq!(result.picks.last().unwrap().source, "Chrome · Small");
    }

    #[test]
    fn a_simple_walk_cannot_switch_to_another_store_under_the_same_name() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let dir = home.join("Cache_Data");
        let leaf = "0123456789abcdef_0";
        let make = || {
            split_index(&dir);
            fs::write(dir.join(leaf), record(b"page")).unwrap();
        };
        make();
        let parent = Root::new(&dir).unwrap();
        let first = Walk::simple_target(&parent, leaf.into()).unwrap();
        assert_eq!(first.identity, Target::new(&dir.join(leaf)).unwrap().identity);
        fs::rename(&dir, home.join("previous")).unwrap();
        make();
        assert!(Target::new(&dir.join(leaf)).is_ok());
        assert!(Walk::simple_target(&parent, leaf.into()).is_err());
    }

    #[test]
    fn editor_bytecode_requires_a_real_profile_both_indexes_and_no_locks() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let scripts = sources(&home, false)
            .into_iter()
            .filter(|s| s.kind == Kind::Script)
            .collect::<Vec<_>>();
        assert_eq!(scripts.len(), 4);
        for app in ["VS Code", "VSCodium", "Cursor", "Windsurf"] {
            assert!(scripts
                .iter()
                .any(|source| source.label == format!("{app} · compiled scripts")));
        }
        for source in scripts {
            let dir = &source.dir;
            fs::create_dir_all(dir.join("index-dir")).unwrap();
            let js = dir.join("0123456789abcdef_0");
            fs::write(&js, record(b"compiled")).unwrap();
            assert!(source.accepts(&js));
            for name in [
                "storage.json",
                "Cookies",
                "workspace.json",
                "0123456789abcdef_1",
                "0123456789abcdef_0.txt",
            ] {
                assert!(!source.accepts(&dir.join(name)));
            }
            assert!(!source.verified());
            split_index(dir);
            assert!(!source.verified());
            let profile = dir.parent().unwrap().parent().unwrap();
            fs::create_dir(profile.join("User")).unwrap();
            assert!(source.verified());
            assert!(!source.locked());
            fs::write(profile.join("SingletonLock"), b"editor").unwrap();
            assert!(source.locked());
            assert!(!source.accepts(&profile.join("User/0123456789abcdef_0")));
            fs::remove_file(dir.join("index")).unwrap();
            assert!(!source.verified());
        }
    }

    #[test]
    fn vivaldi_needs_its_own_profile_and_index_even_after_preview() {
        use crate::system_care::activity::set_test_programs;
        set_test_programs(&[]);
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        #[cfg(target_os = "linux")]
        let (cache, profile) = (".cache/vivaldi", ".config/vivaldi");
        #[cfg(target_os = "macos")]
        let (cache, profile) = ("Library/Caches/Vivaldi", "Library/Application Support/Vivaldi");
        #[cfg(windows)]
        let (cache, profile) = ("AppData/Local/Vivaldi/User Data", "AppData/Local/Vivaldi/User Data");
        let dir = home.join(cache).join("Default/Cache/Cache_Data");
        let root = home.join(profile);
        fs::create_dir_all(root.join("Default")).unwrap();
        fs::create_dir_all(dir.join("index-dir")).unwrap();
        let target = dir.join("0123456789abcdef_0");
        fs::write(&target, record(b"synthetic")).unwrap();
        fs::File::options()
            .write(true)
            .open(&target)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(100000))
            .unwrap();
        let discover = || scan(sources(&home, true), &AtomicBool::new(false)).unwrap();
        assert!(discover().picks.is_empty());
        fs::write(dir.join("index"), b"index").unwrap();
        let index = dir.join("index-dir/the-real-index");
        fs::write(&index, b"index").unwrap();
        assert!(discover().picks.is_empty());
        split_index(&dir);
        let result = discover();
        let item = &result.picks[0];
        assert_eq!(item.source, "Vivaldi · Default");
        assert!(eligible_at(&home, item));
        // Even without a lock the app can be running. A mixed store can also appear after review.
        set_test_programs(&["vivaldi"]);
        assert!(discover().picks.is_empty() && !eligible_at(&home, item));
        set_test_programs(&[]);
        for name in [
            "sqldb0",
            "sqldb2-wal",
            "data_3",
            "f_000001",
            "notes.txt",
            "index-dir/extra",
            "1111111111111111_0",
        ] {
            fs::write(dir.join(name), b"second store").unwrap();
            assert!(discover().picks.is_empty() && !eligible_at(&home, item), "{name}");
            fs::remove_file(dir.join(name)).unwrap();
        }
        let extra = dir.join("1111111111111111_0");
        fs::hard_link(&target, &extra).unwrap();
        assert!(discover().picks.is_empty() && !eligible_at(&home, item));
        fs::remove_file(&extra).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, &extra).unwrap();
            assert!(discover().picks.is_empty() && !eligible_at(&home, item));
            fs::remove_file(&extra).unwrap();
        }
        let mut applying = rules_at(&home, item);
        assert!(applying.eligible(item));
        let mut broken = fs::read(&index).unwrap();
        broken[47] ^= 1;
        fs::rename(&index, home.join("replaced-index")).unwrap();
        fs::write(&index, broken).unwrap();
        assert!(!applying.eligible(item));
        assert!(discover().picks.is_empty() && !eligible_at(&home, item));
        split_index(&dir);
        let sparse = dir.join("0123456789abcdef_s");
        let mut ranges = record(b"");
        ranges.truncate(25);
        ranges[8] = 9;
        ranges.extend_from_slice(&0xeb97_bf01_6553_676b_u64.to_le_bytes());
        ranges.extend_from_slice(&[0; 8]);
        ranges.extend_from_slice(&1_u64.to_le_bytes());
        ranges.extend_from_slice(&[0; 9]);
        fs::write(&sparse, &ranges).unwrap();
        assert_eq!(discover().picks.len(), 1);
        assert!(eligible_at(&home, item));
        ranges.pop();
        fs::write(&sparse, ranges).unwrap();
        assert!(discover().picks.is_empty() && !eligible_at(&home, item));
        fs::remove_file(sparse).unwrap();
        let mut damaged = record(b"old");
        damaged.pop();
        fs::write(&extra, damaged).unwrap();
        assert!(discover().picks.is_empty() && !eligible_at(&home, item));
        fs::remove_file(extra).unwrap();
        assert!(eligible_at(&home, item));
        let lock = root.join("SingletonCookie");
        fs::write(&lock, b"lock").unwrap();
        assert!(!eligible_at(&home, item));
        fs::remove_file(lock).unwrap();
        fs::remove_file(index).unwrap();
        assert!(!eligible_at(&home, item));
        assert!(discover().picks.is_empty());
    }

    #[test]
    fn a_successful_move_only_accounts_for_its_own_directory_change() {
        use crate::system_care::cleanup::{move_file, new_directory};
        crate::system_care::activity::set_test_programs(&[]);
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let source = sources(&home, false)
            .into_iter()
            .find(|s| s.kind == Kind::Script)
            .unwrap();
        let dir = &source.dir;
        split_index(dir);
        fs::create_dir(dir.ancestors().nth(2).unwrap().join("User")).unwrap();
        let pick = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            fs::write(&path, bytes).unwrap();
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(100000))
                .unwrap();
            Pick {
                id: ff_jobs::id(),
                source: source.label.clone(),
                kind: source.kind,
                target: Target::new(&path).unwrap(),
                keeper: None,
            }
        };
        let first = pick("0000000000000001_0", &record(b"first"));
        let next = pick("0000000000000002_0", &record(b"next"));
        let vault = new_directory(&home.join("held")).unwrap();
        let held = first.held(&vault).unwrap();
        let mut applying = rules_at(&home, &first);
        assert!(applying.eligible(&first));
        move_file::move_one(&first.target, &held).unwrap();
        fs::write(dir.join("sqldb1"), b"appeared during the move").unwrap();
        applying.moved(&first);
        assert!(!applying.eligible(&next));
        fs::remove_file(dir.join("sqldb1")).unwrap();
        assert!(held_entry(&first, &held, &AtomicBool::new(false)));
        assert!(applying.eligible(&next));
        for name in ["sqldb2", "index-dir/extra"] {
            let path = dir.join(name);
            fs::write(&path, b"new neighbour").unwrap();
            assert!(!applying.eligible(&next), "{name}");
            fs::remove_file(&path).unwrap();
            assert!(applying.eligible(&next));
        }
        let second = next.held(&vault).unwrap();
        #[cfg(target_os = "linux")]
        let watched = applying.checked_stores[dir].changes.is_some();
        move_file::move_one(&next.target, &second).unwrap();
        applying.moved(&next);
        #[cfg(target_os = "linux")]
        assert_eq!(applying.checked_stores.contains_key(dir), watched);

        // A second incoming rename during Undo must not be mistaken for our own.
        let other = home.join("other");
        fs::write(&other, b"new format").unwrap();
        assert!(applying.restorable(&first, &held));
        move_file::move_one(&held, &first.target).unwrap();
        fs::rename(&other, dir.join("sqldb0")).unwrap();
        applying.moved(&first);
        assert!(!applying.restorable(&next, &second));
        fs::remove_file(dir.join("sqldb0")).unwrap();
        assert!(applying.restorable(&next, &second));
        #[cfg(target_os = "linux")]
        let watched = applying.checked_stores[dir].changes.is_some();
        move_file::move_one(&second, &next.target).unwrap();
        applying.moved(&next);
        #[cfg(target_os = "linux")]
        assert_eq!(applying.checked_stores.contains_key(dir), watched);

        let legacy = pick("0000000000000003_0", b"old format");
        let old = legacy.held(&vault).unwrap();
        move_file::move_one(&legacy.target, &old).unwrap();
        fs::write(dir.join("index"), b"old marker").unwrap();
        fs::write(dir.join("index-dir/the-real-index"), b"old index").unwrap();
        fs::write(dir.join("notes.txt"), b"untouched").unwrap();
        assert!(!held_entry(&legacy, &old, &AtomicBool::new(false)));
        assert!(!eligible_at(&home, &next));
        assert!(rules_at(&home, &legacy).restorable(&legacy, &old));
        fs::write(dir.join("sqldb0"), b"new format").unwrap();
        assert!(!rules_at(&home, &legacy).restorable(&legacy, &old));
        fs::remove_file(dir.join("sqldb0")).unwrap();
        fs::write(dir.join("LOCK"), b"busy").unwrap();
        assert!(!rules_at(&home, &legacy).restorable(&legacy, &old));
    }

    #[test]
    fn only_old_cache_records_match_and_a_browser_lock_vetoes_the_review() {
        crate::system_care::activity::set_test_programs(&[]);
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().canonicalize().unwrap();
        let target = dir.join("0123456789abcdef_0");
        let old = record(b"synthetic");
        fs::write(&target, &old).unwrap();
        fs::File::options()
            .write(true)
            .open(&target)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(100000))
            .unwrap();
        fs::write(dir.join("Cookies"), b"protected").unwrap();
        let mut fresh = record(b"fresh");
        fresh.truncate(fresh.len() - 24);
        fs::write(dir.join("0123456789abcdef_1"), &fresh).unwrap();
        let check = || {
            scan(
                vec![Source {
                    home: dir.clone(),
                    dir: dir.clone(),
                    kind: Kind::Chromium,
                    label: "Chrome · Default".into(),
                    locks: vec![dir.join("lock")],
                }],
                &AtomicBool::new(false),
            )
            .unwrap()
        };
        assert_eq!(check().sources[0].status, UNVERIFIED);
        split_index(&dir);
        assert!(check().picks.is_empty());
        assert_eq!(fs::read(dir.join("Cookies")).unwrap(), b"protected");
        fs::remove_file(dir.join("Cookies")).unwrap();
        let open = check();
        assert_eq!(open.picks.len(), 1);
        assert_eq!(open.sources[0].waiting.as_ref().unwrap().recent, fresh.len() as u64);
        fs::write(dir.join("lock"), b"").unwrap();
        let blocked = check();
        assert!(blocked.picks.is_empty());
        let waiting = blocked.sources[0].waiting.as_ref().unwrap();
        assert_eq!(waiting.recent, fresh.len() as u64);
        assert_eq!(waiting.locked, old.len() as u64);
        assert_eq!(blocked.sources[0].status, "In use or locked");
        assert!(Kind::Npm.matches(&"a".repeat(124)));
        assert!(Kind::Pip.matches(&format!("{}.body", "a".repeat(56))));
        assert!(!Kind::Firefox.matches("sessionstore.jsonlz4"));
    }

    #[test]
    fn windows_chromium_blockfile_cache_moves_as_whole_folder_when_closed_and_never_mixes_personal_files() {
        crate::system_care::activity::set_test_programs(&[]);
        let d = tempfile::Builder::new().prefix("care-blockfile-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let cache = home.join("Chrome/Default/Cache/Cache_Data");
        fs::create_dir_all(&cache).unwrap();

        let index_magic = 0xC103_CAC3_u32.to_le_bytes();
        let block_magic = 0xC104_CAC3_u32.to_le_bytes();
        let mut idx = vec![0; 368 + 4 * 65536];
        idx[..4].copy_from_slice(&index_magic);
        idx[4..8].copy_from_slice(&0x30000_u32.to_le_bytes());
        idx[8] = 1;
        idx[28..32].copy_from_slice(&65536_u32.to_le_bytes());
        idx[368..372].copy_from_slice(&0xa001_0000_u32.to_le_bytes());
        fs::write(cache.join("index"), &idx).unwrap();
        let first = b"external cached body".repeat(1000);
        let second = b"second cached body".repeat(1000);
        for (i, size) in [36_u32, 256, 1024, 4096].into_iter().enumerate() {
            let mut blk = vec![0; 8192];
            blk[..4].copy_from_slice(&block_magic);
            blk[4..8].copy_from_slice(&0x20000_u32.to_le_bytes());
            blk[8] = i as u8;
            blk[12..16].copy_from_slice(&size.to_le_bytes());
            if i < 2 {
                blk[16] = 1;
                blk[20..24].copy_from_slice(&1024_u32.to_le_bytes());
                blk[80] = 1;
                blk.resize(8192 + 1024 * size as usize, 0);
            }
            if i == 1 {
                let entry = &mut blk[8192..];
                entry[8..12].copy_from_slice(&0x9000_0000_u32.to_le_bytes());
                entry[32] = 1;
                entry[40..44].copy_from_slice(&(first.len() as u32).to_le_bytes());
                entry[44..48].copy_from_slice(&(second.len() as u32).to_le_bytes());
                entry[56..60].copy_from_slice(&0x8000_0001_u32.to_le_bytes());
                entry[60..64].copy_from_slice(&0x800a_1b2c_u32.to_le_bytes());
                entry[96] = b'0';
            }
            fs::write(cache.join(format!("data_{i}")), blk).unwrap();
        }
        fs::write(cache.join("f_000001"), &first).unwrap();
        fs::write(cache.join("f_0a1b2c"), second).unwrap();
        fs::write(cache.join("index"), &idx[..68]).unwrap();
        let stop = AtomicBool::new(false);
        assert!(blockfile_cache(&cache, &stop).is_none());
        fs::write(cache.join("index"), &idx).unwrap();
        fs::write(cache.join("f_123456"), &first).unwrap();
        assert!(blockfile_cache(&cache, &stop).is_none());
        fs::remove_file(cache.join("f_123456")).unwrap();

        let make_source = |locks: Vec<PathBuf>, kind: Kind, label: &str| Source {
            home: home.clone(),
            dir: cache.clone(),
            kind,
            label: label.into(),
            locks: locks.into_iter().chain([home.join("Chrome/SingletonLock")]).collect(),
        };

        // 1. Recognises the whole block-file folder as one pick (not per-file).
        let found = scan(
            vec![make_source(vec![], Kind::Chromium, "Vivaldi · Default")],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(found.picks.len(), 1, "block-file cache must be one folder pick");
        assert_eq!(found.picks[0].kind, Kind::ChromiumBlock);
        assert_eq!(found.picks[0].target.path(), cache);
        assert!(found.picks[0].kind.discardable() && released_later(&found.picks[0]));

        // 2. Chromium-based app leftovers (Slack, Discord) also recognise block-file folders as Trash-only.
        let leftover_found = scan(
            vec![make_source(vec![], Kind::Leftover, "Slack")],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(leftover_found.picks.len(), 1);
        assert_eq!(leftover_found.picks[0].kind, Kind::LeftoverBlock);
        assert!(leftover_found.picks[0].kind.trashable() && !leftover_found.picks[0].kind.discardable());

        // 3. Any personal or unexpected file inside Cache_Data vetoes the entire folder.
        fs::write(cache.join("Cookies"), b"secret").unwrap();
        let contaminated = scan(
            vec![make_source(vec![], Kind::Chromium, "Vivaldi · Default")],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(contaminated.picks.is_empty());
        fs::remove_file(cache.join("Cookies")).unwrap();

        // 4. Mixing a Simple Cache entry vetoes the block-file rule.
        fs::write(cache.join("0123456789abcdef_0"), b"mixed").unwrap();
        let mixed = scan(
            vec![make_source(vec![], Kind::Chromium, "Vivaldi · Default")],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(mixed.picks.iter().all(|p| p.target.path() != cache));
        fs::remove_file(cache.join("0123456789abcdef_0")).unwrap();

        // 5. Active browser lock vetoes the block-file cache.
        let lock = home.join("Chrome/lockfile");
        fs::write(&lock, b"busy").unwrap();
        // Windows keeps such a file only as long as the browser has it open.
        #[cfg(windows)]
        let open = {
            use std::os::windows::fs::OpenOptionsExt;
            fs::File::options().write(true).share_mode(1).open(&lock).unwrap()
        };
        let locked = scan(
            vec![make_source(vec![lock.clone()], Kind::Chromium, "Vivaldi · Default")],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(locked.picks.is_empty());
        assert_eq!(locked.sources[0].status, "In use or locked");
        #[cfg(windows)]
        drop(open);
        fs::remove_file(&lock).unwrap();

        // 6. Whole-folder move to Recovery, restart discovery, restore, and verified file-by-file discard.
        use crate::system_care::cleanup::{self, move_file};
        let pick = &found.picks[0];
        let root = cleanup::vault(&home, true).unwrap();
        let batch = ff_jobs::id();
        let receipt = cleanup::Receipt {
            when: cleanup::now(),
            picks: vec![pick.clone()],
        };
        let dir = cleanup::journal(&root, &batch, &receipt).unwrap();
        let held = pick.held(&dir).unwrap();
        move_file::move_dir(&pick.target, &held).unwrap();
        assert!(!cache.exists());
        stop.store(true, Relaxed);
        assert!(move_file::block_files(&held, &stop).is_err());
        stop.store(false, Relaxed);
        assert!(move_file::block_files(&held, &stop).is_ok());
        // An older packed folder can have the expected signatures and size but an
        // unreadable table. It can go back, never through the disposal path.
        let data = held.path().join("data_1");
        let mut bytes = fs::read(&data).unwrap();
        bytes[4] ^= 1;
        fs::write(&data, &bytes).unwrap();
        assert!(move_file::block_files(&held, &stop).is_err());
        let mut restoring = Rules {
            sources: vec![make_source(vec![], Kind::Chromium, "Vivaldi · Default")],
            ..Rules::default()
        };
        assert!(restoring.restorable(pick, &held));
        crate::system_care::activity::set_test_programs(&["vivaldi"]);
        assert!(!restoring.restorable(pick, &held));
        crate::system_care::activity::set_test_programs(&[]);
        bytes[4] ^= 1;
        fs::write(&data, bytes).unwrap();
        assert!(move_file::block_files(&held, &stop).is_ok());
        #[cfg(unix)]
        fs::rename(held.path().join("data_0"), held.path().join("pending-data_0")).unwrap();
        let note = held.path().join(super::super::VIEW_NOTE);
        fs::write(&note, b"view").unwrap();
        let rec = cleanup::Cleanup::default().recovery(&home).unwrap();
        assert!(held.path().join("data_0").exists());
        assert_eq!(fs::read(&note).unwrap(), b"view");
        assert_eq!(held_block(&held), Some(false));
        fs::remove_file(note).unwrap();
        assert_eq!(rec.batches.len(), 1);
        assert!(rec.batches[0].cache);
        assert_eq!(rec.batches[0].items.len(), 1);
        // Restore whole folder back intact.
        move_file::move_dir(&held, &pick.target).unwrap();
        assert_eq!(fs::read(cache.join("f_000001")).unwrap(), first);
        // Move again and permanently discard file by file.
        move_file::move_dir(&pick.target, &held).unwrap();
        let files = move_file::block_files(&held, &stop).unwrap();
        let cleanup = cleanup::Cleanup::default();
        let grant = cleanup.permit();
        assert!(matches!(
            move_file::discard_block_dir(&held, &files, grant, || false),
            Err(FfError::Cancelled)
        ));
        assert_eq!(cleanup.recovery(&home).unwrap().batches[0].items.len(), 1);
        let added = held.path().join("f_123456");
        fs::write(&added, b"personal").unwrap();
        assert!(move_file::discard_block_dir(&held, &files, grant, || true).is_err());
        assert_eq!(fs::read(&added).unwrap(), b"personal");
        fs::remove_file(added).unwrap();
        // A removal that stopped halfway is not permission to delete an incomplete store.
        let first_file = files[0].path();
        let original = fs::read(&first_file).unwrap();
        assert!(move_file::discard_block_dir(&held, &files, grant, || first_file.exists()).is_err());
        assert!(!first_file.exists());
        assert!(files[1..].iter().all(|file| file.path().exists()));
        let partial = cleanup.recovery(&home).unwrap();
        assert!(partial.batches.is_empty());
        assert_eq!(partial.unavailable, 1);
        fs::write(first_file, original).unwrap();
        let original = fs::read(held.path().join("data_1")).unwrap();
        fs::remove_file(held.path().join("data_1")).unwrap();
        fs::rename(held.path().join("data_2"), held.path().join("pending-data_2")).unwrap();
        fs::write(held.path().join(".DS_Store"), b"view").unwrap();
        fs::write(held.path().join("Cookies"), b"secret").unwrap();
        assert!(move_file::discard_block_dir(&held, &files, grant, || true).is_err());
        assert!(held.path().join("f_000001").exists());
        fs::remove_file(held.path().join("Cookies")).unwrap();
        move_file::drop_view_note(&held.path());
        fs::rename(held.path().join("pending-data_2"), held.path().join("data_2")).unwrap();
        assert!(move_file::block_files(&held, &stop).is_err());
        let partial = cleanup::Cleanup::default().recovery(&home).unwrap();
        assert!(partial.batches.is_empty());
        assert_eq!(partial.unavailable, 1);
        fs::write(held.path().join("data_1"), original).unwrap();
        let verified = move_file::block_files(&held, &stop).unwrap();
        fs::write(root.path.join(".DS_Store"), b"view").unwrap();
        fs::write(dir.path.join(".DS_Store"), b"view").unwrap();
        move_file::discard_block_dir(&held, &verified, grant, || true).unwrap();
        assert!(!held.path().exists());
        let rec = cleanup::Cleanup::default().recovery(&home).unwrap();
        assert_eq!((rec.batches.len(), rec.unavailable), (0, 0));
        cleanup::capacity(&root, 1).unwrap();
        assert!(!dir.path.exists());
    }

    /// A cached page that is old enough, in `dir`.
    #[cfg(target_os = "linux")]
    fn old_page(dir: &Path, name: &str) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let file = dir.join(name);
        if Kind::Chromium.matches(name) {
            split_index(dir);
            fs::write(&file, record(b"synthetic")).unwrap();
        } else {
            fs::write(&file, b"synthetic").unwrap();
        }
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(100_000))
            .unwrap();
        file
    }

    /// Another process that holds the lock of Firefox on `file` until it is dropped.
    #[cfg(target_os = "linux")]
    struct Holder(libc::pid_t);

    #[cfg(target_os = "linux")]
    impl Holder {
        fn new(file: &Path) -> Self {
            use std::os::unix::ffi::OsStrExt;
            let path = std::ffi::CString::new(file.as_os_str().as_bytes()).unwrap();
            let mut ready = [0; 2];
            // SAFETY: `ready` has room for both ends. After the fork the child only makes system calls.
            unsafe {
                assert_eq!(libc::pipe(ready.as_mut_ptr()), 0);
                let pid = libc::fork();
                assert!(pid >= 0);
                if pid == 0 {
                    let fd = libc::open(path.as_ptr(), libc::O_WRONLY);
                    let mut lock: libc::flock = std::mem::zeroed();
                    lock.l_type = libc::F_WRLCK as _;
                    let done = [u8::from(fd >= 0 && libc::fcntl(fd, libc::F_SETLK, &lock) == 0)];
                    libc::write(ready[1], done.as_ptr().cast(), 1);
                    loop {
                        libc::pause();
                    }
                }
                let mut done = [0u8];
                assert_eq!(libc::read(ready[0], done.as_mut_ptr().cast(), 1), 1);
                libc::close(ready[0]);
                libc::close(ready[1]);
                let holder = Self(pid);
                assert_eq!(done, [1]);
                holder
            }
        }
    }

    #[cfg(target_os = "linux")]
    impl Drop for Holder {
        fn drop(&mut self) {
            // SAFETY: the number belongs to our own child until it was waited for.
            unsafe {
                libc::kill(self.0, libc::SIGKILL);
                libc::waitpid(self.0, std::ptr::null_mut(), 0);
            }
        }
    }

    /// No system gives a process this number.
    #[cfg(target_os = "linux")]
    const GONE: i32 = i32::MAX;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_closed_firefox_is_offered_and_an_open_one_is_refused() {
        use crate::system_care::activity::set_test_programs;
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let name = "ab12cd34.default-release";
        old_page(
            &home.join(".cache/mozilla/firefox").join(name).join("cache2/entries"),
            &"A".repeat(40),
        );
        let profile = home.join(".mozilla/firefox").join(name);
        fs::create_dir_all(&profile).unwrap();
        // Firefox leaves both behind when it is closed.
        let (held, link) = (profile.join(".parentlock"), profile.join("lock"));
        fs::write(&held, b"").unwrap();
        std::os::unix::fs::symlink(format!("127.0.1.1:+{GONE}"), &link).unwrap();
        let discover = || scan(sources(&home, true), &AtomicBool::new(false)).unwrap();
        let status = |found: &Scan| {
            let source = found.sources.iter().find(|s| s.name == "Firefox · profile 1").unwrap();
            source.status.clone()
        };

        set_test_programs(&[]);
        let closed = discover();
        assert_eq!((closed.picks.len(), status(&closed).as_str()), (1, "Checked"));
        let item = &closed.picks[0];
        assert!(eligible_at(&home, item));
        // Another profile can take its number later. Then a held page must still find its way back.
        let renumbered = Pick {
            source: "Firefox · profile 2".into(),
            ..item.clone()
        };
        assert!(eligible_at(&home, &renumbered));

        // Any of these alone keeps the cache: the program, the lock, a living process.
        set_test_programs(&["firefox-bin"]);
        assert!(discover().picks.is_empty() && !eligible_at(&home, item));
        set_test_programs(&[]);
        let open = Holder::new(&held);
        let refused = discover();
        assert_eq!(
            (refused.picks.len(), status(&refused).as_str()),
            (0, "In use or locked")
        );
        assert!(!eligible_at(&home, item));
        drop(open);
        assert!(eligible_at(&home, item));
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(format!("127.0.1.1:+{}", std::process::id()), &link).unwrap();
        assert!(discover().picks.is_empty() && !eligible_at(&home, item));
        assert_eq!(fs::read(&held).unwrap(), b"");
        assert!(link.is_symlink());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_crashed_chromium_is_offered_only_when_its_process_is_gone_from_this_computer() {
        use crate::system_care::activity::set_test_programs;
        use std::os::unix::fs::symlink;
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        old_page(
            &home.join(".cache/chromium/Default/Cache/Cache_Data"),
            "0123456789abcdef_0",
        );
        let root = home.join(".config/chromium");
        fs::create_dir_all(root.join("Default")).unwrap();
        let host = fs::read_to_string("/proc/sys/kernel/hostname")
            .unwrap()
            .trim()
            .to_owned();
        let mark = |lock: Option<&str>| {
            for name in ["SingletonLock", "SingletonSocket", "SingletonCookie"] {
                let _ = fs::remove_file(root.join(name));
            }
            if let Some(lock) = lock {
                symlink(lock, root.join("SingletonLock")).unwrap();
            }
            symlink("/tmp/made-up/SingletonSocket", root.join("SingletonSocket")).unwrap();
            symlink("16473789268769349374", root.join("SingletonCookie")).unwrap();
        };
        let offered = || {
            !scan(sources(&home, true), &AtomicBool::new(false))
                .unwrap()
                .picks
                .is_empty()
        };

        set_test_programs(&[]);
        mark(Some(&format!("{host}-{GONE}")));
        assert!(offered());
        // The Snap and Flatpak of Chromium run as `chrome`.
        for program in ["chromium", "chrome"] {
            set_test_programs(&[program]);
            assert!(!offered(), "{program}");
        }
        set_test_programs(&[]);
        for unclear in [
            format!("{host}-{}", std::process::id()),
            format!("another-computer-{GONE}"),
            format!("{host}-0"),
            format!("{host}--1"),
            host.clone(),
            "nothing".into(),
        ] {
            mark(Some(&unclear));
            assert!(!offered(), "{unclear}");
        }
        mark(None);
        assert!(!offered(), "a cookie without its lock");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn other_files_beside_the_profiles_do_not_hide_a_profile() {
        crate::system_care::activity::set_test_programs(&[]);
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let (cache, config) = (home.join(".cache/mozilla/firefox"), home.join(".mozilla/firefox"));
        fs::create_dir_all(&cache).unwrap();
        for index in 0..40 {
            fs::write(cache.join(format!("note {index}")), b"x").unwrap();
            fs::create_dir(cache.join(format!("empty {index}"))).unwrap();
        }
        old_page(&cache.join("zz99.default/cache2/entries"), &"B".repeat(40));
        fs::create_dir_all(config.join("zz99.default")).unwrap();
        let found = scan(sources(&home, true), &AtomicBool::new(false)).unwrap();
        assert_eq!(found.picks.len(), 1);
        assert_eq!(found.picks[0].source, "Firefox · profile 1");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn every_known_place_of_a_browser_needs_its_own_profile_and_has_its_own_label() {
        crate::system_care::activity::set_test_programs(&[]);
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let fox = "ab.default/cache2/entries";
        let page = "Default/Cache/Cache_Data";
        let places = [
            (".cache/mozilla/firefox", ".config/mozilla/firefox", fox),
            (
                "snap/firefox/common/.cache/mozilla/firefox",
                "snap/firefox/common/.mozilla/firefox",
                fox,
            ),
            (
                ".var/app/org.mozilla.firefox/cache/mozilla/firefox",
                ".var/app/org.mozilla.firefox/config/mozilla/firefox",
                fox,
            ),
            (".cache/chromium", ".config/chromium", page),
            ("snap/chromium/common/chromium", "snap/chromium/common/chromium", page),
            (
                "snap/brave/common/.cache/BraveSoftware/Brave-Browser",
                "snap/brave/453/.config/BraveSoftware/Brave-Browser",
                page,
            ),
            (
                ".var/app/org.chromium.Chromium/cache/chromium",
                ".var/app/org.chromium.Chromium/config/chromium",
                page,
            ),
            (
                ".var/app/com.google.Chrome/cache/google-chrome",
                ".var/app/com.google.Chrome/config/google-chrome",
                page,
            ),
            (
                ".var/app/com.microsoft.Edge/cache/microsoft-edge",
                ".var/app/com.microsoft.Edge/config/microsoft-edge",
                page,
            ),
            (
                ".var/app/com.brave.Browser/cache/BraveSoftware/Brave-Browser",
                ".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser",
                page,
            ),
        ];
        for (cache, _, kind) in places {
            let name = if kind == fox {
                "C".repeat(40)
            } else {
                "0123456789abcdef_0".into()
            };
            old_page(&home.join(cache).join(kind), &name);
        }
        let discover = || {
            let found = profiles::find(&home);
            let names: std::collections::HashSet<_> = found
                .sources
                .iter()
                .map(|s| s.label.clone())
                .chain(found.gaps.iter().map(|(name, _)| name.clone()))
                .collect();
            assert_eq!(
                names.len(),
                found.sources.len() + found.gaps.len(),
                "a label is used twice"
            );
            let gaps = found.gaps.len();
            assert!(found.gaps.iter().all(|(_, status)| *status == UNVERIFIED));
            (scan(found.sources, &AtomicBool::new(false)).unwrap().picks, gaps)
        };
        // The Snap of Chromium has its cache inside the profile, so it has one from the start.
        let (picks, gaps) = discover();
        assert_eq!((picks.len(), gaps), (1, places.len() - 1));
        for (_, profiles, kind) in places {
            fs::create_dir_all(home.join(profiles).join(kind.split('/').next().unwrap())).unwrap();
        }
        let (picks, gaps) = discover();
        assert_eq!((picks.len(), gaps), (places.len(), 0));
        let mut labels: Vec<_> = picks.iter().map(|pick| pick.source.as_str()).collect();
        labels.sort_unstable();
        assert_eq!(
            labels,
            [
                "Brave · Default · Flatpak",
                "Brave · Default · Snap",
                "Chrome · Default · Flatpak",
                "Chromium · Default",
                "Chromium · Default · Flatpak",
                "Chromium · Default · Snap",
                "Edge · Default · Flatpak",
                "Firefox · profile 1",
                "Firefox · profile 2",
                "Firefox · profile 3",
            ]
        );
        assert!(picks.iter().all(|pick| eligible_at(&home, pick)));

        // A lock in an older version of the Snap counts too, and a profile that left takes the proof with it.
        let brave = picks
            .iter()
            .find(|pick| pick.source == "Brave · Default · Snap")
            .unwrap();
        let older = home.join("snap/brave/451/.config/BraveSoftware/Brave-Browser");
        fs::create_dir_all(older.join("Default")).unwrap();
        assert!(eligible_at(&home, brave));
        fs::write(older.join("SingletonLock"), b"open").unwrap();
        assert!(!eligible_at(&home, brave));
        let fox = picks.iter().find(|pick| pick.source == "Firefox · profile 1").unwrap();
        fs::remove_dir_all(home.join(".config/mozilla")).unwrap();
        assert!(!eligible_at(&home, fox));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn profiles_with_their_own_names_are_found_and_more_than_the_limit_is_said() {
        crate::system_care::activity::set_test_programs(&[]);
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let (cache, config) = (home.join(".cache/google-chrome"), home.join(".config/google-chrome"));
        let add = |name: &str| {
            old_page(&cache.join(name).join("Cache/Cache_Data"), "0123456789abcdef_0");
            fs::create_dir_all(config.join(name)).unwrap();
        };
        add("Work");
        let labels = || -> Vec<_> { profiles::find(&home).sources.into_iter().map(|s| s.label).collect() };
        assert!(
            !labels().contains(&"Chrome · Work".into()),
            "nothing says that it is a profile"
        );
        fs::write(config.join("Work/Preferences"), b"{}").unwrap();
        assert!(labels().contains(&"Chrome · Work".into()));
        assert!(profiles::find(&home).gaps.is_empty());

        // Another way to store pages is said, and never called empty.
        let other = cache.join("Work/Cache/Cache_Data");
        fs::write(other.join("sqldb0"), b"pages").unwrap();
        fs::remove_file(other.join("0123456789abcdef_0")).unwrap();
        let found = scan(sources(&home, true), &AtomicBool::new(false)).unwrap();
        let work = found.sources.iter().find(|s| s.name == "Chrome · Work").unwrap();
        assert_eq!(work.status, UNVERIFIED);

        for number in 1..=12 {
            add(&format!("Profile {number}"));
        }
        let found = profiles::find(&home);
        assert_eq!(
            found
                .sources
                .iter()
                .filter(|s| s.label.starts_with("Chrome · "))
                .count(),
            12
        );
        assert_eq!(found.gaps, [("Chrome · more profiles".to_owned(), "Partial")]);
    }
}
