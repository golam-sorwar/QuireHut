//! A real pointer gesture or a native menu action may propose a link. Never
//! hand WebKit an opener, a second view or the source request's credentials.
use super::{link, Action, Request};
use gtk::{gdk::ModifierType, gio, glib::Propagation, prelude::*};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use tauri::Url;
use webkit2gtk::{
    ContextMenu, ContextMenuExt, ContextMenuItem, HitTestResult, HitTestResultExt, NavigationAction, NavigationType,
    URIRequestExt, WebView, WebViewExt,
};

pub(super) enum LinkDecision {
    Review,
    Block,
}

pub(super) struct Links {
    tab: u64,
    events: EventLoopProxy<Action>,
    revision: Cell<u64>,
    press: Cell<Option<(u32, Instant)>>,
    /// Opens a page beside this one.
    beside: Box<dyn Fn(&Url)>,
}

fn new_tab(button: u32, mods: u32) -> bool {
    button == 2 || (button == 1 && mods & ModifierType::CONTROL_MASK.bits() != 0)
}

impl Links {
    pub fn install(
        view: &WebView,
        tab: u64,
        events: EventLoopProxy<Action>,
        beside: impl Fn(&Url) + 'static,
    ) -> Rc<Self> {
        let links = Rc::new(Self {
            tab,
            events,
            revision: Cell::new(0),
            press: Cell::new(None),
            beside: Box::new(beside),
        });
        let source = links.clone();
        view.connect_button_press_event(move |_, event| {
            source
                .press
                .set(new_tab(event.button(), event.state().bits()).then(|| (event.button(), Instant::now())));
            Propagation::Proceed
        });
        let source = links.clone();
        view.connect_unmap(move |_| source.invalidate());
        let source = links.clone();
        view.connect_uri_notify(move |_| source.invalidate());
        let source = links.clone();
        view.connect_load_changed(move |_, event| {
            if event == webkit2gtk::LoadEvent::Started {
                source.invalidate();
            }
        });
        links
    }
    fn invalidate(&self) {
        self.press.set(None);
        self.revision.set(self.revision.get().wrapping_add(1));
    }
    pub fn current(&self, revision: u64) -> bool {
        self.revision.get() == revision
    }

    fn propose(&self, revision: u64, url: Url) {
        let _ = self
            .events
            .send_event(Action::Navigate(Request::Link(self.tab, revision, url)));
    }

    pub fn menu(self: &Rc<Self>, menu: &ContextMenu, hit: &HitTestResult) -> bool {
        if !hit.context_is_link() || hit.context_is_editable() {
            return false;
        }
        let Some(url) = hit.link_uri().and_then(|uri| link::destination(&uri)) else {
            return false;
        };
        let revision = self.revision.get();
        let add = |name, label, open: Box<dyn Fn(&Self)>| {
            let item = gio::SimpleAction::new(name, None);
            let source = self.clone();
            item.connect_activate(move |_, _| {
                if source.current(revision) {
                    open(&source);
                }
            });
            menu.append(&ContextMenuItem::from_gaction(&item, label, None));
        };
        let other = url.clone();
        let tab = Box::new(move |links: &Self| links.propose(revision, url.clone()));
        add("open-link-tab", "Open link in new tab", tab);
        let split = Box::new(move |links: &Self| (links.beside)(&other));
        add("open-link-split", "Open link in split view", split);
        true
    }

    /// None is an ordinary navigation. Both other outcomes must cancel the
    /// original request, including a modified click with no safe destination.
    pub fn modified(&self, page: &WebView, action: &mut NavigationAction) -> Option<LinkDecision> {
        let press = self.press.take();
        let button = action.mouse_button();
        if action.navigation_type() != NavigationType::LinkClicked || !new_tab(button, action.modifiers()) {
            return None;
        }
        if !page.is_drawable()
            || !action.is_user_gesture()
            || action.is_redirect()
            || !press.is_some_and(|(b, start)| b == button && start.elapsed() < Duration::from_secs(2))
        {
            return Some(LinkDecision::Block);
        }
        let url = action
            .request()
            .filter(|r| r.http_method().as_deref() == Some("GET"))
            .and_then(|r| r.uri())
            .and_then(|uri| link::destination(&uri));
        let Some(url) = url else {
            return Some(LinkDecision::Block);
        };
        self.propose(self.revision.get(), url);
        Some(LinkDecision::Review)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_modified_link_clicks_request_an_independent_tab() {
        let control = ModifierType::CONTROL_MASK.bits();
        assert!(new_tab(1, control));
        assert!(new_tab(2, 0));
        assert!(!new_tab(1, 0));
        assert!(!new_tab(0, control));
        assert!(!new_tab(3, control));
    }
}
