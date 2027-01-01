//! A page may ask for files after the engine saw a click or a key on its file control. WebKitGTK does not say
//! which frame asks, so the question names the site of the page, and only files chosen in it reach the site.
use gtk::prelude::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use tauri::Url;
use webkit2gtk::{FileChooserRequest, FileChooserRequestExt, WebView, WebViewExt};

#[derive(Default)]
pub(super) struct Picker {
    dialog: RefCell<Option<(gtk::FileChooserNative, FileChooserRequest)>>,
    revision: Cell<u64>,
}

impl Picker {
    pub fn cancel(&self) {
        self.revision.set(self.revision.get().wrapping_add(1));
        let open = self.dialog.take();
        if let Some((dialog, request)) = open {
            dialog.hide();
            request.cancel();
        }
    }
    fn current(&self, page: &WebView, revision: u64) -> bool {
        self.revision.get() == revision && page.is_drawable()
    }
    /// `site` is the page in view. The view itself can already name the next one.
    pub fn install(page: &WebView, site: Rc<RefCell<Option<Url>>>) -> Rc<Self> {
        let picker = Rc::new(Self::default());
        let state = picker.clone();
        page.connect_run_file_chooser(move |view, request| {
            let url = site
                .borrow()
                .clone()
                .filter(|u| u.scheme() == "https" && view.is_drawable());
            if url.and_then(|url| state.choose(view, url, request)).is_none() {
                request.cancel();
            }
            true
        });
        picker
    }
    fn choose(self: &Rc<Self>, view: &WebView, url: Url, request: &FileChooserRequest) -> Option<()> {
        if self.dialog.borrow().is_some() {
            return None;
        }
        let revision = self.revision.get();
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
            if response == gtk::ResponseType::Accept && source.upgrade().is_some_and(|v| state.current(&v, revision)) {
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
