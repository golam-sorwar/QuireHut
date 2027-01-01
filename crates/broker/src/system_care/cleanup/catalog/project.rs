//! Project caches are opt-in. The grant limits discovery, but is never a rule
//! for moving a file. Reconstruct the exact layout and evidence for each move.
use super::super::{CarePlan, Cleanup, Locked, MAX_RECEIPT};
use super::{invalid, local, old_enough, CareSource, FfError, Kind, Pick, Result, Scan, Target, MAX_ITEMS};
use crate::{
    system_care::{duplicates::managed, Scope},
    Broker,
};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant, UNIX_EPOCH},
};

const PYTHON: &str = "Python · compiled modules";
const RUST: &str = "Rust · incremental builds";
const TAG: &[u8; 43] = b"Signature: 8a477f597d28d172789f06886806bc55";

fn project_root(dir: &Path) -> bool {
    let Some(base) = [std::env::home_dir(), Some(std::env::temp_dir())]
        .into_iter()
        .flatten()
        .filter_map(|p| p.canonicalize().ok())
        .filter(|p| dir.starts_with(p))
        .max_by_key(|p| p.components().count())
    else {
        return false;
    };
    dir != base
        && local(dir)
        && dir.strip_prefix(base).is_ok_and(|rel| {
            rel.iter().all(|part| {
                let Some(name) = part.to_str().map(str::to_ascii_lowercase) else {
                    return false;
                };
                !managed(part)
                    && !name.starts_with('.')
                    && !name.starts_with("dropbox (")
                    && !name.ends_with(".backupbundle")
                    && !name.ends_with(".sparsebundle")
                    && !matches!(
                        name.as_str(),
                        "backup"
                            | "backups"
                            | "backups.backupdb"
                            | "library"
                            | "appdata"
                            | "windows"
                            | "program files"
                            | "system-care"
                            | "vendor"
                            | "node_modules"
                    )
            })
        })
}

fn prefix<const N: usize>(target: &Target) -> Option<[u8; N]> {
    let mut buffer = [0; N];
    target.open().ok()?.read_exact(&mut buffer).ok()?;
    Some(buffer)
}

fn present(path: &Path) -> bool {
    Target::new(path).is_ok_and(|t| t.identity.len > 0)
}

fn module_name(leaf: &str) -> Option<&str> {
    let stem = leaf.strip_suffix(".pyc")?;
    let stem = stem
        .strip_suffix(".opt-1")
        .or_else(|| stem.strip_suffix(".opt-2"))
        .unwrap_or(stem);
    let (name, minor) = stem.split_once(".cpython-3")?;
    (!name.is_empty()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !name.as_bytes()[0].is_ascii_digit()
        && matches!(minor, "8" | "9" | "10" | "11" | "12" | "13" | "14" | "15"))
    .then_some(name)
}

// Only timestamp-based bytecode. The exact source's size and modification
// time must still match. No source body or project script is evaluated.
fn python(original: &Target, file: &Target) -> Option<()> {
    let cache = &original.parent.path;
    let root = cache.parent()?;
    if cache.file_name()? != "__pycache__" || !project_root(root) || !present(&root.join("pyproject.toml")) {
        return None;
    }
    let module = module_name(&original.leaf)?;
    let source = Target::new(&root.join(format!("{module}.py"))).ok()?;
    if !old_enough(&source, Kind::Project) {
        return None;
    }
    let source = source.identity;
    let modified = source.modified()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as u32;
    let header = prefix::<17>(file)?;
    // CPython 3.8+ timestamp format followed by a marshalled code object.
    (source.len > 0
        && source.len <= u32::MAX as u64
        && (3400..4000).contains(&u16::from_le_bytes([header[0], header[1]]))
        && header[2..8] == [13, 10, 0, 0, 0, 0]
        && header[8..12] == modified.to_le_bytes()
        && header[12..16] == (source.len as u32).to_le_bytes()
        && header[16] & 0x7f == b'c')
        .then_some(())
}

fn generated(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn crate_dir(name: &str) -> bool {
    name.rsplit_once('-').is_some_and(|(package, id)| {
        !package.is_empty() && package.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') && generated(id, 13)
    })
}

fn session_lock(name: &str) -> Option<String> {
    let (session, id) = name.strip_prefix("s-")?.rsplit_once('-')?;
    let (time, key) = session.split_once('-')?;
    (generated(time, 10) && generated(key, 7) && generated(id, 25)).then(|| format!("s-{session}.lock"))
}

fn debug_dir(root: &Path) -> PathBuf {
    root.join("target").join("debug")
}

fn cargo_root(session: &Path) -> Option<&Path> {
    let package = session.parent()?;
    let root = session.ancestors().nth(5)?;
    (crate_dir(package.file_name()?.to_str()?)
        && session_lock(session.file_name()?.to_str()?).is_some()
        && package.parent()? == debug_dir(root).join("incremental")
        && project_root(root))
    .then_some(root)
}

// Keep Cargo and rustc from taking exclusive build locks during a rename.
// Never create lockfiles or infer inactivity from a missing lock.
pub(in crate::system_care::cleanup) fn project_lease(item: &Pick) -> Option<Vec<Locked>> {
    if item.kind != Kind::Project {
        return None;
    }
    if item.source == PYTHON {
        return Some(vec![]);
    }
    if item.source != RUST || item.target.leaf != "dep-graph.bin" {
        return None;
    }
    let session = &item.target.parent.path;
    let debug = debug_dir(cargo_root(session)?);
    let lock = session_lock(session.file_name()?.to_str()?)?;
    [
        debug.join(".cargo-lock"),
        debug.join(".cargo-build-lock"),
        session.parent()?.join(lock),
    ]
    .into_iter()
    .map(|path| {
        let target = Target::new(&path).ok()?;
        let f = Locked::shared(target.open().ok()?)?;
        // Fail closed if a build replaced the lock while we acquired it.
        target.open().ok()?;
        Some(f)
    })
    .collect()
}

fn rust(original: &Target, file: &Target) -> Option<()> {
    let session = &original.parent.path;
    let root = cargo_root(session)?;
    let tag = Target::new(&root.join("target/CACHEDIR.TAG")).ok()?;
    let header = prefix::<16>(file)?;
    // Only the compiler's dependency graph, with matching compiler signatures.
    // Leave products, object files, executables and releases untouched.
    (original.leaf == "dep-graph.bin"
        && present(&root.join("Cargo.toml"))
        && present(&root.join("target/.rustc_info.json"))
        && prefix::<43>(&tag)? == *TAG
        && header.starts_with(b"RSIC")
        && ["work-products.bin", "query-cache.bin"]
            .iter()
            .all(|name| Target::new(&session.join(name)).is_ok_and(|t| prefix::<16>(&t) == Some(header))))
    .then_some(())
}

pub(in crate::system_care::cleanup) fn project_restore(item: &Pick, held: &Target) -> bool {
    item.kind == Kind::Project
        && item.keeper.is_none()
        && item.target.parent.check().is_ok()
        && item.target.identity == held.identity
        && old_enough(held, Kind::Project)
        && match item.source.as_str() {
            PYTHON => python(&item.target, held).is_some(),
            RUST => rust(&item.target, held).is_some(),
            _ => false,
        }
}

pub(super) fn eligible(item: &Pick) -> bool {
    project_lease(item).is_some_and(|_lease| project_restore(item, &item.target))
}

#[derive(Clone, Copy)]
enum Level {
    Modules,
    Incremental,
    Crate,
    Session,
}

fn review(scope: &Scope, stop: &AtomicBool, available: impl Fn(&Path, &str) -> bool) -> Result<Scan> {
    scope.root.check()?;
    let root = &scope.path;
    if stop.load(Relaxed) {
        return Err(FfError::Cancelled);
    }
    if !project_root(root) {
        return Err(invalid());
    }
    let mut scan = Scan {
        picks: vec![],
        sources: vec![],
        skipped: 0,
        limited: false,
    };
    let start = Instant::now();
    let mut left = 25_000;
    let mut size = 128;
    for (name, marker, base, level) in [
        (PYTHON, "pyproject.toml", root.join("__pycache__"), Level::Modules),
        (
            RUST,
            "Cargo.toml",
            debug_dir(root).join("incremental"),
            Level::Incremental,
        ),
    ] {
        let before = scan.picks.len();
        let skipped = scan.skipped;
        let mut status = "Checked";
        let mut dirs = vec![];
        if !present(&root.join(marker)) || !local(&base) {
            status = "Missing or unavailable";
        } else {
            dirs.push((base, level));
        }
        'folders: while let Some((dir, level)) = dirs.pop() {
            if stop.load(Relaxed) {
                return Err(FfError::Cancelled);
            }
            if start.elapsed() >= Duration::from_secs(5) {
                scan.limited = true;
                break;
            }
            if !local(&dir) || !fs::symlink_metadata(&dir).is_ok_and(|m| scope.accepts(&dir, &m)) {
                scan.skipped += 1;
                continue;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                scan.skipped += 1;
                continue;
            };
            for entry in entries {
                if stop.load(Relaxed) {
                    return Err(FfError::Cancelled);
                }
                if left == 0 || start.elapsed() >= Duration::from_secs(5) || scan.picks.len() >= MAX_ITEMS {
                    scan.limited = true;
                    break 'folders;
                }
                left -= 1;
                let Ok(entry) = entry else {
                    scan.skipped += 1;
                    continue;
                };
                let leaf = entry.file_name();
                let Some(leaf) = leaf.to_str() else { continue };
                match level {
                    Level::Incremental if crate_dir(leaf) => {
                        dirs.push((entry.path(), Level::Crate));
                        continue;
                    }
                    Level::Crate if session_lock(leaf).is_some() => {
                        dirs.push((entry.path(), Level::Session));
                        continue;
                    }
                    Level::Session if leaf == "dep-graph.bin" => {}
                    Level::Modules if module_name(leaf).is_some() => {}
                    _ => continue,
                }
                let path = entry.path();
                if !entry.metadata().is_ok_and(|m| scope.accepts(&path, &m) && m.is_file()) || !available(&path, name) {
                    scan.skipped += 1;
                    continue;
                }
                let Ok(target) = Target::new(&path) else {
                    scan.skipped += 1;
                    continue;
                };
                let item = Pick {
                    id: ff_jobs::id(),
                    source: name.into(),
                    target,
                    kind: Kind::Project,
                    keeper: None,
                };
                if !eligible(&item) {
                    scan.skipped += 1;
                    continue;
                }
                size += serde_json::to_vec(&item).map_err(|_| invalid())?.len() + 1;
                if size > MAX_RECEIPT {
                    scan.limited = true;
                    break 'folders;
                }
                scan.picks.push(item);
            }
        }
        if scan.limited || scan.skipped != skipped {
            status = "Partial";
        }
        scan.sources.push(CareSource {
            waiting: None,
            returns: None,
            excluded: vec![],
            name: name.into(),
            count: scan.picks.len() - before,
            status: status.into(),
        });
    }
    scope.root.check()?;
    Ok(scan)
}

impl Cleanup {
    pub(crate) fn project_caches(&self, broker: &Broker, scope: Option<Scope>, stop: &AtomicBool) -> Result<CarePlan> {
        let scope = scope.ok_or_else(invalid)?;
        let scan = review(&scope, stop, |path, source| {
            !broker.care_ignored(source) && !broker.care_kept(path) && broker.care_available(path)
        })?;
        let result = self.remember(scan.picks, scan.skipped, scan.limited, scan.sources)?;
        if stop.load(Relaxed) {
            self.dismiss(&result.plan);
            return Err(FfError::Cancelled);
        }
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::system_care::cleanup::starting;
    use std::{
        fs::File,
        io::{BufRead, BufReader},
        process::{Command, Stdio},
    };
    fn old(path: &Path, content: &[u8]) {
        fs::write(path, content).unwrap();
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(123456))
            .unwrap();
    }
    fn project() -> (tempfile::TempDir, Scope) {
        let d = tempfile::Builder::new().prefix("care-project-").tempdir().unwrap();
        let scope = Scope::new(d.path()).unwrap();
        (d, scope)
    }

    #[test]
    fn only_old_bytecode_with_a_current_source_is_offered_and_can_return() {
        let (_d, scope) = project();
        let root = &scope.path;
        let py = root.join("sample.py");
        old(&py, b"pass");
        fs::write(root.join("pyproject.toml"), b"[project]").unwrap();
        let cache = root.join("__pycache__");
        fs::create_dir(&cache).unwrap();
        let mut header = vec![167, 13, 13, 10, 0, 0, 0, 0];
        header.extend(123456u32.to_le_bytes());
        header.extend(4u32.to_le_bytes());
        header.extend([227, 0, 0, 0]);
        let valid = cache.join("sample.cpython-311.pyc");
        old(&valid, &header);
        old(&cache.join("no_source.cpython-311.pyc"), &header);
        old(&cache.join("sample.cpython-311.opt-1.pyc"), b"unsaved text");
        old(&cache.join("draft.py"), &header);
        fs::write(cache.join("sample.cpython-311.opt-2.pyc"), &header).unwrap();
        let check = || review(&scope, &AtomicBool::new(false), |_, _| true).unwrap();
        assert!(review(&scope, &AtomicBool::new(true), |_, _| true).is_err());
        assert!(review(&scope, &AtomicBool::new(false), |_, _| false)
            .unwrap()
            .picks
            .is_empty());
        let scan = check();
        assert_eq!(scan.picks.len(), 1);
        let pick = &scan.picks[0];
        assert!(!pick.kind.discardable());
        assert_eq!(pick.target.path(), valid);
        assert!(eligible(pick));
        // Exercise the real journal, restart discovery and no-clobber restore.
        use crate::system_care::cleanup::{journal, move_file, now, read_receipt, vault, Receipt};
        let store = vault(root, true).unwrap();
        let batch = ff_jobs::id();
        let receipt = Receipt {
            when: now(),
            picks: vec![pick.clone()],
        };
        let dir = journal(&store, &batch, &receipt).unwrap();
        move_file::move_one(&pick.target, &pick.held(&dir).unwrap()).unwrap();
        let recovery = Cleanup::default().recovery(root).unwrap();
        assert_eq!(recovery.batches.len(), 1);
        assert_eq!(recovery.batches[0].project, Some(true));
        assert!(!recovery.batches[0].cache);
        assert_eq!(fs::read(&py).unwrap(), b"pass");
        let (saved, reviewed) = read_receipt(&store, &batch).unwrap();
        let original = &reviewed.picks[0];
        let held = original.held(&saved).unwrap();
        assert!(project_restore(original, &held));
        fs::write(&valid, b"replacement").unwrap();
        assert!(move_file::move_one(&held, &original.target).is_err());
        assert_eq!(fs::read(&valid).unwrap(), b"replacement");
        fs::rename(&valid, root.join("replacement")).unwrap();
        move_file::move_one(&held, &original.target).unwrap();
        assert_eq!(fs::read(&valid).unwrap(), header);
        fs::write(py, b"changed").unwrap();
        assert!(!eligible(pick));
        assert!(check().picks.is_empty());
        for excluded in ["Backups", "OneDrive - Work", "node_modules", ".hidden", "AppData"] {
            let path = root.join(excluded);
            fs::create_dir(&path).unwrap();
            assert!(!project_root(&path));
        }
    }

    #[test]
    fn rust_requires_idle_locks_real_compiler_indexes_and_debug_layout() {
        // Started once more by itself, as the other program.
        if let Some(path) = std::env::var_os("QUIREHUT_TEST_LOCK") {
            let file = File::options().read(true).write(true).open(path).unwrap();
            file.try_lock().unwrap();
            println!("has the lock");
            let _ = std::io::stdin().read_line(&mut String::new());
            return;
        }
        let (_d, scope) = project();
        let root = &scope.path;
        let debug = root.join("target").join("debug");
        let package = debug.join("incremental/demo-0en1e8nyi3klh");
        let session = package.join("s-hpgdmy91tq-0x3j5kj-6j8hfozfcs83roavx6qbreyr1");
        fs::create_dir_all(&session).unwrap();
        fs::write(root.join("Cargo.toml"), b"[package]").unwrap();
        fs::write(root.join("target/.rustc_info.json"), b"{}").unwrap();
        fs::write(root.join("target/CACHEDIR.TAG"), TAG).unwrap();
        let build = debug.join(".cargo-build-lock");
        for lock in [
            debug.join(".cargo-lock"),
            build.clone(),
            package.join("s-hpgdmy91tq-0x3j5kj.lock"),
        ] {
            fs::write(lock, b"").unwrap();
        }
        let compiler = b"RSIC compiler header";
        for name in ["work-products.bin", "query-cache.bin", "dep-graph.bin", "user.txt"] {
            old(&session.join(name), compiler);
        }
        let check = || review(&scope, &AtomicBool::new(false), |_, _| true).unwrap();
        let scan = check();
        assert_eq!(scan.picks.len(), 1);
        let pick = &scan.picks[0];
        assert_eq!(pick.target.leaf, "dep-graph.bin");
        let busy = File::options().read(true).write(true).open(build).unwrap();
        busy.try_lock().unwrap();
        assert!(!eligible(pick));
        assert!(check().picks.is_empty());
        // Other tests start programs meanwhile, and each briefly holds a copy of this file.
        busy.unlock().unwrap();
        drop(busy);
        assert!(eligible(pick));
        let lease = project_lease(pick).unwrap();
        let mut others = lease.iter().map(|f| starting(f)).collect::<Vec<_>>();
        let build = File::options()
            .read(true)
            .write(true)
            .open(debug.join(".cargo-build-lock"))
            .unwrap();
        assert!(build.try_lock().is_err());
        drop(lease);
        assert!(build.try_lock().is_ok());
        build.unlock().unwrap();
        assert!(others.iter_mut().all(|other| other.runs()));
        drop((others, build));
        // The lock of another program, such as Cargo, still stops the move for as long as it is held.
        let name = "::rust_requires_idle_locks_real_compiler_indexes_and_debug_layout";
        let test = module_path!().split_once("::").unwrap().1.to_owned() + name;
        let mut cargo = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &test, "--nocapture"])
            .env("QUIREHUT_TEST_LOCK", debug.join(".cargo-build-lock"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = BufReader::new(cargo.stdout.take().unwrap()).lines();
        assert!(said.any(|line| line.unwrap().contains("has the lock")));
        assert!(!eligible(pick));
        assert!(check().picks.is_empty());
        drop(cargo.stdin.take());
        said.for_each(drop);
        assert!(cargo.wait().unwrap().success());
        assert!(eligible(pick));
        fs::write(session.join("query-cache.bin"), b"unrecognised").unwrap();
        assert!(!eligible(pick));
        assert!(check().picks.is_empty());
    }
}
