//! Files that belong to one reviewed app, and files whose app is gone. Everything matches by
//! identifier, is checked again just before it moves, and goes to the system Trash.

use super::{
    cleanup,
    installed::{self, entry_id, valid_owner_id, Belongs, Installed, Known},
    label, ordinary, unavailable,
};
use ff_core::{FfError, Result};
use ff_export::{transfer::Root, Identity};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};
use ts_rs::TS;

const MOST_ORPHANS: usize = 120;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareRelatedGroup {
    pub id: String,
    pub category: String,
    pub name: String,
    pub bytes: u64,
    /// Part of it could not be measured, so it is at least this large.
    pub partial: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareRelatedReview {
    pub plan: String,
    pub app_name: String,
    pub reset: bool,
    /// Another copy of the app uses the same files, so nothing is offered.
    pub copy: bool,
    pub groups: Vec<CareRelatedGroup>,
    /// Shared containers that stay, because the apps that use them cannot be told.
    pub kept: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareRelatedOutcome {
    pub id: String,
    pub name: String,
    pub status: String,
}

/// The object that was reviewed. Without an identity there is no target at all.
#[derive(Clone)]
enum Seen {
    File(Identity),
    Folder(Root),
}

#[derive(Clone)]
struct Target {
    name: String,
    path: PathBuf,
    seen: Seen,
}

impl Target {
    fn new(path: PathBuf) -> Option<Self> {
        let meta = fs::symlink_metadata(&path).ok()?;
        if !ordinary(&meta) {
            return None;
        }
        let seen = if meta.is_dir() {
            Seen::Folder(Root::new(&path).ok().filter(|root| root.path == path)?)
        } else {
            Seen::File(Identity::of(&path).ok().filter(|id| id.file_key().is_some())?)
        };
        Some(Self {
            name: label(path.file_name()?),
            path,
            seen,
        })
    }

    fn check(&self) -> Result<()> {
        let meta = fs::symlink_metadata(&self.path).map_err(|_| FfError::InputChanged)?;
        match &self.seen {
            Seen::Folder(root) if ordinary(&meta) && meta.is_dir() => root.check(),
            Seen::File(id) if ordinary(&meta) && meta.is_file() => id.check(&self.path),
            _ => Err(FfError::InputChanged),
        }
    }

    fn move_with(&self, trash: Trash) -> &'static str {
        let (file, dir) = match &self.seen {
            Seen::File(id) => (Some(id), None),
            Seen::Folder(root) => (None, Some(root)),
        };
        if self.check().and_then(|()| trash(&self.path, file, dir)).is_ok() {
            "trashed"
        } else {
            "skipped"
        }
    }
}

/// Moves one place, given what it was when the person saw it.
type Trash<'a> = &'a dyn Fn(&Path, Option<&Identity>, Option<&Root>) -> Result<()>;

pub(super) struct RelatedPlan {
    pub(super) owner_id: String,
    /// The app review this belongs to.
    pub(super) review: String,
    pub(super) reset: bool,
    /// Each target, and whether its name shows the owner.
    targets: HashMap<String, (Target, bool)>,
}

#[derive(Default)]
pub(crate) struct AppActions {
    related: Mutex<HashMap<String, RelatedPlan>>,
    orphans: Mutex<HashMap<String, Target>>,
}

/// Measures several folders, so that one large folder leaves the next ones a share.
struct Sizes {
    left: usize,
    each: usize,
}

impl Sizes {
    fn new() -> Self {
        Self {
            left: 100_000,
            each: 10_000,
        }
    }

    /// The size, and whether part of it could not be measured.
    fn of(&mut self, path: &Path) -> (u64, bool) {
        let share = self.left.clamp(self.each / 50, self.each);
        let (mut left, mut partial) = (share, false);
        let bytes = size(path, &mut left, &mut partial);
        self.left = self.left.saturating_sub(share - left);
        (bytes, partial)
    }
}

fn size(path: &Path, left: &mut usize, partial: &mut bool) -> u64 {
    let Some(next) = left.checked_sub(1) else {
        *partial = true;
        return 0;
    };
    *left = next;
    let Ok(meta) = fs::symlink_metadata(path) else {
        *partial = true;
        return 0;
    };
    if !ordinary(&meta) {
        return 0;
    }
    if !meta.is_dir() {
        return meta.len();
    }
    let Ok(entries) = fs::read_dir(path) else {
        *partial = true;
        return 0;
    };
    let mut total = 0u64;
    for entry in entries {
        let Ok(entry) = entry else {
            *partial = true;
            continue;
        };
        total = total.saturating_add(size(&entry.path(), left, partial));
        if *left == 0 && *partial {
            break;
        }
    }
    total
}

/// Folder, what to call it, and whether the app rebuilds its content.
const LIBRARY: &[(&str, &str, bool)] = &[
    ("Library/Caches", "Caches", true),
    ("Library/Logs", "Logs", true),
    ("Library/Saved Application State", "Open windows", false),
    ("Library/WebKit", "Website data and sign-ins", false),
    ("Library/HTTPStorages", "Website data and sign-ins", false),
    ("Library/Application Support", "App data", false),
    ("Library/Containers", "App data and documents", false),
    ("Library/Preferences", "Settings", false),
    ("Library/LaunchAgents", "Login helper", false),
];
const FLATPAK: &[(&str, &str, bool)] = &[
    ("cache", "Caches", true),
    ("config", "Settings", false),
    ("data", "App data", false),
];

/// Find what belongs to one app in `home`. Shared containers are named and never offered.
fn find_related(
    home: &Path,
    app_name: &str,
    owner_id: &str,
    apps: &Installed,
    known: &dyn Fn(&str) -> Known,
    review: &str,
    reset: bool,
) -> Result<(CareRelatedReview, RelatedPlan)> {
    if !valid_owner_id(owner_id) {
        return Err(FfError::invalid("app identifier could not be verified"));
    }
    let home = home.canonicalize().map_err(|_| unavailable())?;
    let mut groups = Vec::new();
    let mut targets = HashMap::new();
    let mut sizes = Sizes::new();
    let mut offer = |path: PathBuf, category: &str, name: Option<String>, sure: bool, rebuilt: bool| {
        let Some(target) = Target::new(path) else { return };
        let id = ff_jobs::id();
        let (bytes, partial) = sizes.of(&target.path);
        // Folders of a Flatpak are found through their owner and have plain names.
        let named = name.is_none();
        groups.push(CareRelatedGroup {
            id: id.clone(),
            category: category.into(),
            name: name.unwrap_or_else(|| target.name.clone()),
            bytes,
            partial,
            // A reset that is asked for includes the settings. Data and sign-ins are always a choice.
            selected: sure && (rebuilt || reset && category == "Settings"),
        });
        targets.insert(id, (target, named));
    };
    for &(place, category, rebuilt) in LIBRARY {
        for entry in fs::read_dir(home.join(place)).into_iter().flatten().flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            match apps.belongs(&name, owner_id, known) {
                Belongs::Exactly => offer(entry.path(), category, None, true, rebuilt),
                Belongs::Nearest => offer(entry.path(), category, None, false, rebuilt),
                Belongs::Other => {}
            }
        }
    }
    let own = home.join(".var/app").join(owner_id);
    for &(place, category, rebuilt) in FLATPAK {
        offer(
            own.join(place),
            category,
            Some(format!("{owner_id} · {place}")),
            true,
            rebuilt,
        );
    }
    let mut kept: Vec<_> = fs::read_dir(home.join("Library/Group Containers"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.to_ascii_lowercase().contains(&owner_id.to_ascii_lowercase()))
        .map(|name| label(name.as_ref()))
        .collect();
    kept.sort();
    groups.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(&b.name)));
    Ok((
        CareRelatedReview {
            plan: ff_jobs::id(),
            app_name: app_name.to_owned(),
            reset,
            copy: false,
            groups,
            kept,
        },
        RelatedPlan {
            owner_id: owner_id.to_owned(),
            review: review.to_owned(),
            reset,
            targets,
        },
    ))
}

impl RelatedPlan {
    fn apply(&self, selected: &[String], now: &Now, trash: Trash) -> Result<Vec<CareRelatedOutcome>> {
        if selected.is_empty() || selected.len() > 256 || selected.iter().any(|id| !self.targets.contains_key(id)) {
            return Err(FfError::invalid("choose related files to move to Trash"));
        }
        if now.running {
            return Err(FfError::invalid("close the app before moving its files to Trash"));
        }
        if now.copies > usize::from(self.reset) {
            return Err(FfError::invalid("another copy of this app uses these files"));
        }
        Ok(selected
            .iter()
            .filter_map(|id| Some((id, self.targets.get(id)?)))
            .map(|(id, (target, named))| {
                // An app that was installed since the review can own a file by now.
                let own = !named
                    || target
                        .path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|name| now.apps.belongs(name, &self.owner_id, now.known) != Belongs::Other);
                CareRelatedOutcome {
                    id: id.clone(),
                    name: target.name.clone(),
                    status: if own { target.move_with(trash) } else { "skipped" }.into(),
                }
            })
            .collect())
    }
}

/// What is on the computer right before files move.
struct Now<'a> {
    apps: &'a Installed,
    known: &'a dyn Fn(&str) -> Known,
    /// Apps with the identifier of the reviewed one.
    copies: usize,
    running: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareOrphanItem {
    /// Present only when the item may be moved.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub token: Option<String>,
    pub name: String,
    pub category: String,
    pub bytes: u64,
    /// Part of it could not be measured, so it is at least this large.
    pub partial: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareOrphans {
    pub complete: bool,
    pub limited: bool,
    pub skipped: Vec<String>,
    pub items: Vec<CareOrphanItem>,
}

/// Where a name is an app identifier. On Linux only Flatpak data has a provable owner.
#[cfg(target_os = "macos")]
const ORPHANS: &[(&str, &str)] = &[
    ("Library/Caches", "Caches"),
    ("Library/Logs", "Logs"),
    ("Library/Saved Application State", "Open windows"),
    ("Library/Application Support", "App data"),
    ("Library/Containers", "App data and documents"),
    ("Library/Preferences", "Settings"),
];
#[cfg(target_os = "linux")]
const ORPHANS: &[(&str, &str)] = &[(".var/app", "App data and settings")];
#[cfg(windows)]
const ORPHANS: &[(&str, &str)] = &[];

fn find_orphans(
    home: &Path,
    places: &[(&str, &str)],
    apps: &Installed,
    known: &dyn Fn(&str) -> Known,
) -> (CareOrphans, HashMap<String, Target>) {
    let mut items = Vec::new();
    let mut targets = HashMap::new();
    let mut sizes = Sizes::new();
    let mut limited = false;
    for &(place, category) in places {
        for entry in fs::read_dir(home.join(place)).into_iter().flatten().flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let id = entry_id(&name);
            if !valid_owner_id(id) {
                continue;
            }
            let state = apps.orphan(id, known);
            if state == Some(false) {
                continue;
            }
            if items.len() >= MOST_ORPHANS {
                limited = true;
                break;
            }
            let Some(target) = Target::new(entry.path()) else {
                continue;
            };
            let token = (state == Some(true)).then(ff_jobs::id);
            let (bytes, partial) = sizes.of(&target.path);
            items.push(CareOrphanItem {
                token: token.clone(),
                name: target.name.clone(),
                category: category.into(),
                bytes,
                partial,
            });
            if let Some(token) = token {
                targets.insert(token, target);
            }
        }
    }
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(&b.name)));
    (
        CareOrphans {
            complete: apps.complete(),
            limited,
            skipped: apps.skipped.iter().cloned().collect(),
            items,
        },
        targets,
    )
}

/// Move reviewed items whose app is still absent now, not only when the list was made.
fn move_orphans(
    chosen: Vec<(String, Target)>,
    apps: &Installed,
    known: &dyn Fn(&str) -> Known,
    trash: Trash,
) -> Vec<CareRelatedOutcome> {
    chosen
        .into_iter()
        .map(|(id, target)| {
            let gone = target
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| apps.orphan(entry_id(name), known) == Some(true));
            CareRelatedOutcome {
                id,
                status: if gone { target.move_with(trash) } else { "skipped" }.into(),
                name: target.name,
            }
        })
        .collect()
}

impl AppActions {
    pub(super) fn preview_related(
        &self,
        app_name: &str,
        owner_id: &str,
        review: &str,
        reset: bool,
    ) -> Result<CareRelatedReview> {
        let home = std::env::home_dir().ok_or_else(unavailable)?;
        let apps = installed::collect(&home);
        if apps.copies(owner_id, installed::places(owner_id)) > usize::from(reset) {
            return Ok(CareRelatedReview {
                plan: String::new(),
                app_name: app_name.to_owned(),
                reset,
                copy: true,
                groups: Vec::new(),
                kept: Vec::new(),
            });
        }
        let (view, plan) = find_related(&home, app_name, owner_id, &apps, &installed::known, review, reset)?;
        let mut store = self.related.lock().unwrap_or_else(|e| e.into_inner());
        if store.len() >= 16 {
            store.clear();
        }
        store.insert(view.plan.clone(), plan);
        Ok(view)
    }

    /// A plan can be used once.
    pub(super) fn take_related(&self, plan: &str) -> Result<RelatedPlan> {
        self.related
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(plan)
            .ok_or_else(|| FfError::invalid("review the related files again"))
    }

    pub(super) fn trash_related(plan: &RelatedPlan, selected: &[String]) -> Result<Vec<CareRelatedOutcome>> {
        let home = std::env::home_dir().ok_or_else(unavailable)?;
        let apps = installed::collect(&home);
        let now = Now {
            known: &installed::known,
            copies: apps.copies(&plan.owner_id, installed::places(&plan.owner_id)),
            running: installed::running(&plan.owner_id),
            apps: &apps,
        };
        plan.apply(selected, &now, &cleanup::trash_now)
    }

    pub(crate) fn scan_orphans(&self) -> Result<CareOrphans> {
        let home = std::env::home_dir()
            .and_then(|h| h.canonicalize().ok())
            .ok_or_else(unavailable)?;
        let (report, targets) = find_orphans(&home, ORPHANS, &installed::collect(&home), &installed::known);
        *self.orphans.lock().unwrap_or_else(|e| e.into_inner()) = targets;
        Ok(report)
    }

    pub(crate) fn trash_orphans(&self, tokens: &[String]) -> Result<Vec<CareRelatedOutcome>> {
        if tokens.is_empty() || tokens.len() > MOST_ORPHANS {
            return Err(FfError::invalid("choose files to move to Trash"));
        }
        let home = std::env::home_dir().ok_or_else(unavailable)?;
        let chosen: Vec<_> = {
            let mut store = self.orphans.lock().unwrap_or_else(|e| e.into_inner());
            tokens.iter().filter_map(|t| store.remove_entry(t)).collect()
        };
        if chosen.is_empty() {
            return Err(FfError::invalid("look for these files again"));
        }
        Ok(move_orphans(
            chosen,
            &installed::collect(&home),
            &installed::known,
            &cleanup::trash_now,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn unknown(_: &str) -> Known {
        Known::No
    }
    fn home() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::Builder::new().prefix("care-apps-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        (d, home)
    }
    fn put(home: &Path, path: &str) {
        let path = home.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"12345").unwrap();
    }
    fn now(apps: &Installed, copies: usize, running: bool) -> Now<'_> {
        Now {
            apps,
            known: &unknown,
            copies,
            running,
        }
    }
    fn studio(home: &Path, apps: &Installed, reset: bool) -> (CareRelatedReview, RelatedPlan) {
        find_related(home, "Studio", "com.example.Studio", apps, &unknown, "review", reset).unwrap()
    }

    #[test]
    fn only_rebuilt_files_start_selected_and_data_or_sign_ins_never_do() {
        let (_d, home) = home();
        for path in [
            "Library/Caches/com.example.Studio/a",
            "Library/Logs/com.example.Studio/a",
            "Library/WebKit/com.example.Studio/a",
            "Library/HTTPStorages/com.example.Studio/a",
            "Library/Containers/com.example.Studio/a",
            "Library/Application Support/com.example.Studio/a",
            "Library/Saved Application State/com.example.Studio.savedState/a",
            "Library/Preferences/com.example.Studio.plist",
            "Library/Application Support/Studio/notes",
            ".var/app/com.example.Studio/cache/a",
            ".var/app/com.example.Studio/config/a",
        ] {
            put(&home, path);
        }
        let picked = |reset| {
            let (review, _) = studio(&home, &Installed::default(), reset);
            assert_eq!(review.groups.len(), 10, "a folder with only the app's name stays out");
            let mut names: Vec<_> = review
                .groups
                .into_iter()
                .filter(|g| g.selected)
                .map(|g| g.category)
                .collect();
            names.sort();
            names.dedup();
            names
        };
        assert_eq!(picked(false), ["Caches", "Logs"]);
        assert_eq!(picked(true), ["Caches", "Logs", "Settings"]);
    }

    #[test]
    fn files_of_a_similar_app_and_shared_containers_are_never_offered() {
        let (_d, home) = home();
        put(&home, "Library/Caches/com.example.Studio/a");
        put(&home, "Library/Caches/com.example.Studio.beta/a");
        put(&home, "Library/Caches/com.example.Studio.Update/a");
        put(&home, "Library/Group Containers/ABCDE.com.example.Studio/a");
        let mut apps = Installed::default();
        apps.add("com.example.Studio.beta", "com.example.Studio.beta");
        let (review, plan) = studio(&home, &apps, false);
        let mut names: Vec<_> = review.groups.iter().map(|g| (g.name.as_str(), g.selected)).collect();
        names.sort();
        assert_eq!(
            names,
            [("com.example.Studio", true), ("com.example.Studio.Update", false)]
        );
        assert_eq!(review.kept, ["ABCDE.com.example.Studio"]);
        assert!(plan
            .targets
            .values()
            .all(|(t, _)| !t.path.starts_with(home.join("Library/Group Containers"))));
    }

    #[test]
    fn related_files_stay_while_the_app_is_open_or_when_the_file_was_replaced() {
        let (_d, home) = home();
        put(&home, "Library/Caches/com.example.Studio/a");
        put(&home, "Library/Preferences/com.example.Studio.plist");
        let (review, plan) = studio(&home, &Installed::default(), true);
        let ids: Vec<_> = review.groups.iter().map(|g| g.id.clone()).collect();
        let moved = RefCell::new(Vec::new());
        let trash = |path: &Path, _: Option<&Identity>, _: Option<&Root>| {
            moved.borrow_mut().push(path.to_owned());
            Ok(())
        };
        let none = Installed::default();
        assert!(plan.apply(&ids, &now(&none, 1, true), &trash).is_err());
        assert!(plan.apply(&["unknown".into()], &now(&none, 1, false), &trash).is_err());
        assert!(moved.borrow().is_empty());
        // The same names with other objects behind them.
        fs::rename(home.join("Library/Caches/com.example.Studio"), home.join("old")).unwrap();
        fs::create_dir(home.join("Library/Caches/com.example.Studio")).unwrap();
        fs::write(home.join("Library/Preferences/new"), b"other").unwrap();
        fs::rename(
            home.join("Library/Preferences/new"),
            home.join("Library/Preferences/com.example.Studio.plist"),
        )
        .unwrap();
        let outcome = plan.apply(&ids, &now(&none, 1, false), &trash).unwrap();
        assert!(outcome.iter().all(|o| o.status == "skipped"));
        assert!(moved.borrow().is_empty());
        let (review, plan) = studio(&home, &Installed::default(), true);
        let ids: Vec<_> = review.groups.iter().map(|g| g.id.clone()).collect();
        assert!(plan
            .apply(&ids, &now(&none, 1, false), &trash)
            .unwrap()
            .iter()
            .all(|o| o.status == "trashed"));
        assert_eq!(moved.borrow().len(), 2);
    }

    #[test]
    fn files_stay_when_another_copy_or_a_new_app_uses_them() {
        let (_d, home) = home();
        put(&home, "Library/Caches/com.example.Studio/a");
        put(&home, "Library/Caches/com.example.Studio.beta/a");
        let trash = |_: &Path, _: Option<&Identity>, _: Option<&Root>| Ok(());
        let mut apps = Installed::default();
        for (reset, copies) in [(false, 1), (true, 2)] {
            let (review, plan) = studio(&home, &apps, reset);
            let ids: Vec<_> = review.groups.iter().map(|g| g.id.clone()).collect();
            assert_eq!(ids.len(), 2);
            assert!(plan.apply(&ids, &now(&apps, copies, false), &trash).is_err());
            assert!(plan.apply(&ids, &now(&apps, copies - 1, false), &trash).is_ok());
        }
        let (review, plan) = studio(&home, &apps, false);
        apps.add("com.example.Studio.beta", "com.example.Studio.beta");
        for group in review.groups {
            let outcome = plan.apply(&[group.id], &now(&apps, 0, false), &trash).unwrap();
            let expected = if group.name.ends_with("beta") {
                "skipped"
            } else {
                "trashed"
            };
            assert_eq!(outcome[0].status, expected, "{}", group.name);
        }
    }

    #[test]
    fn a_large_folder_leaves_the_next_ones_a_share_and_says_what_it_missed() {
        let (_d, home) = home();
        for n in 0..60 {
            put(&home, &format!("large/{n}"));
        }
        put(&home, "small/a");
        let mut sizes = Sizes { left: 50, each: 50 };
        assert_eq!(sizes.of(&home.join("large")), (49 * 5, true));
        let mut sizes = Sizes { left: 100, each: 50 };
        assert!(sizes.of(&home.join("large")).1);
        assert_eq!(sizes.of(&home.join("small")), (5, false));
        assert_eq!(sizes.of(&home.join("gone")), (0, true));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_a_target() {
        let (_d, home) = home();
        put(&home, "Documents/work");
        fs::create_dir_all(home.join("Library/Caches")).unwrap();
        std::os::unix::fs::symlink(home.join("Documents"), home.join("Library/Caches/com.example.Studio")).unwrap();
        assert!(studio(&home, &Installed::default(), false).0.groups.is_empty());
    }

    #[test]
    fn left_over_files_are_offered_only_when_every_app_was_read() {
        let (_d, home) = home();
        put(&home, "Library/Caches/org.gone.Old/a");
        put(&home, "Library/Caches/com.kept.Live/a");
        put(&home, "Library/Caches/com.kept.Helper/a");
        let places = [("Library/Caches", "Caches")];
        let mut apps = Installed::default();
        apps.add("com.kept.Live", "com.kept.Live");
        let (report, targets) = find_orphans(&home, &places, &apps, &unknown);
        assert!(report.complete);
        let mut names: Vec<_> = report
            .items
            .iter()
            .map(|i| (i.name.as_str(), i.token.is_some()))
            .collect();
        names.sort();
        assert_eq!(names, [("com.kept.Helper", false), ("org.gone.Old", true)]);
        assert_eq!(targets.len(), 1);
        // The app came back after the list was made.
        let count = RefCell::new(0);
        let trash = |_: &Path, _: Option<&Identity>, _: Option<&Root>| {
            *count.borrow_mut() += 1;
            Ok(())
        };
        let chosen: Vec<_> = targets.into_iter().collect();
        apps.add("org.gone.Old", "org.gone.Old");
        assert_eq!(
            move_orphans(chosen.clone(), &apps, &unknown, &trash)[0].status,
            "skipped"
        );
        assert_eq!(*count.borrow(), 0);
        let mut apps = Installed::default();
        assert_eq!(move_orphans(chosen, &apps, &unknown, &trash)[0].status, "trashed");
        apps.skipped.insert("Unread.app".into());
        let (report, targets) = find_orphans(&home, &places, &apps, &unknown);
        assert!(!report.complete && targets.is_empty());
        assert_eq!(report.items.len(), 3);
    }
}
