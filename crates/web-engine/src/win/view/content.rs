//! What the engine itself adds to a page or reads from it, through the DevTools protocol of the view. Both run in an
//! isolated world of their own: the page cannot see their variables or change the objects they use, and no script
//! of the engine ever runs in the world of the page.
use super::{Core, View, WinView};
use crate::{plain_hosts, win::util::later, DARK, LONGEST_SOURCE};
use std::{cell::Cell, rc::Rc, time::Duration};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler,
    Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2_3},
};
use windows::core::{Interface, HSTRING};

/// Both worlds belong to the engine. Chromium gives each name one world in each document.
const DARK_WORLD: &str = "quirehut-dark";
const READ_WORLD: &str = "quirehut-read";

/// The dark pages of one view, and the script that the engine runs at the start of every document for them.
#[derive(Default)]
pub(super) struct Dark {
    hosts: Vec<String>,
    /// The identifier the engine gave the newest script.
    script: Option<String>,
    /// Counts the lists, so that the answer for an older one removes its script.
    round: u64,
}

type Done = Box<dyn FnOnce(Option<String>)>;

/// Calls `done` exactly once, from the window loop: with what it is given, or with nothing when it is dropped.
struct Reply(Option<Done>);

impl Reply {
    fn give(mut self, html: Option<String>) {
        if let Some(done) = self.0.take() {
            later(Duration::ZERO, move || done(html));
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(done) = self.0.take() {
            later(Duration::ZERO, move || done(None));
        }
    }
}

/// Calls a method of the DevTools protocol. `then` hears the answer as JSON, or nothing when it failed. It is not
/// called when the engine lets the call go, for example because the view closed.
fn devtools(webview: &ICoreWebView2, method: &str, params: &str, then: impl FnOnce(Option<String>) + 'static) {
    let slot: Rc<Cell<Option<Done>>> = Rc::new(Cell::new(Some(Box::new(then))));
    let answer = slot.clone();
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, json| {
        if let Some(then) = answer.take() {
            then(result.ok().map(|()| json));
        }
        Ok(())
    }));
    // SAFETY: a COM call on the UI thread; both strings live until it returns and the engine answers through the
    // handler.
    let started =
        unsafe { webview.CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(params), &handler) };
    if started.is_err() {
        if let Some(then) = slot.take() {
            later(Duration::ZERO, move || then(None));
        }
    }
}

fn wake(core: &Core) {
    // A hidden view may rest, and would answer only when it is shown again.
    // SAFETY: a COM call on the UI thread on this view's objects.
    let _ = unsafe {
        core.webview
            .cast::<ICoreWebView2_3>()
            .and_then(|webview| webview.Resume())
    };
}

/// Text as a JSON string, which is also a string of JavaScript.
fn json(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The value of the first member with this name, as text that starts with the value. The engine writes no spaces,
/// and a name inside a string always has a backslash before its quotes.
fn member<'a>(json: &'a str, name: &str) -> Option<&'a str> {
    let quoted = format!("\"{name}\"");
    let mut from = 0;
    while let Some(at) = json[from..].find(&quoted) {
        from += at + quoted.len();
        if let Some(value) = json[from..].trim_start().strip_prefix(':') {
            return Some(value.trim_start());
        }
    }
    None
}

fn hex(chars: &mut std::str::Chars<'_>) -> Option<u32> {
    let digits: String = chars.take(4).collect();
    (digits.len() == 4).then(|| u32::from_str_radix(&digits, 16).ok())?
}

/// A JSON string at the start of `text`. A half of a pair that the page left alone becomes a replacement sign.
fn string(text: &str) -> Option<String> {
    let mut chars = text.strip_prefix('"')?.chars();
    let mut out = String::new();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let first = hex(&mut chars)?;
                    let mut code = first;
                    if (0xD800..0xDC00).contains(&first) {
                        let mut ahead = chars.clone();
                        let low = (ahead.next() == Some('\\') && ahead.next() == Some('u'))
                            .then(|| hex(&mut ahead))
                            .flatten()
                            .filter(|low| (0xDC00..0xE000).contains(low));
                        if let Some(low) = low {
                            chars = ahead;
                            code = 0x10000 + ((first - 0xD800) << 10) + (low - 0xDC00);
                        }
                    }
                    out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
}

fn number(text: &str) -> Option<i64> {
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || c == '-'))
        .unwrap_or(text.len());
    text[..end].parse().ok()
}

/// Runs at the start of every document and once in the open one. Only the main frame, only these hosts. A sheet
/// made by a script is not governed by the page's rules about styles.
fn dark_script(hosts: &[String]) -> String {
    let hosts: Vec<String> = hosts.iter().map(|host| json(host)).collect();
    format!(
        "(() => {{ if (window !== window.top) return; \
         const hosts = [{}], page = document, old = window.quirehutDark; \
         if (old) page.adoptedStyleSheets = page.adoptedStyleSheets.filter((sheet) => sheet !== old); \
         window.quirehutDark = null; \
         if (!hosts.includes(location.hostname)) return; \
         const sheet = new CSSStyleSheet(); sheet.replaceSync({}); \
         page.adoptedStyleSheets = [...page.adoptedStyleSheets, sheet]; window.quirehutDark = sheet; }})();",
        hosts.join(","),
        json(DARK)
    )
}

fn remove_script(webview: &ICoreWebView2, id: &str) {
    let params = format!(r#"{{"identifier":{}}}"#, json(id));
    devtools(webview, "Page.removeScriptToEvaluateOnNewDocument", &params, |_| {});
}

impl View {
    pub(super) fn darken(self: &Rc<Self>, hosts: &[String]) {
        let hosts = plain_hosts(hosts);
        if self.closed.get() || self.dark.borrow().hosts == hosts {
            return;
        }
        self.dark.borrow_mut().hosts = hosts;
        if let Some(core) = self.core() {
            self.apply_dark(&core);
        }
    }

    pub(super) fn darkened(&self) -> Vec<String> {
        self.dark.borrow().hosts.clone()
    }

    /// Replaces the script. An empty list still gets one, which takes the sheet out of the open document.
    pub(super) fn apply_dark(self: &Rc<Self>, core: &Core) {
        let (old, round, hosts) = {
            let mut dark = self.dark.borrow_mut();
            dark.round += 1;
            (dark.script.take(), dark.round, dark.hosts.clone())
        };
        wake(core);
        if let Some(old) = old {
            remove_script(&core.webview, &old);
        }
        let params = format!(
            r#"{{"source":{},"worldName":"{DARK_WORLD}","runImmediately":true}}"#,
            json(&dark_script(&hosts))
        );
        let weak = Rc::downgrade(self);
        devtools(
            &core.webview,
            "Page.addScriptToEvaluateOnNewDocument",
            &params,
            move |answer| {
                let Some(id) = answer
                    .as_deref()
                    .and_then(|answer| member(answer, "identifier"))
                    .and_then(string)
                else {
                    return;
                };
                let Some(view) = weak.upgrade().filter(|view| !view.closed.get()) else {
                    return;
                };
                let current = view.dark.borrow().round == round;
                if current {
                    view.dark.borrow_mut().script = Some(id);
                } else if let Some(core) = view.core() {
                    remove_script(&core.webview, &id);
                }
            },
        );
    }
}

impl WinView {
    /// Reads the main frame in a world of the engine, where the page cannot have replaced anything. Script that the
    /// engine runs with `ExecuteScript` would share the world of the page.
    pub(super) fn read_source(&self, done: Done) {
        let reply = Reply(Some(done));
        let view = &self.0;
        let Some(core) = view.core().filter(|_| !view.closed.get()) else {
            return drop(reply);
        };
        wake(&core);
        let weak = Rc::downgrade(view);
        let alive = move || {
            weak.upgrade()
                .filter(|view| !view.closed.get())
                .and_then(|view| view.core())
        };
        devtools(&core.webview, "Page.getFrameTree", "{}", move |tree| {
            // The main frame comes first, before the frames inside it.
            let frame = tree.as_deref().and_then(|tree| member(tree, "id")).and_then(string);
            let (Some(frame), Some(core)) = (frame, alive()) else {
                return drop(reply);
            };
            let params = format!(r#"{{"frameId":{},"worldName":"{READ_WORLD}"}}"#, json(&frame));
            devtools(&core.webview, "Page.createIsolatedWorld", &params, move |world| {
                let context = world
                    .as_deref()
                    .and_then(|world| member(world, "executionContextId"))
                    .and_then(number);
                let (Some(context), Some(core)) = (context, alive()) else {
                    return drop(reply);
                };
                // Longer than the limit in UTF-16 is longer in UTF-8 too, so such a page never crosses over.
                let script = format!(
                    "(() => {{ const root = document.documentElement; if (!root) return null; \
                     const html = root.outerHTML; return html.length > {LONGEST_SOURCE} ? null : html; }})()"
                );
                let params = format!(
                    r#"{{"expression":{},"contextId":{context},"returnByValue":true}}"#,
                    json(&script)
                );
                devtools(&core.webview, "Runtime.evaluate", &params, move |result| {
                    let html = result
                        .filter(|result| !result.contains("\"exceptionDetails\""))
                        .and_then(|result| member(&result, "value").and_then(string))
                        .filter(|html| html.len() <= LONGEST_SOURCE);
                    reply.give(html);
                });
            });
        });
    }
}

impl Dark {
    pub(super) fn hosts_empty(&self) -> bool {
        self.hosts.is_empty()
    }
}
