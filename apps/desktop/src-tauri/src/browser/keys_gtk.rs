//! Keys and focus of a page in the Browser window on Linux.
use super::{Action, Request};
use gtk::{
    gdk::{
        keys::{constants as key, Key},
        ModifierType,
    },
    glib::Propagation,
    prelude::*,
};
use tao::event_loop::EventLoopProxy;
use webkit2gtk::{WebView, WebViewExt};

fn shortcut(value: Key, mods: ModifierType) -> Option<(String, bool)> {
    if mods.intersects(
        ModifierType::MOD1_MASK | ModifierType::SUPER_MASK | ModifierType::META_MASK | ModifierType::HYPER_MASK,
    ) {
        return None;
    }
    let shift = mods.contains(ModifierType::SHIFT_MASK);
    if value == key::F5 {
        return Some(("r".into(), false));
    }
    if !mods.contains(ModifierType::CONTROL_MASK) {
        return (value == key::F6).then(|| ("F6".into(), shift));
    }
    // GTK can report Shift+Tab as ISO_Left_Tab, which has no Unicode value.
    if matches!(value, key::Tab | key::KP_Tab | key::ISO_Left_Tab) {
        return Some(("Tab".into(), shift || value == key::ISO_Left_Tab));
    }
    let ch = value.to_lower().to_unicode()?;
    // Some layouts need Shift to type a zoom key, including 0.
    let allowed = if shift { "agnprstz" } else { "dfghjlprtwz123456789" };
    (allowed.contains(ch) || "0-=+".contains(ch)).then(|| (ch.to_string(), shift))
}

/// Alt with an arrow, and the extra buttons of a mouse, go through the history of the page.
fn history(value: Key, mods: ModifierType) -> Option<Request> {
    let held =
        ModifierType::MOD1_MASK | ModifierType::CONTROL_MASK | ModifierType::SHIFT_MASK | ModifierType::SUPER_MASK;
    match value {
        key::Back => Some(Request::Back),
        key::Forward => Some(Request::Forward),
        _ if mods & held != ModifierType::MOD1_MASK => None,
        key::Left => Some(Request::Back),
        key::Right => Some(Request::Forward),
        _ => None,
    }
}

/// Passes the Browser's own shortcuts on and says when a page gets the focus.
/// Only native keystrokes may leave the page. Never forward a script's
/// `KeyboardEvent` or arbitrary text from an input.
pub fn watch(view: &WebView, tab: u64, events: EventLoopProxy<Action>) {
    let keys = events.clone();
    let buttons = events.clone();
    view.connect_button_press_event(move |_, event| {
        let request = match event.button() {
            8 => Request::Back,
            9 => Request::Forward,
            _ => return Propagation::Proceed,
        };
        let _ = buttons.send_event(Action::Navigate(request));
        Propagation::Stop
    });
    view.connect_key_press_event(move |page, event| {
        if let Some(request) = history(event.keyval(), event.state()) {
            let _ = keys.send_event(Action::Navigate(request));
            return Propagation::Stop;
        }
        let Some((key, shift)) = shortcut(event.keyval(), event.state()) else {
            return Propagation::Proceed;
        };
        if key == "z" {
            page.execute_editing_command(if shift { "Redo" } else { "Undo" });
        } else {
            let _ = keys.send_event(Action::Shortcut(tab, key, shift));
        }
        Propagation::Stop
    });
    view.connect_focus_in_event(move |_, _| {
        let _ = events.send_event(Action::Pane(tab));
        Propagation::Proceed
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_focus_keeps_tab_direction_and_shifted_zoom_keys() {
        let ctrl = ModifierType::CONTROL_MASK;
        let shift = ModifierType::SHIFT_MASK;
        assert_eq!(shortcut(key::Tab, ctrl), Some(("Tab".into(), false)));
        for tab in [key::Tab, key::ISO_Left_Tab, key::KP_Tab] {
            assert_eq!(shortcut(tab, ctrl | shift), Some(("Tab".into(), true)));
            assert_eq!(shortcut(tab, shift), None);
        }
        for ch in "0-=+".chars() {
            assert_eq!(
                shortcut(Key::from_unicode(ch), ctrl | shift),
                Some((ch.to_string(), true))
            );
        }
        assert_eq!(shortcut(key::F6, shift), Some(("F6".into(), true)));
    }

    #[test]
    fn browser_keys_leave_other_modifiers_and_field_shortcuts_alone() {
        let ctrl = ModifierType::CONTROL_MASK;
        let shift = ModifierType::SHIFT_MASK;
        assert_eq!(shortcut(key::h, ctrl), Some(("h".into(), false)));
        assert_eq!(shortcut(key::N, ctrl | shift), Some(("n".into(), true)));
        assert_eq!(shortcut(key::T, ctrl | shift), Some(("t".into(), true)));
        assert_eq!(shortcut(key::R, ctrl | shift), Some(("r".into(), true)));
        for value in [key::c, key::x, key::v, key::a, key::y, key::F6] {
            assert_eq!(shortcut(value, ctrl), None);
        }
        for extra in [
            ModifierType::MOD1_MASK,
            ModifierType::SUPER_MASK,
            ModifierType::META_MASK,
            ModifierType::HYPER_MASK,
        ] {
            assert_eq!(shortcut(key::w, ctrl | extra), None);
        }
    }
}
