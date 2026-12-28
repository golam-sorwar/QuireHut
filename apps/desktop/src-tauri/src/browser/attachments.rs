//! A click in a visible, public tab may open a native picker. The WebKitGTK
//! request does not identify a subframe's origin. Restrict this path to a
//! directly focused top-level file control on a page without child frames.
use super::reader;
use gtk::prelude::*;
use javascriptcore::ValueExt;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};
use tauri::Url;
use webkit2gtk::{FileChooserRequest, FileChooserRequestExt, WebView, WebViewExt};

const FOCUSED: &str = r#"(() => {
    const input = document.activeElement;
    return document.visibilityState === 'visible' && !frames.length &&
      input instanceof HTMLInputElement && input.type === 'file' &&
      !input.disabled && !input.webkitdirectory && input.getClientRects().length > 0;
})()"#;

#[derive(Default)]
pub(super) struct Picker {
    dialog: RefCell<Option<(gtk::FileChooserNative, FileChooserRequest)>>,
    gesture: Cell<Option<Instant>>,
    revision: Cell<u64>,
}

impl Picker {
    pub fn cancel(&self) {
        self.revision.set(self.revision.get().wrapping_add(1));
        self.gesture.set(None);
        let open = self.dialog.take();
        if let Some((dialog, request)) = open {
            dialog.hide();
            request.cancel();
        }
    }
    fn current(&self, page: &WebView, revision: u64, url: &Url) -> bool {
        self.revision.get() == revision
            && page.is_drawable()
            && !page.is_loading()
            && page.uri().as_deref() == Some(url.as_str())
    }
    pub fn install(page: &WebView) -> Rc<Self> {
        let picker = Rc::new(Self::default());
        let state = picker.clone();
        page.connect_button_press_event(move |_, event| {
            state.gesture.set((event.button() == 1).then(Instant::now));
            gtk::glib::Propagation::Proceed
        });
        let state = picker.clone();
        page.connect_key_press_event(move |_, event| {
            state
                .gesture
                .set(matches!(event.keyval().to_unicode(), Some(' ' | '\r')).then(Instant::now));
            gtk::glib::Propagation::Proceed
        });
        let state = picker.clone();
        page.connect_run_file_chooser(move |view, request| {
            let revision = state.revision.get();
            let url = view.uri().and_then(|u| Url::parse(&u).ok()).filter(reader::allowed);
            let recent = state
                .gesture
                .take()
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
            let Some(url) =
                url.filter(|url| recent && state.current(view, revision, url) && state.dialog.borrow().is_none())
            else {
                request.cancel();
                return true;
            };
            let weak = view.downgrade();
            let state = state.clone();
            let request = request.clone();
            view.evaluate_javascript(
                FOCUSED,
                Some("QuireHutPicker"),
                None,
                None::<&gtk::gio::Cancellable>,
                move |result| {
                    if result.is_ok_and(|v| v.is_boolean() && v.to_boolean()) {
                        if let Some(view) = weak.upgrade().filter(|v| state.current(v, revision, &url)) {
                            if state.choose(&view, url, revision, &request).is_some() {
                                return;
                            }
                        }
                    }
                    request.cancel();
                },
            );
            true
        });
        picker
    }
    fn choose(self: &Rc<Self>, view: &WebView, url: Url, revision: u64, request: &FileChooserRequest) -> Option<()> {
        if self.dialog.borrow().is_some() {
            return None;
        }
        let parent = view.toplevel()?.downcast::<gtk::Window>().ok()?;
        let title = format!("Share files with {}?", url.origin().ascii_serialization());
        let chooser = gtk::FileChooserNative::new(
            Some(&title),
            Some(&parent),
            gtk::FileChooserAction::Open,
            Some("Share with site"),
            Some("Cancel"),
        );
        chooser.set_modal(true);
        chooser.set_local_only(true);
        chooser.set_select_multiple(request.selects_multiple());
        let weak = Rc::downgrade(self);
        let source = view.downgrade();
        chooser.connect_response(move |dialog, response| {
            let Some(state) = weak.upgrade() else { return };
            let Some((current, request)) = state.dialog.take() else {
                return;
            };
            if &current != dialog {
                state.dialog.replace(Some((current, request)));
                return;
            }
            if response == gtk::ResponseType::Accept
                && source.upgrade().is_some_and(|v| state.current(&v, revision, &url))
            {
                if let Some(paths) = selected(dialog.filenames(), request.selects_multiple()) {
                    let names: Vec<_> = paths.iter().map(String::as_str).collect();
                    request.select_files(&names);
                    return;
                }
            }
            request.cancel();
        });
        self.dialog.replace(Some((chooser.clone(), request.clone())));
        // A nested dialog.run() would prevent parent shutdown or revocation.
        chooser.show();
        Some(())
    }
}
fn selected(files: Vec<std::path::PathBuf>, multiple: bool) -> Option<Vec<String>> {
    if files.is_empty() || (!multiple && files.len() != 1) {
        return None;
    }
    files
        .into_iter()
        .map(|path| {
            if !path.is_absolute() || !path.symlink_metadata().ok()?.is_file() {
                return None;
            }
            path.into_os_string().into_string().ok()
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_selected_local_regular_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("বাংলা sample.txt");
        std::fs::write(&file, b"local").unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert_eq!(selected(vec![file.clone()], false).unwrap(), [file.to_str().unwrap()]);
        assert!(selected(vec![], true).is_none());
        assert!(selected(vec![dir.path().to_owned()], true).is_none());
        assert!(selected(vec![file.clone(), link], true).is_none());
        assert!(selected(vec![file.clone(), file], false).is_none());
    }
}
