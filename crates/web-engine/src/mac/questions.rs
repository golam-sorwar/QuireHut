//! Questions of a website that wait for the person. WebKit raises an exception when one is never answered, or twice.
use super::{page::Page, words};
use crate::{Answer, Event, Question};
use block2::{DynBlock, RcBlock};
use objc2::{
    rc::{Retained, Weak},
    runtime::Bool,
    DefinedClass,
};
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
use objc2_foundation::{
    NSArray, NSString, NSURLAuthenticationChallenge, NSURLAuthenticationMethodDefault,
    NSURLAuthenticationMethodHTTPBasic, NSURLAuthenticationMethodHTTPDigest, NSURLAuthenticationMethodServerTrust,
    NSURLCredential, NSURLCredentialPersistence, NSURLSessionAuthChallengeDisposition as Disposition, NSURL,
};
use objc2_web_kit::WKSecurityOrigin;
use std::{cell::Cell, ptr::null_mut};

/// More open questions than this from one page are answered with No.
const MOST_OPEN: usize = 16;

pub(super) type Challenged = DynBlock<dyn Fn(Disposition, *mut NSURLCredential)>;

pub(super) enum Reply {
    Alert(RcBlock<dyn Fn()>),
    Confirm(RcBlock<dyn Fn(Bool)>),
    Prompt(RcBlock<dyn Fn(*mut NSString)>),
    Password(RcBlock<dyn Fn(Disposition, *mut NSURLCredential)>),
    Files(RcBlock<dyn Fn(*mut NSArray<NSURL>)>),
    /// Where a download goes: the first of the files.
    Place(RcBlock<dyn Fn(*mut NSURL)>),
}

/// Answers exactly once: with the answer of the person, or with No when it is dropped.
pub(super) struct Pending(Option<Reply>);

impl Pending {
    pub fn new(reply: Reply) -> Self {
        Self(Some(reply))
    }

    pub fn answer(mut self, answer: Answer) {
        if let Some(reply) = self.0.take() {
            reply.give(answer);
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(reply) = self.0.take() {
            reply.give(Answer::No);
        }
    }
}

impl Reply {
    fn give(self, answer: Answer) {
        match (self, answer) {
            (Self::Alert(done), _) => done.call(()),
            (Self::Confirm(done), answer) => done.call((Bool::new(matches!(answer, Answer::Yes)),)),
            (Self::Prompt(done), Answer::Text(text)) => {
                done.call((Retained::as_ptr(&NSString::from_str(&text)).cast_mut(),));
            }
            (Self::Prompt(done), _) => done.call((null_mut(),)),
            (Self::Password(done), Answer::Password { user, password }) => {
                // Only for this session. A password never goes into the keychain from here.
                let credential = NSURLCredential::credentialWithUser_password_persistence(
                    &NSString::from_str(&user),
                    &NSString::from_str(&password),
                    NSURLCredentialPersistence::ForSession,
                );
                done.call((Disposition::UseCredential, Retained::as_ptr(&credential).cast_mut()));
            }
            // Goes on without a password, so that the website can say what is missing.
            (Self::Password(done), _) => done.call((Disposition::UseCredential, null_mut())),
            (Self::Files(done), Answer::Files(paths)) => {
                let files: Vec<_> = paths.iter().filter_map(NSURL::from_file_path).collect();
                if files.is_empty() {
                    done.call((null_mut(),));
                } else {
                    done.call((Retained::as_ptr(&NSArray::from_retained_slice(&files)).cast_mut(),));
                }
            }
            (Self::Files(done), _) => done.call((null_mut(),)),
            (Self::Place(done), Answer::Files(paths)) => match paths.first().and_then(NSURL::from_file_path) {
                Some(file) => done.call((Retained::as_ptr(&file).cast_mut(),)),
                None => done.call((null_mut(),)),
            },
            (Self::Place(done), _) => done.call((null_mut(),)),
        }
    }
}

/// The site as a person knows it. Only an unusual kind of address or port is added.
pub(super) fn site(origin: &WKSecurityOrigin) -> String {
    // SAFETY: Plain values of an object that is alive.
    let (kind, host, port) = unsafe { (origin.protocol().to_string(), origin.host().to_string(), origin.port()) };
    let host = with_port(host, port);
    match kind.as_str() {
        // A frame without an origin of its own must not borrow the name of the page around it.
        _ if host.is_empty() => "An unknown site".into(),
        "https" => host,
        _ => format!("{kind}://{host}"),
    }
}

fn with_port(host: String, port: isize) -> String {
    match port {
        _ if host.is_empty() => host,
        0 | 443 => host,
        _ => format!("{host}:{port}"),
    }
}

impl Page {
    /// The number of the question, or nothing when it was answered with No at once.
    pub(super) fn ask(&self, site: String, ask: Question, reply: Reply) -> Option<u64> {
        let pending = Pending::new(reply);
        if self.closed() || self.ivars().questions.borrow().len() >= MOST_OPEN {
            return None;
        }
        let id = self.ivars().shared.number();
        self.ivars().questions.borrow_mut().insert(id, pending);
        self.send(Event::Question {
            view: self.id(),
            id,
            site,
            ask,
        });
        Some(id)
    }

    /// The window of the system, which names the site. Only for the page in view, and one at a time.
    pub(super) fn choose_files(&self, site: &str, several: bool, folders: bool, files: Pending) {
        let view = &self.ivars().view;
        let window = view.window().filter(|window| window.attachedSheet().is_none());
        let Some(window) = window.filter(|_| !self.closed() && !view.isHiddenOrHasHiddenAncestor()) else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.ivars().shared.mtm);
        panel.setAllowsMultipleSelection(several);
        panel.setCanChooseDirectories(folders);
        panel.setMessage(Some(&NSString::from_str(&format!("Share files with {site}?"))));
        let (chosen, files) = (panel.clone(), Cell::new(Some(files)));
        let done = RcBlock::new(move |answer| {
            if let Some(files) = files.take().filter(|_| answer == NSModalResponseOK) {
                let paths = chosen.URLs().iter().filter_map(|url| url.to_file_path()).collect();
                files.answer(Answer::Files(paths));
            }
        });
        panel.beginSheetModalForWindow_completionHandler(&window, &done);
        self.ivars().panel.replace(Weak::from_retained(&panel));
    }

    /// Cheap, and allowed straight from the event, so the application can turn down a page that never stops asking.
    pub(super) fn answer(&self, question: u64, answer: Answer) {
        let pending = self.ivars().questions.borrow_mut().remove(&question);
        if let Some(pending) = pending {
            // The page may show what was written here. A No can also come from the application itself.
            if !matches!(answer, Answer::No) {
                self.ivars().view.touch();
            }
            self.leave_answered(question, matches!(answer, Answer::Yes));
            pending.answer(answer);
        }
    }

    /// The document that asked is gone.
    pub(super) fn drop_questions(&self) {
        let all = self.ivars().questions.take();
        self.leave_forgotten();
        drop(all);
        self.end_panel();
    }

    /// A window for files must not stay over another page than the one it names.
    pub(super) fn end_panel(&self) {
        if let Some(panel) = self.ivars().panel.take().load() {
            if let Some(window) = panel.sheetParent() {
                window.endSheet(&panel);
            }
        }
    }

    pub(super) fn challenge(&self, challenge: &NSURLAuthenticationChallenge, done: &Challenged) {
        let space = challenge.protectionSpace();
        // The guard got its password with the proxy. An answer here would bring up a window of macOS.
        if space.isProxy() {
            return done.call((Disposition::CancelAuthenticationChallenge, null_mut()));
        }
        let method = space.authenticationMethod();
        // SAFETY: These names are constants of the system.
        let (trust, password) = unsafe {
            (
                &*method == NSURLAuthenticationMethodServerTrust,
                [
                    NSURLAuthenticationMethodDefault,
                    NSURLAuthenticationMethodHTTPBasic,
                    NSURLAuthenticationMethodHTTPDigest,
                ]
                .contains(&&*method),
            )
        };
        if trust {
            // The system looks at the certificate. A bad one ends the load, and nothing here can change that.
            done.call((Disposition::PerformDefaultHandling, null_mut()));
        } else if password {
            let realm = space.realm().map(|realm| words(&realm)).unwrap_or_default();
            let site = with_port(space.host().to_string(), space.port());
            self.ask(site, Question::Password { realm }, Reply::Password(done.copy()));
        } else {
            // Certificates and accounts of the person are never offered to a website.
            done.call((Disposition::RejectProtectionSpace, null_mut()));
        }
    }
}
