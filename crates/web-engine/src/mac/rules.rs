//! The second lock. WebKit goes straight to this computer and to private addresses, past every proxy. This list stops
//! it, for pages, frames, pictures, sockets and workers alike. Without the list no page opens.
use super::{page::Page, Shared};
use crate::site_policy::LOCAL;
use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2_foundation::{ns_string, NSError, NSString};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};
use std::rc::Rc;

#[derive(Default)]
pub(super) enum Rules {
    /// Not asked for yet, or it failed. The next page tries again.
    #[default]
    Missing,
    /// These pages wait for the list.
    Compiling(Vec<Weak<Page>>),
    Ready(Retained<WKContentRuleList>),
}

/// The list knows no "or", so each case is a rule. Each starts at the front, so that an address inside another address
/// does not count. WebKit has already written every kind of IPv4 address as four numbers.
fn text() -> String {
    let start = "^[a-z]+://([^/?#]*@)?";
    let mut all = vec![
        format!(r"{start}[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+[:/]"),
        format!(r"{start}\["),
        format!(r"{start}[^./?#:@]+\.?[:/]"),
    ];
    all.extend(LOCAL.map(|name| format!(r"{start}[^/?#:@]+\.{name}\.?[:/]")));
    let all: Vec<_> = all
        .iter()
        .map(|rule| {
            let rule = rule.replace('\\', r"\\");
            format!(r#"{{"trigger":{{"url-filter":"{rule}"}},"action":{{"type":"block"}}}}"#)
        })
        .collect();
    format!("[{}]", all.join(","))
}

/// Calls `release` of the page as soon as the list is there, or is known to be impossible.
pub(super) fn wait(shared: &Rc<Shared>, page: &Page) {
    let mut rules = shared.rules.borrow_mut();
    match &mut *rules {
        Rules::Ready(list) => {
            let list = list.clone();
            drop(rules);
            page.release(Some(&list));
        }
        Rules::Compiling(pages) => pages.push(Weak::new(page)),
        Rules::Missing => {
            *rules = Rules::Compiling(vec![Weak::new(page)]);
            drop(rules);
            compile(shared);
        }
    }
}

fn compile(shared: &Rc<Shared>) {
    // SAFETY: Called on the main thread, as the marker shows.
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(shared.mtm) }) else {
        return finish(shared, None);
    };
    let weak = Rc::downgrade(shared);
    let done = RcBlock::new(move |list: *mut WKContentRuleList, _: *mut NSError| {
        // SAFETY: WebKit passes a list that is alive during this call, or nothing when it failed.
        let list = unsafe { Retained::retain(list) };
        if let Some(shared) = weak.upgrade() {
            finish(&shared, list);
        }
    });
    // SAFETY: The store copies the block and both texts, and answers on the main thread.
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(ns_string!("quirehut-own-network")),
            Some(&NSString::from_str(&text())),
            Some(&done),
        );
    }
}

fn finish(shared: &Rc<Shared>, list: Option<Retained<WKContentRuleList>>) {
    let next = list.clone().map_or(Rules::Missing, Rules::Ready);
    if let Rules::Compiling(pages) = shared.rules.replace(next) {
        for page in pages.iter().filter_map(Weak::load) {
            page.release(list.as_deref());
        }
    }
}
