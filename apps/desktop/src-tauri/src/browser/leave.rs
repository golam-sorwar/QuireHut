//! Only the engine's beforeunload request may interrupt navigation. Never
//! display site-supplied dialog text or run a nested GTK event loop.
use gtk::{prelude::*, ResponseType};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};
use tauri::Url;
use webkit2gtk::{ScriptDialog, ScriptDialogType, WebView, WebViewExt};

pub(super) struct Guard {
    /// Since when the page is asked whether its tab may close. It has not answered yet.
    pub closing: Cell<Option<Instant>>,
    /// The person stayed before the page answered. That answer no longer counts.
    late: Cell<bool>,
    pending: RefCell<Option<(gtk::MessageDialog, ScriptDialog)>>,
    /// Closes the tab after Leave. WebKit forgets to when it was asked twice, as for a hidden tab.
    left: Box<dyn Fn()>,
    /// Says that the person is asked whether the tab may close, and later that the person stays.
    told: Box<dyn Fn(bool)>,
    /// The page in view. WebKit may already name the one that comes next.
    page: Rc<RefCell<Option<Url>>>,
}

impl Guard {
    /// `ask` gets every other dialog. `front` brings the tab forward when a hidden page has unsaved changes.
    pub fn install(
        view: &WebView,
        page: Rc<RefCell<Option<Url>>>,
        ask: impl Fn(&WebView, &ScriptDialog) + 'static,
        front: impl Fn() + 'static,
        left: impl Fn() + 'static,
        told: impl Fn(bool) + 'static,
    ) -> Rc<Self> {
        let guard = Rc::new(Self {
            closing: Cell::default(),
            late: Cell::default(),
            pending: RefCell::default(),
            left: Box::new(left),
            told: Box::new(told),
            page,
        });
        let owner = guard.clone();
        view.connect_script_dialog(move |view, request| {
            if request.dialog_type() != ScriptDialogType::BeforeUnloadConfirm {
                ask(view, request);
            } else if owner.closing.get().is_none() && owner.late.replace(false) {
                // Answered with No below.
            } else if view.is_drawable() {
                owner.ask(view, request);
            } else if owner.closing.take().is_some() {
                front();
            }
            // A dialog that nobody kept is answered with No. Closing it in here would crash WebKit.
            true
        });
        let owner = guard.clone();
        view.connect_unmap(move |_| owner.stay());
        let owner = guard.clone();
        view.connect_web_process_terminated(move |_, _| owner.stay());
        guard
    }

    fn ask(self: &Rc<Self>, view: &WebView, request: &ScriptDialog) {
        if self.pending.borrow().is_some() {
            return;
        }
        let Some(parent) = view.toplevel().and_then(|w| w.downcast::<gtk::Window>().ok()) else {
            return;
        };
        let dialog = gtk::MessageDialog::new(
            Some(&parent),
            gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
            gtk::MessageType::Warning,
            gtk::ButtonsType::None,
            "Leave this page?",
        );
        dialog.set_title("Unsaved changes");
        let page = self.page.borrow();
        let site = page.as_ref().and_then(Url::host_str);
        dialog.set_secondary_text(Some(&format!(
            "{} reports unsaved changes. Stay to finish your work or leave and lose those changes.",
            site.unwrap_or("The page")
        )));
        let stay = dialog.add_button("Stay", ResponseType::Cancel);
        dialog.add_button("Leave", ResponseType::Accept);
        dialog.set_default_response(ResponseType::Cancel);
        let page = view.downgrade();
        let owner = Rc::downgrade(self);
        dialog.connect_response(move |source, answer| {
            if let Some(owner) = owner.upgrade() {
                let leave = answer == ResponseType::Accept && page.upgrade().is_some_and(|view| view.is_drawable());
                owner.resolve(Some(source), leave);
            }
        });
        let owner = Rc::downgrade(self);
        dialog.connect_destroy(move |source| {
            if let Some(owner) = owner.upgrade() {
                owner.resolve(Some(source), false);
            }
        });
        // Retain WebKit's request until exactly one asynchronous decision.
        self.pending.replace(Some((dialog.clone(), request.clone())));
        dialog.show_all();
        stay.grab_focus();
        if self.closing.get().is_some() {
            (self.told)(true);
        }
    }

    pub fn stay(&self) {
        self.resolve(None, false);
    }

    /// The person sees the question right now.
    pub fn asks(&self) -> bool {
        self.pending.borrow().is_some()
    }

    /// The tab stays open, whatever the page answers later.
    pub fn keep(&self) {
        if self.closing.take().is_some() {
            self.late.set(true);
        }
    }

    /// The page handled the request of this moment and did not object.
    pub fn answered(&self, asked: Option<Instant>) {
        if asked.is_some() && self.closing.get() == asked && !self.asks() {
            self.closing.take();
            (self.left)();
        }
    }

    /// Whether WebKit closes the page because of a request that no longer counts.
    pub fn outdated(&self) -> bool {
        self.closing.get().is_none() && self.late.replace(false)
    }

    fn resolve(&self, source: Option<&gtk::MessageDialog>, leave: bool) {
        let pending = self
            .pending
            .borrow_mut()
            .take_if(|(dialog, _)| source.is_none_or(|s| s == dialog));
        let Some((dialog, request)) = pending else { return };
        let closing = self.closing.take().is_some();
        // Retire the request before any operation that can re-enter GTK.
        if dialog.is_visible() {
            dialog.hide();
            dialog.close();
        }
        if leave {
            request.confirm_set_confirmed(true);
        }
        request.close();
        match (closing, leave) {
            (true, true) => (self.left)(),
            (true, false) => (self.told)(false),
            (false, _) => {}
        }
    }
}
