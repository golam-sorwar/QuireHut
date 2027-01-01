//! What the engine itself adds to a page or reads from it. Both happen in a world of their own, which the page can
//! neither see nor change, and which its Content-Security-Policy does not govern.
use super::{later, page::Page};
use crate::{plain_hosts, DARK, LONGEST_SOURCE};
use block2::RcBlock;
use objc2::{
    msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject, NSObjectProtocol},
    sel, DefinedClass,
};
use objc2_foundation::{ns_string, NSArray, NSError, NSString, NSURL};
use objc2_web_kit::{WKContentWorld, WKUserContentController, WKWebView};
use std::cell::Cell;

/// WebKit's own way to add a style sheet to a page, below every script of it. WebKit writes the sheet into the
/// document itself, so no rule of the page about styles applies. `forWKWebView:` stays empty: a sheet for one view
/// would skip the addresses and last only until the next document.
const SHEET: &std::ffi::CStr = c"_WKUserStyleSheet";
/// `_WKUserStyleUserLevel`: the sheet of the person, which wins over `!important` of the page.
const USER_LEVEL: isize = 0;

/// The style sheet of one view. A pop-up shares the controller of the page that opened it, and so its sheet too.
#[derive(Default)]
pub(super) struct Dark {
    hosts: Vec<String>,
    sheet: Option<Retained<AnyObject>>,
}

type Done = Box<dyn FnOnce(Option<String>)>;

/// Calls `done` exactly once, from the run loop: with what it is given, or with nothing when WebKit lets it go.
struct Reply(Option<Done>);

impl Reply {
    fn give(mut self, html: Option<String>) {
        if let Some(done) = self.0.take() {
            later(0.0, move || done(html));
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(done) = self.0.take() {
            later(0.0, move || done(None));
        }
    }
}

fn world(page: &Page) -> Retained<WKContentWorld> {
    // SAFETY: Called on the main thread, as the marker shows. The same name gives the same world.
    unsafe { WKContentWorld::worldWithName(ns_string!("QuireHut"), page.ivars().shared.mtm) }
}

fn controller(view: &WKWebView) -> Option<Retained<WKUserContentController>> {
    // SAFETY: Plain values of a view that is alive. The configuration is a copy that names the same controller.
    let controller = unsafe { view.configuration().userContentController() };
    let can = controller.respondsToSelector(sel!(_addUserStyleSheet:))
        && controller.respondsToSelector(sel!(_removeUserStyleSheet:));
    can.then_some(controller)
}

/// A new sheet for these hosts, main frame only.
fn sheet(page: &Page, hosts: &[String]) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(SHEET)?;
    let init = sel!(initWithSource:forWKWebView:forMainFrameOnly:includeMatchPatternStrings:excludeMatchPatternStrings:baseURL:level:contentWorld:);
    if !class.responds_to(init) {
        return None;
    }
    // Only these hosts, over http and https, and none of their subdomains.
    let patterns: Vec<_> = hosts
        .iter()
        .map(|host| NSString::from_str(&format!("*://{host}/*")))
        .collect();
    let patterns = NSArray::from_retained_slice(&patterns);
    let world = world(page);
    // SAFETY: The class and its initialiser exist, and these are the types of WebKit's header: text, a view or nil, a
    // truth value, two arrays of text or nil, an address or nil, a signed number and a content world.
    unsafe {
        let new: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![
            new,
            initWithSource: &*NSString::from_str(DARK),
            forWKWebView: None::<&WKWebView>,
            forMainFrameOnly: true,
            includeMatchPatternStrings: &*patterns,
            excludeMatchPatternStrings: None::<&NSArray<NSString>>,
            baseURL: None::<&NSURL>,
            level: USER_LEVEL,
            contentWorld: &*world
        ]
    }
}

impl Page {
    /// WebKit takes a change of its sheets into the open document at once, and checks the address of every next one.
    pub(super) fn darken(&self, hosts: &[String]) {
        let this = self.ivars();
        let hosts = plain_hosts(hosts);
        if self.closed() || this.dark.borrow().hosts == hosts {
            return;
        }
        let Some(controller) = controller(&this.view) else {
            return;
        };
        let new = if hosts.is_empty() { None } else { sheet(self, &hosts) };
        let old = std::mem::replace(
            &mut *this.dark.borrow_mut(),
            Dark {
                hosts,
                sheet: new.clone(),
            },
        );
        // SAFETY: Both methods exist, see `controller`, and take a sheet that this class made. Only this view's own
        // sheet goes; the rule list and every other content stay.
        unsafe {
            if let Some(new) = &new {
                let () = msg_send![&controller, _addUserStyleSheet: &**new];
            }
            if let Some(old) = &old.sheet {
                let () = msg_send![&controller, _removeUserStyleSheet: &**old];
            }
        }
    }

    pub(super) fn darkened(&self) -> Vec<String> {
        self.ivars().dark.borrow().hosts.clone()
    }

    /// Takes this view's sheet away from a controller that a pop-up may share with the page that opened it.
    pub(super) fn undarken(&self) {
        let old = self.ivars().dark.take();
        if let (Some(old), Some(controller)) = (old.sheet, controller(&self.ivars().view)) {
            // SAFETY: As in `darken`.
            let () = unsafe { msg_send![&controller, _removeUserStyleSheet: &*old] };
        }
    }

    /// Reads the main frame in a world of its own, where the page cannot have replaced anything.
    pub(super) fn source(&self, done: Done) {
        let reply = Reply(Some(done));
        if self.closed() {
            return drop(reply);
        }
        let reply = Cell::new(Some(reply));
        let read = RcBlock::new(move |result: *mut AnyObject, _: *mut NSError| {
            let Some(reply) = reply.take() else { return };
            // SAFETY: WebKit passes a result that is alive during this call, or nothing when it failed.
            let text = unsafe { result.as_ref() }.and_then(|result| result.downcast_ref::<NSString>());
            let html = text
                .map(NSString::to_string)
                .filter(|html| html.len() <= LONGEST_SOURCE);
            reply.give(html);
        });
        // Longer than the limit in UTF-16 is longer in UTF-8 too, so such a page never crosses to this process.
        let script = format!(
            "(() => {{ const root = document.documentElement; if (!root) return null; \
             const html = root.outerHTML; return html.length > {LONGEST_SOURCE} ? null : html; }})()"
        );
        // SAFETY: Called on the main thread. The block is copied. Without a frame WebKit reads the main frame.
        unsafe {
            self.ivars()
                .view
                .evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                    &NSString::from_str(&script),
                    None,
                    &world(self),
                    Some(&read),
                );
        }
    }

    /// Runs when the page has handled everything that was sent to it before, or is gone.
    pub(super) fn after_all(&self, run: impl FnOnce() + 'static) {
        let run = Cell::new(Some(run));
        let done = RcBlock::new(move |_: *mut AnyObject, _: *mut NSError| {
            if let Some(run) = run.take() {
                run();
            }
        });
        // SAFETY: Called on the main thread. The block is copied. Without a frame WebKit uses the main frame.
        unsafe {
            self.ivars()
                .view
                .evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                    ns_string!("0"),
                    None,
                    &world(self),
                    Some(&done),
                );
        }
    }
}
