use crate::{settings, store::to_json, Broker, NotebookAsk, Reply};
use ff_core::{FfError, Reminder, ReminderState, Result};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};
use ts_rs::TS;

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
fn save(path: &Path, r: &Reminder, alert: bool) -> Result<bool> {
    if r.id.is_empty()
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
        || r.shown.iter().any(|d| d.len() != 10)
    {
        return Err(FfError::invalid("Check the reminder title, date and time."));
    }
    let mut reminders = list(path)?;
    if let Some(old) = reminders.iter_mut().find(|item| item.id == r.id) {
        // Mark the occurrence before asking the desktop. A declined notification must not cause another attempt.
        if alert
            && (old == r
                || old.state == ReminderState::Done
                || old.date != r.date
                || old.time != r.time
                || old.zone != r.zone
                || old.repeat != r.repeat
                || old.note != r.note
                || old.place != r.place
                || r.state != ReminderState::Due
                || r.shown.is_empty())
        {
            return Ok(false);
        }
        *old = r.clone();
    } else if alert {
        return Ok(false);
    } else if reminders.len() >= 10000 {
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
                    self.shell.remind();
                }
                to_json(reminder)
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
    fn an_unreadable_list_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reminders.json");
        std::fs::write(&path, "{").unwrap();
        assert!(list(&path).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{")
    }
}
