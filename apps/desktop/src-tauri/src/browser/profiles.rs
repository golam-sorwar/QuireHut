//! The profiles of the Browser. Each one has its own sign-ins, its own site data and its own guard.
//! Only the identifier decides what belongs to a profile. A name is a label, and never part of a place on disk.
use super::{
    library,
    profile_id::{identifier, spell, Id},
    public_proxy::PublicProxy,
};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    rc::{Rc, Weak},
};
use web_engine::Profile;

const FILE: &str = "profiles-v1.json";
const VERSION: u32 = 1;
const MAX_BYTES: usize = 16 * 1024;
const MAX: usize = 8;
const MAX_NAME: usize = 32;
const UNAVAILABLE: &str =
    "Your profiles could not be read, so nothing was changed. Check your Browser data folder and reopen Browser. Private still works.";
const UNSAVED: &str = "Your profiles could not be saved. Check your Browser data folder and free space.";
const CHANGED: &str = "Your profiles changed elsewhere. Reopen Browser and try again.";
const NAME: &str = "Use a name of 1 to 32 letters, numbers or signs.";
const DUPLICATE: &str = "There is already a profile with this name.";
const FULL: &str = "You have reached the limit of 8 profiles.";
const CLOSED: &str = "This profile is no longer open. Open a new tab.";
const NO_GUARD: &str = "The protected connection for this profile could not start. Try again.";
const ERASING: &str = "Site data is being erased from this profile. Try again when it finishes.";

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Colour {
    Blue,
    Green,
    Orange,
    Purple,
    Red,
    Grey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    #[serde(with = "hex")]
    pub(super) id: Id,
    pub(super) name: String,
    pub(super) colour: Colour,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    version: u32,
    profiles: Vec<Entry>,
}

mod hex {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(id: &super::Id, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&super::spell(*id))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<super::Id, D::Error> {
        super::identifier(&String::deserialize(from)?).ok_or_else(|| D::Error::custom("not an identifier"))
    }
}

/// What the tabs of one profile share. The guard ends with the last tab that holds this.
pub(super) struct Session {
    pub(super) profile: Profile,
    /// Cookies without an end date live in here and go with it, so it has to outlast a page that sleeps.
    #[cfg(target_os = "linux")]
    pub(super) context: std::cell::RefCell<Option<webkit2gtk::WebContext>>,
    /// WebKit can reuse an HTTP password even after it has removed the site's cookies and storage.
    #[cfg(target_os = "linux")]
    pub(super) http_auth: std::cell::RefCell<Option<std::collections::HashSet<String>>>,
    pub(super) proxy: PublicProxy,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DataRequest {
    Find,
    Erase,
}

struct Pending {
    profile: Id,
    request: DataRequest,
    ticket: Id,
}

pub(super) struct Profiles {
    root: Option<PathBuf>,
    /// The file as it was read or written last.
    saved: Option<Vec<u8>>,
    list: Vec<Entry>,
    /// At most one request per profile. A late answer names the request, not just the profile.
    pending: Vec<Pending>,
    serial: u128,
    open: Vec<Weak<Session>>,
    /// The kept profiles that a tab still has, even when all its tabs sleep.
    held: Vec<Rc<Session>>,
    private: u64,
}

impl Profiles {
    /// Reads the list and writes nothing. Without a usable list only Private is available.
    pub(super) fn new(root: Option<PathBuf>) -> Self {
        let found = root.ok_or(UNAVAILABLE).and_then(|dir| {
            let saved = library::read(&dir, FILE, MAX_BYTES).map_err(|_| UNAVAILABLE)?;
            let list = match &saved {
                Some(bytes) => parse(bytes)?,
                None => vec![entry("Personal", Colour::Blue)?],
            };
            Ok((dir, saved, list))
        });
        let (root, saved, list) = match found {
            Ok((dir, saved, list)) => (Some(dir), saved, list),
            Err(_) => (None, None, Vec::new()),
        };
        Self {
            root,
            saved,
            list,
            pending: Vec::new(),
            serial: 0,
            open: Vec::new(),
            held: Vec::new(),
            private: 0,
        }
    }

    /// Personal is first. Empty when the list could not be read.
    pub(super) fn list(&self) -> &[Entry] {
        &self.list
    }

    /// Why there are no kept profiles, as a sentence for the person.
    pub(super) fn problem(&self) -> Option<&'static str> {
        self.root.is_none().then_some(UNAVAILABLE)
    }

    pub(super) fn add(&mut self, name: &str, colour: Colour) -> Result<Id> {
        self.problem().map_or(Ok(()), Err)?;
        let name = name.trim();
        if !named(name) {
            return Err(NAME);
        }
        if self.list.iter().any(|e| same(&e.name, name)) {
            return Err(DUPLICATE);
        }
        if self.list.len() >= MAX {
            return Err(FULL);
        }
        let added = entry(name, colour)?;
        let id = added.id;
        let mut next = self.list.clone();
        next.push(added);
        self.save(next)?;
        Ok(id)
    }

    /// Save Personal before anything on disk refers to its identifier.
    pub(super) fn keep_ids(&mut self) -> Result<()> {
        if self.saved.is_none() {
            self.save(self.list.clone())?;
        }
        Ok(())
    }

    /// A new request replaces an earlier lookup, but nothing can interrupt an erasure.
    pub(super) fn begin_data(&mut self, profile: Id, request: DataRequest) -> Result<(Id, Rc<Session>)> {
        let session = self.enter(Profile::Kept(profile))?;
        self.pending.retain(|p| p.profile != profile);
        self.serial += 1;
        let ticket = self.serial.to_be_bytes();
        self.pending.push(Pending {
            profile,
            request,
            ticket,
        });
        Ok((ticket, session))
    }

    pub(super) fn finish_data(&mut self, ticket: Id, request: DataRequest) -> Option<Id> {
        let at = self
            .pending
            .iter()
            .position(|p| p.ticket == ticket && p.request == request)?;
        Some(self.pending.swap_remove(at).profile)
    }

    pub(super) fn erasing(&self) -> bool {
        self.pending.iter().any(|p| p.request == DataRequest::Erase)
    }

    /// For a new tab of this profile. Keep the answer as long as the tab exists.
    pub(super) fn enter(&mut self, profile: Profile) -> Result<Rc<Session>> {
        if self
            .pending
            .iter()
            .any(|p| p.request == DataRequest::Erase && profile == Profile::Kept(p.profile))
        {
            return Err(ERASING);
        }
        if let Some(session) = self
            .open
            .iter()
            .filter_map(Weak::upgrade)
            .find(|s| s.profile == profile)
        {
            return Ok(session);
        }
        match profile {
            Profile::Kept(id) if self.list.iter().any(|e| e.id == id) => {
                self.keep_ids()?;
                self.start(profile)
            }
            Profile::Kept(_) => Err(self.problem().unwrap_or(CLOSED)),
            // An ended private session never comes back, not even with the same number.
            Profile::Private(_) => Err(CLOSED),
        }
    }

    /// The first tab of a new private session. Further tabs of it use `enter`.
    pub(super) fn enter_private(&mut self) -> Result<Rc<Session>> {
        self.private += 1;
        self.start(Profile::Private(self.private))
    }

    /// Keeps the open profiles that a tab needs, and lets go of the others. Private ends with its last page.
    pub(super) fn hold(&mut self, needed: impl Fn(Id) -> bool) {
        let open = self.open.iter().filter_map(Weak::upgrade);
        self.held = open
            .filter(|session| matches!(session.profile, Profile::Kept(id) if needed(id)))
            .collect();
    }

    fn start(&mut self, profile: Profile) -> Result<Rc<Session>> {
        let session = Rc::new(Session {
            profile,
            #[cfg(target_os = "linux")]
            context: Default::default(),
            #[cfg(target_os = "linux")]
            http_auth: std::cell::RefCell::new(Some(Default::default())),
            proxy: PublicProxy::start().map_err(|_| NO_GUARD)?,
        });
        self.open.retain(|s| s.strong_count() > 0);
        self.open.push(Rc::downgrade(&session));
        Ok(session)
    }

    fn save(&mut self, next: Vec<Entry>) -> Result<()> {
        let dir = self.root.as_deref().ok_or(UNAVAILABLE)?;
        let saved = Saved {
            version: VERSION,
            profiles: next,
        };
        let bytes = serde_json::to_vec_pretty(&saved).map_err(|_| UNSAVED)?;
        let stage = library::stage(dir, &bytes).map_err(|_| UNSAVED)?;
        // Another window may have added a profile. Its data would be lost with its identifier.
        if library::read(dir, FILE, MAX_BYTES).map_err(|_| CHANGED)? != self.saved {
            return Err(CHANGED);
        }
        library::publish(stage, dir.join(FILE), self.saved.is_some()).map_err(|_| UNSAVED)?;
        self.saved = Some(bytes);
        self.list = saved.profiles;
        Ok(())
    }
}

fn entry(name: &str, colour: Colour) -> Result<Entry> {
    let mut id = [0; 16];
    getrandom::fill(&mut id).map_err(|_| UNSAVED)?;
    Ok(Entry {
        id,
        name: name.into(),
        colour,
    })
}

fn named(name: &str) -> bool {
    name.trim() == name && (1..=MAX_NAME).contains(&name.chars().count()) && !name.chars().any(char::is_control)
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Refuses a list that this version would not have written. It may come from a newer one.
fn parse(bytes: &[u8]) -> Result<Vec<Entry>> {
    let saved: Saved = serde_json::from_slice(bytes).map_err(|_| UNAVAILABLE)?;
    let list = saved.profiles;
    let repeated = |(at, entry): (usize, &Entry)| {
        list[..at]
            .iter()
            .any(|other| other.id == entry.id || same(&other.name, &entry.name))
    };
    if saved.version != VERSION
        || !(1..=MAX).contains(&list.len())
        || !list.iter().all(|e| named(&e.name))
        || list.iter().enumerate().any(repeated)
    {
        return Err(UNAVAILABLE);
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erasing_a_profile_blocks_only_its_own_sessions_until_the_matching_reply() {
        use DataRequest::{Erase, Find};

        let home = tempfile::tempdir().unwrap();
        let mut profiles = Profiles::new(Some(home.path().canonicalize().unwrap().join("browser")));
        let personal = profiles.list()[0].id;
        let work = profiles.add("Work", Colour::Green).unwrap();
        let (lookup, page) = profiles.begin_data(work, Find).unwrap();
        assert!(!profiles.erasing());
        let (first, store) = profiles.begin_data(work, Erase).unwrap();
        assert!(Rc::ptr_eq(&page, &store));
        assert_eq!(profiles.enter(Profile::Kept(work)).err(), Some(ERASING));
        assert_eq!(profiles.begin_data(work, Erase).err(), Some(ERASING));
        assert_eq!(profiles.begin_data(work, Find).err(), Some(ERASING));
        assert_eq!(profiles.finish_data(lookup, Find), None);
        assert!(profiles.enter(Profile::Kept(personal)).is_ok());
        assert!(profiles.enter_private().is_ok());

        assert_eq!(profiles.finish_data(first, Erase), Some(work));
        let (second, _) = profiles.begin_data(work, Erase).unwrap();
        drop((page, store));
        assert_eq!(profiles.finish_data(first, Erase), None);
        assert!(profiles.erasing());
        assert_eq!(profiles.enter(Profile::Kept(work)).err(), Some(ERASING));
        assert_eq!(profiles.finish_data(second, Erase), Some(work));
        assert!(!profiles.erasing());
        assert!(profiles.enter(Profile::Kept(work)).is_ok());
    }

    #[test]
    fn a_kept_profile_stays_open_as_long_as_a_tab_has_it_and_private_does_not() {
        let home = tempfile::tempdir().unwrap();
        let mut profiles = Profiles::new(Some(home.path().canonicalize().unwrap().join("browser")));
        let id = profiles.list()[0].id;
        let page = profiles.enter(Profile::Kept(id)).unwrap();
        let private = profiles.enter_private().unwrap();
        let (kept, secret) = (Rc::downgrade(&page), Rc::downgrade(&private));
        profiles.hold(|needed| needed == id);
        drop((page, private));
        assert!(secret.upgrade().is_none());
        // The page sleeps and wakes in the same session.
        let woken = profiles.enter(Profile::Kept(id)).unwrap();
        assert!(Rc::ptr_eq(&woken, &kept.upgrade().unwrap()));
        drop(woken);
        profiles.hold(|_| false);
        assert!(kept.upgrade().is_none(), "the last tab is closed");
    }
}
