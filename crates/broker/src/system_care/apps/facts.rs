//! Measurements are requested by short-lived inventory token. A caller never
//! supplies a path. Missing artwork or ambiguous tokens affect only that item.
use super::*;
use ff_export::transfer::Root;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

#[derive(Clone)]
struct Entry {
    icon: Option<String>,
    root: Option<Root>,
}
#[derive(Default)]
pub(super) struct Registry {
    entries: HashMap<String, Option<Entry>>,
    protected: HashSet<String>,
}
type Published = Option<(Instant, Registry)>;
static CURRENT: Mutex<Published> = Mutex::new(None);
impl Registry {
    pub(super) fn record(&mut self, item: &AppObservation, icon: Option<String>, dir: Option<&Path>) {
        let root = dir.and_then(|path| Root::new(path).ok());
        self.entries
            .entry(item.token.clone())
            .and_modify(|previous| *previous = None)
            .or_insert(Some(Entry { icon, root }));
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

    pub(super) fn publish(mut self, sources: &[AppLocation]) {
        let mut guard = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        self.protect(sources, guard.as_ref().map(|(_, registry)| registry));
        *guard = Some((Instant::now(), self));
    }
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

fn measure(root: &Root, until: Instant, left: &mut usize) -> Option<u64> {
    root.check().ok()?;
    let device = key(&fs::symlink_metadata(&root.path).ok()?).map(|k| k.0);
    let mut pending = vec![root.path.clone()];
    let mut seen = HashSet::new();
    let mut sum = 0u64;
    while let Some(dir) = pending.pop() {
        if Instant::now() >= until || !super::discovery::local_dir(&dir) {
            return None;
        }
        for item in fs::read_dir(dir).ok()? {
            *left = left.checked_sub(1)?;
            if Instant::now() >= until {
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
    let mut left = 80000;
    let until = Instant::now() + Duration::from_millis(650);
    lookup(tokens)
        .into_iter()
        .filter_map(|(token, entry)| {
            let root = entry.root?;
            let limit = (Instant::now() + Duration::from_millis(150)).min(until);
            let size_bytes = measure(&root, limit, &mut left);
            Some(CareAppFact { token, size_bytes })
        })
        .collect()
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
        assert_eq!(measure(&root, until, &mut 10), Some(17));
        assert_eq!(measure(&root, until, &mut 0), None);
    }
}
