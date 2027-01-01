//! Backups and support files of phones and tablets, told apart by device. This only explains what is there.
//! Nothing here gives a token, a path or a permission to move a file.
use super::{allocation, label, ordinary, Scope, MAX_BYTES};
use ff_core::{FfError, Result};
use serde::Serialize;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant, UNIX_EPOCH},
};
use ts_rs::TS;

/// A backup lists every app with its icon, so this file can have many megabytes.
const MAX_INFO: u64 = 64 << 20;
const MAX_ROWS: usize = 64;
const MAX_ENTRIES: usize = 2_000_000;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub(crate) struct CarePhones {
    /// `Checked`, `Partial`, `Missing`, `Not allowed` or `Permission needed`, as for caches.
    backups: CarePhoneGroup,
    support: CarePhoneGroup,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
struct CarePhoneGroup {
    status: String,
    rows: Vec<CarePhoneRow>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
struct CarePhoneRow {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    version: Option<String>,
    bytes: u64,
    /// More files exist than were counted.
    partial: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    modified: Option<u64>,
    /// The newest one of its device, or one that could not be compared. Only a proven older one is not kept.
    keep: bool,
}

/// Folders to look in, each with the name of its system.
type Places<'a> = Vec<(PathBuf, &'a str)>;

/// What decides which entry of a device is the newest.
struct Entry<K> {
    row: CarePhoneRow,
    path: PathBuf,
    device: Option<String>,
    order: Option<K>,
    /// Only a complete entry can make another one older.
    complete: bool,
}

/// An entry is older only when a complete one of the same device is newer. Everything unclear is kept.
fn keep_newest<K: Ord + Clone>(entries: &mut [Entry<K>]) {
    for i in 0..entries.len() {
        let older = entries[i].order.as_ref().is_some_and(|own| {
            entries[i].device.is_some()
                && entries.iter().any(|other| {
                    other.complete && other.device == entries[i].device && other.order.as_ref().is_some_and(|o| o > own)
                })
        });
        entries[i].row.keep = !older;
    }
}

/// The few values of an Apple property list that name a device. Keys below the first level belong to apps.
fn top_values(text: &str, wanted: &[&str]) -> Vec<Option<String>> {
    let mut found = vec![None; wanted.len()];
    let (mut depth, mut key, mut rest) = (0usize, None, text);
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>').map(|n| start + n) else {
            break;
        };
        let tag = &rest[start + 1..end];
        rest = &rest[end + 1..];
        match tag {
            "dict" | "array" => depth += 1,
            "/dict" | "/array" => depth = depth.saturating_sub(1),
            "key" | "string" | "date" if depth == 1 => {
                let Some(close) = rest.find('<') else { break };
                let value = &rest[..close];
                if tag == "key" {
                    key = wanted.iter().position(|name| *name == value);
                    continue;
                }
                if let Some(at) = key {
                    found[at] = Some(plain(value));
                }
            }
            _ => {
                // The end of the key itself comes before its value.
                if tag == "/key" {
                    continue;
                }
            }
        }
        key = None;
    }
    found
}

fn plain(value: &str) -> String {
    ["&lt;<", "&gt;>", "&quot;\"", "&apos;'", "&amp;&"]
        .iter()
        .fold(value.trim().to_owned(), |text, pair| {
            let (name, sign) = pair.split_at(pair.len() - 1);
            text.replace(name, sign)
        })
}

/// `2026-12-01T10:00:00Z` sorts by time as it is written. Anything else has no known order.
fn date(value: &str) -> Option<&str> {
    let shape = b"0000-00-00T00:00:00Z";
    (value.len() == shape.len()
        && value.bytes().zip(shape).all(|(c, s)| match s {
            b'0' => c.is_ascii_digit(),
            _ => c == *s,
        }))
    .then_some(value)
}

fn read(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !ordinary(&meta) || !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

fn row(name: String, path: &Path) -> CarePhoneRow {
    let modified = fs::symlink_metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|t| u64::try_from(t.as_millis()).ok())
        .filter(|n| *n <= MAX_BYTES);
    CarePhoneRow {
        name,
        version: None,
        bytes: 0,
        partial: true,
        modified,
        keep: true,
    }
}

/// The name of a backup folder is the device, and an archived one adds its time: `<device>-20261201-100000`.
fn device_of(folder: &str) -> Option<&str> {
    let mut parts = folder.rsplitn(3, '-');
    let digits = |s: Option<&str>, n| s.is_some_and(|s| s.len() == n && s.bytes().all(|c| c.is_ascii_digit()));
    let device = if digits(parts.next(), 6) && digits(parts.next(), 8) {
        parts.next()?
    } else {
        folder
    };
    (device.len() >= 24 && device.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')).then_some(device)
}

fn backup(path: PathBuf, folder: &str) -> Option<Entry<String>> {
    let device = device_of(folder)?.to_ascii_lowercase();
    let info = read(&path.join("Info.plist"), MAX_INFO).and_then(|b| String::from_utf8(b).ok());
    let values = top_values(
        info.as_deref().unwrap_or_default(),
        &[
            "Device Name",
            "Product Version",
            "Last Backup Date",
            "Target Identifier",
        ],
    );
    let [name, version, when, target] = <[Option<String>; 4]>::try_from(values).ok()?;
    let mut row = row(
        name.filter(|n| !n.is_empty())
            .map_or_else(|| "Phone or tablet".into(), |n| label(n.as_ref())),
        &path,
    );
    row.version = version.map(|v| label(v.as_ref()));
    // The state is an ASCII word in both forms of a property list.
    let finished = read(&path.join("Status.plist"), 1 << 20)
        .is_some_and(|b| b.windows(b"finished".len()).any(|word| word == b"finished"));
    let listed = fs::symlink_metadata(path.join("Manifest.db")).is_ok_and(|m| m.is_file() && m.len() > 0);
    Some(Entry {
        row,
        path,
        // Two names for one device mean that one of them is wrong.
        device: target.is_none_or(|t| t.eq_ignore_ascii_case(&device)).then_some(device),
        order: when.as_deref().and_then(date).map(str::to_owned),
        complete: finished && listed,
    })
}

/// `iPhone14,2 17.0.1 (21A340)`, or only `17.0.1 (21A340)` from an earlier Xcode.
fn support(path: PathBuf, folder: &str, system: &str) -> Entry<Vec<u32>> {
    let words: Vec<_> = folder.split(' ').collect();
    let (model, rest) = match words.as_slice() {
        [model, rest @ ..] if model.contains(',') => (*model, rest),
        all => ("", all),
    };
    let order = rest.first().and_then(|version| {
        version
            .split('.')
            .map(|n| n.parse::<u32>().ok())
            .collect::<Option<Vec<_>>>()
            .filter(|v| v.len() > 1)
    });
    let mut row = row(format!("{system} {}", label(folder.as_ref())), &path);
    row.version = order.is_some().then(|| rest.first().map(|v| (*v).to_owned())).flatten();
    Entry {
        row,
        path,
        // Without a model, files of one version can serve several devices.
        device: (!model.is_empty()).then(|| format!("{system} {model}")),
        order,
        complete: true,
    }
}

struct Look<'a> {
    stop: &'a AtomicBool,
    until: Instant,
    left: usize,
}

impl Look<'_> {
    /// Count one folder within its share, so that a large backup does not hide the size of the next.
    fn size(&mut self, scope: &Scope, root: &Path, shares: usize) -> Result<(u64, bool)> {
        let now = Instant::now();
        let until = now + self.until.saturating_duration_since(now) / shares.max(1) as u32;
        let mut share = self.left / shares.max(1);
        let (mut total, mut partial) = (0u64, false);
        let mut folders = vec![root.to_path_buf()];
        'folders: while let Some(dir) = folders.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                partial = true;
                continue;
            };
            for entry in entries {
                if self.stop.load(Relaxed) {
                    return Err(FfError::Cancelled);
                }
                if share == 0 || Instant::now() >= until {
                    partial = true;
                    break 'folders;
                }
                share -= 1;
                self.left -= 1;
                let Some((path, meta)) = entry.ok().and_then(|e| Some((e.path(), e.metadata().ok()?))) else {
                    partial = true;
                    continue;
                };
                if !scope.accepts(&path, &meta) {
                    partial = true;
                } else if meta.is_dir() {
                    folders.push(path);
                } else {
                    total = total
                        .saturating_add(allocation(&meta).unwrap_or(meta.len()))
                        .min(MAX_BYTES);
                }
            }
        }
        Ok((total, partial))
    }

    fn group<K: Ord + Clone>(
        &mut self,
        places: &[(PathBuf, &str)],
        read: impl Fn(PathBuf, &str, &str) -> Option<Entry<K>>,
    ) -> Result<CarePhoneGroup> {
        let (mut status, mut entries, mut scopes) = ("Missing", Vec::new(), Vec::new());
        for (place, system) in places {
            let listed = match fs::symlink_metadata(place) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                _ => Scope::new(place).and_then(|scope| Ok((fs::read_dir(&scope.path)?, scope))),
            };
            let Ok((list, scope)) = listed else {
                status = "Not allowed";
                continue;
            };
            if status == "Missing" {
                status = "Checked";
            }
            for entry in list {
                if self.stop.load(Relaxed) {
                    return Err(FfError::Cancelled);
                }
                let Ok(entry) = entry else {
                    status = "Partial";
                    continue;
                };
                let name = entry.file_name();
                let Some(name) = name.to_str().filter(|n| !n.starts_with('.')) else {
                    continue;
                };
                if !entry
                    .metadata()
                    .is_ok_and(|m| m.is_dir() && scope.accepts(&entry.path(), &m))
                {
                    continue;
                }
                if entries.len() == MAX_ROWS {
                    // A newer one may be among the rest, so nothing can be called older.
                    status = "Partial";
                    break;
                }
                if let Some(found) = read(entry.path(), name, system) {
                    entries.push(found);
                    scopes.push(scope.clone());
                }
            }
        }
        if status == "Checked" {
            keep_newest(&mut entries);
        }
        let count = entries.len();
        for (i, (entry, scope)) in entries.iter_mut().zip(&scopes).enumerate() {
            (entry.row.bytes, entry.row.partial) = self.size(scope, &entry.path, count - i)?;
        }
        let mut rows: Vec<_> = entries.into_iter().map(|e| e.row).collect();
        rows.sort_by_key(|r| (std::cmp::Reverse(r.bytes), std::cmp::Reverse(r.modified)));
        Ok(CarePhoneGroup {
            status: status.into(),
            rows,
        })
    }
}

fn places(home: &Path) -> (Places<'static>, Places<'static>) {
    let backups: &[&str] = if cfg!(target_os = "macos") {
        &["Library/Application Support/MobileSync/Backup"]
    } else if cfg!(windows) {
        &[
            "AppData/Roaming/Apple Computer/MobileSync/Backup",
            "Apple/MobileSync/Backup",
        ]
    } else {
        &[]
    };
    let systems: &[&str] = if cfg!(target_os = "macos") {
        &["iOS", "watchOS", "tvOS", "visionOS"]
    } else {
        &[]
    };
    (
        backups.iter().map(|p| (home.join(p), "")).collect(),
        systems
            .iter()
            .map(|s| (home.join(format!("Library/Developer/Xcode/{s} DeviceSupport")), *s))
            .collect(),
    )
}

fn review((backups, systems): (Places, Places), protected: bool, stop: &AtomicBool) -> Result<CarePhones> {
    let mut look = Look {
        stop,
        until: Instant::now() + Duration::from_secs(10),
        left: MAX_ENTRIES,
    };
    let support = look.group(&systems, |path, name, system| Some(support(path, name, system)))?;
    look.until = Instant::now() + Duration::from_secs(20);
    let backups = if protected || backups.is_empty() {
        look.group(&backups, |path, name, _| backup(path, name))?
    } else {
        CarePhoneGroup {
            status: "Permission needed".into(),
            rows: vec![],
        }
    };
    Ok(CarePhones { backups, support })
}

pub(crate) fn phones(protected: bool, stop: &AtomicBool) -> Result<CarePhones> {
    let home = std::env::home_dir().ok_or_else(super::unavailable)?;
    review(places(&home), protected, stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: &str = "00008110-001122334455667A";
    const TABLET: &str = "00008103-00998877665544BB";

    struct Made<'a> {
        folder: String,
        target: &'a str,
        when: &'a str,
        state: &'a str,
        bytes: usize,
    }

    fn make(root: &Path, made: &Made) {
        let dir = root.join(&made.folder);
        fs::create_dir_all(dir.join("0a")).unwrap();
        let info = format!(
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>Applications</key><dict><key>com.example</key>\
             <dict><key>Device Name</key><string>Not this one</string></dict></dict><key>Device Name</key>\
             <string>Ann &amp; Ben</string><key>Last Backup Date</key><date>{}</date><key>Product Version</key>\
             <string>19.1</string><key>Target Identifier</key><string>{}</string></dict></plist>",
            made.when, made.target
        );
        fs::write(dir.join("Info.plist"), info).unwrap();
        fs::write(
            dir.join("Status.plist"),
            format!("bplist00 SnapshotState {}", made.state),
        )
        .unwrap();
        fs::write(dir.join("Manifest.db"), b"list").unwrap();
        fs::write(dir.join("0a/file"), vec![1; made.bytes]).unwrap();
    }

    fn look(root: &Path) -> CarePhones {
        let root = root.canonicalize().unwrap();
        review((vec![(root, "")], vec![]), true, &AtomicBool::new(false)).unwrap()
    }

    fn kept(result: &CarePhoneGroup) -> Vec<(String, bool)> {
        let mut rows: Vec<_> = result.rows.iter().map(|r| (r.name.clone(), r.keep)).collect();
        rows.sort();
        rows
    }

    #[test]
    fn only_a_backup_with_a_newer_complete_one_of_the_same_device_is_called_older() {
        let d = tempfile::tempdir().unwrap();
        let one = |folder: String, target, when, state, bytes| {
            make(
                d.path(),
                &Made {
                    folder,
                    target,
                    when,
                    state,
                    bytes,
                },
            )
        };
        one(PHONE.into(), PHONE, "2026-12-20T10:00:00Z", "finished", 300_000);
        one(
            format!("{PHONE}-20260301-100000"),
            PHONE,
            "2026-03-01T10:00:00Z",
            "finished",
            200_000,
        );
        // The only backup of another device is older than both, and stays.
        one(TABLET.into(), TABLET, "2025-01-01T10:00:00Z", "finished", 100_000);
        let result = look(d.path()).backups;
        assert_eq!(result.status, "Checked");
        let rows: Vec<_> = result.rows.iter().map(|r| (r.keep, r.bytes / 100_000)).collect();
        assert_eq!(rows, [(true, 3), (false, 2), (true, 1)]);
        assert_eq!(result.rows[0].name, "Ann & Ben");
        assert_eq!(result.rows[0].version.as_deref(), Some("19.1"));
        assert!(result.rows.iter().all(|r| !r.partial));
    }

    #[test]
    fn an_unfinished_or_unreadable_backup_never_makes_an_earlier_one_look_old() {
        for (when, state, target) in [
            ("2026-12-20T10:00:00Z", "uploading", PHONE),
            ("tomorrow", "finished", PHONE),
            ("2026-12-20T10:00:00Z", "finished", TABLET),
        ] {
            let d = tempfile::tempdir().unwrap();
            make(
                d.path(),
                &Made {
                    folder: PHONE.into(),
                    target,
                    when,
                    state,
                    bytes: 10,
                },
            );
            make(
                d.path(),
                &Made {
                    folder: format!("{PHONE}-20260301-100000"),
                    target: PHONE,
                    when: "2026-03-01T10:00:00Z",
                    state: "finished",
                    bytes: 10,
                },
            );
            let result = look(d.path()).backups;
            assert!(result.rows.iter().all(|r| r.keep), "{when} {state} {result:?}");
        }
    }

    #[test]
    fn support_files_are_compared_by_number_and_only_for_the_same_model() {
        let d = tempfile::tempdir().unwrap();
        for name in [
            "iPhone14,2 17.9 (21A1)",
            "iPhone14,2 17.10 (21B2)",
            "iPhone15,3 17.2 (21C3)",
            "16.4 (20E247)",
            "18.0 (22A1)",
            "iPhone14,2 later",
        ] {
            fs::create_dir(d.path().join(name)).unwrap();
            fs::write(d.path().join(name).join("Symbols"), b"made up").unwrap();
        }
        let root = d.path().canonicalize().unwrap();
        let result = review((vec![], vec![(root, "iOS")]), false, &AtomicBool::new(false)).unwrap();
        let row = |name: &str, keep| (format!("iOS {name}"), keep);
        assert_eq!(
            kept(&result.support),
            [
                row("16.4 (20E247)", true),
                row("18.0 (22A1)", true),
                row("iPhone14,2 17.10 (21B2)", true),
                row("iPhone14,2 17.9 (21A1)", false),
                row("iPhone14,2 later", true),
                row("iPhone15,3 17.2 (21C3)", true),
            ]
        );
        assert_eq!(result.backups.status, "Missing");
    }

    #[test]
    fn backups_wait_for_the_choice_and_stop_ends_the_reading() {
        let d = tempfile::tempdir().unwrap();
        make(
            d.path(),
            &Made {
                folder: PHONE.into(),
                target: PHONE,
                when: "2026-12-20T10:00:00Z",
                state: "finished",
                bytes: 10,
            },
        );
        let place = || (vec![(d.path().canonicalize().unwrap(), "")], vec![]);
        let result = review(place(), false, &AtomicBool::new(false)).unwrap();
        assert_eq!(result.backups.status, "Permission needed");
        assert!(result.backups.rows.is_empty());
        assert!(matches!(
            review(place(), true, &AtomicBool::new(true)),
            Err(FfError::Cancelled)
        ));
    }
}
