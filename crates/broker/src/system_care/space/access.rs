//! Permission boundaries for automatic readings. Decide entirely from the
//! components already returned by the parent listing, before stat/read_dir.
use std::path::Path;

#[derive(Clone, Copy)]
pub(super) struct Access {
    pub(super) protected: bool,
    pub(super) drives: bool,
}

impl Access {
    #[cfg(test)]
    pub(super) const FULL: Self = Self {
        protected: true,
        drives: true,
    };

    pub(super) fn omits(self, relative: &Path) -> bool {
        if self.protected {
            return false;
        }
        let mut parts = relative.iter();
        let Some(first) = parts.next() else { return false };
        let lower = |name: &std::ffi::OsStr| name.to_string_lossy().to_ascii_lowercase();
        let root = lower(first);
        let last = relative.file_name().map(lower).unwrap_or_default();
        if super::photo(&last) || matches!(root.as_str(), ".trash" | ".mozilla" | ".thunderbird") {
            return true;
        }
        let Some(second) = parts.next() else { return false };
        let child = lower(second);
        match root.as_str() {
            "library" => match child.as_str() {
                // App data, containers, backup data, account and browser stores
                // stay private by default, including new protected locations.
                "developer" | "android" | "audio" | "sounds" | "pnpm" | "fonts" => false,
                "caches" | "logs" => parts.next().is_some_and(|app| browser(&lower(app))),
                _ => true,
            },
            ".cache" | ".config" => browser(&child),
            "apple" => child == "mobilesync",
            "pictures" => child.ends_with(".photoboothlibrary"),
            _ => false,
        }
    }
}

fn browser(name: &str) -> bool {
    [
        "safari",
        "webkit",
        "firefox",
        "mozilla",
        "chrome",
        "chromium",
        "google",
        "brave",
        "microsoft edge",
        "com.microsoft.edgemac",
        "opera",
        "vivaldi",
        "arc browser",
        "com.thebrowser.browser",
        "duckduckgo",
        "mail",
        "imessage",
        "messages",
        "mobilesync",
        "com.apple.notes",
        "com.apple.photos",
        "addressbook",
    ]
    .iter()
    .any(|needle| name.contains(needle))
}

// Only generic, fixed labels may leave the broker if the OS itself
// refuses access after consent. Missing directories are not denials.
pub(super) fn denial(relative: &Path) -> Option<&'static str> {
    let mut parts = relative.iter();
    if !parts.next()?.to_string_lossy().eq_ignore_ascii_case("Library") {
        return None;
    }
    Some(match parts.next()?.to_string_lossy().to_ascii_lowercase().as_str() {
        "mail" | "mail downloads" => "Mail",
        "messages" => "Messages",
        "safari" => "Safari",
        "containers" | "group containers" => "App containers",
        "application support"
            if parts
                .next()
                .is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case("MobileSync")) =>
        {
            "Phone backups"
        }
        "application support" => "App data",
        _ => return None,
    })
}
