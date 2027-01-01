//! Questions of a website that wait for the person. WebKit raises an exception when one is never answered, or twice.
use super::{page::Page, words};
use crate::{Answer, Event, Permission, Question};
use block2::{DynBlock, RcBlock};
use objc2::{rc::Retained, runtime::Bool, DefinedClass};
use objc2_foundation::{
    NSArray, NSBundle, NSString, NSURLAuthenticationChallenge, NSURLAuthenticationMethodDefault,
    NSURLAuthenticationMethodHTTPBasic, NSURLAuthenticationMethodHTTPDigest, NSURLAuthenticationMethodServerTrust,
    NSURLCredential, NSURLCredentialPersistence, NSURLSessionAuthChallengeDisposition as Disposition, NSURL,
};
use objc2_web_kit::{WKMediaCaptureType, WKPermissionDecision, WKSecurityOrigin};
use std::ptr::null_mut;

/// More open questions than this from one page are answered with No.
const MOST_OPEN: usize = 16;

pub(super) type Challenged = DynBlock<dyn Fn(Disposition, *mut NSURLCredential)>;

pub(super) enum Reply {
    Alert(RcBlock<dyn Fn()>),
    Confirm(RcBlock<dyn Fn(Bool)>),
    Prompt(RcBlock<dyn Fn(*mut NSString)>),
    Password(RcBlock<dyn Fn(Disposition, *mut NSURLCredential)>),
    Files(RcBlock<dyn Fn(*mut NSArray<NSURL>)>),
    Capture(RcBlock<dyn Fn(WKPermissionDecision)>),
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
            (Self::Capture(done), Answer::Yes) => done.call((WKPermissionDecision::Grant,)),
            (Self::Capture(done), _) => done.call((WKPermissionDecision::Deny,)),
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
    pub(super) fn ask(&self, site: String, ask: Question, reply: Reply) {
        let pending = Pending::new(reply);
        if self.closed() || self.ivars().questions.borrow().len() >= MOST_OPEN {
            return;
        }
        let id = self.ivars().shared.number();
        self.ivars().questions.borrow_mut().insert(id, pending);
        self.send(Event::Question {
            view: self.id(),
            id,
            site,
            ask,
        });
    }

    /// Cheap, and allowed straight from the event, so the application can turn down a page that never stops asking.
    pub(super) fn answer(&self, question: u64, answer: Answer) {
        let pending = self.ivars().questions.borrow_mut().remove(&question);
        if let Some(pending) = pending {
            pending.answer(answer);
        }
    }

    /// The document that asked is gone.
    pub(super) fn drop_questions(&self) {
        let all = self.ivars().questions.take();
        drop(all);
    }

    pub(super) fn ask_capture(&self, site: String, kind: WKMediaCaptureType, reply: Reply) {
        let (permission, needs) = match kind {
            WKMediaCaptureType::Camera => (Permission::Camera, &["NSCameraUsageDescription"][..]),
            WKMediaCaptureType::Microphone => (Permission::Microphone, &["NSMicrophoneUsageDescription"][..]),
            WKMediaCaptureType::CameraAndMicrophone => (
                Permission::CameraAndMicrophone,
                &["NSCameraUsageDescription", "NSMicrophoneUsageDescription"][..],
            ),
            _ => return drop(Pending::new(reply)),
        };
        // macOS ends a program that reaches for these without the sentence that explains it.
        let bundle = NSBundle::mainBundle();
        if needs
            .iter()
            .any(|key| bundle.objectForInfoDictionaryKey(&NSString::from_str(key)).is_none())
        {
            return drop(Pending::new(reply));
        }
        self.ask(site, Question::Permission(permission), reply);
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
