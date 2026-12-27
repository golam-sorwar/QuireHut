//! Explicit, local permission checks. These statuses describe access to a folder
//! just checked, never a system-wide permission or the contents of a file.
use super::ordinary;
use serde::Serialize;
use std::{fs, io::ErrorKind, path::Path};

#[derive(Serialize)]
pub(crate) struct Reading {
    id: &'static str,
    status: &'static str,
}

fn reason(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::PermissionDenied => "blocked",
        ErrorKind::NotFound => "missing",
        _ => "unknown",
    }
}

fn probe(home: &Path, relative: &str) -> &'static str {
    let path = home.join(relative);
    let ancestors: Vec<_> = path.ancestors().collect();
    for dir in ancestors.into_iter().rev() {
        match fs::symlink_metadata(dir) {
            Ok(m) if ordinary(&m) && m.is_dir() => (),
            Ok(_) => return "unknown",
            Err(e) => return reason(e.kind()),
        }
    }
    // Some volumes return an iterator successfully, then deny the first entry.
    match fs::read_dir(path).and_then(|mut entries| entries.next().transpose()) {
        Ok(_) => "allowed",
        Err(e) => reason(e.kind()),
    }
}

fn combine(checks: &[&str]) -> &'static str {
    if checks.contains(&"allowed") {
        if checks.contains(&"blocked") || checks.contains(&"unknown") {
            "partial"
        } else {
            "allowed"
        }
    } else if checks.contains(&"blocked") {
        "blocked"
    } else if checks.iter().all(|s| *s == "missing") {
        "missing"
    } else {
        "unknown"
    }
}

fn check(home: Option<&Path>, protected: bool) -> Vec<Reading> {
    let probe = |s| home.map_or("unknown", |root| probe(root, s));
    if protected {
        let status = if cfg!(target_os = "macos") {
            combine(&[
                probe("Library/Mail"),
                probe("Library/Messages"),
                probe("Library/Safari"),
            ])
        } else {
            "unknown"
        };
        return vec![Reading {
            id: "protected",
            status,
        }];
    }
    [
        ("desktop", "Desktop"),
        ("documents", "Documents"),
        ("downloads", "Downloads"),
    ]
    .into_iter()
    .map(|(id, dir)| Reading { id, status: probe(dir) })
    .collect()
}
pub(crate) fn reading(protected: bool, allowed: bool) -> Vec<Reading> {
    let home = allowed
        .then(std::env::home_dir)
        .flatten()
        .filter(|p| p.is_absolute() && super::insight::local_mount(p));
    check(home.as_deref(), protected)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_requires_a_fresh_local_check_and_distinguishes_denial_from_absence() {
        for flag in [true, false] {
            assert!(reading(flag, false).iter().all(|r| r.status == "unknown"));
        }
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap();
        fs::create_dir(home.join("Documents")).unwrap();
        let statuses = check(Some(&home), false);
        assert_eq!(statuses[0].status, "missing");
        assert_eq!(statuses[1].status, "allowed");
        assert_eq!(reason(ErrorKind::PermissionDenied), "blocked");
        assert_eq!(combine(&["allowed", "blocked"]), "partial");
        assert_eq!(combine(&["missing", "missing"]), "missing");
        assert_eq!(combine(&["blocked", "missing"]), "blocked");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(home.join("Documents"), home.join("Downloads")).unwrap();
            assert_eq!(check(Some(&home), false)[2].status, "unknown");
        }
    }
}
