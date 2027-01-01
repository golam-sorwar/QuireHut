//! The tabs of the last day of use, as a private list on this computer. It holds places and names, never contents.
use crate::{
    history::ordinary,
    settings::{read, write},
    store::to_json,
    Broker, Reply,
};
use ff_core::{FfError, OpenedFile, Result};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use ts_rs::TS;

pub(crate) const FILE: &str = "last-tabs.json";
/// Tabs of one day. Only the newest day and the one before it are kept.
const MOST: usize = 50;
/// Letters of a name. File systems allow no more.
const NAME: usize = 255;
// Clearing the history must wait for a list that is being written, or the list would come back.
static TURN: Mutex<()> = Mutex::new(());

/// A tab that is open now. A tab without a file is only the tool it shows.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct OpenTab {
    pub kind: String,
    pub tool: Option<String>,
    pub title: String,
    pub handle: Option<String>,
}

/// A tab of an earlier day. Its file is absent when it was moved, renamed or deleted.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EarlierTab {
    pub id: String,
    pub kind: String,
    pub tool: Option<String>,
    pub title: String,
    pub file: Option<OpenedFile>,
    pub missing: bool,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(
    tag = "act",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[ts(export)]
pub enum LastTabsAsk {
    /// Replaces the list of today. `day` is the local date of the person, such as `2027-01-31`.
    Keep {
        day: String,
        tabs: Vec<OpenTab>,
    },
    /// Tabs of the latest day before `day`.
    List {
        day: String,
    },
    Forget {},
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Kept {
    id: String,
    kind: String,
    tool: Option<String>,
    title: String,
    path: Option<PathBuf>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Day {
    day: String,
    tabs: Vec<Kept>,
}

/// A local date such as `2027-01-31`, which sorts as text.
fn check_day(day: &str) -> Result<()> {
    let number = |from: usize, to: usize| day.get(from..to).and_then(|n| n.parse::<u32>().ok());
    let plain = day.len() == 10
        && day.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    if plain
        && number(5, 7).is_some_and(|m| (1..=12).contains(&m))
        && number(8, 10).is_some_and(|d| (1..=31).contains(&d))
    {
        Ok(())
    } else {
        Err(FfError::invalid("day"))
    }
}
/// The name of a tool, which is all that a tab without a file may leave behind.
fn plain_tool(tool: &str) -> bool {
    !tool.is_empty()
        && tool.len() <= 64
        && tool
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
/// Files that only an editor here opens, beside the ordinary ones. Keys, certificates and settings stay out.
fn worth_keeping(path: &Path) -> bool {
    ordinary(path)
        || path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            [
                "xls", "xlsm", "doc", "ppt", "htm", "psd", "jfif", "markdown", "mdown", "mkd", "xml",
            ]
            .contains(&e.to_ascii_lowercase().as_str())
        })
}
/// A damaged list counts as none. It only offers tabs, so nothing else depends on it.
fn load(config: &Path) -> Vec<Day> {
    let mut days: Vec<Day> = read(&config.join(FILE)).unwrap_or_default();
    days.retain(|d| check_day(&d.day).is_ok());
    for d in &mut days {
        d.tabs.truncate(MOST);
    }
    days
}

impl Broker {
    pub(crate) fn last_tabs(&self, ask: LastTabsAsk) -> Result<Reply> {
        let earlier = {
            let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
            if !self.keep_note_recents() {
                crate::sheet::kept::remove(&self.config().join(FILE))?;
                return to_json(Vec::<EarlierTab>::new());
            }
            match ask {
                LastTabsAsk::Keep { day, tabs } => {
                    check_day(&day)?;
                    let tabs = tabs.into_iter().filter_map(|t| self.kept_tab(t)).take(MOST).collect();
                    // A later day can only come from a clock that was wrong.
                    let mut days = load(self.config());
                    days.retain(|d| d.day < day);
                    days.sort_by(|a, b| b.day.cmp(&a.day));
                    days.truncate(1);
                    days.insert(0, Day { day, tabs });
                    write(&self.config().join(FILE), &days)?;
                    return to_json(());
                }
                LastTabsAsk::Forget {} => {
                    crate::sheet::kept::remove(&self.config().join(FILE))?;
                    return to_json(());
                }
                LastTabsAsk::List { day } => {
                    check_day(&day)?;
                    load(self.config())
                        .into_iter()
                        .filter(|d| d.day < day)
                        .max_by(|a, b| a.day.cmp(&b.day))
                        .map_or_else(Vec::new, |d| d.tabs)
                }
            }
        };
        // Looking at the files can take long on a drive that is away, so nothing waits for it.
        to_json(earlier.into_iter().map(|t| self.earlier_tab(t)).collect::<Vec<_>>())
    }
    /// Copies made here, drafts and files that were never saved have no place of their own to come back to.
    fn kept_tab(&self, tab: OpenTab) -> Option<Kept> {
        if !matches!(tab.kind.as_str(), "document" | "tool") || tab.tool.as_deref().is_some_and(|t| !plain_tool(t)) {
            return None;
        }
        let (title, path) = match tab.handle {
            Some(handle) => {
                let file = self.file(&handle).ok()?;
                let own = |dir: &Path| {
                    file.path.starts_with(dir) || dir.canonicalize().is_ok_and(|d| file.path.starts_with(d))
                };
                if file.copy
                    || own(self.config())
                    || own(self.cache_dir())
                    || self.scratches().iter().any(|d| own(d))
                    || !worth_keeping(&file.path)
                    || self.history.forgotten(&file.path)
                {
                    return None;
                }
                (file.name, Some(file.path))
            }
            None if tab.kind == "tool" && tab.tool.is_some() => (tab.title, None),
            None => return None,
        };
        Some(Kept {
            id: ff_jobs::id(),
            kind: tab.kind,
            tool: tab.tool,
            title: title.chars().take(NAME).collect(),
            path,
        })
    }
    fn earlier_tab(&self, tab: Kept) -> EarlierTab {
        let had_file = tab.path.is_some();
        let file = tab
            .path
            .filter(|p| p.is_file())
            .and_then(|p| self.add(vec![p]).pop())
            .filter(|f| f.error.is_none());
        EarlierTab {
            id: tab.id,
            kind: tab.kind,
            tool: tab.tool,
            title: tab.title,
            missing: had_file && file.is_none(),
            file,
        }
    }
}

/// A file that a person takes out of the history leaves this list too.
pub(crate) fn forget(config: &Path, path: &Path) -> Result<()> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut days = load(config);
    let count = |days: &[Day]| days.iter().map(|d| d.tabs.len()).sum::<usize>();
    let before = count(&days);
    for d in &mut days {
        d.tabs.retain(|t| t.path.as_deref() != Some(path));
    }
    if count(&days) == before {
        return Ok(());
    }
    write(&config.join(FILE), &days)
}

/// The list as it is, for a clearing that can be undone.
pub(crate) fn days(config: &Path) -> Vec<Day> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    load(config)
}
/// Brings days back after a clearing. A day that has a list again keeps the newer one.
pub(crate) fn bring_back(config: &Path, before: &[Day]) -> Result<()> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut days = load(config);
    let now = days.len();
    for d in before {
        if days.iter().all(|other| other.day != d.day) {
            days.push(d.clone());
        }
    }
    if days.len() == now {
        return Ok(());
    }
    days.sort_by(|a, b| b.day.cmp(&a.day));
    days.truncate(2);
    write(&config.join(FILE), &days)
}

pub(crate) fn clear(config: &Path) -> Result<()> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    crate::sheet::kept::remove(&config.join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_day_is_a_plain_date() {
        assert!(check_day("2027-01-31").is_ok());
        for bad in [
            "",
            "2027-1-31",
            "2027-13-01",
            "2027-01-32",
            "../../../ab",
            "2027-01-3é",
            "+027-01-31",
        ] {
            assert!(check_day(bad).is_err(), "{bad}");
        }
    }
}
