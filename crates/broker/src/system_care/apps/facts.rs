//! Measurements are requested by short-lived inventory token. A caller never
//! supplies a path. Missing artwork or ambiguous tokens affect only that item.
use super::*;
use ff_export::transfer::Root;
use std::collections::{HashMap, HashSet};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};

#[derive(Clone)]
struct Entry {
    icon: Option<String>,
    root: Option<Root>,
    measure: bool,
}
#[derive(Default)]
pub(super) struct Registry {
    entries: HashMap<String, Option<Entry>>,
    protected: HashSet<String>,
    reveals: HashMap<String, Root>,
}
type Published = Option<(Instant, Registry)>;
static CURRENT: Mutex<Published> = Mutex::new(None);
static GENERATION: AtomicUsize = AtomicUsize::new(0);
pub(super) fn generation() -> usize {
    GENERATION.load(Ordering::Acquire)
}
pub(crate) fn forget_inventory() {
    let mut guard = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    GENERATION.fetch_add(1, Ordering::AcqRel);
    if let Some((_, registry)) = guard.as_mut() {
        registry.entries.clear();
        registry.reveals.clear();
        // Keep only the allowlisted vetoes. Losing permission cannot prove
        // that another installation has gone away.
    }
}
impl Registry {
    pub(super) fn record(&mut self, item: &AppObservation, icon: Option<String>, dir: Option<&Path>) {
        let root = dir
            .filter(|path| super::discovery::local_dir(path))
            .and_then(|path| Root::new(path).ok())
            .filter(|root| cfg!(windows) || Some(root.path.as_path()) == dir);
        self.entries
            .entry(item.token.clone())
            .and_modify(|previous| *previous = None)
            .or_insert(Some(Entry {
                icon,
                root,
                measure: item.measure == Some(true),
            }));
    }

    // A second copy can live outside the roots that support uninstalling an
    // app. Remember only allowlisted aliases, never unrelated app names. A
    // partial rescan cannot rule out a previously observed second copy.
    fn protect(&mut self, sources: &[AppLocation], previous: Option<&Self>) {
        let mut complete = true;
        for source in sources.iter().filter(|s| s.kind == AppEvidence::App) {
            complete &= matches!(source.state, AppCoverage::Checked | AppCoverage::Missing)
                && !source.incomplete
                && source.skipped == 0;
            for entry in source.entries.iter().filter(|e| e.view_only == Some(true)) {
                if let Some(name) = entry.name.as_ref().filter(|n| super::super::cleanup::known_label(n)) {
                    self.protected.insert(name.to_ascii_lowercase());
                }
            }
        }
        if let Some(before) = previous.filter(|_| !complete) {
            self.protected.extend(before.protected.iter().cloned());
        }
    }

    fn protects(&self, label: &str) -> bool {
        self.protected
            .iter()
            .any(|name| super::super::cleanup::related(name, label))
    }

    // Display tokens may repeat on later scans. A separate random capability
    // binds only a unique, already observed folder to this single reading.
    fn issue_reveals(&mut self, sources: &mut [AppLocation]) {
        let mut unique = HashSet::new();
        for entry in sources
            .iter()
            .filter(|s| s.kind == AppEvidence::App)
            .flat_map(|s| &s.entries)
        {
            if !unique.insert(&entry.token) {
                self.entries.remove(&entry.token);
            }
        }
        for source in sources.iter_mut().filter(|s| s.kind == AppEvidence::App) {
            for item in &mut source.entries {
                let Some(root) = self
                    .entries
                    .get(&item.token)
                    .and_then(Option::as_ref)
                    .and_then(|entry| entry.root.as_ref())
                else {
                    continue;
                };
                let token = ff_jobs::id();
                self.reveals.insert(token.clone(), root.clone());
                item.reveal_token = Some(token);
            }
        }
    }

    pub(super) fn publish(mut self, sources: &mut [AppLocation], epoch: usize, personal: bool) -> bool {
        self.issue_reveals(sources);
        let mut guard = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        if epoch != generation() {
            return false;
        }
        let previous = guard.as_ref().map(|(_, registry)| registry);
        self.protect(sources, previous);
        if let Some(before) = previous.filter(|_| !personal) {
            self.protected.extend(before.protected.iter().cloned());
        }
        *guard = Some((Instant::now(), self));
        true
    }
}

fn reveal_root(published: &Published, token: &str, now: Instant) -> Option<Root> {
    let (at, registry) = published.as_ref()?;
    if now.checked_duration_since(*at)? >= Duration::from_secs(900) || token.len() != 32 {
        return None;
    }
    registry.reveals.get(token).cloned()
}

fn verified(root: &Root) -> bool {
    super::super::insight::local_mount(&root.path) && super::discovery::local_dir(&root.path) && root.check().is_ok()
}

pub(crate) fn reveal(broker: &crate::Broker, token: &str) -> ff_core::Result<()> {
    let epoch = generation();
    let root = reveal_root(
        &CURRENT.lock().unwrap_or_else(|e| e.into_inner()),
        token,
        Instant::now(),
    )
    .filter(verified)
    .filter(|_| epoch == generation())
    .ok_or(ff_core::FfError::InputChanged)?;
    // Reveal the entry in its parent. Never start the program, a shell, or
    // open a command that came from launcher or registry metadata.
    broker.shell.reveal(&root.path)?;
    Ok(())
}

pub(super) fn also_seen(label: &str) -> bool {
    CURRENT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|(_, registry)| registry.protects(label))
}

fn lookup(tokens: &[String]) -> Vec<(String, Entry)> {
    if tokens.len() > 24 {
        return vec![];
    }
    let guard = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    let Some((at, registry)) = guard.as_ref() else {
        return vec![];
    };
    if at.elapsed() > Duration::from_secs(900) {
        return vec![];
    }
    let mut seen = HashSet::new();
    tokens
        .iter()
        .filter(|token| token.len() == 16 && seen.insert(*token))
        .filter_map(|token| Some((token.clone(), registry.entries.get(token)?.clone()?)))
        .collect()
}

pub(super) fn icons(tokens: &[String]) -> Vec<(String, String)> {
    lookup(tokens)
        .into_iter()
        .filter_map(|(token, item)| {
            if let Some(root) = item.root {
                if root.check().is_err() || !super::discovery::local_dir(&root.path) {
                    return None;
                }
            }
            Some((token, item.icon?))
        })
        .collect()
}

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareAppFact {
    token: String,
    size_bytes: Option<u64>,
}

fn measure_at(root: &Root, until: Instant, left: &mut usize, epoch: usize) -> Option<u64> {
    if epoch != generation() {
        return None;
    }
    root.check().ok()?;
    let device = key(&fs::symlink_metadata(&root.path).ok()?).map(|k| k.0);
    let mut pending = vec![root.path.clone()];
    let mut seen = HashSet::new();
    let mut sum = 0u64;
    while let Some(dir) = pending.pop() {
        if epoch != generation() || Instant::now() >= until || !super::discovery::local_dir(&dir) {
            return None;
        }
        for item in fs::read_dir(dir).ok()? {
            *left = left.checked_sub(1)?;
            if epoch != generation() || Instant::now() >= until {
                return None;
            }
            let entry = item.ok()?;
            let m = entry.metadata().ok()?;
            if m.file_type().is_symlink() {
                continue;
            }
            if !ordinary(&m) || key(&m).map(|k| k.0) != device {
                return None;
            }
            if m.is_dir() {
                pending.push(entry.path());
            } else if key(&m).is_none_or(|k| seen.insert(k)) {
                sum = sum.checked_add(m.len())?;
            }
        }
    }
    root.check().ok()?;
    (sum > 0 && sum <= super::super::MAX_BYTES).then_some(sum)
}

pub(crate) fn app_facts(tokens: &[String]) -> Vec<CareAppFact> {
    if tokens.len() > 8 {
        return vec![];
    }
    let epoch = generation();
    let mut left = 80000;
    let until = Instant::now() + Duration::from_millis(650);
    lookup(tokens)
        .into_iter()
        .filter_map(|(token, entry)| {
            if !entry.measure {
                return None;
            }
            let root = entry.root?;
            let limit = (Instant::now() + Duration::from_millis(150)).min(until);
            let size_bytes = measure_at(&root, limit, &mut left, epoch);
            Some(CareAppFact { token, size_bytes })
        })
        .collect()
}

#[cfg(test)]
fn measure(root: &Root, until: Instant, left: &mut usize) -> Option<u64> {
    measure_at(root, until, left, generation())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn another_copy_blocks_leftovers_even_after_a_partial_recheck() {
        let mut source = AppLocation::new("Applications", false, AppEvidence::App);
        source.shown("Slack", "Slack", None, false).unwrap();
        source.shown("Obsidian", "Obsidian", None, false).unwrap();
        source.shown("Personal Tool", "Personal Tool", None, true).unwrap();
        source.shown("Slack", "Slack", None, true).unwrap();
        let mut registry = Registry::default();
        registry.protect(&[source], None);
        assert!(registry.protects("com.slack.Slack"));
        assert!(!registry.protects("Obsidian"));
        assert!(!registry.protects("Personal Tool"));
        let mut partial = Registry::default();
        let mut source = AppLocation::new("Applications", false, AppEvidence::App);
        source.state = AppCoverage::Limited;
        partial.protect(std::slice::from_ref(&source), Some(&registry));
        assert!(partial.protects("Slack"));
        source.state = AppCoverage::Checked;
        let mut checked = Registry::default();
        checked.protect(&[source], Some(&partial));
        assert!(!checked.protects("Slack"));
    }

    #[test]
    fn reveal_grants_are_distinct_from_app_tokens_and_reject_replacements() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let folder = base.join("Demo.app");
        fs::create_dir(&folder).unwrap();
        let mut sources = [AppLocation::new("Applications", false, AppEvidence::App)];
        let item = sources[0].shown("Demo", "Demo", None, true).unwrap();
        let mut registry = Registry::default();
        registry.record(item, None, Some(&folder));
        registry.issue_reveals(&mut sources);
        let token = sources[0].entries[0].reveal_token.as_ref().unwrap();
        let now = Instant::now();
        let published = Some((now, registry));
        assert!(reveal_root(&published, &sources[0].entries[0].token, now).is_none());
        assert!(reveal_root(&None, token, now).is_none());
        let target = reveal_root(&published, token, now).unwrap();
        assert_eq!(target.path, folder);
        assert!(target.check().is_ok());
        fs::rename(&folder, base.join("Old.app")).unwrap();
        fs::create_dir(&folder).unwrap();
        assert!(target.check().is_err());
        assert!(!verified(&target));
        assert!(reveal_root(&published, token, now + Duration::from_secs(900)).is_none());
    }
    #[test]
    fn duplicated_display_tokens_never_borrow_a_reveal_grant() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().canonicalize().unwrap();
        let mut sources = [AppLocation::new("Applications", false, AppEvidence::App)];
        let item = sources[0].shown("Demo", "Demo", None, true).unwrap();
        let mut registry = Registry::default();
        registry.record(item, None, Some(&folder));
        sources[0].shown("Alias", "Demo", None, true).unwrap();
        registry.issue_reveals(&mut sources);
        assert!(registry.reveals.is_empty());
        assert!(sources[0].entries.iter().all(|item| item.reveal_token.is_none()));
    }

    #[test]
    fn size_never_follows_a_link_or_publishes_a_partial_measurement() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        fs::create_dir(base.join("Demo.app")).unwrap();
        fs::write(base.join("Demo.app/file"), [0; 17]).unwrap();
        fs::write(base.join("outside"), [0; 100]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(base.join("outside"), base.join("Demo.app/alias")).unwrap();
        let root = Root::new(&base.join("Demo.app")).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        assert_eq!(measure_at(&root, until, &mut 10, generation().wrapping_sub(1)), None);
        assert_eq!(measure(&root, until, &mut 10), Some(17));
        assert_eq!(measure(&root, until, &mut 0), None);
    }
}
