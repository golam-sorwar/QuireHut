//! Closing the Browser asks every website that may hold unsaved work, one after the other, like closing its tab does.
use super::{project::Project, readers::Tab, Tabs};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use web_engine::{Closing, SILENT_AFTER};

/// The app that waits for the Browser wants to hear about once a second that a person is still being asked.
pub(super) const REMIND: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Quit {
    /// A page is being asked.
    Waits,
    /// The person wants to stay.
    Stays,
    /// No page objects. A page that did not answer may hold unsaved work.
    Clear { silent: bool },
}

struct Asked {
    id: u64,
    since: Instant,
    /// The page shows its question to the person.
    person: bool,
}

pub(super) struct Round {
    left: VecDeque<u64>,
    asked: Option<Asked>,
    silent: bool,
}

fn page<V>(tabs: &Tabs<V>, id: u64) -> Option<&Project> {
    tabs.readers.slots.iter().find(|t| t.id == id)?.project.as_ref()
}

impl Round {
    pub fn new<V>(tabs: &Tabs<V>) -> Self {
        let open = |tab: &&Tab| tab.project.is_some();
        Self {
            left: tabs.readers.slots.iter().filter(open).map(|tab| tab.id).collect(),
            asked: None,
            silent: false,
        }
    }

    pub fn asks(&self, id: u64) -> bool {
        self.asked.as_ref().is_some_and(|asked| asked.id == id)
    }

    pub fn shown(&mut self, id: u64) {
        if let Some(asked) = self.asked.as_mut().filter(|asked| asked.id == id) {
            asked.person = true;
        }
    }

    /// This page may go.
    pub fn agreed(&mut self, id: u64) {
        self.asked.take_if(|asked| asked.id == id);
    }

    pub fn step<V>(&mut self, tabs: &Tabs<V>, now: Instant) -> Quit {
        if let Some(asked) = &self.asked {
            let open = page(tabs, asked.id).is_some();
            if asked.person && open {
                // A question out of view is withdrawn. The other half of a split view stays in view.
                return if tabs.in_view(asked.id) {
                    Quit::Waits
                } else {
                    Quit::Stays
                };
            }
            if open && now.duration_since(asked.since) < SILENT_AFTER {
                return Quit::Waits;
            }
            self.silent |= open;
            self.asked = None;
        }
        while let Some(id) = self.left.pop_front() {
            let Some(closing) = page(tabs, id).map(Project::close) else {
                continue;
            };
            if closing == Closing::Silent {
                self.silent = true;
            } else if closing != Closing::Free {
                self.asked = Some(Asked {
                    id,
                    since: now,
                    person: closing == Closing::Prompted,
                });
                return Quit::Waits;
            }
        }
        Quit::Clear { silent: self.silent }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::Url;

    #[test]
    fn quitting_waits_for_a_question_in_either_half_of_a_split_view() {
        let mut tabs = Tabs::<()>::default();
        let url = Url::parse("https://example.org/").unwrap();
        tabs.readers.active_mut().visit(url.clone());
        tabs.start(false);
        tabs.readers.active_mut().visit(url);
        tabs.reveal();
        let asked = || Round {
            left: VecDeque::new(),
            asked: Some(Asked {
                id: 1,
                since: Instant::now(),
                person: true,
            }),
            silent: false,
        };
        assert_eq!(asked().step(&tabs, Instant::now()), Quit::Stays);
        tabs.tab("split-tab", 1);
        assert_eq!(asked().step(&tabs, Instant::now()), Quit::Waits);
    }
}
