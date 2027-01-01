//! One data store for each profile, and the guard that all its traffic goes through.
use super::{later, Shared};
use crate::{EngineError, Guard, Profile};
use block2::RcBlock;
use objc2::{msg_send, rc::Retained, runtime::NSObject, sel, ClassType, MainThreadMarker};
use objc2_foundation::{NSArray, NSDate, NSError, NSSet, NSString, NSUUID};
use objc2_web_kit::{
    WKPreferences, WKWebsiteDataRecord, WKWebsiteDataStore, WKWebsiteDataTypeCookies,
    WKWebsiteDataTypeIndexedDBDatabases, WKWebsiteDataTypeLocalStorage, WKWebsiteDataTypeServiceWorkerRegistrations,
};
use std::{
    cell::Cell,
    collections::HashMap,
    ffi::{c_char, c_int, c_void, CStr, CString},
    mem::transmute,
    ptr::{null_mut, NonNull},
    rc::{Rc, Weak},
};

pub(super) struct Store {
    pub data: Retained<WKWebsiteDataStore>,
    guard: Guard,
}

#[derive(Default)]
pub(super) struct Profiles {
    /// Kept until the engine ends: WebKit holds on to a store for a while, and its guard may not be set twice.
    kept: HashMap<[u8; 16], Rc<Store>>,
    /// Only the views hold these, so everything in them is gone with the last view.
    private: HashMap<u64, Weak<Store>>,
}

impl Profiles {
    fn find(&self, profile: Profile) -> Option<Rc<Store>> {
        match profile {
            Profile::Kept(id) => self.kept.get(&id).cloned(),
            Profile::Private(number) => self.private.get(&number)?.upgrade(),
        }
    }

    pub fn open(&mut self, mtm: MainThreadMarker, profile: Profile, guard: &Guard) -> Result<Rc<Store>, EngineError> {
        if let Some(store) = self.find(profile) {
            let old = &store.guard;
            if (old.port, &old.user, &old.password) != (guard.port, &guard.user, &guard.password) {
                return Err(EngineError(
                    "The safe connection of this profile changed. Restart the Browser.".into(),
                ));
            }
            return Ok(store);
        }
        let proxy = proxy(guard)
            .ok_or_else(|| EngineError("The safe connection of this profile could not be prepared.".into()))?;
        let data = match profile {
            // WebKit raises an exception for these two.
            Profile::Kept(id) if u128::from_be_bytes(id) <= 1 => {
                return Err(EngineError("This profile has no valid identifier.".into()));
            }
            // SAFETY: The identifier is valid, and `support` made sure that the method exists.
            Profile::Kept(id) => unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&NSUUID::from_bytes(id), mtm) },
            // SAFETY: Called on the main thread, as the marker shows.
            Profile::Private(_) => unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) },
        };
        let proxies = NSArray::from_retained_slice(&[proxy]);
        // SAFETY: The method exists, see `support`, and takes an array of proxy configurations, which this is. Nothing
        // has used the store yet, so no connection can have been made without the guard.
        let () = unsafe { msg_send![&data, setProxyConfigurations: &*proxies] };
        // A service worker can start again when none of its pages is open, and then no view gives it these.
        // SAFETY: Called on the main thread. The method exists, see `support`, and takes preferences.
        unsafe {
            let preferences = WKPreferences::new(mtm);
            super::view::close_gaps(&preferences);
            let () = msg_send![&data, _setServiceWorkerOverridePreferences: &*preferences];
        }
        let store = Rc::new(Store {
            data,
            guard: guard.clone(),
        });
        match profile {
            Profile::Kept(id) => {
                self.kept.insert(id, store.clone());
            }
            Profile::Private(number) => {
                self.private.retain(|_, old| old.strong_count() > 0);
                self.private.insert(number, Rc::downgrade(&store));
            }
        }
        Ok(store)
    }
}

type Done = Rc<Cell<Option<Box<dyn FnOnce(bool)>>>>;

fn finish(done: &Done, worked: bool) {
    if let Some(done) = done.take() {
        done(worked);
    }
}

pub(super) fn erase(shared: &Rc<Shared>, profile: Profile, done: Box<dyn FnOnce(bool)>) {
    let done: Done = Rc::new(Cell::new(Some(done)));
    let store = shared.profiles.borrow().find(profile);
    match (store, profile) {
        (Some(store), _) => empty(&store.data, shared.mtm, done),
        (None, Profile::Kept(id)) if can_keep() => remove(NSUUID::from_bytes(id), shared.mtm, done),
        // Nothing was ever kept.
        (None, _) => later(0.0, move || finish(&done, true)),
    }
}

fn can_keep() -> bool {
    let class = WKWebsiteDataStore::class().metaclass();
    class.responds_to(sel!(removeDataStoreForIdentifier:completionHandler:))
        && class.responds_to(sel!(fetchAllDataStoreIdentifiers:))
}

/// For a profile that is in use. WebKit does not say whether it worked, so this looks at what can identify a person. An
/// open page can write again at once, and then the answer is no, which is true.
fn empty(data: &Retained<WKWebsiteDataStore>, mtm: MainThreadMarker, done: Done) {
    let store = data.clone();
    let erased = RcBlock::new(move || {
        let done = done.clone();
        let looked = RcBlock::new(move |left: NonNull<NSArray<WKWebsiteDataRecord>>| {
            // SAFETY: WebKit passes an array that is alive during this call.
            finish(&done, unsafe { left.as_ref() }.count() == 0);
        });
        // SAFETY: The names are constants of WebKit. The block is copied and called on the main thread.
        unsafe {
            let kinds = NSSet::from_slice(&[
                WKWebsiteDataTypeCookies,
                WKWebsiteDataTypeLocalStorage,
                WKWebsiteDataTypeIndexedDBDatabases,
                WKWebsiteDataTypeServiceWorkerRegistrations,
            ]);
            store.fetchDataRecordsOfTypes_completionHandler(&kinds, &looked);
        }
    });
    // SAFETY: The names come from WebKit itself. The block is copied and called on the main thread.
    unsafe {
        // Also what WebKit does not name in public, such as sites that want encryption and passwords of this session.
        let class = WKWebsiteDataStore::class();
        let all: Retained<NSSet<NSString>> = if class
            .metaclass()
            .responds_to(sel!(_allWebsiteDataTypesIncludingPrivate))
        {
            msg_send![class, _allWebsiteDataTypesIncludingPrivate]
        } else {
            WKWebsiteDataStore::allWebsiteDataTypes(mtm)
        };
        data.removeDataOfTypes_modifiedSince_completionHandler(&all, &NSDate::distantPast(), &erased);
    }
}

/// For a profile that is not in use. Opening its store would use it before it has a guard. WebKit calls it a failure
/// to remove a profile that has nothing on the disk, so this asks first.
fn remove(id: Retained<NSUUID>, mtm: MainThreadMarker, done: Done) {
    let found = RcBlock::new(move |all: NonNull<NSArray<NSUUID>>| {
        // SAFETY: WebKit passes an array that is alive during this call.
        if !unsafe { all.as_ref() }.containsObject(&id) {
            return finish(&done, true);
        }
        let done = done.clone();
        let removed = RcBlock::new(move |error: *mut NSError| finish(&done, error.is_null()));
        // SAFETY: The method exists, see `can_keep`. The block is copied and called on the main thread.
        unsafe { WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(&id, &removed, mtm) };
    });
    // SAFETY: The same as above.
    unsafe { WKWebsiteDataStore::fetchAllDataStoreIdentifiers(&found, mtm) };
}

// Both are in the library that every program on macOS is linked with.
unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
}
const RTLD_LAZY: c_int = 1;

/// The calls that describe a proxy. They start with macOS 14, and a direct link to them would stop the whole
/// application from starting on macOS 12.
pub(super) struct Network {
    endpoint: unsafe extern "C" fn(*const c_char, *const c_char) -> *mut NSObject,
    connect: unsafe extern "C" fn(*mut NSObject, *mut NSObject) -> *mut NSObject,
    password: unsafe extern "C" fn(*mut NSObject, *const c_char, *const c_char),
}

impl Network {
    pub fn load() -> Option<Self> {
        // SAFETY: Both take text that ends with a zero. The library belongs to the system and is never closed.
        let library = unsafe {
            dlopen(
                c"/System/Library/Frameworks/Network.framework/Network".as_ptr(),
                RTLD_LAZY,
            )
        };
        let find = |name: &CStr| {
            if library.is_null() {
                return None;
            }
            // SAFETY: The same as above, and the library is open.
            NonNull::new(unsafe { dlsym(library, name.as_ptr()) }).map(NonNull::as_ptr)
        };
        let endpoint = find(c"nw_endpoint_create_host")?;
        let connect = find(c"nw_proxy_config_create_http_connect")?;
        let password = find(c"nw_proxy_config_set_username_and_password")?;
        // SAFETY: These are the types that the header files of the system give for these three functions.
        unsafe {
            Some(Self {
                endpoint: transmute::<*mut c_void, unsafe extern "C" fn(*const c_char, *const c_char) -> *mut NSObject>(
                    endpoint,
                ),
                connect: transmute::<*mut c_void, unsafe extern "C" fn(*mut NSObject, *mut NSObject) -> *mut NSObject>(
                    connect,
                ),
                password: transmute::<*mut c_void, unsafe extern "C" fn(*mut NSObject, *const c_char, *const c_char)>(
                    password,
                ),
            })
        }
    }
}

/// The password belongs here. When the guard has to ask for it, macOS shows a window of its own and nothing loads.
fn proxy(guard: &Guard) -> Option<Retained<NSObject>> {
    let network = Network::load()?;
    let port = CString::new(guard.port.to_string()).ok()?;
    let user = CString::new(guard.user.as_str()).ok()?;
    let password = CString::new(guard.password.as_str()).ok()?;
    // SAFETY: All text ends with a zero and outlives the calls, which copy it. Both `create` functions return an object
    // that the caller owns, or nothing. No TLS options, because the guard is on this computer.
    unsafe {
        let endpoint = Retained::from_raw((network.endpoint)(c"127.0.0.1".as_ptr(), port.as_ptr()))?;
        let proxy = Retained::from_raw((network.connect)(Retained::as_ptr(&endpoint).cast_mut(), null_mut()))?;
        (network.password)(Retained::as_ptr(&proxy).cast_mut(), user.as_ptr(), password.as_ptr());
        Some(proxy)
    }
}
