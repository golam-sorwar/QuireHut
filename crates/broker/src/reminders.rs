use crate::{settings, store::to_json, Broker, NotebookAsk, Reply};
use ff_core::{FfError, Reminder, ReminderState, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
    time::UNIX_EPOCH,
};
use ts_rs::TS;

/// A desktop may accept an alert without ever displaying it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DesktopAlert {
    Disabled,
    Unavailable,
    Unknown,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AlertReply {
    #[serde(flatten)]
    reminder: Reminder,
    desktop_alert: DesktopAlert,
    desktop_id: i32,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(
    tag = "act",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[ts(export)]
pub enum RemindersAsk {
    List {},
    Save { reminder: Reminder },
    Show { reminder: Reminder },
}
fn list(path: &Path) -> Result<Vec<Reminder>> {
    match fs::File::open(path) {
        Ok(file) => serde_json::from_reader(file)
            .map_err(|_| FfError::invalid("The reminder list could not be read. Keep a copy before repairing it.")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}
const MOST: usize = 10_000;
/// Whether the fields of a reminder can be kept. A backup can hold anything.
fn fits(r: &Reminder) -> bool {
    !(r.id.is_empty()
        || r.id.len() > 128
        || r.title.trim().is_empty()
        || r.title.chars().count() > 240
        || r.zone.is_empty()
        || r.zone.len() > 128
        || r.date.len() != 10
        || r.time.as_ref().is_some_and(|s| s.len() != 5)
        || r.note.as_ref().is_some_and(|s| s.len() > 128)
        || r.place.as_ref().is_some_and(|s| {
            r.note.is_none() || s.len() != 36 || !s.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
        })
        || r.shown.len() > 400
        || r.shown.iter().any(|d| d.len() != 10))
}
fn save(path: &Path, r: &Reminder, alert: bool) -> Result<bool> {
    if !fits(r) {
        return Err(FfError::invalid("Check the reminder title, date and time."));
    }
    let mut reminders = list(path)?;
    if let Some(old) = reminders.iter_mut().find(|item| item.id == r.id) {
        if alert {
            // Only the next unseen date or an expired snooze may ring. A late request cannot undo Later or Done.
            let next = r.shown.split_last().is_some_and(|(date, previous)| {
                !old.shown.contains(date) && previous == &old.shown[old.shown.len().saturating_sub(399)..]
            });
            let snoozed = old
                .later_until
                .is_some_and(|until| u128::from(until) > UNIX_EPOCH.elapsed().unwrap_or_default().as_millis());
            if snoozed
                || (!next && (old.later_until.is_none() || old.shown != r.shown))
                || old.state == ReminderState::Done
                || old.title != r.title
                || old.date != r.date
                || old.time != r.time
                || old.zone != r.zone
                || old.repeat != r.repeat
                || old.note != r.note
                || old.place != r.place
                || r.state != ReminderState::Due
                || r.later_until.is_some()
                || r.shown.is_empty()
            {
                return Ok(false);
            }
        }
        *old = r.clone();
    } else if alert {
        return Ok(false);
    } else if reminders.len() >= MOST {
        return Err(FfError::invalid("The reminder list is full."));
    } else {
        reminders.push(r.clone())
    }
    settings::write(path, &reminders)?;
    Ok(alert)
}
/// The notes that have a reminder.
pub(crate) fn reminded(config: &Path) -> Result<HashSet<String>> {
    let all = list(&config.join("reminders.json"))?;
    Ok(all.into_iter().filter_map(|r| r.note).collect())
}
/// Reminders from a backup that can be kept, each id once.
pub(crate) fn usable(all: Vec<Reminder>) -> Vec<Reminder> {
    let mut ids = HashSet::new();
    all.into_iter()
        .filter(|r| fits(r) && ids.insert(r.id.clone()))
        .take(MOST)
        .collect()
}
/// What a restore does to the reminders. It is written down before, so that it can be finished after a stop, and it is
/// what an undo takes back.
#[derive(Default, Clone, Serialize, Deserialize)]
pub(crate) struct Merged(Vec<Change>);
#[derive(Clone, Serialize, Deserialize)]
struct Change {
    before: Option<Reminder>,
    after: Reminder,
}
impl Merged {
    pub(crate) fn count(&self) -> usize {
        self.0.len()
    }
}
fn plan(now: &[Reminder], incoming: Vec<Reminder>, replace: bool) -> Result<Merged> {
    let mut changes = vec![];
    for after in incoming {
        let before = now.iter().find(|old| old.id == after.id).cloned();
        if before.as_ref().is_none_or(|old| replace && *old != after) {
            changes.push(Change { before, after });
        }
    }
    if now.len() + changes.iter().filter(|c| c.before.is_none()).count() > MOST {
        return Err(FfError::invalid("The reminder list is full."));
    }
    Ok(Merged(changes))
}
/// Does the changes, or takes them `back`. A reminder that is neither as it was before nor as it should become was
/// changed by somebody, so it stays. Gives how many of those there are.
fn change(path: &Path, ids: &HashMap<String, String>, done: &Merged, back: bool) -> Result<usize> {
    if done.0.is_empty() {
        return Ok(0);
    }
    let mut now = list(path)?;
    let mut at: HashMap<String, usize> = now.iter().enumerate().map(|(i, r)| (r.id.clone(), i)).collect();
    let own = |r: &Reminder| {
        let mut r = r.clone();
        own_id(ids, &mut r);
        r
    };
    let (mut left, mut any, mut gone) = (0, false, HashSet::new());
    for Change { before, after } in &done.0 {
        let (before, after) = (before.as_ref().map(own), Some(own(after)));
        let (from, to) = if back { (after, before) } else { (before, after) };
        let place = at
            .get(to.as_ref().or(from.as_ref()).map_or("", |r| r.id.as_str()))
            .copied();
        let here = place.map(|i| own(&now[i]));
        if here == to {
            continue;
        }
        if here != from {
            // One that is gone altogether needs nothing taken back.
            left += usize::from(here.is_some() || !back);
            continue;
        }
        any = true;
        match (place, to) {
            (Some(i), Some(to)) => now[i] = to,
            (Some(_), None) => {
                gone.extend(from.map(|r| r.id));
            }
            (None, Some(to)) => {
                at.insert(to.id.clone(), now.len());
                now.push(to);
            }
            (None, None) => {}
        }
    }
    if any {
        now.retain(|r| !gone.contains(&r.id));
        settings::write(path, &now)?;
    }
    Ok(left)
}
/// Gives a reminder the id that its note has now. The page can still know the first one.
fn own_id(ids: &HashMap<String, String>, r: &mut Reminder) -> bool {
    let Some(id) = r.note.as_ref().and_then(|note| ids.get(note)) else {
        return false;
    };
    r.note = Some(id.clone());
    true
}
impl Broker {
    /// Notes that got another id keep their reminders. A list that cannot be read stays as it is.
    pub(crate) fn follow_notes(&self, moved: &HashMap<String, String>) -> Result<()> {
        let path = self.config().join("reminders.json");
        let mut ids = self.reminder_write.lock().unwrap_or_else(|e| e.into_inner());
        for to in moved.values() {
            // The disk can give an id from before to a note again, which goes by it now.
            ids.remove(to);
        }
        ids.extend(moved.iter().map(|(from, to)| (from.clone(), to.clone())));
        let mut reminders = list(&path)?;
        let mut any = false;
        for r in &mut reminders {
            any |= own_id(&ids, r);
        }
        if any {
            settings::write(&path, &reminders)?;
        }
        Ok(())
    }
    /// The ids that notes had in this session before they got one of their own, each with that one.
    pub(crate) fn note_ids(&self) -> HashMap<String, String> {
        self.reminder_write.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(crate) fn all_reminders(&self) -> Result<Vec<Reminder>> {
        let _turn = self.reminder_write.lock().unwrap_or_else(|e| e.into_inner());
        list(&self.config().join("reminders.json"))
    }
    /// What reminders of a backup add. One that is here already stays, unless the person chose the one of the backup.
    /// `known` has the ids that notes got since the list was written.
    pub(crate) fn plan_reminders(
        &self,
        known: &HashMap<String, String>,
        incoming: Vec<Reminder>,
        replace: bool,
    ) -> Result<Merged> {
        let mut now = self.all_reminders()?;
        for r in &mut now {
            own_id(known, r);
        }
        plan(&now, incoming, replace)
    }
    /// Does what was planned, or takes it back. Gives how many reminders somebody changed since, which stay.
    pub(crate) fn change_reminders(&self, done: &Merged, back: bool) -> Result<usize> {
        let ids = self.reminder_write.lock().unwrap_or_else(|e| e.into_inner());
        change(&self.config().join("reminders.json"), &ids, done, back)
    }

    pub(crate) fn reminders(&self, ask: RemindersAsk) -> Result<Reply> {
        let path = self.config().join("reminders.json");
        if matches!(ask, RemindersAsk::List {}) && self.unfinished_moves() {
            // Opening the notebook ends what a sudden stop left half done. The reminders are read in any case.
            let _ = self.notebook(NotebookAsk::List {});
        }
        let ids = self.reminder_write.lock().unwrap_or_else(|e| e.into_inner());
        let alert = matches!(ask, RemindersAsk::Show { .. });
        match ask {
            RemindersAsk::List {} => to_json(list(&path)?),
            RemindersAsk::Save { mut reminder } | RemindersAsk::Show { mut reminder } => {
                own_id(&ids, &mut reminder);
                let notify = save(&path, &reminder, alert)?;
                drop(ids);
                if notify {
                    // A snooze can ring twice on the same date. Never send a note or task ID to the desktop.
                    use std::sync::atomic::{AtomicI32, Ordering};
                    static NEXT: AtomicI32 = AtomicI32::new(1);
                    let desktop_id = NEXT.fetch_add(1, Ordering::Relaxed);
                    to_json(AlertReply {
                        reminder,
                        desktop_alert: self.shell.remind(desktop_id),
                        desktop_id,
                    })
                } else if alert {
                    // A newer edit won. The page must read it instead of displaying its stale proposal.
                    Ok(Reply::Json(serde_json::Value::Null))
                } else {
                    to_json(reminder)
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ff_core::RepeatRule;
    #[test]
    fn previews_are_private_and_reopened_dates_do_not_notify_twice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reminders.json");
        let mut r = Reminder {
            id: "test".into(),
            title: "Private title".into(),
            date: "2026-06-07".into(),
            time: None,
            zone: "Europe/Dublin".into(),
            repeat: RepeatRule::Once,
            note: Some("note".into()),
            place: None,
            state: ReminderState::Waiting,
            later_until: None,
            shown: vec![],
        };
        assert!(list(&path).unwrap().is_empty());
        assert!(!save(&path, &r, false).unwrap());
        r.state = ReminderState::Due;
        r.shown.push(r.date.clone());
        assert!(save(&path, &r, true).unwrap());
        assert!(!save(&path, &r, true).unwrap());
        assert_eq!(list(&path).unwrap(), vec![r.clone()]);
        r.zone.clear();
        assert!(save(&path, &r, false).is_err());
        assert_eq!(list(&path).unwrap()[0].zone, "Europe/Dublin");
    }
    #[test]
    fn old_reminders_reopen_and_a_place_requires_its_note() {
        let path = tempfile::tempdir().unwrap();
        let file = path.path().join("list.json");
        let mut r: Reminder = serde_json::from_value(serde_json::json!({
            "id":"a", "note":null, "title":"Read", "date":"2026-04-04",
            "zone":"UTC", "repeat":"once", "state":"waiting", "shown":[]
        }))
        .unwrap();
        assert!(r.place.is_none());
        r.place = Some("d3c49502-5537-40ba-9fc9-1a9dd69e1538".into());
        assert!(save(&file, &r, false).is_err());
        r.note = Some("note".into());
        save(&file, &r, false).unwrap();
        assert_eq!(list(&file).unwrap(), vec![r]);
    }

    #[test]
    fn a_restore_adds_what_is_missing_and_its_undo_keeps_every_other_reminder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reminders.json");
        let make = |id: &str, title: &str| -> Reminder {
            serde_json::from_value(serde_json::json!({
                "id":id, "note":null, "title":title, "date":"2026-04-04", "time":null, "laterUntil":null,
                "zone":"UTC", "repeat":"once", "state":"waiting", "shown":[]
            }))
            .unwrap()
        };
        save(&path, &make("a", "Mine"), false).unwrap();
        let incoming = usable(vec![
            make("a", "Old"),
            make("b", "Back"),
            make("b", "Twice"),
            make("", "No id"),
        ]);
        assert_eq!(incoming.len(), 2);
        let titles = || list(&path).unwrap().into_iter().map(|r| r.title).collect::<Vec<_>>();
        let merge = |incoming, replace| {
            let done = plan(&list(&path).unwrap(), incoming, replace).unwrap();
            assert_eq!(change(&path, &HashMap::new(), &done, false).unwrap(), 0);
            done
        };
        let unmerge = |done: &Merged| change(&path, &HashMap::new(), done, true).unwrap();
        let done = merge(incoming.clone(), false);
        assert_eq!((done.count(), titles()), (1, vec!["Mine".into(), "Back".into()]));
        assert_eq!(merge(incoming.clone(), false).count(), 0);
        assert_eq!(unmerge(&done), 0);
        assert_eq!(titles(), ["Mine"]);
        let done = merge(incoming.clone(), true);
        assert_eq!(titles(), ["Old", "Back"]);
        save(&path, &make("c", "Later"), false).unwrap();
        assert_eq!(unmerge(&done), 0);
        assert_eq!(titles(), ["Mine", "Later"]);

        // What a person changed since the restore stays, both of one that was there before and of one that was added.
        let done = merge(incoming, true);
        save(&path, &make("b", "Edited"), false).unwrap();
        assert_eq!(
            (unmerge(&done), titles()),
            (1, vec!["Mine".into(), "Later".into(), "Edited".into()])
        );
        save(&path, &make("a", "Edited too"), false).unwrap();
        assert_eq!((unmerge(&done), titles().len()), (2, 3));
        assert_eq!(titles()[0], "Edited too");
        // Finishing a restore after a stop keeps such a change too, and doing it twice changes nothing.
        assert_eq!(change(&path, &HashMap::new(), &done, false).unwrap(), 2);
        assert_eq!(titles()[0], "Edited too");
    }

    #[test]
    fn a_change_of_a_restore_finds_its_reminder_after_the_note_got_another_id() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reminders.json");
        let make = |title: &str, note: &str| -> Reminder {
            serde_json::from_value(serde_json::json!({
                "id":"a", "note":note, "title":title, "date":"2026-04-04", "time":null, "laterUntil":null,
                "zone":"UTC", "repeat":"once", "state":"waiting", "shown":[]
            }))
            .unwrap()
        };
        save(&path, &make("Mine", "place"), false).unwrap();
        let done = plan(&list(&path).unwrap(), vec![make("Old", "place")], true).unwrap();
        let ids = HashMap::from([("place".to_owned(), "own".to_owned())]);
        assert_eq!(change(&path, &ids, &done, false).unwrap(), 0);
        assert_eq!(list(&path).unwrap(), [make("Old", "own")]);
        assert_eq!(change(&path, &ids, &done, true).unwrap(), 0);
        assert_eq!(list(&path).unwrap(), [make("Mine", "own")]);
    }

    #[test]
    fn an_unreadable_list_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reminders.json");
        std::fs::write(&path, "{").unwrap();
        assert!(list(&path).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{")
    }
}
