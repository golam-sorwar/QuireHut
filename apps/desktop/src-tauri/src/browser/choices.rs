//! What the person chose for the tabs: when hidden ones sleep, which sites stay awake and where the tabs stand.
//! In a file of its own, because earlier versions refuse a list of choices with a name they do not know.
use super::{
    library,
    resources::{TEMPORARY, UNREADABLE},
    site_prefs::{can_remember, normalized_host, valid_host, MAX_HOSTS},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{collections::HashSet, path::PathBuf, time::Duration};
use tauri::Url;

const FILE: &str = "tabs-v1.json";
const VERSION: u32 = 1;
const MAX_BYTES: usize = 32 * 1024;
/// Input events alone cannot rule out unfinished work or a page that would object to closing.
pub(super) const CAN_SLEEP: bool = cfg!(any(test, feature = "browser-fixtures"));

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Sleep {
    #[default]
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "30")]
    Half,
    #[serde(rename = "120")]
    Long,
}

pub(super) enum Choice {
    Sleep(Sleep),
    Side(bool),
    Width(u32),
    Rail(bool),
    Compact(bool),
    Awake(String, bool),
    /// No site stays awake any more.
    ForgetAwake,
}

impl Choice {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "side-on" => Self::Side(true),
            "side-off" => Self::Side(false),
            "side-rail-on" => Self::Rail(true),
            "side-rail-off" => Self::Rail(false),
            "compact-on" => Self::Compact(true),
            "compact-off" => Self::Compact(false),
            "sleep:off" => Self::Sleep(Sleep::Off),
            "sleep:30" => Self::Sleep(Sleep::Half),
            "sleep:120" => Self::Sleep(Sleep::Long),
            _ => match text.split_once(':')? {
                ("side-width", width) => Self::Width(width.parse().ok().filter(|width| wide(*width))?),
                ("awake-on", host) if CAN_SLEEP && valid_host(host) => Self::Awake(host.into(), true),
                ("awake-off", host) if valid_host(host) => Self::Awake(host.into(), false),
                _ => return None,
            },
        })
    }
}

fn wide(width: u32) -> bool {
    (180..=360).contains(&width)
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Record {
    version: u32,
    sleep: Sleep,
    side: bool,
    width: u32,
    rail: bool,
    compact: bool,
    awake: Vec<String>,
    /// What another version wrote here stays in the file.
    #[serde(flatten)]
    others: Map<String, Value>,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            version: VERSION,
            sleep: Sleep::default(),
            side: false,
            width: 240,
            rail: false,
            compact: false,
            awake: Vec::new(),
            others: Map::new(),
        }
    }
}

impl Record {
    fn read(bytes: &[u8]) -> Option<Self> {
        let record: Self = serde_json::from_slice(bytes).ok()?;
        let mut seen = HashSet::new();
        let known = record.awake.iter().all(|host| valid_host(host) && seen.insert(host));
        (record.version == VERSION && wide(record.width) && record.awake.len() <= MAX_HOSTS && known).then_some(record)
    }

    fn apply(&mut self, choice: &Choice) -> Result<(), &'static str> {
        match choice {
            Choice::Sleep(after) => self.sleep = *after,
            Choice::Side(on) => self.side = *on,
            Choice::Width(width) => self.width = *width,
            Choice::Rail(on) => self.rail = *on,
            Choice::Compact(on) => self.compact = *on,
            Choice::ForgetAwake => self.awake.clear(),
            Choice::Awake(host, on) => {
                if *on && !can_remember(host) {
                    return Err("Browser cannot remember preferences for this site.");
                }
                self.awake.retain(|other| other != host);
                if *on {
                    if self.awake.len() >= MAX_HOSTS {
                        return Err("Too many sites stay awake. Remove one first.");
                    }
                    self.awake.insert(0, host.clone());
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Choices {
    root: Option<PathBuf>,
    original: Option<Vec<u8>>,
    saved: Record,
    /// The same with what was chosen in a private tab, until the window closes.
    now: Record,
    notice: &'static str,
}

impl Choices {
    pub fn new(root: Option<PathBuf>) -> Self {
        let Some(dir) = root else { return Self::default() };
        let found = library::read(&dir, FILE, MAX_BYTES).ok().and_then(|original| {
            let saved = original.as_deref().map_or(Some(Record::default()), Record::read)?;
            Some((original, saved))
        });
        let Some((original, saved)) = found else {
            return Self {
                notice: UNREADABLE,
                ..Self::default()
            };
        };
        Self {
            root: Some(dir),
            original,
            now: saved.clone(),
            saved,
            notice: "",
        }
    }

    pub fn change(&mut self, choice: &Choice, private: bool) {
        if private && matches!(choice, Choice::Awake(..) | Choice::ForgetAwake) {
            return;
        }
        if let Err(why) = self.now.apply(choice) {
            self.notice = why;
            return;
        }
        if !private {
            let mut next = self.saved.clone();
            let kept = next.apply(choice).is_ok() && self.save(next).is_some();
            self.notice = if kept { "" } else { TEMPORARY };
        }
    }

    fn save(&mut self, next: Record) -> Option<()> {
        if next == self.saved {
            return Some(());
        }
        let dir = self.root.as_deref()?;
        let bytes = serde_json::to_vec(&next)
            .ok()
            .filter(|bytes| bytes.len() <= MAX_BYTES)?;
        let stage = library::stage(dir, &bytes).ok()?;
        // Another window may have changed the file since.
        if library::read(dir, FILE, MAX_BYTES).ok()? != self.original {
            return None;
        }
        library::publish(stage, dir.join(FILE), self.original.is_some()).ok()?;
        self.original = Some(bytes);
        self.saved = next;
        Some(())
    }

    /// How long a tab is out of view before it sleeps. Builds for tests count seconds instead of minutes.
    pub fn sleep_after(&self) -> Option<Duration> {
        // A saved choice from a test build must not start the timer in an installed copy.
        if !CAN_SLEEP {
            return None;
        }
        let minutes = match self.now.sleep {
            Sleep::Off => return None,
            Sleep::Half => 30,
            Sleep::Long => 120,
        };
        let unit = if cfg!(feature = "browser-fixtures") { 1 } else { 60 };
        Some(Duration::from_secs(minutes * unit))
    }

    pub fn awake(&self, url: &Url) -> bool {
        normalized_host(url).is_some_and(|host| self.now.awake.contains(&host))
    }

    /// The sites that stay awake, and whether the website in front is one of them.
    pub fn awake_sites(&self, current: Option<&Url>, private: bool) -> Value {
        let awake = &self.now.awake;
        let host = current
            .and_then(normalized_host)
            .filter(|host| !private && can_remember(host));
        json!({
            "current": host.map(|host| awake.contains(&host)),
            "sites": if private { &[][..] } else { awake },
        })
    }

    /// `current` is the website in front.
    pub fn describe(&self, current: Option<&Url>, private: bool, snapshot: &mut Value) {
        let Record {
            sleep,
            side,
            width,
            rail,
            compact,
            ..
        } = &self.now;
        snapshot["view"] = json!({"side": side, "width": width, "rail": rail, "compact": compact});
        snapshot["sleepAfter"] = json!(sleep);
        snapshot["awake"] = self.awake_sites(current, private);
        if !self.notice.is_empty() && snapshot["resourceNotice"].as_str().is_none_or(str::is_empty) {
            snapshot["resourceNotice"] = self.notice.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn choose(choices: &mut Choices, command: &str, private: bool) {
        choices.change(&Choice::parse(command).unwrap(), private);
    }

    #[test]
    fn choices_survive_reopening_and_private_tabs_never_change_the_file() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap().join("browser");
        let mut choices = Choices::new(Some(dir.clone()));
        assert_eq!(choices.sleep_after(), None);
        for command in ["compact-on", "sleep:30", "awake-on:example.org", "side-off"] {
            choose(&mut choices, command, true);
        }
        choose(&mut choices, "sleep:off", false);
        assert!(!dir.exists(), "only a choice that differs is written");
        for command in ["side-on", "side-width:300", "sleep:120", "awake-on:example.org"] {
            choose(&mut choices, command, false);
        }
        // A later version may add a choice. It stays when this one saves.
        let text = fs::read_to_string(dir.join(FILE)).unwrap();
        fs::write(dir.join(FILE), text.replacen('{', r#"{"later":[1],"#, 1)).unwrap();
        let mut choices = Choices::new(Some(dir.clone()));
        choose(&mut choices, "side-rail-on", false);
        let mut seen = json!({});
        let url = Url::parse("https://example.org/page").unwrap();
        Choices::new(Some(dir.clone())).describe(Some(&url), false, &mut seen);
        assert_eq!(
            seen,
            json!({
                "view": {"side": true, "width": 300, "rail": true, "compact": false},
                "sleepAfter": "120",
                "awake": {"current": true, "sites": ["example.org"]},
            })
        );
        assert!(fs::read_to_string(dir.join(FILE)).unwrap().contains(r#""later":[1]"#));
        choose(&mut choices, "awake-on:login.example.org", false);
        assert!(!fs::read_to_string(dir.join(FILE)).unwrap().contains("login"));
        for bad in [
            "sleep:31",
            "side-width:179",
            "side-width:361",
            "awake-on:a b",
            "awake-on:",
        ] {
            assert!(Choice::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_damaged_or_newer_file_of_choices_stays_as_it_is() {
        for text in [
            "broken",
            r#"{"version":2,"side":true}"#,
            r#"{"version":1,"sleep":"45"}"#,
            r#"{"version":1,"awake":["example.org","example.org"]}"#,
            r#"[1,"off",true,240,false,false,[]]"#,
        ] {
            let home = tempfile::tempdir().unwrap();
            let dir = home.path().canonicalize().unwrap();
            fs::write(dir.join(FILE), text).unwrap();
            let mut choices = Choices::new(Some(dir.clone()));
            let mut seen = json!({});
            choices.describe(None, false, &mut seen);
            assert_eq!(seen["view"]["side"], false);
            assert_eq!(seen["resourceNotice"], UNREADABLE);
            choose(&mut choices, "side-on", false);
            assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), text);
        }
    }
}
