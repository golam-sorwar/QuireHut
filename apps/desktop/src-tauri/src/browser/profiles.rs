//! The profiles of the Browser. Each one has its own sign-ins, its own site data and its own guard.
//! Only the identifier decides what belongs to a profile. A name is a label, and never part of a place on disk.
use super::{library, public_proxy::PublicProxy};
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
    pub(super) id: [u8; 16],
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

    pub(super) fn serialize<S: Serializer>(id: &[u8; 16], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&format!("{:032x}", u128::from_be_bytes(*id)))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<[u8; 16], D::Error> {
        let text = String::deserialize(from)?;
        let id = u128::from_str_radix(&text, 16).map_err(D::Error::custom)?;
        // One spelling for each identifier. Zero is refused, because an engine can take it for "no profile".
        if id == 0 || format!("{id:032x}") != text {
            return Err(D::Error::custom("not an identifier"));
        }
        Ok(id.to_be_bytes())
    }
}

/// What the tabs of one profile share. The guard ends with the last tab that holds this.
pub(super) struct Session {
    pub(super) profile: Profile,
    pub(super) proxy: PublicProxy,
}

pub(super) struct Profiles {
    root: Option<PathBuf>,
    /// The file as it was read or written last.
    saved: Option<Vec<u8>>,
    list: Vec<Entry>,
    open: Vec<Weak<Session>>,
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
            open: Vec::new(),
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

    pub(super) fn add(&mut self, name: &str, colour: Colour) -> Result<Profile> {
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
        let profile = Profile::Kept(added.id);
        let mut next = self.list.clone();
        next.push(added);
        self.save(next)?;
        Ok(profile)
    }

    /// For a new tab of this profile. Keep the answer as long as the tab exists.
    pub(super) fn enter(&mut self, profile: Profile) -> Result<Rc<Session>> {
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
                // An engine is about to keep data under this identifier. Losing it would lose the sign-ins.
                if self.saved.is_none() {
                    self.save(self.list.clone())?;
                }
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

    fn start(&mut self, profile: Profile) -> Result<Rc<Session>> {
        let session = Rc::new(Session {
            profile,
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
