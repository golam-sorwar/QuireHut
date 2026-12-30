//! Match download archives only. Installation trees, manifests and package
//! manager state can provide supporting evidence but never become candidates.
use super::{local, ordinary, Kind};
use std::fs;
use std::path::Path;

fn component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
}

fn version(s: &str) -> bool {
    let mut parts = s.split('.');
    (0..3).all(|_| {
        parts
            .next()
            .is_some_and(|s| s.parse::<u32>().is_ok() && s.bytes().all(|c| c.is_ascii_digit()))
    }) && parts.next().is_none()
}

fn present(path: &Path) -> bool {
    path.parent().is_some_and(local)
        && fs::symlink_metadata(path).is_ok_and(|m| ordinary(&m) && m.is_file() && m.len() > 0)
}

fn absent(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

impl Kind {
    pub(super) fn depth(self) -> usize {
        match self {
            Self::Cargo => 1,
            Self::Composer | Self::Npm => 2,
            Self::Go => 4,
            Self::Pip => 5,
            _ => 0,
        }
    }

    pub(super) fn cache_dir(self, level: usize, name: &str) -> bool {
        let hex = |s: &str, n| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
        match self {
            Self::Npm => hex(name, 2),
            Self::Pip => hex(name, 1),
            Self::Cargo => name.strip_prefix("index.crates.io-").is_some_and(|s| hex(s, 16)),
            Self::Composer => component(name) && name.bytes().all(|c| !c.is_ascii_uppercase()),
            Self::Go => match level {
                0 => matches!(name, "github.com" | "golang.org"),
                1 | 2 => component(name) && name.bytes().all(|c| !c.is_ascii_uppercase()),
                _ => name == "@v",
            },
            _ => false,
        }
    }

    pub(super) fn archive_name(self, name: &str) -> bool {
        match self {
            Self::Cargo => name
                .strip_suffix(".crate")
                .and_then(|s| s.rsplit_once('-'))
                .is_some_and(|(package, v)| component(package) && !package.contains('.') && version(v)),
            Self::Composer => name
                .strip_suffix(".zip")
                .is_some_and(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())),
            Self::Go => name
                .strip_suffix(".zip")
                .and_then(|s| s.strip_prefix('v'))
                .is_some_and(version),
            _ => false,
        }
    }

    // Repeat these checks at confirmation. A familiar suffix alone cannot establish
    // that the selected object belongs to a recognised cache.
    pub(super) fn companions(self, home: &Path, root: &Path, relative: &Path) -> bool {
        if !matches!(self, Self::Cargo | Self::Composer | Self::Go) {
            return true;
        }
        let Some(base) = root.parent() else { return false };
        let file = root.join(relative);
        let Some(parent) = file.parent() else { return false };
        // The entire account, including its root, is inside the check. Never probe another account above it.
        if !parent.starts_with(home)
            || !local(parent)
            || parent
                .ancestors()
                .take_while(|dir| dir.starts_with(home))
                .any(|dir| [".git", ".hg", ".svn"].iter().any(|marker| !absent(&dir.join(marker))))
        {
            return false;
        }
        let Some(stem) = relative.file_stem().and_then(|s| s.to_str()) else {
            return false;
        };
        let mut names = relative.iter().filter_map(|s| s.to_str());
        match self {
            Self::Cargo => {
                let Some(registry) = names.next() else { return false };
                let package = base.join("src").join(registry).join(stem);
                present(&base.join("index").join(registry).join("config.json"))
                    && present(&package.join("Cargo.toml"))
                    && present(&package.join(".cargo-ok"))
            }
            Self::Composer => {
                let (Some(vendor), Some(package)) = (names.next(), names.next()) else {
                    return false;
                };
                let metadata = base.join("repo/https---repo.packagist.org");
                present(&metadata.join(format!("provider-{vendor}~{package}.json")))
            }
            Self::Go => {
                let (Some(site), Some(owner), Some(package), Some(modules)) =
                    (names.next(), names.next(), names.next(), base.parent())
                else {
                    return false;
                };
                let module = modules.join(site).join(owner).join(format!("{package}@{stem}"));
                present(&module.join("go.mod"))
                    && ["info", "mod", "ziphash"]
                        .iter()
                        .all(|suffix| present(&file.with_extension(suffix)))
                    && absent(&file.with_extension("partial"))
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{eligible_at, scan, sources};
    use super::*;
    use std::{
        sync::atomic::AtomicBool,
        time::{Duration, UNIX_EPOCH},
    };

    fn fixture(home: &Path, kind: Kind, name: &str, required: &[&str]) {
        let source = sources(home, false).into_iter().find(|s| s.kind == kind).unwrap();
        let file = source.dir.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let handle = fs::File::create(file).unwrap();
        use std::io::Write;
        (&handle).write_all(b"archive").unwrap();
        handle.set_modified(UNIX_EPOCH + Duration::from_secs(100_000)).unwrap();
        for proof in required {
            let path = source.dir.parent().unwrap().join(proof);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"metadata").unwrap();
        }
    }

    #[test]
    fn only_a_download_with_its_companions_qualifies_and_identity_is_rechecked() {
        crate::system_care::activity::set_test_programs(&[]);
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let proof = [
            "src/index.crates.io-1234567890abcdef/box-crate-1.0.0/Cargo.toml",
            "src/index.crates.io-1234567890abcdef/box-crate-1.0.0/.cargo-ok",
            "index/index.crates.io-1234567890abcdef/config.json",
        ];
        fixture(
            &home,
            Kind::Cargo,
            "index.crates.io-1234567890abcdef/box-crate-1.0.0.crate",
            &proof,
        );
        fixture(
            &home,
            Kind::Cargo,
            "index.crates.io-1234567890abcdef/private-1.2.3.crate",
            &[],
        );
        fixture(
            &home,
            Kind::Cargo,
            "other.example-1234567890abcdef/box-crate-1.0.0.crate",
            &[],
        );
        fixture(
            &home,
            Kind::Composer,
            &format!("demo/library/{}.zip", "a".repeat(40)),
            &["repo/https---repo.packagist.org/provider-demo~library.json"],
        );
        fixture(&home, Kind::Composer, "demo/library/application.zip", &[]);
        fixture(
            &home,
            Kind::Go,
            "github.com/demo/unit/@v/v1.2.3.zip",
            &[
                "download/github.com/demo/unit/@v/v1.2.3.ziphash",
                "download/github.com/demo/unit/@v/v1.2.3.mod",
                "download/github.com/demo/unit/@v/v1.2.3.info",
            ],
        );
        let manifest = home.join("go/pkg/mod/github.com/demo/unit@v1.2.3/go.mod");
        fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        fs::write(&manifest, b"module").unwrap();
        let check = || scan(sources(&home, false), &AtomicBool::new(false)).unwrap();
        let found = check();
        assert_eq!(found.picks.len(), 3);
        for kind in [Kind::Cargo, Kind::Go, Kind::Composer] {
            let item = found.picks.iter().find(|p| p.kind == kind).unwrap();
            assert!(eligible_at(&home, item));
            let folder = item.target.path().parent().unwrap().to_path_buf();
            fs::write(folder.join(".git"), b"worktree").unwrap();
            assert!(!eligible_at(&home, item));
            fs::remove_file(folder.join(".git")).unwrap();
        }
        fs::write(home.join(".git"), b"worktree").unwrap();
        assert!(found.picks.iter().all(|p| !eligible_at(&home, p)));
        fs::remove_file(home.join(".git")).unwrap();
        fs::remove_file(home.join(".cargo/registry").join(proof[0])).unwrap();
        fs::remove_file(manifest).unwrap();
        let composer = sources(&home, false)
            .into_iter()
            .find(|s| s.kind == Kind::Composer)
            .unwrap();
        fs::remove_file(
            composer
                .dir
                .parent()
                .unwrap()
                .join("repo/https---repo.packagist.org/provider-demo~library.json"),
        )
        .unwrap();
        assert!(found.picks.iter().all(|p| !eligible_at(&home, p)));
        assert!(check().picks.is_empty());
    }

    #[test]
    fn a_running_package_tool_keeps_its_downloads_and_a_closed_one_does_not() {
        use crate::system_care::activity::{set_test_programs, ToolActivity};
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let npm = sources(&home, false).into_iter().find(|s| s.kind == Kind::Npm).unwrap();
        let file = npm.dir.join("aa/bb").join("c".repeat(124));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"made up").unwrap();
        let handle = fs::File::options().write(true).open(&file).unwrap();
        handle.set_modified(UNIX_EPOCH + Duration::from_secs(100_000)).unwrap();
        let check = || scan(sources(&home, false), &AtomicBool::new(false)).unwrap();

        // A tool with a name of its own blocks its cache. Another tool is no reason to wait.
        for (program, status, count) in [
            ("npm", "In use or locked", 0),
            ("npm install", "In use or locked", 0),
            ("cargo", "Checked", 1),
            ("node", "Checked", 1),
        ] {
            set_test_programs(&[program]);
            let found = check();
            let source = found.sources.iter().find(|s| s.name == "npm downloads").unwrap();
            assert_eq!(
                (source.status.as_str(), found.picks.len()),
                (status, count),
                "{program}"
            );
        }
        for (source, own) in [
            ("Yarn downloads", "yarn"),
            ("pip downloads", "pip"),
            ("Homebrew downloads", "brew"),
            ("Cargo downloads", "cargo"),
            ("Composer downloads", "php"),
            ("Go build cache", "go"),
            ("Gradle build cache", "gradle"),
        ] {
            set_test_programs(&[own]);
            let tool = super::super::rules::tool(source).unwrap();
            assert_eq!(tool.activity(), ToolActivity::Open, "{source}");
        }

        // The tool can start after the review, so the check just before the move counts.
        set_test_programs(&[]);
        let found = check();
        assert!(eligible_at(&home, &found.picks[0]));
        set_test_programs(&["npm"]);
        assert!(!eligible_at(&home, &found.picks[0]));
        set_test_programs(&["node"]);
        assert!(!eligible_at(&home, &found.picks[0]), "Node alone needs an answer first");
    }

    #[test]
    fn missing_sources_and_redirected_sources_are_different() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let missing = home.join("missing");
        assert_eq!(super::super::directory(&missing), Err("Missing"));
        fs::write(&missing, b"ordinary file").unwrap();
        assert_eq!(super::super::directory(&missing), Err("Missing or unavailable"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&home, home.join("redirect")).unwrap();
            assert_eq!(
                super::super::directory(&home.join("redirect/not-here")),
                Err("Missing or unavailable")
            );
        }
    }
}
