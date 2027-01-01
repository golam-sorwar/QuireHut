//! Selection review starts in a native context menu. A page cannot request
//! generation or receive a suggestion before the user chooses Replace.
use super::{editor, link_gtk::Links, Action};
use gtk::{gio, prelude::WidgetExt};
use javascriptcore::ValueExt;
use std::{cell::Cell, rc::Rc};
use tao::event_loop::EventLoopProxy;
use webkit2gtk::{ContextMenuExt, ContextMenuItem, HitTestResultExt, UserContentManagerExt, WebView, WebViewExt};
const WORLD: &str = "QuireHutSelection";
pub(super) fn install(
    view: &WebView,
    channel: EventLoopProxy<Action>,
    tab: u64,
    links: Option<Rc<Links>>,
) -> Rc<Cell<bool>> {
    let enabled = Rc::new(Cell::new(false));
    let active = enabled.clone();
    view.connect_context_menu(move |view, menu, _, hit| {
        use webkit2gtk::{ContextMenuAction as Edit, ContextMenuItemExt};
        let safe: Vec<_> = menu
            .items()
            .into_iter()
            .filter(|item| {
                matches!(
                    item.stock_action(),
                    Edit::Copy | Edit::Cut | Edit::Paste | Edit::PasteAsPlainText | Edit::SelectAll
                )
            })
            .collect();
        menu.remove_all();
        let link = view.is_drawable() && links.as_ref().is_some_and(|links| links.menu(menu, hit));
        if link && !safe.is_empty() {
            menu.append(&ContextMenuItem::new_separator());
        }
        if !active.get() || !hit.context_is_editable() || !hit.context_is_selection() {
            for action in &safe {
                menu.append(action);
            }
            return !link && safe.is_empty();
        }
        let item = gio::SimpleAction::new("rewrite", None);
        let tx = channel.clone();
        item.connect_activate(move |_, _| {
            let _ = tx.send_event(Action::Writing(editor::Event::Site(tab)));
        });
        menu.append(&ContextMenuItem::from_gaction(&item, "Rewrite selection…", None));
        if !safe.is_empty() {
            menu.append(&ContextMenuItem::new_separator());
        }
        for action in &safe {
            menu.append(action);
        }
        false
    });
    enabled
}
pub(super) fn read(view: &WebView, serial: u64, tx: EventLoopProxy<Action>) {
    use webkit2gtk::{UserContentInjectedFrames, UserScript, UserScriptInjectionTime};
    // Hold the isolated world across asynchronous review. Without a registered
    // world WebKit can release the closure as soon as the first call returns.
    // This view owns a dedicated manager, without page message handlers.
    if let Some(manager) = view.user_content_manager() {
        manager.remove_all_scripts();
        manager.add_script(&UserScript::for_world(
            "void 0",
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            WORLD,
            &[],
            &[],
        ));
    }
    view.evaluate_javascript(
        include_str!("selection.js"),
        Some(WORLD),
        None,
        None::<&gio::Cancellable>,
        move |result| {
            let text = result
                .ok()
                .filter(|v| v.is_string())
                .map(|v| v.to_str().to_string())
                .unwrap_or_default();
            let _ = tx.send_event(Action::Writing(editor::Event::Selected(super::Page::Web, serial, text)));
        },
    );
}
/// The page as it is now. Its own scripts cannot see or change what this does.
pub(super) fn source(view: &WebView, done: Box<dyn FnOnce(Option<String>)>) {
    let script = format!(
        "(() => {{ const text = document.documentElement?.outerHTML ?? ''; return text.length > {} ? '' : text; }})()",
        web_engine::LONGEST_SOURCE
    );
    view.evaluate_javascript(&script, Some(WORLD), None, None::<&gio::Cancellable>, move |result| {
        let text = result.ok().filter(|v| v.is_string()).map(|v| v.to_str().to_string());
        done(text.filter(|text| !text.is_empty()));
    });
}
/// Runs when the page has handled everything that was sent to it before, or is gone.
pub(super) fn after_all(view: &WebView, run: impl FnOnce() + 'static) {
    view.evaluate_javascript("0", Some(WORLD), None, None::<&gio::Cancellable>, move |_| run());
}
pub(super) fn finish(view: &WebView, serial: u64, text: Option<String>, tx: EventLoopProxy<Action>) {
    let manager = view.user_content_manager();
    let applying = text.is_some();
    let script = format!("globalThis.qhFinish?.({})", serde_json::json!(text));
    view.evaluate_javascript(&script, Some(WORLD), None, None::<&gio::Cancellable>, move |result| {
        if let Some(manager) = manager {
            manager.remove_all_scripts();
        }
        if applying {
            let ok = result.is_ok_and(|v| v.is_boolean() && v.to_boolean());
            let _ = tx.send_event(Action::Writing(editor::Event::Applied(serial, ok)));
        }
    });
}
