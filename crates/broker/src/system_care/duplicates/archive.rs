//! Two explicit, read-only Care grants. Never issue copy tokens, digests or full paths.
use super::{
    collect, transfer, unavailable, Candidate, CareDuplicates, FfError, Identity, Limit, Result, Reviews, Scope,
    READ_LIMIT,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant},
};
use ts_rs::TS;

const EXAMPLES: usize = 40;

#[derive(Default, Serialize, TS)]
#[ts(export)]
pub(crate) struct CareArchiveComparison {
    same: usize,
    different: usize,
    working: usize,
    archive: usize,
    linked: usize,
    unchecked: usize,
    skipped: usize,
    limited: bool,
    rows: Vec<CareArchiveEntry>,
}

#[derive(Serialize, TS)]
#[ts(export)]
struct CareArchiveEntry {
    name: String,
    folder: Option<String>,
    working: Option<u64>,
    archive: Option<u64>,
    status: CareArchiveStatus,
    // A verified, differently named or located archive copy is only a hint, never a backup guarantee.
    other: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
enum CareArchiveStatus {
    Same,
    Different,
    Working,
    Archive,
    Linked,
    Unchecked,
}

use CareArchiveStatus as Status;

impl CareArchiveComparison {
    fn record(&mut self, status: Status, left: Option<&Candidate>, right: Option<&Candidate>) {
        let count = match status {
            Status::Same => &mut self.same,
            Status::Different => &mut self.different,
            Status::Working => &mut self.working,
            Status::Archive => &mut self.archive,
            Status::Linked => &mut self.linked,
            Status::Unchecked => &mut self.unchecked,
        };
        *count += 1;
        if *count > EXAMPLES {
            return;
        }
        let Some(file) = left.or(right) else { return };
        let shown = file.shown();
        self.rows.push(CareArchiveEntry {
            name: shown.name,
            folder: shown.folder,
            status,
            working: left.map(|c| c.size),
            archive: right.map(|c| c.size),
            other: None,
        });
    }
}

fn proof(file: &Candidate, scope: &Scope, limit: &mut Limit<'_>) -> Result<([u8; 32], Identity)> {
    if !limit.reserve(file.size) {
        return Err(unavailable());
    }
    let (mut handle, id) = file.open(scope)?;
    let (digest, bytes) = transfer::hash(&mut handle, file.size, &mut |_| limit.tick())?;
    if bytes != file.size || file.open(scope)?.1 != id {
        return Err(FfError::InputChanged);
    }
    Ok((digest, id))
}

fn check_pair(
    left: &Candidate,
    work: &Scope,
    right: &Candidate,
    archive: &Scope,
    limit: &mut Limit<'_>,
) -> Result<Status> {
    if left.size != right.size {
        left.open(work)?;
        right.open(archive)?;
        return Ok(Status::Different);
    }
    let (a, first) = proof(left, work, limit)?;
    let (b, second) = proof(right, archive, limit)?;
    if left.open(work)?.1 != first {
        return Err(FfError::InputChanged);
    }
    Ok(if first.file_key() == second.file_key() {
        Status::Linked
    } else if a == b {
        Status::Same
    } else {
        Status::Different
    })
}

// Use any remaining budget to look for differently named copies of the displayed working files.
// Prioritise matching paths. Never mark one-sided listings as missing backups.
fn hints(
    result: &mut CareArchiveComparison,
    examples: &[(usize, &Candidate)],
    work: &Scope,
    others: &[&Candidate],
    archive: &Scope,
    limit: &mut Limit<'_>,
) {
    let sizes = examples.iter().map(|(_, f)| f.size).collect::<HashSet<_>>();
    let mut index = HashMap::new();
    for &file in others {
        if limit.stopped() {
            return;
        }
        if sizes.contains(&file.size) {
            if let Ok((digest, id)) = proof(file, archive, limit) {
                index.entry((file.size, digest)).or_insert((file, id));
            }
        }
    }
    for &(row, file) in examples {
        if limit.stopped() {
            return;
        }
        let Ok((digest, id)) = proof(file, work, limit) else {
            continue;
        };
        let Some((other, verified)) = index.get(&(file.size, digest)) else {
            continue;
        };
        if id.file_key() != verified.file_key() && other.open(archive).is_ok_and(|(_, key)| key == *verified) {
            result.rows[row].other = Some(other.shown().name);
        }
    }
}

fn compare(
    work: &Scope,
    archive: &Scope,
    recursive: bool,
    stop: &AtomicBool,
    budget: u64,
) -> Result<CareArchiveComparison> {
    if work.path.starts_with(&archive.path)
        || archive.path.starts_with(&work.path)
        || work.key.zip(archive.key).is_some_and(|(a, b)| a == b)
    {
        return Err(unavailable());
    }
    let mut limit = Limit {
        stop,
        until: Instant::now() + Duration::from_secs(90),
        remaining: budget,
    };
    limit.tick()?;
    let mut scan = CareDuplicates::default();
    let left = collect(work, recursive, &mut super::listing(stop), &mut scan)?;
    limit.tick()?;
    let right = collect(archive, recursive, &mut super::listing(stop), &mut scan)?;
    let mut pairs = BTreeMap::<&Path, (Option<&Candidate>, Option<&Candidate>)>::new();
    for file in left.values().flatten() {
        pairs.entry(&file.rel).or_default().0 = Some(file);
    }
    for file in right.values().flatten() {
        pairs.entry(&file.rel).or_default().1 = Some(file);
    }
    let mut result = CareArchiveComparison {
        skipped: scan.skipped + scan.empty + scan.linked,
        limited: scan.truncated,
        ..Default::default()
    };
    let mut examples = vec![];
    let mut others = vec![];
    for (a, b) in pairs.into_values() {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        let status = match (a, b) {
            (Some(l), Some(r)) if !limit.stopped() => {
                check_pair(l, work, r, archive, &mut limit).unwrap_or(Status::Unchecked)
            }
            (Some(l), None) => {
                if result.working < EXAMPLES {
                    examples.push((result.rows.len(), l));
                }
                Status::Working
            }
            (None, Some(r)) => {
                others.push(r);
                Status::Archive
            }
            _ => Status::Unchecked,
        };
        result.record(status, a, b);
    }
    if !examples.is_empty() && !others.is_empty() {
        hints(&mut result, &examples, work, &others, archive, &mut limit);
    }
    result.limited |= limit.stopped() || result.unchecked > 0;
    work.root.check()?;
    archive.root.check()?;
    Ok(result)
}

impl Reviews {
    pub(crate) fn compare_archive(
        &self,
        id: &str,
        grant: &str,
        archive: &str,
        recursive: bool,
    ) -> Result<CareArchiveComparison> {
        self.task(id, Some(grant), |scope, stop| {
            let work = scope.ok_or_else(unavailable)?;
            let other = self.state().scopes.get(archive).cloned().ok_or_else(unavailable)?;
            let result = compare(&work, &other, recursive, stop, READ_LIMIT)?;
            if !self.state().scopes.contains_key(archive) {
                return Err(FfError::Cancelled);
            }
            Ok(result)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_distinct_full_reads_count_and_a_move_to_another_name_is_a_hint() {
        let root = tempfile::tempdir().unwrap();
        let work = root.path().join("working-folder");
        let archive = root.path().join("archive-folder");
        fs::create_dir(&work).unwrap();
        fs::create_dir(&archive).unwrap();
        for (dir, body, name) in [(&work, b"ab", "here.txt"), (&archive, b"cd", "there.txt")] {
            fs::write(dir.join("same.txt"), "saved-content").unwrap();
            fs::write(dir.join("changed.txt"), body).unwrap();
            fs::write(dir.join(name), "renamed-content").unwrap();
            fs::write(dir.join(".secret"), "excluded").unwrap();
        }
        fs::write(work.join("link.txt"), "hard-linked").unwrap();
        fs::hard_link(work.join("link.txt"), archive.join("link.txt")).unwrap();
        let reviews = Reviews::default();
        let a = reviews.grant(work.clone()).unwrap().grant;
        let b = reviews.grant(archive).unwrap().grant;
        let report = reviews.compare_archive("compare", &a, &b, false).unwrap();
        assert_eq!(
            (
                report.same,
                report.different,
                report.working,
                report.archive,
                report.linked,
                report.skipped
            ),
            (1, 1, 1, 1, 1, 2)
        );
        let example = report.rows.iter().find(|r| r.name == "here.txt").unwrap();
        assert_eq!(example.other.as_deref(), Some("there.txt"));
        let shown = serde_json::to_string(&report).unwrap();
        for private in [
            work.to_str().unwrap(),
            ".secret",
            "saved-content",
            "renamed-content",
            &a,
            &b,
        ] {
            assert!(!shown.contains(private));
        }
        assert!(reviews.compare_archive("same", &a, &a, false).is_err());
        reviews.forget(&b);
        assert!(reviews.compare_archive("gone", &a, &b, false).is_err());
    }

    #[test]
    fn stopped_limited_or_nested_archive_checks_never_claim_a_match() {
        let root = tempfile::tempdir().unwrap();
        let a = tempfile::tempdir_in(root.path()).unwrap();
        let b = tempfile::tempdir_in(root.path()).unwrap();
        for folder in [&a, &b] {
            fs::write(folder.path().join("same.txt"), "payload").unwrap();
        }
        let work = Scope::new(a.path()).unwrap();
        let archive = Scope::new(b.path()).unwrap();
        let subfolder = Scope::new(root.path()).unwrap();
        let stop = AtomicBool::new(false);
        let short = compare(&work, &archive, false, &stop, 7).unwrap();
        assert_eq!((short.same, short.unchecked, short.limited), (0, 1, true));
        assert!(compare(&work, &subfolder, false, &stop, READ_LIMIT).is_err());
        stop.store(true, Relaxed);
        assert!(compare(&work, &archive, false, &stop, READ_LIMIT).is_err());
    }
}
