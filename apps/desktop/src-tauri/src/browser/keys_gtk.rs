//! Keys and focus of a page in the Browser window on Linux.
use super::Action;
use gtk::{gdk::ModifierType, glib::Propagation, prelude::*};
use tao::event_loop::EventLoopProxy;
use webkit2gtk::{WebView, WebViewExt};

/// Passes the Browser's own shortcuts on and says when a page gets the focus.
/// Only native keystrokes may leave the page. Never forward a script's
/// `KeyboardEvent` or arbitrary text from an input.
pub fn watch(view: &WebView, tab: u64, events: EventLoopProxy<Action>) {
    let keys = events.clone();
    view.connect_key_press_event(move |page, event| {
        let mods = event.state();
        if mods.intersects(ModifierType::MOD1_MASK | ModifierType::SUPER_MASK) {
            return Propagation::Proceed;
        }
        let shift = mods.contains(ModifierType::SHIFT_MASK);
        if !mods.contains(ModifierType::CONTROL_MASK) {
            if event.keyval() == gtk::gdk::keys::constants::F6 {
                let _ = keys.send_event(Action::Shortcut(tab, "F6".into(), shift));
                return Propagation::Stop;
            }
            return Propagation::Proceed;
        }
        let Some(key) = event.keyval().to_lower().to_unicode() else {
            return Propagation::Proceed;
        };
        if key == 'z' {
            page.execute_editing_command(if shift { "Redo" } else { "Undo" });
            return Propagation::Stop;
        }
        if (if shift { "anpst+\t" } else { "tfhlwdr0123456789-=+\t" }).contains(key) {
            let key = if key == '\t' { "Tab".into() } else { key.to_string() };
            let _ = keys.send_event(Action::Shortcut(tab, key, shift));
            return Propagation::Stop;
        }
        Propagation::Proceed
    });
    view.connect_focus_in_event(move |_, _| {
        let _ = events.send_event(Action::Pane(tab));
        Propagation::Proceed
    });
}
