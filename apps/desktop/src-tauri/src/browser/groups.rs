//! Groups of tabs, and the groups that a person keeps for later. A group holds tabs of one kept profile, which stand
//! together. Private tabs, local projects and pinned tabs are never in one. Only cleaned addresses reach the disk.
use super::{
    library,
    profile_id::{identifier, spell, Id},
    project,
    readers::{identifier as numbered, session_label, Readers, Tab},
    Tabs,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::HashMap, path::PathBuf};
use tauri::Url;

const FILE: &str = "groups-v1.json";
const VERSION: u32 = 1;
const MAX_BYTES: usize = 256 * 1024;
/// For each profile.
const MAX_KEPT: usize = 32;
const MAX_TABS: usize = 64;
const UNREADABLE: &str = "Your kept groups could not be read, so the file was left as it is. Check the Browser data folder and reopen Browser.";
const PARTIAL: &str =
    "Some addresses in your kept groups are hidden for privacy. The groups can’t be changed, so that nothing is lost.";
const CHANGED: &str = "Your kept groups changed elsewhere. Reopen Browser and try again.";
const UNSAVED: &str = "Your kept groups could not be saved. Check the Browser data folder and free space.";
const LARGE: &str = "There is no room for more kept groups. Remove one first.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Colour {
    Grey,
    Blue,
    Red,
    Orange,
    Green,
    Purple,
    Pink,
    Cyan,
}

const COLOURS: [Colour; 8] = [
    Colour::Blue,
    Colour::Green,
    Colour::Orange,
    Colour::Purple,
    Colour::Red,
    Colour::Cyan,
    Colour::Pink,
    Colour::Grey,
];

/// Tabs and groups are named by their numbers.
#[derive(Debug, PartialEq)]
pub(super) enum Command {
    /// The tab, the tab that comes after it, and its group from now on.
    Move(u64, Option<u64>, Option<u64>),
    New(u64, Option<u64>),
    Name(u64, String),
    Colour(u64, Colour),
    Fold(u64, bool),
    Left(u64),
    Right(u64),
    Ungroup(u64),
    Close(u64),
    Keep(u64),
    Open(u64),
    Forget(u64),
}

pub(super) fn parse(text: &str) -> Option<Command> {
    // Two numbers, or a number and a name of up to 40 characters.
    if text.len() > 256 {
        return None;
    }
    let (op, body) = text.split_once(':')?;
    let unless = |word: &str, other: &str| match word {
        _ if word == other => Some(None),
        _ => numbered(word).map(Some),
    };
    Some(match op {
        "move-tab" => {
            let (tab, place) = body.split_once(':')?;
            let (before, group) = place.split_once(':')?;
            Command::Move(numbered(tab)?, unless(before, "end")?, unless(group, "none")?)
        }
        "group-new" => match body.split_once(':') {
            Some((tab, other)) => Command::New(numbered(tab)?, Some(numbered(other)?)),
            None => Command::New(numbered(body)?, None),
        },
        "group-name" => {
            let (id, name) = body.split_once(':')?;
            Command::Name(numbered(id)?, session_label(name)?.to_owned())
        }
        "group-colour" => {
            let (id, colour) = body.split_once(':')?;
            Command::Colour(numbered(id)?, serde_json::from_value(colour.into()).ok()?)
        }
        "group-fold" => Command::Fold(numbered(body)?, true),
        "group-unfold" => Command::Fold(numbered(body)?, false),
        "group-left" => Command::Left(numbered(body)?),
        "group-right" => Command::Right(numbered(body)?),
        "group-ungroup" => Command::Ungroup(numbered(body)?),
        "group-close" => Command::Close(numbered(body)?),
        "group-keep" => Command::Keep(numbered(body)?),
        "group-open" => Command::Open(numbered(body)?),
        "group-forget" => Command::Forget(numbered(body)?),
        _ => return None,
    })
}

pub(super) struct Group {
    pub id: u64,
    name: String,
    colour: Colour,
    folded: bool,
    /// The kept group that this one came from. It is replaced when this one is kept again.
    kept: Option<u64>,
}

impl Tab {
    fn groups(&self) -> bool {
        !self.private && !self.pinned && !self.local_project()
    }
}

impl Readers {
    /// The profile of a tab. Tabs that name none belong to the first one.
    fn owner(&self, tab: &Tab) -> Option<Id> {
        tab.profile.or(self.first)
    }

    fn place(&self, id: u64) -> Option<usize> {
        self.slots.iter().position(|t| t.id == id)
    }

    /// Where the tabs of a group are. They stand together.
    fn range(&self, group: u64) -> Option<std::ops::Range<usize>> {
        let first = self.slots.iter().position(|t| t.group == Some(group))?;
        let count = self.slots[first..]
            .iter()
            .take_while(|t| t.group == Some(group))
            .count();
        Some(first..first + count)
    }

    /// Puts pinned tabs first and the tabs of a group behind its first one. A group without tabs ends.
    pub fn tidy(&mut self) {
        let mut first = HashMap::new();
        let mut order: Vec<_> = std::mem::take(&mut self.slots)
            .into_iter()
            .enumerate()
            .map(|(at, mut tab)| {
                tab.group = tab.group.filter(|_| tab.groups());
                let at = tab.group.map_or(at, |group| *first.entry(group).or_insert(at));
                ((!tab.pinned, at), tab)
            })
            .collect();
        order.sort_by_key(|(place, _)| *place);
        self.slots = order.into_iter().map(|(_, tab)| tab).collect();
        self.groups.retain(|group| first.contains_key(&group.id));
    }

    /// Moves everything in `from` past the tab or the group beside it. Pinned tabs stay in front of all others.
    fn pass(&mut self, from: std::ops::Range<usize>, left: bool) {
        let beside = if left {
            from.start.checked_sub(1)
        } else {
            Some(from.end)
        };
        let Some((at, other)) = beside.and_then(|at| Some((at, self.slots.get(at)?))) else {
            return;
        };
        if other.pinned != self.slots[from.start].pinned {
            return;
        }
        let past = other.group.and_then(|group| self.range(group)).unwrap_or(at..at + 1);
        if left {
            self.slots[past.start..from.end].rotate_right(from.len());
        } else {
            self.slots[from.start..past.end].rotate_left(from.len());
        }
    }

    /// One step to the side. A tab at the edge of its group leaves it first.
    pub fn step(&mut self, index: usize, left: bool) {
        let other = if left { index.checked_sub(1) } else { Some(index + 1) };
        let beside = other.and_then(|at| self.slots.get(at)).map(|t| t.group);
        match self.slots[index].group {
            Some(group) if beside == Some(Some(group)) => self.slots.swap(index, other.unwrap_or(index)),
            Some(group) if self.range(group).is_some_and(|range| range.len() > 1) => self.slots[index].group = None,
            _ => self.pass(index..index + 1, left),
        }
    }

    fn move_tab(&mut self, id: u64, before: Option<u64>, group: Option<u64>) -> Result<(), &'static str> {
        let (Some(from), false) = (self.place(id), before == Some(id)) else {
            return Ok(());
        };
        if before.is_some_and(|id| self.place(id).is_none()) {
            return Ok(());
        }
        if let Some(group) = group {
            let member = self.range(group).map(|range| &self.slots[range.start]);
            let Some(member) = member.filter(|_| self.slots[from].groups()) else {
                return Ok(());
            };
            if self.owner(member) != self.owner(&self.slots[from]) {
                return Err("A group holds tabs of one profile.");
            }
        }
        let mut tab = self.slots.remove(from);
        tab.group = group;
        let wanted = before.and_then(|id| self.place(id)).unwrap_or(self.slots.len());
        // Beside other tabs of its group, and never between those of another one.
        let around = |group: Option<u64>| group.and_then(|group| self.range(group));
        let at = match around(group) {
            Some(range) => wanted.clamp(range.start, range.end),
            None => {
                let other = around(self.slots.get(wanted).and_then(|t| t.group));
                other
                    .filter(|range| range.start < wanted)
                    .map_or(wanted, |range| range.end)
            }
        };
        self.slots.insert(at, tab);
        self.tidy();
        Ok(())
    }

    fn colour(&self) -> Colour {
        let free = |colour: &&Colour| !self.groups.iter().any(|group| group.colour == **colour);
        *COLOURS.iter().find(free).unwrap_or(&COLOURS[0])
    }

    fn new_group(&mut self, name: String, colour: Colour, kept: Option<u64>) -> u64 {
        self.serial += 1;
        let id = self.serial;
        self.groups.push(Group {
            id,
            name,
            colour,
            folded: false,
            kept,
        });
        id
    }

    fn group_up(&mut self, id: u64, other: Option<u64>) -> Result<(), &'static str> {
        let target = other.unwrap_or(id);
        let (Some(from), Some(to)) = (self.place(id), self.place(target)) else {
            return Ok(());
        };
        let tabs = [&self.slots[from], &self.slots[to]];
        if other == Some(id) || !tabs.iter().all(|tab| tab.groups()) {
            return Ok(());
        }
        if self.owner(tabs[0]) != self.owner(tabs[1]) {
            return Err("A group holds tabs of one profile.");
        }
        let colour = self.colour();
        let group = self.new_group(String::new(), colour, None);
        self.slots[to].group = Some(group);
        self.slots[from].group = Some(group);
        // The group takes the place of the second tab. The first one comes behind it.
        let tab = self.slots.remove(from);
        let to = self.place(target).map_or(from, |at| at + 1);
        self.slots.insert(to, tab);
        // What is left of a group that the second tab stood in stays together in front.
        self.tidy();
        Ok(())
    }

    fn arrange(&mut self, command: Command) -> Result<(), &'static str> {
        let named = |groups: &mut Vec<Group>, id: u64, change: &dyn Fn(&mut Group)| {
            groups.iter_mut().filter(|group| group.id == id).for_each(change);
        };
        match command {
            Command::Move(id, before, group) => return self.move_tab(id, before, group),
            Command::New(id, other) => return self.group_up(id, other),
            Command::Name(id, name) => named(&mut self.groups, id, &|group| group.name.clone_from(&name)),
            Command::Colour(id, colour) => named(&mut self.groups, id, &|group| group.colour = colour),
            Command::Fold(id, folded) => named(&mut self.groups, id, &|group| group.folded = folded),
            Command::Left(id) | Command::Right(id) => {
                if let Some(range) = self.range(id) {
                    self.pass(range, matches!(command, Command::Left(_)));
                }
            }
            Command::Ungroup(id) => {
                let members = self.slots.iter_mut().filter(|t| t.group == Some(id));
                members.for_each(|t| t.group = None);
                self.tidy();
            }
            Command::Close(_) | Command::Keep(_) | Command::Open(_) | Command::Forget(_) => {}
        }
        Ok(())
    }

    /// In the order of the strip.
    pub fn describe_groups(&self) -> Value {
        let first = |group: &&Group| self.slots.iter().position(|t| t.group == Some(group.id));
        let mut groups: Vec<_> = self.groups.iter().collect();
        groups.sort_by_key(first);
        // A person hears before "Close and keep" how many tabs will not come back as they are.
        let changes = |tab: &&Tab| {
            tab.url()
                .is_some_and(|url| project::handoff(&url, tab).is_some_and(|kept| kept != url))
        };
        let describe = |group: &Group| {
            let members = self.slots.iter().filter(|t| t.group == Some(group.id));
            json!({"id": group.id.to_string(), "name": group.name, "colour": group.colour, "open": !group.folded,
                "shortened": members.filter(changes).count()})
        };
        groups.into_iter().map(describe).collect()
    }
}

impl<V> Tabs<V> {
    /// Returns the address of the tab that comes to the front, when it has no page yet.
    pub fn group(&mut self, command: Command, kept: &mut Kept) -> Result<Option<Url>, &'static str> {
        match command {
            Command::Close(id) => self.leave(id, |_| true),
            Command::Keep(_) if self.private() => return Err("Choose an ordinary tab before you keep this group."),
            Command::Keep(id) => self.keep(id, kept)?,
            // A private tab does not show them either.
            Command::Open(_) | Command::Forget(_) if self.private() => {}
            Command::Open(id) => return Ok(self.open_kept(id, kept)),
            Command::Forget(id) => kept.forget(id)?,
            other => self.readers.arrange(other)?,
        }
        Ok(None)
    }

    /// Closes the tabs of a group one after the other, each by the usual way, so that a page can object. The one in
    /// front is last, or every tab behind it would come to the front and wake up.
    fn leave(&mut self, group: u64, goes: impl Fn(&Tab) -> bool) {
        let front = self.readers.active().id;
        let members = self.readers.slots.iter().filter(|t| t.group == Some(group) && goes(t));
        self.leaving = members.map(|t| (t.id, group)).rev().collect();
        self.leaving.sort_by_key(|(id, _)| *id != front);
    }

    fn keep(&mut self, id: u64, kept: &mut Kept) -> Result<(), &'static str> {
        let readers = &self.readers;
        let Some(at) = readers.groups.iter().position(|group| group.id == id) else {
            return Ok(());
        };
        let members: Vec<_> = readers.slots.iter().filter(|t| t.group == Some(id)).collect();
        let Some(profile) = members.first().and_then(|t| readers.owner(t)) else {
            return Err(UNSAVED);
        };
        if members.len() > MAX_TABS {
            return Err("A kept group holds up to 64 tabs. Take some tabs out of it first.");
        }
        let (mut tabs, mut short, mut stay) = (Vec::new(), 0, Vec::new());
        for tab in members {
            let Some(url) = tab.url() else {
                // An empty tab has nothing to lose, but a page without an address may.
                stay.extend(tab.loaded().then_some(tab.id));
                continue;
            };
            match project::handoff(&url, tab) {
                Some(clean) => {
                    short += usize::from(clean != url);
                    tabs.push(clean);
                }
                None => stay.push(tab.id),
            }
        }
        if tabs.is_empty() {
            return Err("No address in this group can be kept, so nothing was closed.");
        }
        let group = &readers.groups[at];
        let entry = Entry {
            id: group.kept.unwrap_or_default(),
            profile,
            name: group.name.clone(),
            colour: group.colour,
            tabs,
        };
        kept.keep(entry)?;
        // A tab that stays open is a new group from here on. Keeping it later must not replace the one just kept.
        self.readers.groups[at].kept = None;
        let mut note = vec!["Group kept.".to_owned()];
        match short {
            0 => {}
            1 => note.push("One address was shortened, because the full one can be private.".into()),
            _ => note.push(format!(
                "{short} addresses were shortened, because the full ones can be private."
            )),
        }
        match stay.len() {
            0 => {}
            1 => note.push("One tab stays open, because its address can’t be kept.".into()),
            count => note.push(format!(
                "{count} tabs stay open, because their addresses can’t be kept."
            )),
        }
        kept.note = Some(note.join(" "));
        self.leave(id, |tab| !stay.contains(&tab.id));
        Ok(())
    }

    /// Nothing connects before a tab comes to the front, and only the first one does.
    fn open_kept(&mut self, id: u64, kept: &Kept) -> Option<Url> {
        let front = self.readers.active();
        let profile = self.readers.owner(front);
        let blank = front.empty().then_some(front.id);
        let open = self.readers.groups.iter().any(|group| group.kept == Some(id));
        let entry = kept.list.iter().find(|entry| entry.id == id)?;
        if open || Some(entry.profile) != profile {
            return None;
        }
        let group = self.readers.new_group(entry.name.clone(), entry.colour, Some(id));
        let tabs: Vec<_> = entry
            .tabs
            .iter()
            .cloned()
            .map(|url| self.readers.add_asleep(url, profile))
            .collect();
        for tab in self.readers.slots.iter_mut().filter(|t| tabs.contains(&t.id)) {
            tab.group = Some(group);
        }
        let first = tabs.first()?;
        let url = self.tab("select-tab", *first);
        // The empty tab that it was opened from is no longer needed.
        if let Some(blank) = blank {
            self.readers.slots.retain(|t| t.id != blank);
        }
        url
    }
}

#[derive(Clone)]
struct Entry {
    /// Only for this window. An old command never reaches another group.
    id: u64,
    profile: Id,
    name: String,
    colour: Colour,
    tabs: Vec<Url>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    version: u32,
    groups: Vec<SavedGroup>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedGroup {
    profile: String,
    name: String,
    colour: Colour,
    tabs: Vec<String>,
}

/// The groups that a person keeps on this computer.
#[derive(Default)]
pub(super) struct Kept {
    root: Option<PathBuf>,
    original: Option<Vec<u8>>,
    list: Vec<Entry>,
    /// Why the file must stay as it is.
    problem: Option<&'static str>,
    serial: u64,
    /// What the person should know about the file or the last change.
    pub note: Option<String>,
}

impl Kept {
    pub fn new(root: Option<PathBuf>) -> Self {
        let mut kept = Self {
            root,
            ..Self::default()
        };
        if let Err(why) = kept.load() {
            kept.problem = Some(why);
            kept.note = Some(why.into());
        }
        kept
    }

    fn load(&mut self) -> Result<(), &'static str> {
        let Some(dir) = self.root.as_deref() else { return Ok(()) };
        let Some(bytes) = library::read(dir, FILE, MAX_BYTES).map_err(|_| UNREADABLE)? else {
            return Ok(());
        };
        let saved: Saved = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
        if saved.version != VERSION {
            return Err(UNREADABLE);
        }
        let mut list = Vec::new();
        let mut complete = true;
        for group in saved.groups {
            let profile = identifier(&group.profile).ok_or(UNREADABLE)?;
            if session_label(&group.name) != Some(&group.name) || !(1..=MAX_TABS).contains(&group.tabs.len()) {
                return Err(UNREADABLE);
            }
            let clean = |text: &String| {
                let url = Url::parse(text).ok()?;
                library::clean(&url).filter(|clean| clean.as_str() == text)
            };
            let tabs: Vec<_> = group.tabs.iter().filter_map(clean).collect();
            complete &= tabs.len() == group.tabs.len();
            self.serial += 1;
            list.push(Entry {
                id: self.serial,
                profile,
                name: group.name,
                colour: group.colour,
                tabs,
            });
        }
        list.retain(|entry| !entry.tabs.is_empty());
        self.list = list;
        self.original = Some(bytes);
        complete.then_some(()).ok_or(PARTIAL)
    }

    /// Writes the group and reads it back. Only then its tabs may close.
    fn keep(&mut self, mut entry: Entry) -> Result<(), &'static str> {
        let mut next = self.list.clone();
        if let Some(old) = next.iter_mut().find(|old| old.id == entry.id) {
            old.clone_from(&entry);
        } else {
            if next.iter().filter(|old| old.profile == entry.profile).count() >= MAX_KEPT {
                return Err(LARGE);
            }
            self.serial += 1;
            entry.id = self.serial;
            next.insert(0, entry.clone());
        }
        self.save(next)
    }

    fn forget(&mut self, id: u64) -> Result<(), &'static str> {
        self.retain(|entry| entry.id != id)
    }

    /// The groups of a profile go with its data.
    #[cfg(any(test, feature = "project-preview"))]
    pub fn erase(&mut self, profile: Id) -> Result<(), &'static str> {
        // An unreadable file may hold groups of this profile.
        self.problem.map_or(Ok(()), Err)?;
        self.retain(|entry| entry.profile != profile)
    }

    fn retain(&mut self, stays: impl Fn(&Entry) -> bool) -> Result<(), &'static str> {
        if self.list.iter().all(&stays) {
            return Ok(());
        }
        let mut next = self.list.clone();
        next.retain(stays);
        self.save(next)
    }

    fn save(&mut self, next: Vec<Entry>) -> Result<(), &'static str> {
        self.problem.map_or(Ok(()), Err)?;
        let dir = self.root.as_deref().ok_or(UNSAVED)?;
        let saved = Saved {
            version: VERSION,
            groups: next
                .iter()
                .map(|entry| SavedGroup {
                    profile: spell(entry.profile),
                    name: entry.name.clone(),
                    colour: entry.colour,
                    tabs: entry.tabs.iter().map(Url::to_string).collect(),
                })
                .collect(),
        };
        let bytes = serde_json::to_vec(&saved).map_err(|_| UNSAVED)?;
        if bytes.len() > MAX_BYTES {
            return Err(LARGE);
        }
        let stage = library::stage(dir, &bytes).map_err(|_| UNSAVED)?;
        if library::read(dir, FILE, MAX_BYTES).map_err(|_| UNSAVED)? != self.original {
            return Err(CHANGED);
        }
        library::publish(stage, dir.join(FILE), self.original.is_some()).map_err(|_| UNSAVED)?;
        if library::read(dir, FILE, MAX_BYTES).ok().flatten().as_ref() != Some(&bytes) {
            return Err(UNSAVED);
        }
        self.original = Some(bytes);
        self.list = next;
        Ok(())
    }

    /// The groups of the profile in front that are not open already.
    pub fn describe<V>(&self, tabs: &Tabs<V>) -> Value {
        let readers = &tabs.readers;
        let profile = readers.owner(readers.active()).filter(|_| !tabs.private());
        let shown = |entry: &&Entry| {
            Some(entry.profile) == profile && !readers.groups.iter().any(|group| group.kept == Some(entry.id))
        };
        let describe = |entry: &Entry| {
            let mut sites: Vec<&str> = Vec::new();
            for host in entry.tabs.iter().filter_map(Url::host_str) {
                if sites.len() < 4 && !sites.contains(&host) {
                    sites.push(host);
                }
            }
            json!({"id": entry.id.to_string(), "name": entry.name, "colour": entry.colour,
                "count": entry.tabs.len(), "sites": sites})
        };
        self.list.iter().filter(shown).map(describe).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::Instant};
    use tao::event_loop::ControlFlow;
    use web_engine::SILENT_AFTER;

    const PERSONAL: Id = [7; 16];

    /// Tabs 1 and later, each with a page of its own site.
    fn strip(count: u64) -> Tabs<()> {
        let mut tabs = Tabs::<()>::default();
        tabs.readers.first = Some(PERSONAL);
        for n in 1..=count {
            if n > 1 {
                tabs.start(false);
            }
            let url = Url::parse(&format!(
                "https://site-{}.example.org/guide",
                ["a", "b", "c", "d", "e"][n as usize - 1]
            ));
            tabs.readers.active_mut().visit(url.unwrap());
        }
        tabs.reveal();
        tabs
    }

    fn run(tabs: &mut Tabs<()>, kept: &mut Kept, command: &str) -> Result<Option<Url>, &'static str> {
        let command = parse(command).unwrap_or_else(|| panic!("{command}"));
        tabs.group(command, kept)
    }

    /// The tabs in order, with the number of their group.
    fn order(tabs: &Tabs<()>) -> String {
        let name = |tab: &Tab| {
            tab.group
                .map_or(tab.id.to_string(), |group| format!("{}:{group}", tab.id))
        };
        tabs.readers.slots.iter().map(name).collect::<Vec<_>>().join(" ")
    }

    fn close(tabs: &mut Tabs<()>) {
        while let Some(id) = tabs.next_to_close(Instant::now()) {
            tabs.tab("close-tab", id);
        }
    }

    #[test]
    fn the_tabs_of_a_group_stay_together_wherever_they_are_moved() {
        let mut tabs = strip(5);
        let mut kept = Kept::default();
        for (command, expected) in [
            ("group-new:1:3", "2 3:1 1:1 4 5"),
            // Between two tabs of a group there is no place for another one.
            ("move-tab:5:1:none", "2 3:1 1:1 5 4"),
            ("move-tab:4:2:1", "2 4:1 3:1 1:1 5"),
            ("move-tab:5:end:1", "2 4:1 3:1 1:1 5:1"),
            ("group-new:5", "2 4:1 3:1 1:1 5:2"),
            ("group-left:2", "2 5:2 4:1 3:1 1:1"),
            ("group-right:2", "2 4:1 3:1 1:1 5:2"),
            ("group-left:1", "4:1 3:1 1:1 2 5:2"),
            ("group-left:1", "4:1 3:1 1:1 2 5:2"),
            ("move-tab:5:3:none", "4:1 3:1 1:1 5 2"),
            ("move-tab:9:end:1", "4:1 3:1 1:1 5 2"),
            ("move-tab:2:end:7", "4:1 3:1 1:1 5 2"),
        ] {
            run(&mut tabs, &mut kept, command).unwrap();
            assert_eq!(order(&tabs), expected, "{command}");
        }
        assert_eq!(tabs.readers.describe_groups().as_array().unwrap().len(), 1);
        for (op, id, expected) in [
            ("left-tab", 5, "5 4:1 3:1 1:1 2"),
            ("right-tab", 3, "5 4:1 1:1 3:1 2"),
            ("right-tab", 3, "5 4:1 1:1 3 2"),
            ("pin-tab", 1, "1 5 4:1 3 2"),
        ] {
            tabs.tab(op, id);
            assert_eq!(order(&tabs), expected, "{op} {id}");
        }
        // A pinned or a private tab, a local project and another profile stay out.
        tabs.readers.slots[1].private = true;
        tabs.readers.slots[3].visit(Url::parse("http://localhost:3000/").unwrap());
        tabs.readers.slots[4].profile = Some([9; 16]);
        for id in [1, 5, 3] {
            run(&mut tabs, &mut kept, &format!("move-tab:{id}:end:1")).unwrap();
        }
        assert!(run(&mut tabs, &mut kept, "move-tab:2:end:1").is_err());
        assert_eq!(order(&tabs), "1 5 4:1 3 2");
        for bad in [
            "move-tab:1:2",
            "move-tab:1:end:none:1",
            "move-tab:1:none:end",
            "group-new:0",
            "group-new:1:2:3",
            "group-colour:1:black",
            "group-name:1:a\u{202e}b",
            "group-close:01",
        ] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_kept_group_comes_back_asleep_without_the_private_part_of_its_addresses() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap().join("browser");
        let mut kept = Kept::new(Some(dir.clone()));
        let mut tabs = strip(4);
        tabs.readers.slots[1].visit(Url::parse("https://site-b.example.org/share/k7RzmBv?user=me").unwrap());
        // A page that no address can stand for.
        let sign_in = Url::parse("https://login.example.org/start?code=k7RzmBv").unwrap();
        tabs.readers.slots[2].show(project::Project::made_up(sign_in));
        for command in [
            "group-new:1:2",
            "move-tab:3:end:1",
            "group-name:1:Trip",
            "group-colour:1:pink",
        ] {
            run(&mut tabs, &mut kept, command).unwrap();
        }
        assert!(!dir.exists(), "an open group is not written down");
        // The sign-in is no part of this number, because its tab stays open.
        assert_eq!(tabs.readers.describe_groups()[0]["shortened"], 1);
        run(&mut tabs, &mut kept, "group-keep:1").unwrap();
        let note = kept.note.take().unwrap();
        assert!(
            note.contains("One address was shortened") && note.contains("One tab stays open"),
            "{note}"
        );
        close(&mut tabs);
        assert_eq!(order(&tabs), "3:1 4");
        // What stayed open can be kept as well, and the group from before loses nothing.
        tabs.readers.slots[0].visit(Url::parse("https://site-c.example.org/help").unwrap());
        run(&mut tabs, &mut kept, "group-keep:1").unwrap();
        let counts: Vec<_> = kept.list.iter().map(|entry| entry.tabs.len()).collect();
        assert_eq!(counts, [1, 2]);
        kept.forget(2).unwrap();

        let text = fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(
            !text.contains("k7RzmBv") && !text.contains("user") && !text.contains("login"),
            "{text}"
        );
        let mut kept = Kept::new(Some(dir.clone()));
        let mut tabs = strip(1);
        let list = kept.describe(&tabs);
        assert_eq!(
            (&list[0]["name"], &list[0]["colour"], &list[0]["count"]),
            (&"Trip".into(), &"pink".into(), &2.into())
        );
        tabs.start(true);
        assert_eq!(kept.describe(&tabs), json!([]));
        assert_eq!(run(&mut tabs, &mut kept, "group-open:1"), Ok(None));
        tabs.start(false);
        let first = run(&mut tabs, &mut kept, "group-open:1").unwrap();
        assert_eq!(first.unwrap().as_str(), "https://site-b.example.org/");
        assert!(tabs.readers.slots[2..].iter().all(|t| !t.loaded() && t.group.is_some()));
        // An open group is not offered a second time, and stays on disk until the person removes it.
        assert_eq!(kept.describe(&tabs), json!([]));
        assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), text);
        kept.erase([9; 16]).unwrap();
        assert_eq!(kept.list.len(), 1);
        kept.erase(PERSONAL).unwrap();
        assert!(!fs::read_to_string(dir.join(FILE)).unwrap().contains("example.org"));
    }

    #[test]
    fn a_group_that_cannot_be_kept_stays_open_and_a_damaged_file_as_it_is() {
        let id = spell(PERSONAL);
        let group = |address: &str| {
            format!(
                r#"{{"version":1,"groups":[{{"profile":"{id}","name":"","colour":"blue","tabs":["https://example.org/","{address}"]}}]}}"#
            )
        };
        let private = group("https://example.org/share/k7RzmBv");
        let newer = group("https://example.org/").replace("\"version\":1", "\"version\":2");
        for (text, shown) in [("broken", 0), (newer.as_str(), 0), (private.as_str(), 1)] {
            let home = tempfile::tempdir().unwrap();
            let dir = home.path().canonicalize().unwrap();
            fs::write(dir.join(FILE), text).unwrap();
            let mut kept = Kept::new(Some(dir.clone()));
            let mut tabs = strip(2);
            assert_eq!(kept.describe(&tabs).as_array().unwrap().len(), shown);
            assert!(kept
                .list
                .iter()
                .flat_map(|entry| &entry.tabs)
                .all(|url| url.path() == "/"));
            run(&mut tabs, &mut kept, "group-new:1:2").unwrap();
            assert!(run(&mut tabs, &mut kept, "group-keep:1").is_err());
            assert!(kept.erase(PERSONAL).is_err());
            assert_eq!(tabs.next_to_close(Instant::now()), None);
            assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), text);
        }
    }

    #[test]
    fn staying_in_one_tab_keeps_the_rest_of_its_group_open() {
        let mut tabs = strip(4);
        let mut kept = Kept::default();
        run(&mut tabs, &mut kept, "group-new:1:2").unwrap();
        run(&mut tabs, &mut kept, "move-tab:3:end:1").unwrap();
        run(&mut tabs, &mut kept, "group-close:1").unwrap();
        let now = Instant::now();
        let first = tabs.next_to_close(now).unwrap();
        // Its page asks the person. Until it is gone, no other tab is told to close.
        assert_eq!(tabs.next_to_close(now), None);
        assert!(matches!(tabs.wait_flow(), ControlFlow::WaitUntil(at) if at == now + SILENT_AFTER));
        // A page that hangs is asked again, and the others still wait.
        let late = now + SILENT_AFTER;
        assert_eq!(tabs.next_to_close(late), Some(first));
        assert_eq!(tabs.next_to_close(late), None);
        tabs.stop_closing();
        tabs.tab("close-tab", first);
        assert_eq!(tabs.next_to_close(late + SILENT_AFTER), None);
        assert_eq!(tabs.wait_flow(), ControlFlow::Wait);
        assert_eq!(tabs.readers.slots.len(), 3);
    }

    #[test]
    fn a_tab_taken_out_of_a_closing_group_stays_open() {
        for rescue in ["move-tab:3:end:none", "group-ungroup:1"] {
            let mut tabs = strip(4);
            let mut kept = Kept::default();
            run(&mut tabs, &mut kept, "group-new:1:2").unwrap();
            run(&mut tabs, &mut kept, "move-tab:3:end:1").unwrap();
            run(&mut tabs, &mut kept, "group-close:1").unwrap();
            let asked = tabs.next_to_close(Instant::now()).unwrap();
            assert_ne!(asked, 3);
            run(&mut tabs, &mut kept, rescue).unwrap();
            tabs.tab("close-tab", asked);
            close(&mut tabs);
            assert!(tabs.readers.slots.iter().any(|t| t.id == 3), "{rescue}");
        }
    }

    #[test]
    fn closing_a_group_never_wakes_one_of_its_tabs() {
        let mut tabs = strip(4);
        let mut kept = Kept::default();
        run(&mut tabs, &mut kept, "group-new:2:3").unwrap();
        tabs.tab("select-tab", 3);
        tabs.tab("suspend-tab", 2);
        run(&mut tabs, &mut kept, "group-close:1").unwrap();
        // While a question is open, no other tab closes.
        let now = Instant::now();
        tabs.dialog = true;
        assert_eq!(tabs.next_to_close(now), None);
        tabs.dialog = false;
        assert_eq!(tabs.next_to_close(now), Some(2));
        assert_eq!(tabs.tab("close-tab", 2), None);
        assert_eq!(tabs.next_to_close(now), Some(3));
        assert_eq!(tabs.tab("close-tab", 3), None);
        assert_eq!(order(&tabs), "1 4");
        assert_eq!(tabs.readers.describe_groups(), json!([]));
        // Each closed tab can be brought back by its own number.
        let closed = tabs.readers.describe_closed();
        assert_eq!(closed[1]["label"], "site-b.example.org/guide");
        let number = closed[1]["n"].as_u64().unwrap();
        assert_eq!(
            tabs.reopen(Some(number)).unwrap().host_str(),
            Some("site-b.example.org")
        );
        assert_eq!(tabs.reopen(Some(number)), None);
    }
}
