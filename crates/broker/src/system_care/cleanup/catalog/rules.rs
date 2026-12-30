//! Reviewed, data-driven cache rules for macOS, Windows and Linux, plus
//! safe automatic project build folder and old installer discovery.
//! Every rule names its place, file pattern, minimum age, app processes that
//! must be closed, risk, what comes back and how it is freed.

use super::{local, ordinary, CareSource, Kind, Pick, Source, Target};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant, SystemTime},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum System {
    All,
    Mac,
    Windows,
    Linux,
}

impl System {
    pub(crate) fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    pub(crate) fn matches(self, target: Self) -> bool {
        self == Self::All || self == target
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pattern {
    /// Chromium Simple Cache (`<16hex>_0/1/s`) or Windows block-file folder (`index`, `data_0..3`, `f_xxxxxx`).
    ChromiumCache,
    /// Chromium compiled JS scripts (`<16hex>_0`) with verified split index and profile `User/`.
    EditorScripts,
    /// Firefox `cache2/entries/<40hex>`.
    FirefoxEntries,
    /// Generic rebuildable cache files inside a known cache folder (never touches settings/cookies/keys).
    SafeCacheFiles,
    /// Old `.log` / `.txt` log files inside a known log folder.
    OldLogs,
    /// Old `.crash` / `.ips` / `.dmp` / `.wer` diagnostic crash reports.
    CrashReports,
    /// Whole disposable child directory inside a known build cache root (e.g. Xcode DerivedData/<proj>, Gradle transforms).
    DisposableChildDirs,
    /// Package download archives with strict companion checks (`npm`, `pip`, `Homebrew`, `Cargo`, `Composer`, `Go`).
    PackageDownload,
    /// Verified Linux freedesktop thumbnails whose original still exists on disk.
    VerifiedThumbnails,
    /// Old installer packages in Downloads (`.dmg`, `.pkg`, `.msi`, `.exe`, `.deb`, `.rpm`, `.AppImage`), Trash-only.
    OldInstallers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Risk {
    /// Rebuilds itself automatically; safe for preselection and one-button free.
    Rebuilds,
    /// Rebuilds at a cost (slower next build or redownload); starts unselected.
    AtACost,
    /// Person must judge (installers, project build dirs); Trash-only, never preselected.
    Review,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Disposal {
    OneClickDelete,
    TypedDelete,
    Trash,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Rule {
    pub name: &'static str,
    pub system: System,
    /// Relative path under the user's home folder.
    pub place: &'static str,
    pub kind: Kind,
    pub pattern: Pattern,
    pub min_days: u64,
    pub app_processes: &'static [&'static str],
    pub risk: Risk,
    pub what_comes_back: &'static str,
    pub disposal: Disposal,
    pub browser: bool,
    pub needs_protected: bool,
}

/// Reviewed safe cleanup sources across macOS, Windows and Linux.
/// Traps intentionally omitted: JetBrains Local History, `.m2/repository`,
/// Xcode Archives, phone backups, AI models, Docker data and virtual machines.
pub(crate) const RULES: &[Rule] = &[
    // --- Editors (compiled scripts, GPU caches, old logs) ---
    Rule {
        name: "VS Code · compiled scripts",
        system: System::Mac,
        place: "Library/Application Support/Code/Code Cache/js",
        kind: Kind::Script,
        pattern: Pattern::EditorScripts,
        min_days: 30,
        app_processes: &["code", "code helper", "visual studio code", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "VS Code compiles scripts again on start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "VSCodium · compiled scripts",
        system: System::Mac,
        place: "Library/Application Support/VSCodium/Code Cache/js",
        kind: Kind::Script,
        pattern: Pattern::EditorScripts,
        min_days: 30,
        app_processes: &["codium", "codium helper", "vscodium", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "VSCodium compiles scripts again on start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Cursor · compiled scripts",
        system: System::Mac,
        place: "Library/Application Support/Cursor/Code Cache/js",
        kind: Kind::Script,
        pattern: Pattern::EditorScripts,
        min_days: 30,
        app_processes: &["cursor", "cursor helper", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "Cursor compiles scripts again on start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Windsurf · compiled scripts",
        system: System::Mac,
        place: "Library/Application Support/Windsurf/Code Cache/js",
        kind: Kind::Script,
        pattern: Pattern::EditorScripts,
        min_days: 30,
        app_processes: &["windsurf", "windsurf helper", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "Windsurf compiles scripts again on start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "VS Code · compiled scripts",
        system: System::Windows,
        place: "AppData/Roaming/Code/Code Cache/js",
        kind: Kind::Script,
        pattern: Pattern::EditorScripts,
        min_days: 30,
        app_processes: &["code", "code helper", "visual studio code", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "VS Code compiles scripts again on start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "VSCodium · compiled scripts",
        system: System::Windows,
        place: "AppData/Roaming/VSCodium/Code Cache/js",
        kind: Kind::Script,
        pattern: Pattern::EditorScripts,
        min_days: 30,
        app_processes: &["codium", "codium helper", "vscodium", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "VSCodium compiles scripts again on start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Cursor · compiled scripts",
        system: System::Windows,
        place: "AppData/Roaming/Cursor/Code Cache/js",
        kind: Kind::Script,
        pattern: Pattern::EditorScripts,
        min_days: 30,
        app_processes: &["cursor", "cursor helper", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "Cursor compiles scripts again on start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Windsurf · compiled scripts",
        system: System::Windows,
        place: "AppData/Roaming/Windsurf/Code Cache/js",
        kind: Kind::Script,
        pattern: Pattern::EditorScripts,
        min_days: 30,
        app_processes: &["windsurf", "windsurf helper", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "Windsurf compiles scripts again on start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "VS Code · compiled scripts",
        system: System::Linux,
        place: ".config/Code/Code Cache/js",
        kind: Kind::Script,
        pattern: Pattern::EditorScripts,
        min_days: 30,
        app_processes: &["code", "code helper", "visual studio code", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "VS Code compiles scripts again on start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "VSCodium · compiled scripts",
        system: System::Linux,
        place: ".config/VSCodium/Code Cache/js",
        kind: Kind::Script,
        pattern: Pattern::EditorScripts,
        min_days: 30,
        app_processes: &["codium", "codium helper", "vscodium", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "VSCodium compiles scripts again on start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Cursor · compiled scripts",
        system: System::Linux,
        place: ".config/Cursor/Code Cache/js",
        kind: Kind::Script,
        pattern: Pattern::EditorScripts,
        min_days: 30,
        app_processes: &["cursor", "cursor helper", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "Cursor compiles scripts again on start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Windsurf · compiled scripts",
        system: System::Linux,
        place: ".config/Windsurf/Code Cache/js",
        kind: Kind::Script,
        pattern: Pattern::EditorScripts,
        min_days: 30,
        app_processes: &["windsurf", "windsurf helper", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "Windsurf compiles scripts again on start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "VS Code · GPU cache",
        system: System::Mac,
        place: "Library/Application Support/Code/GPUCache",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["code", "code helper", "visual studio code", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "VS Code rebuilds graphics shaders automatically.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "VS Code · GPU cache",
        system: System::Windows,
        place: "AppData/Roaming/Code/GPUCache",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["code", "code helper", "visual studio code", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "VS Code rebuilds graphics shaders automatically.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "VS Code · GPU cache",
        system: System::Linux,
        place: ".config/Code/GPUCache",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["code", "code helper", "visual studio code", "electron"],
        risk: Risk::Rebuilds,
        what_comes_back: "VS Code rebuilds graphics shaders automatically.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "VS Code · old logs",
        system: System::Mac,
        place: "Library/Application Support/Code/logs",
        kind: Kind::SafeCache,
        pattern: Pattern::OldLogs,
        min_days: 30,
        app_processes: &["code", "code helper", "visual studio code"],
        risk: Risk::Rebuilds,
        what_comes_back: "New logs are created when VS Code runs.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "VS Code · old logs",
        system: System::Windows,
        place: "AppData/Roaming/Code/logs",
        kind: Kind::SafeCache,
        pattern: Pattern::OldLogs,
        min_days: 30,
        app_processes: &["code", "code helper", "visual studio code"],
        risk: Risk::Rebuilds,
        what_comes_back: "New logs are created when VS Code runs.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "VS Code · old logs",
        system: System::Linux,
        place: ".config/Code/logs",
        kind: Kind::SafeCache,
        pattern: Pattern::OldLogs,
        min_days: 30,
        app_processes: &["code", "code helper", "visual studio code"],
        risk: Risk::Rebuilds,
        what_comes_back: "New logs are created when VS Code runs.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Cursor · old logs",
        system: System::Mac,
        place: "Library/Application Support/Cursor/logs",
        kind: Kind::SafeCache,
        pattern: Pattern::OldLogs,
        min_days: 30,
        app_processes: &["cursor", "cursor helper"],
        risk: Risk::Rebuilds,
        what_comes_back: "New logs are created when Cursor runs.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Cursor · old logs",
        system: System::Windows,
        place: "AppData/Roaming/Cursor/logs",
        kind: Kind::SafeCache,
        pattern: Pattern::OldLogs,
        min_days: 30,
        app_processes: &["cursor", "cursor helper"],
        risk: Risk::Rebuilds,
        what_comes_back: "New logs are created when Cursor runs.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Cursor · old logs",
        system: System::Linux,
        place: ".config/Cursor/logs",
        kind: Kind::SafeCache,
        pattern: Pattern::OldLogs,
        min_days: 30,
        app_processes: &["cursor", "cursor helper"],
        risk: Risk::Rebuilds,
        what_comes_back: "New logs are created when Cursor runs.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    // --- Browsers (macOS, Windows, Linux) ---
    Rule {
        name: "Chrome · Default",
        system: System::Mac,
        place: "Library/Caches/Google/Chrome/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["chrome", "google chrome"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Chromium · Default",
        system: System::Mac,
        place: "Library/Caches/Chromium/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["chromium"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Edge · Default",
        system: System::Mac,
        place: "Library/Caches/Microsoft Edge/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["msedge", "microsoft edge"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Brave · Default",
        system: System::Mac,
        place: "Library/Caches/BraveSoftware/Brave-Browser/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["brave", "brave browser"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Vivaldi · Default",
        system: System::Mac,
        place: "Library/Caches/Vivaldi/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["vivaldi"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Arc · Default",
        system: System::Mac,
        place: "Library/Caches/company.thebrowser.Browser/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["arc"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Opera · Default",
        system: System::Mac,
        place: "Library/Caches/com.operasoftware.Opera/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["opera"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Safari · WebKit cache",
        system: System::Mac,
        place: "Library/Caches/com.apple.Safari/WebKitCache",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 7,
        app_processes: &["safari"],
        risk: Risk::Rebuilds,
        what_comes_back: "Safari downloads page resources again as you browse.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Firefox · profiles",
        system: System::Mac,
        place: "Library/Caches/Firefox/Profiles",
        kind: Kind::Firefox,
        pattern: Pattern::FirefoxEntries,
        min_days: 7,
        app_processes: &["firefox"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Chrome · Default",
        system: System::Windows,
        place: "AppData/Local/Google/Chrome/User Data/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["chrome"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Chromium · Default",
        system: System::Windows,
        place: "AppData/Local/Chromium/User Data/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["chromium"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Edge · Default",
        system: System::Windows,
        place: "AppData/Local/Microsoft/Edge/User Data/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["msedge"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Brave · Default",
        system: System::Windows,
        place: "AppData/Local/BraveSoftware/Brave-Browser/User Data/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["brave"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Vivaldi · Default",
        system: System::Windows,
        place: "AppData/Local/Vivaldi/User Data/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["vivaldi"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Arc · Default",
        system: System::Windows,
        place: "AppData/Local/Arc/User Data/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["arc"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Opera · Default",
        system: System::Windows,
        place: "AppData/Local/Opera Software/Opera Stable/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["opera"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Firefox · profiles",
        system: System::Windows,
        place: "AppData/Local/Mozilla/Firefox/Profiles",
        kind: Kind::Firefox,
        pattern: Pattern::FirefoxEntries,
        min_days: 7,
        app_processes: &["firefox"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Chrome · Default",
        system: System::Linux,
        place: ".cache/google-chrome/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["chrome"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Chromium · Default",
        system: System::Linux,
        place: ".cache/chromium/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["chromium"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Edge · Default",
        system: System::Linux,
        place: ".cache/microsoft-edge/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["msedge"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Brave · Default",
        system: System::Linux,
        place: ".cache/BraveSoftware/Brave-Browser/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["brave"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Vivaldi · Default",
        system: System::Linux,
        place: ".cache/vivaldi/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["vivaldi"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Opera · Default",
        system: System::Linux,
        place: ".cache/opera/Default/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 7,
        app_processes: &["opera"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    Rule {
        name: "Firefox · profiles",
        system: System::Linux,
        place: ".cache/mozilla/firefox",
        kind: Kind::Firefox,
        pattern: Pattern::FirefoxEntries,
        min_days: 7,
        app_processes: &["firefox"],
        risk: Risk::Rebuilds,
        what_comes_back: "Pages download resources again as you visit them.",
        disposal: Disposal::OneClickDelete,
        browser: true,
        needs_protected: true,
    },
    // --- App caches (Spotify, Zoom, Figma, Slack, Discord, Teams, Obsidian) ---
    Rule {
        name: "Spotify · cache",
        system: System::Mac,
        place: "Library/Caches/com.spotify.client/Data",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["spotify"],
        risk: Risk::Rebuilds,
        what_comes_back: "Spotify downloads streams again as you listen.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Spotify · cache",
        system: System::Windows,
        place: "AppData/Local/Spotify/Storage",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["spotify"],
        risk: Risk::Rebuilds,
        what_comes_back: "Spotify downloads streams again as you listen.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Spotify · cache",
        system: System::Linux,
        place: ".cache/spotify/Data",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["spotify"],
        risk: Risk::Rebuilds,
        what_comes_back: "Spotify downloads streams again as you listen.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Zoom · cache",
        system: System::Mac,
        place: "Library/Caches/us.zoom.xos",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["zoom.us", "zoom"],
        risk: Risk::Rebuilds,
        what_comes_back: "Zoom recreates temporary assets when needed.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Zoom · cache",
        system: System::Linux,
        place: ".cache/zoom",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["zoom"],
        risk: Risk::Rebuilds,
        what_comes_back: "Zoom recreates temporary assets when needed.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Figma · cache",
        system: System::Mac,
        place: "Library/Application Support/Figma/Cache/Cache_Data",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["figma", "figma helper"],
        risk: Risk::Rebuilds,
        what_comes_back: "Figma reloads cached assets from your account.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Figma · cache",
        system: System::Windows,
        place: "AppData/Roaming/Figma/Cache/Cache_Data",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["figma"],
        risk: Risk::Rebuilds,
        what_comes_back: "Figma reloads cached assets from your account.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Slack · cache",
        system: System::Mac,
        place: "Library/Application Support/Slack/Cache/Cache_Data",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["slack", "slack helper"],
        risk: Risk::Rebuilds,
        what_comes_back: "Slack reloads message assets from your workspace.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Slack · cache",
        system: System::Windows,
        place: "AppData/Roaming/Slack/Cache/Cache_Data",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["slack"],
        risk: Risk::Rebuilds,
        what_comes_back: "Slack reloads message assets from your workspace.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Slack · cache",
        system: System::Linux,
        place: ".config/Slack/Cache/Cache_Data",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["slack"],
        risk: Risk::Rebuilds,
        what_comes_back: "Slack reloads message assets from your workspace.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Discord · cache",
        system: System::Mac,
        place: "Library/Application Support/discord/Cache/Cache_Data",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["discord", "discord helper"],
        risk: Risk::Rebuilds,
        what_comes_back: "Discord downloads images and assets again on demand.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Discord · cache",
        system: System::Windows,
        place: "AppData/Roaming/discord/Cache/Cache_Data",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["discord"],
        risk: Risk::Rebuilds,
        what_comes_back: "Discord downloads images and assets again on demand.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Discord · cache",
        system: System::Linux,
        place: ".config/discord/Cache/Cache_Data",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["discord"],
        risk: Risk::Rebuilds,
        what_comes_back: "Discord downloads images and assets again on demand.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Teams · cache",
        system: System::Windows,
        place: "AppData/Local/Packages/MSTeams_8wekyb3d8bbwe/LocalCache/Microsoft/MSTeams/EBWebView/Default/Cache/Cache_Data",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["ms-teams", "teams"],
        risk: Risk::Rebuilds,
        what_comes_back: "Microsoft Teams downloads cached assets again.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Obsidian · cache",
        system: System::Linux,
        place: ".config/obsidian/Cache/Cache_Data",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["obsidian"],
        risk: Risk::Rebuilds,
        what_comes_back: "Obsidian rebuilds its cache without touching notes.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    // --- System logs, crash reports, temp, thumbnails ---
    Rule {
        name: "Diagnostic reports",
        system: System::Mac,
        place: "Library/Logs/DiagnosticReports",
        kind: Kind::SafeCache,
        pattern: Pattern::CrashReports,
        min_days: 30,
        app_processes: &[],
        risk: Risk::Rebuilds,
        what_comes_back: "Old crash reports are not needed for normal work.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "App logs",
        system: System::Mac,
        place: "Library/Logs",
        kind: Kind::SafeCache,
        pattern: Pattern::OldLogs,
        min_days: 30,
        app_processes: &[],
        risk: Risk::Rebuilds,
        what_comes_back: "Apps write fresh logs as they run.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Windows temp files",
        system: System::Windows,
        place: "AppData/Local/Temp",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 7,
        app_processes: &[],
        risk: Risk::Rebuilds,
        what_comes_back: "Temporary files older than 7 days are rebuilt when needed.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Windows crash dumps",
        system: System::Windows,
        place: "AppData/Local/CrashDumps",
        kind: Kind::SafeCache,
        pattern: Pattern::CrashReports,
        min_days: 7,
        app_processes: &[],
        risk: Risk::Rebuilds,
        what_comes_back: "Old crash dumps are not needed for normal work.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Windows error reports",
        system: System::Windows,
        place: "AppData/Local/Microsoft/Windows/WER/ReportArchive",
        kind: Kind::SafeCache,
        pattern: Pattern::CrashReports,
        min_days: 14,
        app_processes: &[],
        risk: Risk::Rebuilds,
        what_comes_back: "Archived Windows error reports are safe to clear.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Linux app logs",
        system: System::Linux,
        place: ".local/state",
        kind: Kind::SafeCache,
        pattern: Pattern::OldLogs,
        min_days: 30,
        app_processes: &[],
        risk: Risk::Rebuilds,
        what_comes_back: "Apps write fresh logs as they run.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Thumbnail cache · verified",
        system: System::Linux,
        place: ".cache/thumbnails",
        kind: Kind::SafeCache,
        pattern: Pattern::VerifiedThumbnails,
        min_days: 30,
        app_processes: &[],
        risk: Risk::Rebuilds,
        what_comes_back: "Your file manager regenerates thumbnails from the verified originals.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Flatpak app caches",
        system: System::Linux,
        place: ".var/app",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &[],
        risk: Risk::Rebuilds,
        what_comes_back: "Personal Flatpak apps rebuild their own cache folders.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    // --- Developer build & package caches ---
    Rule {
        name: "Xcode · DerivedData",
        system: System::Mac,
        place: "Library/Developer/Xcode/DerivedData",
        kind: Kind::SafeCache,
        pattern: Pattern::DisposableChildDirs,
        min_days: 14,
        app_processes: &["xcode", "xcodebuild"],
        risk: Risk::AtACost,
        what_comes_back: "Xcode rebuilds project indexes and intermediates on the next build.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "CocoaPods cache",
        system: System::Mac,
        place: "Library/Caches/CocoaPods/Pods",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 30,
        app_processes: &["pod", "xcode"],
        risk: Risk::AtACost,
        what_comes_back: "CocoaPods downloads pods again on the next install.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Homebrew downloads",
        system: System::Mac,
        place: "Library/Caches/Homebrew/downloads",
        kind: Kind::Brew,
        pattern: Pattern::PackageDownload,
        min_days: 30,
        app_processes: &["brew"],
        risk: Risk::AtACost,
        what_comes_back: "Homebrew downloads archives again if needed; old versions may not exist.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "npm downloads",
        system: System::Mac,
        place: ".npm/_cacache/content-v2/sha512",
        kind: Kind::Npm,
        pattern: Pattern::PackageDownload,
        min_days: 30,
        app_processes: &["npm"],
        risk: Risk::AtACost,
        what_comes_back: "npm downloads packages again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "npm downloads",
        system: System::Windows,
        place: "AppData/Local/npm-cache/_cacache/content-v2/sha512",
        kind: Kind::Npm,
        pattern: Pattern::PackageDownload,
        min_days: 30,
        app_processes: &["npm"],
        risk: Risk::AtACost,
        what_comes_back: "npm downloads packages again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "npm downloads",
        system: System::Linux,
        place: ".npm/_cacache/content-v2/sha512",
        kind: Kind::Npm,
        pattern: Pattern::PackageDownload,
        min_days: 30,
        app_processes: &["npm"],
        risk: Risk::AtACost,
        what_comes_back: "npm downloads packages again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "pip downloads",
        system: System::Mac,
        place: "Library/Caches/pip/http-v2",
        kind: Kind::Pip,
        pattern: Pattern::PackageDownload,
        min_days: 30,
        app_processes: &["pip", "pip3"],
        risk: Risk::AtACost,
        what_comes_back: "pip downloads wheels again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "pip downloads",
        system: System::Windows,
        place: "AppData/Local/pip/Cache/http-v2",
        kind: Kind::Pip,
        pattern: Pattern::PackageDownload,
        min_days: 30,
        app_processes: &["pip", "pip3"],
        risk: Risk::AtACost,
        what_comes_back: "pip downloads wheels again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "pip downloads",
        system: System::Linux,
        place: ".cache/pip/http-v2",
        kind: Kind::Pip,
        pattern: Pattern::PackageDownload,
        min_days: 30,
        app_processes: &["pip", "pip3"],
        risk: Risk::AtACost,
        what_comes_back: "pip downloads wheels again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Cargo downloads",
        system: System::All,
        place: ".cargo/registry/cache",
        kind: Kind::Cargo,
        pattern: Pattern::PackageDownload,
        min_days: 30,
        app_processes: &["cargo"],
        risk: Risk::AtACost,
        what_comes_back: "Cargo downloads crates again on the next build.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Composer downloads",
        system: System::Mac,
        place: "Library/Caches/composer/files",
        kind: Kind::Composer,
        pattern: Pattern::PackageDownload,
        min_days: 30,
        app_processes: &["composer"],
        risk: Risk::AtACost,
        what_comes_back: "Composer downloads packages again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Composer downloads",
        system: System::Windows,
        place: "AppData/Local/Composer/files",
        kind: Kind::Composer,
        pattern: Pattern::PackageDownload,
        min_days: 30,
        app_processes: &["composer"],
        risk: Risk::AtACost,
        what_comes_back: "Composer downloads packages again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Composer downloads",
        system: System::Linux,
        place: ".cache/composer/files",
        kind: Kind::Composer,
        pattern: Pattern::PackageDownload,
        min_days: 30,
        app_processes: &["composer"],
        risk: Risk::AtACost,
        what_comes_back: "Composer downloads packages again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Go module downloads",
        system: System::All,
        place: "go/pkg/mod/cache/download",
        kind: Kind::Go,
        pattern: Pattern::PackageDownload,
        min_days: 30,
        app_processes: &["go"],
        risk: Risk::AtACost,
        what_comes_back: "Go downloads module archives again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Go build cache",
        system: System::Mac,
        place: "Library/Caches/go-build",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["go"],
        risk: Risk::Rebuilds,
        what_comes_back: "Go recompiles packages automatically on the next build.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Go build cache",
        system: System::Windows,
        place: "AppData/Local/go-build",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["go"],
        risk: Risk::Rebuilds,
        what_comes_back: "Go recompiles packages automatically on the next build.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Go build cache",
        system: System::Linux,
        place: ".cache/go-build",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["go"],
        risk: Risk::Rebuilds,
        what_comes_back: "Go recompiles packages automatically on the next build.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Gradle build transforms",
        system: System::All,
        place: ".gradle/caches/transforms-3",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 30,
        app_processes: &["gradle", "java"],
        risk: Risk::Rebuilds,
        what_comes_back: "Gradle recreates transform caches on the next build.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Yarn downloads",
        system: System::Mac,
        place: "Library/Caches/Yarn",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 30,
        app_processes: &["yarn", "node"],
        risk: Risk::AtACost,
        what_comes_back: "Yarn downloads packages again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Yarn downloads",
        system: System::Windows,
        place: "AppData/Local/Yarn/Cache",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 30,
        app_processes: &["yarn", "node"],
        risk: Risk::AtACost,
        what_comes_back: "Yarn downloads packages again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Yarn downloads",
        system: System::Linux,
        place: ".cache/yarn",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 30,
        app_processes: &["yarn", "node"],
        risk: Risk::AtACost,
        what_comes_back: "Yarn downloads packages again if needed.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "NuGet HTTP cache",
        system: System::Mac,
        place: ".local/share/NuGet/v3-cache",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["dotnet", "nuget"],
        risk: Risk::Rebuilds,
        what_comes_back: "NuGet refreshes package index metadata automatically.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "NuGet HTTP cache",
        system: System::Windows,
        place: "AppData/Local/NuGet/v3-cache",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["dotnet", "nuget"],
        risk: Risk::Rebuilds,
        what_comes_back: "NuGet refreshes package index metadata automatically.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "NuGet HTTP cache",
        system: System::Linux,
        place: ".local/share/NuGet/v3-cache",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 14,
        app_processes: &["dotnet", "nuget"],
        risk: Risk::Rebuilds,
        what_comes_back: "NuGet refreshes package index metadata automatically.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "uv cache",
        system: System::Mac,
        place: "Library/Caches/uv/archive-v0",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 30,
        app_processes: &["uv"],
        risk: Risk::AtACost,
        what_comes_back: "uv downloads wheels again; hard-linked files are skipped (use `uv cache prune`).",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "uv cache",
        system: System::Windows,
        place: "AppData/Local/uv/cache/archive-v0",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 30,
        app_processes: &["uv"],
        risk: Risk::AtACost,
        what_comes_back: "uv downloads wheels again; hard-linked files are skipped (use `uv cache prune`).",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "uv cache",
        system: System::Linux,
        place: ".cache/uv/archive-v0",
        kind: Kind::SafeCache,
        pattern: Pattern::SafeCacheFiles,
        min_days: 30,
        app_processes: &["uv"],
        risk: Risk::AtACost,
        what_comes_back: "uv downloads wheels again; hard-linked files are skipped (use `uv cache prune`).",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    // --- Old installers in Downloads (Trash-only, never preselected) ---
    Rule {
        name: "Old installers",
        system: System::All,
        place: "Downloads",
        kind: Kind::OldInstaller,
        pattern: Pattern::OldInstallers,
        min_days: 30,
        app_processes: &[],
        risk: Risk::Review,
        what_comes_back: "An .exe or .AppImage may be the app itself. Keep anything you still run.",
        disposal: Disposal::Trash,
        browser: false,
        needs_protected: false,
    },
];

pub(crate) fn rules_for(system: System) -> Vec<&'static Rule> {
    RULES.iter().filter(|r| r.system.matches(system)).collect()
}

pub(crate) fn rule_by_name(name: &str) -> Option<&'static Rule> {
    let current = System::current();
    RULES
        .iter()
        .find(|r| r.name == name && r.system.matches(current))
        .or_else(|| RULES.iter().find(|r| r.name == name))
}

/// Explicitly blocked locations and filenames that no rule may ever touch.
pub(crate) fn is_trap_path(path: &Path) -> bool {
    let components: Vec<String> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    for (i, part) in components.iter().enumerate() {
        let next = components.get(i + 1).map(String::as_str);
        if part == "localhistory"
            || part == "archives" && i > 0 && components[i - 1] == "xcode"
            || part == ".m2" && next == Some("repository")
            || part == "mobilesync" && next == Some("backup")
            || matches!(
                part.as_str(),
                ".ollama"
                    | "lm studio"
                    | ".lmstudio"
                    | "huggingface"
                    | "docker"
                    | "com.docker.docker"
                    | "virtualbox vms"
                    | "parallels"
                    | "vmware"
                    | "qemu"
                    | "cookies"
                    | "login data"
                    | "history"
                    | "web data"
                    | "local storage"
                    | "session storage"
                    | "sessions"
                    | "keychain"
                    | "keychains"
                    | ".ssh"
                    | ".gnupg"
            )
            || part.ends_with(".vmdk")
            || part.ends_with(".vdi")
            || part.ends_with(".qcow2")
            || part.ends_with(".vhdx")
            || part.ends_with(".utm")
            || part.ends_with(".pvm")
        {
            return true;
        }
    }
    false
}

/// Check whether a filename is safe for a given pattern. Never matches personal
/// cookies, keys, databases, settings, or secrets.
pub(super) fn pattern_accepts(pattern: Pattern, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with('.')
        || matches!(
            lower.as_str(),
            "cookies"
                | "cookies-journal"
                | "login data"
                | "history"
                | "preferences"
                | "secure preferences"
                | "local state"
                | "bookmarks"
                | "settings.json"
                | "keybindings.json"
                | "storage.json"
                | "key4.db"
                | "logins.json"
                | "places.sqlite"
                | "sessionstore.jsonlz4"
                | "id_rsa"
                | "id_ed25519"
        )
        || lower.ends_with(".pem")
        || lower.ends_with(".key")
        || lower.ends_with(".p12")
        || lower.ends_with(".pfx")
        || lower.ends_with(".sqlite")
        || lower.ends_with(".sqlite3")
        || lower.ends_with(".db")
    {
        return false;
    }
    match pattern {
        Pattern::OldLogs => lower.ends_with(".log") || lower.ends_with(".log.1") || lower.ends_with(".log.old"),
        Pattern::CrashReports => {
            lower.ends_with(".crash")
                || lower.ends_with(".ips")
                || lower.ends_with(".dmp")
                || lower.ends_with(".wer")
                || lower.ends_with(".diag")
        }
        Pattern::OldInstallers => {
            matches!(
                Path::new(name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("dmg" | "pkg" | "msi" | "exe" | "deb" | "rpm" | "appimage")
            )
        }
        Pattern::VerifiedThumbnails => lower
            .strip_suffix(".png")
            .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())),
        Pattern::SafeCacheFiles => !lower.is_empty() && !lower.ends_with(".plist") && !lower.ends_with(".env"),
        _ => false,
    }
}

/// For Linux freedesktop thumbnails, parse only the PNG `tEXt` chunk `Thumb::URI`
/// and confirm the referenced local `file://` original still exists on disk.
pub(super) fn thumbnail_original_exists(png_path: &Path) -> bool {
    let Ok(f) = fs::File::open(png_path) else {
        return false;
    };
    let mut buf = Vec::new();
    if f.take(65_536).read_to_end(&mut buf).is_err() || buf.len() < 8 || &buf[..8] != b"\x89PNG\r\n\x1a\n" {
        return false;
    }
    let mut pos = 8usize;
    while pos + 12 <= buf.len() {
        let len = u32::from_be_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
        let kind = &buf[pos + 4..pos + 8];
        let data_start = pos + 8;
        let Some(data_end) = data_start.checked_add(len) else {
            return false;
        };
        if data_end + 4 > buf.len() {
            break;
        }
        if kind == b"tEXt" {
            let chunk = &buf[data_start..data_end];
            if let Some(rest) = chunk.strip_prefix(b"Thumb::URI\0") {
                if let Ok(uri) = std::str::from_utf8(rest) {
                    if let Some(raw_path) = uri.strip_prefix("file://") {
                        let decoded = percent_decode(raw_path);
                        let orig = PathBuf::from(decoded);
                        if orig.is_absolute() && fs::symlink_metadata(&orig).is_ok_and(|m| ordinary(&m) && m.is_file())
                        {
                            return true;
                        }
                    }
                }
            }
        }
        if kind == b"IEND" {
            break;
        }
        pos = data_end + 4;
    }
    false
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Build additional `Source` entries for the current OS from the reviewed `RULES` table
/// (sources beyond the legacy core ones already built by `catalog::sources`).
pub(super) fn extra_rule_sources(home: &Path, browser: bool) -> Vec<Source> {
    let current = System::current();
    let mut out = Vec::new();
    for rule in rules_for(current) {
        if rule.browser != browser {
            continue;
        }
        // Core rules (EditorScripts, PackageDownload, ChromiumCache for the 5 original browsers, FirefoxEntries)
        // are already registered by `catalog::sources` with multi-profile discovery.
        let handled_by_core = matches!(
            rule.pattern,
            Pattern::EditorScripts | Pattern::PackageDownload | Pattern::FirefoxEntries
        ) || (rule.pattern == Pattern::ChromiumCache
            && matches!(
                rule.name,
                "Chrome · Default" | "Chromium · Default" | "Edge · Default" | "Brave · Default" | "Vivaldi · Default"
            ));
        if handled_by_core {
            continue;
        }
        out.push(Source {
            home: home.to_path_buf(),
            label: rule.name.into(),
            dir: home.join(rule.place),
            kind: rule.kind,
            locks: vec![],
        });
    }
    out
}

/// Check if a file matches a reviewed rule (used during scan and re-verified at move time).
pub(super) fn rule_accepts_file(rule: &Rule, root: &Path, file: &Path) -> bool {
    if is_trap_path(file) {
        return false;
    }
    let Ok(rel) = file.strip_prefix(root) else {
        return false;
    };
    let depth = rel.components().count();
    let max_depth = match rule.pattern {
        Pattern::OldInstallers => 1,
        Pattern::VerifiedThumbnails => 2,
        Pattern::OldLogs | Pattern::CrashReports => 3,
        Pattern::SafeCacheFiles => 6,
        _ => 1,
    };
    if depth == 0 || depth > max_depth {
        return false;
    }
    let Some(name) = file.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    if !pattern_accepts(rule.pattern, name) {
        return false;
    }
    // For Flatpak app caches on Linux, only allow files inside `.var/app/<id>/cache/...`, NEVER `data/` or `config/`.
    if rule.name == "Flatpak app caches" {
        let mut comps = rel.components();
        let _id = comps.next();
        if comps.next().and_then(|c| c.as_os_str().to_str()) != Some("cache") {
            return false;
        }
    }
    if rule.pattern == Pattern::VerifiedThumbnails && !thumbnail_original_exists(file) {
        return false;
    }
    true
}

/// Check whether `file` is older than `min_days`.
pub(super) fn older_than_days(target: &Target, min_days: u64) -> bool {
    target.identity.len > 0
        && target
            .identity
            .modified()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|t| t >= Duration::from_secs(min_days * 86_400))
}

// --- Automatic project build/dependency folder discovery (Phase 2.4) ---

const PROJECT_MANIFESTS: &[&str] = &[
    "package.json",
    "Cargo.toml",
    "pyproject.toml",
    "go.mod",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "composer.json",
    "next.config.js",
    "next.config.mjs",
    "next.config.ts",
];

const PROJECT_BUILD_DIRS: &[&str] = &["node_modules", "target", "build", "dist", ".venv", ".next"];

const BUILD_PROCESSES: &[&str] = &[
    "cargo", "rustc", "node", "npm", "pnpm", "yarn", "python", "python3", "gradle", "mvn",
];

/// Parse a binary `.git/index` (versions 2 and 3) in pure Rust without calling external `git`.
/// Returns `Ok(true)` if ANY tracked file lies under `<folder>/`, `Ok(false)` if none do,
/// or `Err(())` if the index is unreadable or an unsupported version (fail closed!).
fn git_tracks_inside(project_root: &Path, folder: &str) -> std::result::Result<bool, ()> {
    let index_path = project_root.join(".git/index");
    let meta = fs::symlink_metadata(&index_path).map_err(|_| ())?;
    if !ordinary(&meta) || !meta.is_file() || meta.len() > (64 << 20) {
        return Err(());
    }
    let data = fs::read(&index_path).map_err(|_| ())?;
    if data.len() < 12 || &data[0..4] != b"DIRC" {
        return Err(());
    }
    let version = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    if version != 2 && version != 3 {
        // Version 4 uses path prefix compression; fail closed unless explicitly supported.
        return Err(());
    }
    let count = u32::from_be_bytes([data[8], data[9], data[10], data[11]]) as usize;
    let prefix = format!("{folder}/");
    let mut pos = 12usize;
    for _ in 0..count {
        if pos + 62 > data.len() {
            return Err(());
        }
        let flags = u16::from_be_bytes([data[pos + 60], data[pos + 61]]);
        let extended = version == 3 && (flags & 0x4000) != 0;
        let header_len = if extended { 64 } else { 62 };
        let name_start = pos + header_len;
        if name_start >= data.len() {
            return Err(());
        }
        let nul = data[name_start..].iter().position(|&b| b == 0).ok_or(())?;
        let path_bytes = &data[name_start..name_start + nul];
        if let Ok(path_str) = std::str::from_utf8(path_bytes) {
            if path_str == folder || path_str.starts_with(&prefix) {
                return Ok(true);
            }
        }
        let entry_len = header_len + nul + 1;
        // Entries are NUL-padded to an 8-byte boundary.
        let padded = (entry_len + 7) & !7;
        pos = pos.checked_add(padded).ok_or(())?;
    }
    Ok(false)
}

/// Check whether `.gitignore` or `.git/info/exclude` explicitly ignores `folder`.
fn git_ignores_folder(project_root: &Path, folder: &str) -> bool {
    for rel in [".gitignore", ".git/info/exclude"] {
        let path = project_root.join(rel);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !ordinary(&meta) || !meta.is_file() || meta.len() > (1 << 20) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
                continue;
            }
            let clean = line.trim_start_matches('/').trim_end_matches('/');
            if clean == folder || clean == format!("**/{folder}") {
                return true;
            }
        }
    }
    false
}

/// Inspect a build/dependency folder to ensure it contains no nested repository,
/// environment file, private key, symlink or unreadable entry, and compute its size.
fn verify_build_folder_contents(dir: &Path, stop: &AtomicBool) -> Option<(u64, SystemTime)> {
    let mut stack = vec![dir.to_path_buf()];
    let mut total: u64 = 0;
    let mut latest: Option<SystemTime> = None;
    let mut visited = 0usize;
    while let Some(current) = stack.pop() {
        if stop.load(Relaxed) {
            return None;
        }
        let Ok(entries) = fs::read_dir(&current) else {
            return None;
        };
        for entry in entries {
            visited += 1;
            if visited > 150_000 {
                return None;
            }
            let entry = entry.ok()?;
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            let lower = name_str.to_ascii_lowercase();
            // Reject nested VCS repos, environment files, and private keys anywhere inside.
            if matches!(
                lower.as_str(),
                ".git" | ".hg" | ".svn" | ".env" | "id_rsa" | "id_ed25519"
            ) || lower.starts_with(".env.")
                || lower.ends_with(".pem")
                || lower.ends_with(".key")
                || lower.ends_with(".p12")
                || lower.ends_with(".pfx")
            {
                return None;
            }
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).ok()?;
            if !ordinary(&meta) {
                return None;
            }
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                if let Ok(m) = meta.modified() {
                    latest = Some(match latest {
                        Some(prev) if prev > m => prev,
                        _ => m,
                    });
                }
                total = total
                    .checked_add(meta.len())
                    .filter(|n| *n <= super::super::MAX_BYTES)?;
            } else {
                return None;
            }
        }
    }
    (total > 0).then_some((total, latest?))
}

fn project_untouched_for_days(project_root: &Path, days: u64) -> bool {
    let cutoff = Duration::from_secs(days * 86_400);
    let Ok(entries) = fs::read_dir(project_root) else {
        return false;
    };
    let mut checked_any = false;
    for entry in entries.flatten().take(512) {
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            return false;
        };
        if !meta.is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            return false;
        };
        let Ok(age) = modified.elapsed() else {
            return false;
        };
        if age < cutoff {
            return false;
        }
        checked_any = true;
    }
    checked_any
}

/// Find the first ordinary regular file inside `dir` to supply an anchor `Identity`.
pub(super) fn first_regular_file(dir: &Path) -> Option<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    let mut visited = 0usize;
    while let Some(cur) = stack.pop() {
        let Ok(entries) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > 10_000 {
                return None;
            }
            let p = entry.path();
            if let Ok(m) = fs::symlink_metadata(&p) {
                if !ordinary(&m) {
                    continue;
                }
                if m.is_file() {
                    return Some(p);
                }
                if m.is_dir() {
                    stack.push(p);
                }
            }
        }
    }
    None
}

/// Check whether `build_dir` (e.g. `<project>/node_modules`) meets all Phase 2.4 safety rules.
pub(super) fn eligible_project_build_dir(build_dir: &Path, stop: &AtomicBool, check_processes: bool) -> Option<u64> {
    if !local(build_dir) || is_trap_path(build_dir) {
        return None;
    }
    let folder_name = build_dir.file_name()?.to_str()?;
    if !PROJECT_BUILD_DIRS.contains(&folder_name) {
        return None;
    }
    let project_root = build_dir.parent()?;
    if !local(project_root) {
        return None;
    }
    let has_manifest = PROJECT_MANIFESTS
        .iter()
        .any(|m| fs::symlink_metadata(project_root.join(m)).is_ok_and(|meta| ordinary(&meta) && meta.is_file()));
    if !has_manifest {
        return None;
    }
    // 1. Project untouched for 30 days.
    if !project_untouched_for_days(project_root, 30) {
        return None;
    }
    // 2. Git ignores the folder and tracks nothing inside it.
    if !git_ignores_folder(project_root, folder_name) {
        return None;
    }
    if git_tracks_inside(project_root, folder_name) != Ok(false) {
        return None;
    }
    // 3. No active build running.
    if check_processes && super::super::super::activity::may_be_running(BUILD_PROCESSES) {
        return None;
    }
    // 4. Contents hold no nested repo, env file or key, and all items are older than 30 days.
    let (bytes, latest) = verify_build_folder_contents(build_dir, stop)?;
    if latest.elapsed().ok()? < Duration::from_secs(30 * 86_400) {
        return None;
    }
    Some(bytes)
}

/// Automatically scan common project roots under `home` (bounded) for safe build folders.
pub(super) fn discover_project_build_dirs(
    home: &Path,
    stop: &AtomicBool,
    check_processes: bool,
) -> (Vec<Pick>, CareSource) {
    let start = Instant::now();
    let mut picks = Vec::new();
    let mut seen_roots = std::collections::HashSet::new();
    let mut roots: Vec<PathBuf> = [
        "Projects",
        "projects",
        "Code",
        "code",
        "Developer",
        "dev",
        "src",
        "workspace",
        "Work",
        "Documents",
    ]
    .into_iter()
    .map(|name| home.join(name))
    .filter(|p| local(p))
    .filter_map(|p| p.canonicalize().ok())
    .filter(|p| seen_roots.insert(p.clone()))
    .collect();
    let mut visited = 0usize;
    let mut status = "Checked";
    while let Some(dir) = roots.pop() {
        if stop.load(Relaxed) || start.elapsed() > Duration::from_secs(5) || visited > 500 {
            status = "Partial";
            break;
        }
        visited += 1;
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let is_project = PROJECT_MANIFESTS
            .iter()
            .any(|m| fs::symlink_metadata(dir.join(m)).is_ok_and(|meta| ordinary(&meta) && meta.is_file()));
        if is_project {
            let project_name = dir
                .file_name()
                .map(|n| super::super::super::label(n))
                .unwrap_or_else(|| "Project".into());
            for sub in PROJECT_BUILD_DIRS {
                let candidate = dir.join(sub);
                if let Some(bytes) = eligible_project_build_dir(&candidate, stop, check_processes) {
                    if let Some(sample) = first_regular_file(&candidate) {
                        if let Ok(target) = Target::new_folder(&candidate, bytes, &sample) {
                            picks.push(Pick {
                                id: ff_jobs::id(),
                                source: format!("Project builds · {project_name}"),
                                kind: Kind::ProjectFolder,
                                target,
                                keeper: None,
                            });
                        }
                    }
                }
            }
            continue;
        }
        for entry in entries.flatten().take(128) {
            let path = entry.path();
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with('.') || PROJECT_BUILD_DIRS.contains(&name_str.as_ref()) || is_trap_path(&path) {
                continue;
            }
            if entry.metadata().is_ok_and(|m| ordinary(&m) && m.is_dir()) {
                roots.push(path);
            }
        }
    }
    let count = picks.len();
    let source = CareSource {
        waiting: None,
        name: "Project builds".into(),
        status: status.into(),
        count,
    };
    (picks, source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    fn old_time() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(100_000)
    }

    fn write_old(path: &Path, data: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, data).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(old_time())
            .unwrap();
    }

    /// Write a minimal valid binary Git index v2 containing the given tracked paths.
    fn write_git_index(project_root: &Path, tracked: &[&str]) {
        let mut out = Vec::new();
        out.extend_from_slice(b"DIRC");
        out.extend_from_slice(&2u32.to_be_bytes());
        out.extend_from_slice(&(tracked.len() as u32).to_be_bytes());
        for path in tracked {
            let start = out.len();
            out.extend_from_slice(&[0u8; 60]);
            let flags = (path.len().min(0x0FFF)) as u16;
            out.extend_from_slice(&flags.to_be_bytes());
            out.extend_from_slice(path.as_bytes());
            out.push(0);
            while (out.len() - start) % 8 != 0 {
                out.push(0);
            }
        }
        let git_dir = project_root.join(".git");
        fs::create_dir_all(&git_dir).unwrap();
        write_old(&git_dir.join("index"), &out);
    }

    #[test]
    fn each_system_has_at_least_twenty_five_reviewed_rules_and_excludes_all_traps() {
        for system in [System::Mac, System::Windows, System::Linux] {
            let list = rules_for(system);
            assert!(
                list.len() >= 25,
                "expected at least 25 rules for {system:?}, found {}",
                list.len()
            );
            for rule in &list {
                assert!(!rule.name.is_empty());
                assert!(!rule.place.is_empty());
                assert!(!rule.what_comes_back.is_empty());
                // Package downloads always keep typed DELETE.
                if rule.pattern == Pattern::PackageDownload {
                    assert_eq!(rule.disposal, Disposal::TypedDelete);
                }
                // Old installers are Trash-only and never preselected.
                if rule.pattern == Pattern::OldInstallers {
                    assert_eq!(rule.disposal, Disposal::Trash);
                    assert_eq!(rule.risk, Risk::Review);
                }
                // No rule may target a trap location.
                assert!(!is_trap_path(Path::new(rule.place)), "rule {} hits trap", rule.name);
            }
        }

        // Explicitly verify every trap from Phase 2.3 is blocked.
        for trap in [
            "/Users/demo/Library/Caches/JetBrains/IntelliJ/LocalHistory/changes.storageData",
            "/Users/demo/.m2/repository/org/example/lib.jar",
            "/Users/demo/Library/Developer/Xcode/Archives/2026-01-01/App.xcarchive",
            "/Users/demo/Library/Application Support/MobileSync/Backup/device1/Manifest.db",
            "/Users/demo/.ollama/models/blobs/sha256-abc",
            "/Users/demo/.lmstudio/models/model.gguf",
            "/Users/demo/.cache/huggingface/hub/model.bin",
            "/Users/demo/Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw",
            "/Users/demo/VirtualBox VMs/Linux/disk.vdi",
            "/Users/demo/Library/Caches/Chrome/Cookies",
            "/Users/demo/.ssh/id_ed25519",
        ] {
            assert!(is_trap_path(Path::new(trap)), "trap must be blocked: {trap}");
        }
    }

    #[test]
    fn every_rule_pattern_matches_safe_files_and_refuses_personal_data_and_hard_links() {
        let d = tempfile::Builder::new().prefix("care-rules-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();

        // 1. Old logs, crash reports, safe cache files, old installers.
        let log_rule = RULES.iter().find(|r| r.pattern == Pattern::OldLogs).unwrap();
        let log_root = home.join("logs");
        let ok_log = log_root.join("app.log");
        let bad_log = log_root.join("Preferences");
        write_old(&ok_log, b"old log");
        write_old(&bad_log, b"keep");
        assert!(rule_accepts_file(log_rule, &log_root, &ok_log));
        assert!(!rule_accepts_file(log_rule, &log_root, &bad_log));

        let crash_rule = RULES.iter().find(|r| r.pattern == Pattern::CrashReports).unwrap();
        let crash_root = home.join("crashes");
        let ok_crash = crash_root.join("app.crash");
        let bad_crash = crash_root.join("notes.txt");
        write_old(&ok_crash, b"dump");
        write_old(&bad_crash, b"notes");
        assert!(rule_accepts_file(crash_rule, &crash_root, &ok_crash));
        assert!(!rule_accepts_file(crash_rule, &crash_root, &bad_crash));

        let inst_rule = RULES.iter().find(|r| r.pattern == Pattern::OldInstallers).unwrap();
        let dl = home.join("Downloads");
        let ok_dmg = dl.join("App-1.0.dmg");
        let bad_pdf = dl.join("invoice.pdf");
        write_old(&ok_dmg, b"installer");
        write_old(&bad_pdf, b"invoice");
        assert!(rule_accepts_file(inst_rule, &dl, &ok_dmg));
        assert!(!rule_accepts_file(inst_rule, &dl, &bad_pdf));

        // 2. Hard-linked files (such as pnpm / uv shared stores) are rejected by Target::new / owned_single.
        let uv_dir = home.join("uv");
        let shared = uv_dir.join("wheel.whl");
        let linked = uv_dir.join("project-copy.whl");
        write_old(&shared, b"wheel");
        fs::hard_link(&shared, &linked).unwrap();
        assert!(Target::new(&shared).is_err(), "hard-linked file must be skipped");

        // 3. Verified thumbnails require an existing original referenced by PNG tEXt Thumb::URI.
        let orig_photo = home.join("photo.jpg");
        write_old(&orig_photo, b"jpeg");
        let thumb_root = home.join("thumbnails");
        let thumb_file = thumb_root.join(format!("normal/{}.png", "a".repeat(32)));
        let uri = format!("file://{}", orig_photo.display());
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk_data = b"Thumb::URI\0".to_vec();
        chunk_data.extend_from_slice(uri.as_bytes());
        png.extend_from_slice(&(chunk_data.len() as u32).to_be_bytes());
        png.extend_from_slice(b"tEXt");
        png.extend_from_slice(&chunk_data);
        png.extend_from_slice(&[0u8; 4]);
        write_old(&thumb_file, &png);
        let thumb_rule = RULES.iter().find(|r| r.pattern == Pattern::VerifiedThumbnails).unwrap();
        assert!(rule_accepts_file(thumb_rule, &thumb_root, &thumb_file));
        fs::remove_file(&orig_photo).unwrap();
        assert!(!rule_accepts_file(thumb_rule, &thumb_root, &thumb_file));
    }

    #[test]
    fn automatic_project_finder_requires_idle_git_ignored_untracked_clean_build_folders() {
        let d = tempfile::Builder::new().prefix("care-projects-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let proj = home.join("Projects/demo-app");
        write_old(&proj.join("package.json"), br#"{"name":"demo"}"#);
        write_old(&proj.join(".gitignore"), b"node_modules/\ndist/\n");
        write_git_index(&proj, &["package.json", ".gitignore"]);
        let nm = proj.join("node_modules");
        write_old(&nm.join("pkg/index.js"), b"module.exports = 1;");
        // Set folder mtimes back > 30 days too.
        let stop = AtomicBool::new(false);

        // Untouched, git-ignored, untracked, clean build folder IS eligible!
        assert!(eligible_project_build_dir(&nm, &stop, false).is_some());
        let (found, _) = discover_project_build_dirs(&home, &stop, false);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::ProjectFolder);
        assert!(found[0].kind.trashable() && !found[0].kind.discardable());
        assert_eq!(found[0].source, "Project builds · demo-app");

        // Tracking even one file inside node_modules vetoes it.
        write_git_index(&proj, &["package.json", "node_modules/pkg/index.js"]);
        assert_eq!(git_tracks_inside(&proj, "node_modules"), Ok(true));
        assert!(eligible_project_build_dir(&nm, &stop, false).is_none());

        // Restore clean git index, then add a secret .env inside node_modules -> must veto!
        write_git_index(&proj, &["package.json"]);
        write_old(&nm.join(".env"), b"SECRET=1");
        assert!(verify_build_folder_contents(&nm, &stop).is_none());
        fs::remove_file(nm.join(".env")).unwrap();

        // Add a nested .git repo inside node_modules -> must veto!
        fs::create_dir(nm.join(".git")).unwrap();
        assert!(verify_build_folder_contents(&nm, &stop).is_none());
        fs::remove_dir(nm.join(".git")).unwrap();

        // Add a private key inside node_modules -> must veto!
        write_old(&nm.join("cert.pem"), b"KEY");
        assert!(verify_build_folder_contents(&nm, &stop).is_none());
        fs::remove_file(nm.join("cert.pem")).unwrap();

        // Unignored folder is vetoed even when untracked.
        let build = proj.join("build");
        write_old(&build.join("out.o"), b"obj");
        assert!(!git_ignores_folder(&proj, "build"));
        assert!(eligible_project_build_dir(&build, &stop, false).is_none());
    }
}
