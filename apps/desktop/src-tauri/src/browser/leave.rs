//! Only the engine's beforeunload request may interrupt navigation. Never
//! display site-supplied dialog text or run a nested GTK event loop.
use gtk::{prelude::*, ResponseType};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use webkit2gtk::{ScriptDialog, ScriptDialogType, WebView, WebViewExt};

pub(super) struct Guard {
    /// The page was asked whether its tab may close, and has not answered yet.
    pub closing: Cell<bool>,
    pending: RefCell<Option<(gtk::MessageDialog, ScriptDialog)>>,
    /// Closes the tab after Leave. WebKit forgets to when it was asked twice, as for a hidden tab.
    left: Box<dyn Fn()>,
}

impl Guard {
    /// `ask` gets every other dialog. `front` brings the tab forward when a hidden page has unsaved changes.
    pub fn install(
        view: &WebView,
        ask: impl Fn(&WebView, &ScriptDialog) + 'static,
        front: impl Fn() + 'static,
        left: impl Fn() + 'static,
    ) -> Rc<Self> {
        let guard = Rc::new(Self {
            closing: Cell::default(),
            pending: RefCell::default(),
            left: Box::new(left),
        });
        let owner = guard.clone();
        view.connect_script_dialog(move |view, request| {
            if request.dialog_type() != ScriptDialogType::BeforeUnloadConfirm {
                ask(view, request);
            } else if view.is_drawable() {
                owner.ask(view, request);
            } else if owner.closing.replace(false) {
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
        dialog.set_secondary_text(Some(
            "The page reports unsaved changes. Stay to finish your work or leave and lose those changes.",
        ));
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
    }

    pub fn stay(&self) {
        self.resolve(None, false);
    }

    fn resolve(&self, source: Option<&gtk::MessageDialog>, leave: bool) {
        let pending = self
            .pending
            .borrow_mut()
            .take_if(|(dialog, _)| source.is_none_or(|s| s == dialog));
        let Some((dialog, request)) = pending else { return };
        let closing = self.closing.replace(false);
        // Retire the request before any operation that can re-enter GTK.
        if dialog.is_visible() {
            dialog.hide();
            dialog.close();
        }
        if leave {
            request.confirm_set_confirmed(true);
        }
        request.close();
        if leave && closing {
            (self.left)();
        }
    }
}
