//! The macOS menu bar. Child webviews do not see Command keys there, so without
//! a menu even Copy and Paste do nothing.
#[cfg(target_os = "macos")]
use super::Action;
#[cfg(target_os = "macos")]
use muda::{accelerator::KeyAccelerator, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

/// Title, key as the toolbar names it, and whether Shift is held.
type Item = (&'static str, &'static str, bool);
const QUIT: Item = ("Quit QuireHut Browser", "q", false);
const FILE: &[Item] = &[
    ("New Tab", "t", false),
    ("New Private Tab", "n", true),
    ("Reopen Closed Tab", "t", true),
    ("Close Tab", "w", false),
    ("Print…", "p", false),
];
// The toolbar can undo a rewrite itself, so these two go there first.
const UNDO: &[Item] = &[("Undo", "z", false), ("Redo", "z", true)];
const FIND: &[Item] = &[
    ("Find", "f", false),
    ("Find Next", "g", false),
    ("Find Previous", "g", true),
];
const VIEW: &[Item] = &[
    ("Back", "[", false),
    ("Forward", "]", false),
    ("Go to Address", "l", false),
    ("Reload", "r", false),
    ("Reload Without Cache", "r", true),
    ("Bookmark Page", "d", false),
    ("Bookmarks and History", "y", false),
    ("Downloads", "j", false),
    ("Tabs and Resources", "a", true),
    ("Split View", "s", true),
    ("Command Bar", "k", true),
    ("Compact View", "d", true),
    ("Zoom In", "+", false),
    ("Zoom Out", "-", false),
    ("Actual Size", "0", false),
];
const TABS: &[Item] = &[
    ("Next Tab", "Tab", false),
    ("Previous Tab", "Tab", true),
    ("Tab 1", "1", false),
    ("Tab 2", "2", false),
    ("Tab 3", "3", false),
    ("Tab 4", "4", false),
    ("Tab 5", "5", false),
    ("Tab 6", "6", false),
    ("Tab 7", "7", false),
    ("Tab 8", "8", false),
    ("Last Tab", "9", false),
];

/// Command everywhere, except that macOS keeps Command-Tab for itself.
fn accelerator((_, key, shift): &Item) -> String {
    let modifier = if *key == "Tab" { "ctrl" } else { "cmd" };
    format!("{modifier}+{}{key}", if *shift { "shift+" } else { "" })
}

fn find(id: &str) -> Option<(&'static str, bool)> {
    [std::slice::from_ref(&QUIT), FILE, UNDO, FIND, VIEW, TABS]
        .into_iter()
        .flatten()
        .find(|item| accelerator(item) == id)
        .map(|(_, key, shift)| (*key, *shift))
}

/// The returned menu must stay alive as long as the window.
#[cfg(target_os = "macos")]
pub(super) fn install(proxy: tao::event_loop::EventLoopProxy<Action>) -> super::Result<Menu> {
    fn fill(menu: &Submenu, items: &[Item]) -> super::Result<()> {
        for item in items {
            let id = accelerator(item);
            let entry = MenuItem::with_id(id.as_str(), item.0, true, None);
            entry.set_key_accelerator(Some(id.parse::<KeyAccelerator>()?))?;
            menu.append(&entry)?;
        }
        Ok(())
    }
    let line = PredefinedMenuItem::separator();
    let app = Submenu::new("QuireHut Browser", true);
    app.append_items(&[
        &PredefinedMenuItem::hide(None),
        &PredefinedMenuItem::hide_others(None),
        &PredefinedMenuItem::show_all(None),
        &line,
    ])?;
    fill(&app, &[QUIT])?;
    let file = Submenu::new("File", true);
    fill(&file, FILE)?;
    let edit = Submenu::new("Edit", true);
    fill(&edit, UNDO)?;
    edit.append_items(&[
        &line,
        &PredefinedMenuItem::cut(None),
        &PredefinedMenuItem::copy(None),
        &PredefinedMenuItem::paste(None),
        &PredefinedMenuItem::select_all(None),
        &line,
    ])?;
    fill(&edit, FIND)?;
    let view = Submenu::new("View", true);
    fill(&view, VIEW)?;
    let tabs = Submenu::new("Tabs", true);
    fill(&tabs, TABS)?;
    let window = Submenu::with_items(
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(None) as &dyn IsMenuItem,
            &PredefinedMenuItem::fullscreen(None),
        ],
    )?;
    let menu = Menu::with_items(&[&app, &file, &edit, &view, &tabs, &window])?;
    menu.init_for_nsapp();
    window.set_as_windows_menu_for_nsapp();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event| {
        if let Some((key, shift)) = find(event.id().as_ref()) {
            let _ = proxy.send_event(Action::Menu(key, shift));
        }
    })));
    Ok(menu)
}

/// Undo and Redo of a page that has the keyboard. The toolbar does its own, and then this says false.
#[cfg(target_os = "macos")]
pub(super) fn undo_in_page(again: bool) -> bool {
    use objc2::{class, msg_send, runtime::AnyObject, sel};
    let action = if again { sel!(redo:) } else { sel!(undo:) };
    // SAFETY: Called from the event loop on the main thread. Every receiver is checked or may be null, and the types
    // are those of NSApplication, NSWindow and NSObject.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let window: *mut AnyObject = msg_send![app, keyWindow];
        let first: *mut AnyObject = msg_send![window, firstResponder];
        let Some(first) = first.as_ref() else { return false };
        let toolbar = objc2::runtime::AnyClass::get(c"WryWebView");
        if toolbar.is_none_or(|toolbar| msg_send![first, isKindOfClass: toolbar]) {
            return false;
        }
        let none: *mut AnyObject = std::ptr::null_mut();
        msg_send![app, sendAction: action, to: none, from: none]
    }
}

#[cfg(target_os = "macos")]
objc2::define_class!(
    // SAFETY: NSObject has no rules for its subclasses, and this one has no Drop.
    #[unsafe(super(objc2::runtime::NSObject))]
    #[name = "QuireHutBrowserQuit"]
    #[ivars = tao::event_loop::EventLoopProxy<Action>]
    pub(super) struct Quit;

    impl Quit {
        #[unsafe(method(quit:reply:))]
        fn quit(&self, _event: &objc2::runtime::AnyObject, _reply: &objc2::runtime::AnyObject) {
            use objc2::DefinedClass;
            let _ = self.ivars().send_event(Action::Menu(QUIT.1, QUIT.2));
        }
    }
);

/// Quit in the Dock and logging out ask the program with an Apple event. The
/// system would end it at once, and an unsaved draft with it. Call this when
/// the window is ready, as launching sets the system's own answer. The result
/// must stay alive.
#[cfg(target_os = "macos")]
pub(super) fn catch_quit(proxy: tao::event_loop::EventLoopProxy<Action>) -> objc2::rc::Retained<Quit> {
    use objc2::{class, msg_send, runtime::AnyObject, sel, AnyThread};
    let this = Quit::alloc().set_ivars(proxy);
    // SAFETY: `init` of NSObject. The manager is a shared object that exists as
    // long as the program, and the selector takes the two objects it passes.
    unsafe {
        let quit: objc2::rc::Retained<Quit> = msg_send![super(this), init];
        let manager: *mut AnyObject = msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let () = msg_send![
            manager,
            setEventHandler: &*quit,
            andSelector: sel!(quit:reply:),
            forEventClass: u32::from_be_bytes(*b"aevt"),
            andEventID: u32::from_be_bytes(*b"quit"),
        ];
        quit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_item_has_its_own_shortcut_and_reaches_its_own_action() {
        let mut used = std::collections::HashSet::new();
        let items = [std::slice::from_ref(&QUIT), FILE, UNDO, FIND, VIEW, TABS];
        for item in items.into_iter().flatten() {
            let id = accelerator(item);
            assert_eq!(find(&id), Some((item.1, item.2)), "{}", item.0);
            #[cfg(target_os = "macos")]
            assert!(id.parse::<KeyAccelerator>().is_ok(), "{}", item.0);
            assert!(used.insert(id), "Duplicate shortcut for {}", item.0);
        }
        assert_eq!(find("cmd+y"), Some(("y", false)));
        assert_eq!(find("cmd+shift+n"), Some(("n", true)));
        assert_eq!(find("ctrl+Tab"), Some(("Tab", false)));
        assert_eq!(find("ctrl+shift+Tab"), Some(("Tab", true)));
        // Leave editing, Minimise, Hide and the app switcher to macOS.
        for taken in [
            "cmd+x",
            "cmd+c",
            "cmd+v",
            "cmd+a",
            "cmd+m",
            "cmd+h",
            "cmd+Tab",
            "cmd+shift+Tab",
        ] {
            assert_eq!(find(taken), None);
        }
    }
}
