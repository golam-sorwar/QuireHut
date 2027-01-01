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
use std::{cell::Cell, rc::Rc};
use tao::event_loop::EventLoopProxy;
use webkit2gtk::{InputMethodContextExt, WebView, WebViewExt};

/// Whether a page can hold work of a person. This program sees a press but not what it does, so every press counts, and
/// so does a document that came in a way it cannot explain.
pub struct Touch {
    page: Cell<bool>,
    /// The same for the document on its way. A key can reach it before WebKit says that it arrived.
    next: Cell<bool>,
    /// The next document comes out of the history, with what was typed in it.
    back: Cell<bool>,
    /// The website just sent the next document, for an ordinary request.
    new: Cell<bool>,
    /// This view goes back to a page that was asleep and that nobody had touched.
    woken: Cell<bool>,
    /// A form was sent from here. Going back to its answer can send it again.
    sent: Cell<bool>,
}

impl Touch {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            page: Cell::new(true),
            next: Cell::default(),
            back: Cell::default(),
            new: Cell::default(),
            woken: Cell::default(),
            sent: Cell::default(),
        })
    }

    pub fn press(&self) {
        self.page.set(true);
        self.next.set(true);
    }

    /// The page, or a frame in it, wants to go somewhere. WebKit does not say which of the two.
    pub fn wish(&self, history: bool, form: bool) {
        if history && !self.woken.take() {
            self.back.set(true);
        }
        if form {
            self.sent.set(true);
        }
    }

    pub fn start(&self) {
        self.next.set(self.back.take());
        self.new.set(false);
    }

    pub fn answer(&self, ordinary: bool) {
        self.new.set(ordinary);
    }

    pub fn arrive(&self) {
        self.page.set(self.next.get() || !self.new.get());
    }

    pub fn wake(&self) {
        self.woken.set(true);
    }

    pub fn touched(&self) -> bool {
        self.page.get()
    }

    pub fn sent(&self) -> bool {
        self.sent.get()
    }
}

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
    let allowed = if shift { "adgknprstz" } else { "dfghjlprtwz123456789" };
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
pub fn watch(view: &WebView, tab: u64, events: EventLoopProxy<Action>, touch: &Rc<Touch>) {
    let keys = events.clone();
    let buttons = events.clone();
    let hand = touch.clone();
    view.connect_button_press_event(move |_, event| {
        let request = match event.button() {
            8 => Request::Back,
            9 => Request::Forward,
            _ => {
                hand.press();
                return Propagation::Proceed;
            }
        };
        let _ = buttons.send_event(Action::Navigate(request));
        Propagation::Stop
    });
    let hand = touch.clone();
    view.connect_touch_event(move |_, _| {
        hand.press();
        Propagation::Proceed
    });
    // Words can also come without a key, from a keyboard on the screen or from dictation.
    if let Some(words) = view.input_method_context() {
        let hand = touch.clone();
        words.connect_preedit_started(move |_| hand.press());
        let hand = touch.clone();
        words.connect_committed(move |_, _| hand.press());
        let hand = touch.clone();
        words.connect_delete_surrounding(move |_, _, _| hand.press());
    }
    let hand = touch.clone();
    view.connect_key_press_event(move |page, event| {
        if let Some(request) = history(event.keyval(), event.state()) {
            let _ = keys.send_event(Action::Navigate(request));
            return Propagation::Stop;
        }
        let Some((key, shift)) = shortcut(event.keyval(), event.state()) else {
            // These write nothing alone, and every shortcut of the Browser begins with one of them.
            let begins = matches!(
                event.keyval(),
                key::Control_L | key::Control_R | key::Shift_L | key::Shift_R
            );
            if !begins {
                hand.press();
            }
            return Propagation::Proceed;
        };
        if key == "z" {
            hand.press();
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

    /// One document arrives the way WebKit tells it. Nothing answers for a page that it kept in memory.
    fn load(touch: &Touch, history: bool, answer: Option<bool>) {
        touch.wish(history, answer == Some(false));
        touch.start();
        if let Some(ordinary) = answer {
            touch.answer(ordinary);
        }
        touch.arrive();
    }

    #[test]
    fn only_a_new_document_that_nobody_pressed_in_counts_as_untouched() {
        let touch = Touch::new();
        assert!(touch.touched(), "nothing is known yet");
        load(&touch, false, Some(true));
        assert!(!touch.touched());
        touch.press();
        assert!(touch.touched());
        load(&touch, false, Some(true));
        assert!(!touch.touched());
        // A kept page, an empty page, a page out of the history and the answer to a form.
        for (history, answer) in [(true, None), (false, None), (true, Some(true)), (false, Some(false))] {
            load(&touch, history, answer);
            assert!(touch.touched(), "{history} {answer:?}");
        }
        // A load that never arrives leaves the page as it was.
        load(&touch, false, Some(true));
        touch.press();
        touch.wish(false, false);
        touch.start();
        assert!(touch.touched());
    }

    #[test]
    fn a_key_pressed_while_a_document_arrives_counts_for_it() {
        let touch = Touch::new();
        touch.wish(false, false);
        touch.start();
        touch.answer(true);
        touch.press();
        touch.arrive();
        assert!(touch.touched());
    }

    #[test]
    fn a_page_that_wakes_untouched_can_sleep_again_but_going_back_from_it_counts() {
        let touch = Touch::new();
        touch.wake();
        load(&touch, true, Some(true));
        assert!(!touch.touched() && !touch.sent());
        load(&touch, true, Some(true));
        assert!(touch.touched());
        load(&touch, false, Some(false));
        load(&touch, false, Some(true));
        assert!(touch.sent(), "the answer to the form is still among the pages before");
    }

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
        assert_eq!(shortcut(key::K, ctrl | shift), Some(("k".into(), true)));
        assert_eq!(shortcut(key::D, ctrl | shift), Some(("d".into(), true)));
        for value in [key::c, key::x, key::v, key::a, key::k, key::y, key::F6] {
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
