//! Reviewed, data-driven cache rules for macOS, Windows and Linux, plus
//! safe automatic project build folder and old installer discovery.
//! Every rule names its place, file pattern, minimum age, app processes that
//! must be closed, risk, what comes back and how it is freed.

use super::{
    super::{
        super::activity::{may_be_running, tool_activity, ToolActivity},
        CareExcluded, CareReason, Identity,
    },
    directory, local, ordinary, CareProgram, CareSource, Kind, Pick, Source, Target,
};
use std::{
    collections::VecDeque,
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
    /// Whole child folder of a known cache place, such as one project in Xcode DerivedData. It moves as one unit,
    /// because the tool that made it does not expect single files to be missing.
    DisposableChildDirs,
    /// Build results stored under the hash of their contents. The tool makes a missing one again.
    /// Other files in the same place, such as the fuzzing corpus of Go, are not made again.
    HashedBuildFiles,
    /// Fonts and shaders that a Flatpak app prepared for drawing. The rest of its cache folder can hold
    /// music kept for offline use, so it is left alone.
    FlatpakDrawing,
    /// Files in the Temp folder whose ending says that they are temporary.
    TemporaryFiles,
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

const NODE: &[&str] = &["npm", "npx", "pnpm", "yarn"];

/// A tool that installs packages or builds projects.
pub(crate) struct Tool {
    own: &'static [&'static str],
    /// The programs that can run the tool, if the system lists the tool only under their name.
    shared: &'static [CareProgram],
}

impl Tool {
    pub(crate) fn activity(&self) -> ToolActivity {
        tool_activity(self.own, self.shared)
    }
}

/// Build folders of all projects share their tools, whatever the project is called.
const PROJECTS: &str = "Project builds";

/// The part of a source name that decides about its tool.
pub(crate) fn tool_source(source: &str) -> &str {
    match source.split_once(" · ") {
        Some((PROJECTS, _)) => PROJECTS,
        _ => source,
    }
}

/// The tool that fills this source, if it is the cache of one or a build folder.
pub(crate) fn tool(source: &str) -> Option<Tool> {
    if tool_source(source) == PROJECTS {
        return Some(Tool {
            own: BUILD_TOOLS,
            shared: &[CareProgram::Node, CareProgram::Python, CareProgram::Java],
        });
    }
    let rule = rule_by_name(source)?;
    let shared: &[CareProgram] = match source {
        "npm downloads" | "Yarn downloads" => &[CareProgram::Node],
        "pip downloads" => &[CareProgram::Python],
        "Gradle build cache" => &[CareProgram::Java],
        "Go build cache" | "golangci-lint cache" | "NuGet HTTP cache" | "CocoaPods cache" => &[],
        _ if rule.kind.package() => &[],
        _ => return None,
    };
    Some(Tool {
        own: rule.app_processes,
        shared,
    })
}

/// Reviewed safe cleanup sources across macOS, Windows and Linux.
/// Traps intentionally omitted: JetBrains Local History, `.m2/repository`,
/// Xcode Archives, phone backups, AI models, Docker data and virtual machines.
pub(crate) const RULES: &[Rule] = &[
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
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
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
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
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
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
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
        risk: Risk::Review,
        what_comes_back: "Apps write new logs, but the old ones do not come back. Keep them if you are looking into a problem.",
        disposal: Disposal::TypedDelete,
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
        risk: Risk::Review,
        what_comes_back: "Apps write new logs, but the old ones do not come back. Keep them if you are looking into a problem.",
        disposal: Disposal::TypedDelete,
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
        risk: Risk::Review,
        what_comes_back: "Apps write new logs, but the old ones do not come back. Keep them if you are looking into a problem.",
        disposal: Disposal::TypedDelete,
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
        risk: Risk::Review,
        what_comes_back: "Apps write new logs, but the old ones do not come back. Keep them if you are looking into a problem.",
        disposal: Disposal::TypedDelete,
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
        risk: Risk::Review,
        what_comes_back: "Apps write new logs, but the old ones do not come back. Keep them if you are looking into a problem.",
        disposal: Disposal::TypedDelete,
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
        risk: Risk::Review,
        what_comes_back: "Apps write new logs, but the old ones do not come back. Keep them if you are looking into a problem.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: true,
    },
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
        place: "Library/Caches/Arc/User Data/Default/Cache/Cache_Data",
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
        place: "Library/Containers/com.apple.Safari/Data/Library/Caches/com.apple.Safari/WebKitCache",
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
        place: "AppData/Local/Packages/TheBrowserCompany.Arc_ttt1ap7aakyb4/LocalCache/Local/Arc/User Data/Default/Cache/Cache_Data",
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
        place: "AppData/Local/Opera Software/Opera Stable/Default/Cache/Cache_Data",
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
        name: "Slack · cache",
        system: System::Mac,
        place: "Library/Application Support/Slack/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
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
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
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
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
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
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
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
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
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
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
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
        place: "AppData/Local/Packages/MSTeams_8wekyb3d8bbwe/LocalCache/Microsoft/MSTeams/EBWebView/WV2Profile_tfw/Cache/Cache_Data",
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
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
        kind: Kind::Chromium,
        pattern: Pattern::ChromiumCache,
        min_days: 14,
        app_processes: &["obsidian"],
        risk: Risk::Rebuilds,
        what_comes_back: "Obsidian rebuilds its cache without touching notes.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Diagnostic reports",
        system: System::Mac,
        place: "Library/Logs/DiagnosticReports",
        kind: Kind::SafeCache,
        pattern: Pattern::CrashReports,
        min_days: 30,
        app_processes: &[],
        risk: Risk::Review,
        what_comes_back: "Nothing makes these again. Keep them if you are still looking into a crash.",
        disposal: Disposal::TypedDelete,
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
        risk: Risk::Review,
        what_comes_back: "Apps write new logs, but the old ones do not come back. Keep them if you are looking into a problem.",
        disposal: Disposal::TypedDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Windows temp files",
        system: System::Windows,
        place: "AppData/Local/Temp",
        kind: Kind::SafeCache,
        pattern: Pattern::TemporaryFiles,
        min_days: 7,
        app_processes: &[],
        risk: Risk::Review,
        what_comes_back: "Close your apps first. An app can keep work here that you did not save.",
        disposal: Disposal::TypedDelete,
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
        risk: Risk::Review,
        what_comes_back: "Nothing makes these again. Keep them if you are still looking into a crash.",
        disposal: Disposal::TypedDelete,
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
        risk: Risk::Review,
        what_comes_back: "Nothing makes these again. Keep them if you are still looking into a crash.",
        disposal: Disposal::TypedDelete,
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
        risk: Risk::Review,
        what_comes_back: "Apps write new logs, but the old ones do not come back. Keep them if you are looking into a problem.",
        disposal: Disposal::TypedDelete,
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
        name: "Flatpak font and shader caches",
        system: System::Linux,
        place: ".var/app",
        kind: Kind::SafeCache,
        pattern: Pattern::FlatpakDrawing,
        min_days: 14,
        app_processes: &[],
        risk: Risk::Rebuilds,
        what_comes_back: "Apps prepare fonts and graphics again when they start.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: true,
    },
    Rule {
        name: "Xcode · DerivedData",
        system: System::Mac,
        place: "Library/Developer/Xcode/DerivedData",
        kind: Kind::CacheFolder,
        pattern: Pattern::DisposableChildDirs,
        min_days: 14,
        app_processes: &["xcode", "xcodebuild"],
        risk: Risk::AtACost,
        what_comes_back: "Xcode rebuilds project indexes and intermediates on the next build.",
        disposal: Disposal::Trash,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "CocoaPods cache",
        system: System::Mac,
        place: "Library/Caches/CocoaPods/Pods",
        kind: Kind::CacheFolder,
        pattern: Pattern::DisposableChildDirs,
        min_days: 30,
        app_processes: &["pod", "ruby", "xcode"],
        risk: Risk::AtACost,
        what_comes_back: "CocoaPods downloads pods again on the next install.",
        disposal: Disposal::Trash,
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
        app_processes: &["brew", "ruby"],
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
        app_processes: NODE,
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
        app_processes: NODE,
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
        app_processes: NODE,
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
        app_processes: &["composer", "composer.phar", "php"],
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
        app_processes: &["composer", "composer.phar", "php"],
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
        app_processes: &["composer", "composer.phar", "php"],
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
        pattern: Pattern::HashedBuildFiles,
        min_days: 14,
        app_processes: &["go"],
        risk: Risk::Rebuilds,
        what_comes_back: "Go recompiles packages automatically on the next build.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "golangci-lint cache",
        system: System::Mac,
        place: "Library/Caches/golangci-lint",
        kind: Kind::SafeCache,
        pattern: Pattern::HashedBuildFiles,
        min_days: 14,
        app_processes: &["golangci-lint"],
        risk: Risk::Rebuilds,
        what_comes_back: "The next check of your code takes longer.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Go build cache",
        system: System::Windows,
        place: "AppData/Local/go-build",
        kind: Kind::SafeCache,
        pattern: Pattern::HashedBuildFiles,
        min_days: 14,
        app_processes: &["go"],
        risk: Risk::Rebuilds,
        what_comes_back: "Go recompiles packages automatically on the next build.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "golangci-lint cache",
        system: System::Windows,
        place: "AppData/Local/golangci-lint",
        kind: Kind::SafeCache,
        pattern: Pattern::HashedBuildFiles,
        min_days: 14,
        app_processes: &["golangci-lint"],
        risk: Risk::Rebuilds,
        what_comes_back: "The next check of your code takes longer.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Go build cache",
        system: System::Linux,
        place: ".cache/go-build",
        kind: Kind::SafeCache,
        pattern: Pattern::HashedBuildFiles,
        min_days: 14,
        app_processes: &["go"],
        risk: Risk::Rebuilds,
        what_comes_back: "Go recompiles packages automatically on the next build.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "golangci-lint cache",
        system: System::Linux,
        place: ".cache/golangci-lint",
        kind: Kind::SafeCache,
        pattern: Pattern::HashedBuildFiles,
        min_days: 14,
        app_processes: &["golangci-lint"],
        risk: Risk::Rebuilds,
        what_comes_back: "The next check of your code takes longer.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Gradle build cache",
        system: System::All,
        place: ".gradle/caches/build-cache-1",
        kind: Kind::SafeCache,
        pattern: Pattern::HashedBuildFiles,
        min_days: 30,
        app_processes: &["gradle"],
        // Its key describes the task, not the bytes. Only offer it for manual review.
        risk: Risk::AtACost,
        what_comes_back: "Gradle builds these results again.",
        disposal: Disposal::OneClickDelete,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Yarn downloads",
        system: System::Mac,
        place: "Library/Caches/Yarn",
        kind: Kind::CacheFolder,
        pattern: Pattern::DisposableChildDirs,
        min_days: 30,
        app_processes: NODE,
        risk: Risk::AtACost,
        what_comes_back: "Yarn downloads packages again if needed.",
        disposal: Disposal::Trash,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Yarn downloads",
        system: System::Windows,
        place: "AppData/Local/Yarn/Cache",
        kind: Kind::CacheFolder,
        pattern: Pattern::DisposableChildDirs,
        min_days: 30,
        app_processes: NODE,
        risk: Risk::AtACost,
        what_comes_back: "Yarn downloads packages again if needed.",
        disposal: Disposal::Trash,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "Yarn downloads",
        system: System::Linux,
        place: ".cache/yarn",
        kind: Kind::CacheFolder,
        pattern: Pattern::DisposableChildDirs,
        min_days: 30,
        app_processes: NODE,
        risk: Risk::AtACost,
        what_comes_back: "Yarn downloads packages again if needed.",
        disposal: Disposal::Trash,
        browser: false,
        needs_protected: false,
    },
    Rule {
        name: "NuGet HTTP cache",
        system: System::Mac,
        place: ".local/share/NuGet/http-cache",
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
        place: ".local/share/NuGet/http-cache",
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
        Pattern::HashedBuildFiles => {
            let hash = lower
                .strip_suffix("-a")
                .or_else(|| lower.strip_suffix("-d"))
                .unwrap_or(&lower);
            matches!(hash.len(), 32 | 64) && hash.bytes().all(|b| b.is_ascii_hexdigit())
        }
        // A person may have opened a document from an email or an archive, which also lands in Temp.
        Pattern::TemporaryFiles => matches!(
            Path::new(&lower).extension().and_then(|e| e.to_str()),
            Some("tmp" | "temp" | "log" | "etl" | "dmp" | "cache")
        ),
        Pattern::SafeCacheFiles | Pattern::FlatpakDrawing => {
            !lower.is_empty() && !lower.ends_with(".plist") && !lower.ends_with(".env")
        }
        _ => false,
    }
}

/// The freedesktop filename is keyed by the exact URI, not its decoded path.
#[cfg(target_os = "linux")]
fn thumbnail_key(uri: &str) -> String {
    use md5::{Digest, Md5};
    let digest = Md5::digest(uri.as_bytes());
    format!("{:032x}.png", u128::from_be_bytes(digest.into()))
}

#[cfg(not(target_os = "linux"))]
pub(super) fn thumbnail_original(_: &Path, _: &Target) -> Option<Identity> {
    None
}

#[cfg(target_os = "linux")]
fn thumbnail_source(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file:///")?;
    if raw.len() > 3 * 4096 || raw.contains(['?', '#', '\\']) || !raw.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let mut bytes = raw.bytes();
    let mut path = vec![b'/'];
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hi = char::from(bytes.next()?).to_digit(16)?;
            let lo = char::from(bytes.next()?).to_digit(16)?;
            let decoded = (hi * 16 + lo) as u8;
            if decoded.is_ascii_control() || matches!(decoded, b'/' | b'\\') {
                return None;
            }
            path.push(decoded);
        } else {
            path.push(b);
        }
    }
    let path = String::from_utf8(path).ok()?;
    if path.len() >= 4096
        || path[1..].split('/').enumerate().any(|(depth, part)| {
            depth >= 64
                || matches!(part, "" | "." | "..")
                || part.eq_ignore_ascii_case("thumbnails")
                || part.eq_ignore_ascii_case(".thumbnails")
        })
    {
        return None;
    }
    Some(path.into())
}

/// Read bounded PNG framing and uncompressed metadata only. Never choose between
/// two possible originals or accept metadata after a truncated image.
#[cfg(target_os = "linux")]
fn thumbnail_metadata(png: &[u8]) -> Option<(&str, u64, Option<u64>)> {
    let mut chunks = png.strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")?.get(17..)?;
    let (mut uri, mut modified, mut size) = (None, None, None);
    let mut pixels = false;
    loop {
        let len = u32::from_be_bytes(chunks.get(..4)?.try_into().ok()?) as usize;
        let kind = chunks.get(4..8)?;
        let (data, rest) = chunks.get(8..)?.split_at_checked(len)?;
        chunks = rest.get(4..)?;
        match kind {
            b"IEND" => return (pixels && data.is_empty() && chunks.is_empty()).then_some((uri?, modified?, size)),
            b"IDAT" => pixels |= !data.is_empty(),
            b"IHDR" | b"zTXt" | b"iTXt" => return None,
            b"tEXt" if data.starts_with(b"Thumb::") => {
                let (key, value) = std::str::from_utf8(data).ok()?.split_once('\0')?;
                match key {
                    "Thumb::URI" if uri.replace(value).is_some() => return None,
                    "Thumb::MTime" if modified.replace(value.parse().ok()?).is_some() => return None,
                    "Thumb::Size" if size.replace(value.parse().ok()?).is_some() => return None,
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// Even after a move, use the cache name for the key and the held file for all bytes.
fn verified_thumbnail(original_path: &Path, held: &Target) -> bool {
    held.thumbnail_of
        .as_deref()
        .is_some_and(|expected| thumbnail_original(original_path, held).as_ref() == Some(expected))
}

#[cfg(target_os = "linux")]
pub(super) fn thumbnail_original(original_path: &Path, held: &Target) -> Option<Identity> {
    use std::os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    };

    let dir = original_path.parent()?;
    if !matches!(
        dir.file_name().and_then(|n| n.to_str()),
        Some("normal" | "large" | "x-large" | "xx-large")
    ) || !dir.parent().is_some_and(|root| root.ends_with(".cache/thumbnails"))
        || held.identity.len > 65_536
    {
        return None;
    }
    let file = held.open().ok()?;
    let mut png = Vec::new();
    if file.take(65_537).read_to_end(&mut png).ok().map(|n| n as u64) != Some(held.identity.len) {
        return None;
    }
    let (uri, modified, size) = thumbnail_metadata(&png)?;
    let source = thumbnail_source(uri)?;
    let key = thumbnail_key(uri);
    let home = dir.ancestors().nth(3)?;
    if original_path.file_name().and_then(|n| n.to_str()) != Some(key.as_str())
        || source
            .strip_prefix(home)
            .ok()?
            .iter()
            .any(|part| part.as_encoded_bytes().starts_with(b"."))
        || is_trap_path(&source)
        || !crate::system_care::insight::local_mount(&source)
    {
        return None;
    }
    // The URI is untrusted. Pin each component without following links or opening the original for reading.
    let mut node = fs::File::open("/").ok()?;
    for part in source.strip_prefix("/").ok()? {
        let parent = PathBuf::from(format!("/proc/self/fd/{}", node.as_raw_fd()));
        node = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(parent.join(part))
            .ok()?;
        if node.metadata().ok()?.is_symlink() {
            return None;
        }
    }
    let original = Identity::of_file(&node).ok()?;
    (original.len > 0
        && node.metadata().ok()?.nlink() == 1
        && !original.same_file(&held.identity)
        && size.is_none_or(|n| n == original.len)
        && original
            .modified()
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .is_some_and(|time| time.as_secs() == modified))
    .then_some(original)
}

/// `catalog::sources` finds these by itself, with every profile and its lock files.
pub(super) fn built_in(rule: &Rule) -> bool {
    matches!(
        rule.pattern,
        Pattern::EditorScripts | Pattern::PackageDownload | Pattern::FirefoxEntries
    ) || (rule.pattern == Pattern::ChromiumCache
        && matches!(
            rule.name,
            "Chrome · Default" | "Chromium · Default" | "Edge · Default" | "Brave · Default" | "Vivaldi · Default"
        ))
}

/// Old installers wait in Downloads, which needs the permission for personal folders.
pub(super) fn installer_source(home: &Path) -> Option<Source> {
    let rule = RULES.iter().find(|r| r.pattern == Pattern::OldInstallers)?;
    Some(Source {
        home: home.to_path_buf(),
        label: rule.name.into(),
        dir: home.join(rule.place),
        kind: rule.kind,
        locks: vec![],
    })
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
        if built_in(rule) || rule.pattern == Pattern::DisposableChildDirs || rule.pattern == Pattern::OldInstallers {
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
        Pattern::HashedBuildFiles => 2,
        Pattern::OldLogs | Pattern::CrashReports => 3,
        Pattern::SafeCacheFiles | Pattern::TemporaryFiles | Pattern::FlatpakDrawing => 6,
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
    if rule.pattern == Pattern::FlatpakDrawing {
        let parts: Vec<_> = rel.iter().filter_map(|n| n.to_str()).collect();
        return parts.len() > 3
            && parts[1] == "cache"
            && matches!(
                parts[2],
                "fontconfig" | "mesa_shader_cache" | "mesa_shader_cache_db" | "nvidia"
            );
    }
    true
}

/// Keep the broad path check above for restoring old receipts. Before offering or moving a
/// build result, check the tool's actual format as well, not just a hash-shaped filename.
pub(super) fn review_content(rule: &Rule, target: &mut Target) -> bool {
    if rule.pattern == Pattern::VerifiedThumbnails {
        target.thumbnail_of = thumbnail_original(&target.path(), target).map(Box::new);
        return target.thumbnail_of.is_some();
    }
    matches_content(rule, &target.path(), target)
}

pub(in super::super) fn matches_content(rule: &Rule, file: &Path, target: &Target) -> bool {
    match rule.pattern {
        Pattern::VerifiedThumbnails => verified_thumbnail(file, target),
        Pattern::HashedBuildFiles => build_entry(rule, file, target),
        _ => true,
    }
}

fn lower_hex(value: &[u8]) -> bool {
    value.iter().all(|&b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

/// The original path carries the key even when the bytes are now held under another name.
fn build_entry(rule: &Rule, original: &Path, target: &Target) -> bool {
    let (Some(parent), Some(name)) = (original.parent(), original.file_name().and_then(|n| n.to_str())) else {
        return false;
    };
    let Ok(mut file) = target.open() else { return false };
    let len = target.identity.len;
    match rule.name {
        "Go build cache" | "golangci-lint cache" => {
            let Some((id, kind)) = name.split_once('-') else {
                return false;
            };
            if id.len() != 64
                || !lower_hex(id.as_bytes())
                || parent.file_name().and_then(|n| n.to_str()) != Some(&id[..2])
                || !parent.parent().is_some_and(|root| root.ends_with(rule.place))
            {
                return false;
            }
            match kind {
                "a" if len == 175 => {
                    let mut line = [0; 175];
                    file.read_exact(&mut line).is_ok() && go_action(&line, id)
                }
                // A single large output must not hold up Stop while the scanner hashes it.
                "d" if (1..=8 * 1024 * 1024).contains(&len) => {
                    ff_export::transfer::hash(&mut file, len, &mut |_| Ok(())).is_ok_and(|(digest, size)| {
                        size == len
                            && digest
                                .iter()
                                .enumerate()
                                .all(|(i, b)| u8::from_str_radix(&id[2 * i..2 * i + 2], 16) == Ok(*b))
                    })
                }
                _ => false,
            }
        }
        "Gradle build cache" => {
            use std::io::{Seek, SeekFrom};
            // Gradle stores gzip-compressed tar archives directly beside the cache lock.
            // This envelope is not proof of the archive's contents, so never suggest it.
            let mut header = [0; 9];
            let mut size = [0; 4];
            parent.ends_with(rule.place)
                && name.len() == 32
                && lower_hex(name.as_bytes())
                && len >= 29
                && file.read_exact(&mut header).is_ok()
                && header == [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0]
                && file.seek(SeekFrom::End(-4)).is_ok()
                && file.read_exact(&mut size).is_ok()
                && u32::from_le_bytes(size) >= 1536
                && u32::from_le_bytes(size).is_multiple_of(512)
                && Target::new(&parent.join("build-cache-1.lock")).is_ok_and(|lock| lock.identity.len > 0)
        }
        _ => false,
    }
}

/// Both tools use Go's fixed-width v1 action record: action, output, byte count and time.
fn go_action(line: &[u8; 175], id: &str) -> bool {
    let number = |field: &[u8]| {
        std::str::from_utf8(field).is_ok_and(|s| {
            let digits = s.trim_start_matches(' ');
            digits.bytes().all(|b| b.is_ascii_digit()) && digits.parse::<i64>().is_ok()
        })
    };
    &line[..3] == b"v1 "
        && &line[3..67] == id.as_bytes()
        && line[67] == b' '
        && lower_hex(&line[68..132])
        && line[132] == b' '
        && number(&line[133..153])
        && line[153] == b' '
        && number(&line[154..174])
        && line[174] == b'\n'
}

/// How many folders below its place a rule looks for files.
pub(super) fn walk_depth(rule: &Rule) -> usize {
    match rule.pattern {
        Pattern::VerifiedThumbnails | Pattern::HashedBuildFiles => 1,
        Pattern::OldLogs | Pattern::CrashReports => 2,
        Pattern::SafeCacheFiles | Pattern::TemporaryFiles | Pattern::FlatpakDrawing => 5,
        _ => 0,
    }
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

/// Tools with a program name of their own. Node, Python and Java also run much else, so the person is asked.
const BUILD_TOOLS: &[&str] = &[
    "cargo",
    "rustc",
    "npm",
    "npx",
    "pnpm",
    "yarn",
    "bun",
    "deno",
    "pip",
    "uv",
    "gradle",
    "mvn",
    "go",
    "php",
    "composer",
    "make",
    "cmake",
    "ninja",
    "xcodebuild",
    "next-server",
    "esbuild",
    "tsc",
    "vite",
    "webpack",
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
    // A repository with SHA-256 names has longer entries, which this reader does not know.
    if fs::read_to_string(project_root.join(".git/config"))
        .map_err(|_| ())?
        .to_ascii_lowercase()
        .contains("sha256")
    {
        return Err(());
    }
    let version = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    if version != 2 && version != 3 {
        // Version 4 uses path prefix compression; fail closed unless explicitly supported.
        return Err(());
    }
    let count = u32::from_be_bytes([data[8], data[9], data[10], data[11]]) as usize;
    // Some drives do not tell `Build` from `build`. Git records the name as it was added.
    let prefix = format!("{}/", folder.to_lowercase());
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
        let path = format!("{}/", String::from_utf8_lossy(path_bytes).to_lowercase());
        if path.starts_with(&prefix) {
            return Ok(true);
        }
        let entry_len = header_len + nul + 1;
        // Entries are NUL-padded to an 8-byte boundary.
        let padded = (entry_len + 7) & !7;
        pos = pos.checked_add(padded).ok_or(())?;
    }
    // The checksum ends the file. A split index keeps its other entries in a second file.
    let mut rest = data
        .len()
        .checked_sub(20)
        .and_then(|end| data.get(pos..end))
        .ok_or(())?;
    while !rest.is_empty() {
        let head = rest.get(..8).ok_or(())?;
        if &head[..4] == b"link" {
            return Err(());
        }
        let size = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
        rest = rest.get(8..).and_then(|r| r.get(size..)).ok_or(())?;
    }
    Ok(false)
}

/// Check whether `.gitignore` or `.git/info/exclude` explicitly ignores `folder`.
/// Any exception that could name the folder or something inside it counts as "not ignored".
fn git_ignores_folder(project_root: &Path, folder: &str) -> bool {
    let mut ignored = false;
    for rel in [".gitignore", ".git/info/exclude"] {
        let path = project_root.join(rel);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !ordinary(&meta) || !meta.is_file() || meta.len() > (1 << 20) {
            return false;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            return false;
        };
        for raw in text.lines() {
            let line = raw.trim();
            if let Some(kept) = line.strip_prefix('!') {
                if kept.contains(['*', '?', '[']) || kept.to_lowercase().contains(&folder.to_lowercase()) {
                    return false;
                }
                continue;
            }
            let clean = line.trim_start_matches('/').trim_end_matches('/');
            ignored |= clean == folder || clean == format!("**/{folder}");
        }
    }
    ignored
}

/// The most entries of one folder that are read. Discovery and the check before a move share it, so a
/// folder that was offered is not refused later for its size. Reading this many takes half a second
/// when the system remembers them and about five seconds when it does not.
const FOLDER_ENTRIES: usize = 300_000;

/// When a long look ends: the person stopped, its time is over, or the folder is too large.
pub(super) struct Limit<'a> {
    stop: &'a AtomicBool,
    until: Option<Instant>,
    entries: usize,
}

impl<'a> Limit<'a> {
    pub(super) fn new(stop: &'a AtomicBool, time: Duration) -> Self {
        Self {
            stop,
            until: Some(Instant::now() + time),
            entries: FOLDER_ENTRIES,
        }
    }

    /// It reads the whole folder, whatever time that takes.
    pub(super) fn whole() -> Self {
        static NEVER: AtomicBool = AtomicBool::new(false);
        Self {
            stop: &NEVER,
            until: None,
            entries: FOLDER_ENTRIES,
        }
    }

    /// For the check before a move. A Stop ends it, and then the folder stays.
    pub(super) fn unless(stop: &'a AtomicBool) -> Self {
        Self { stop, ..Self::whole() }
    }

    /// A share of the time that is left, so one folder can't use up all of it.
    fn turn(&self) -> Self {
        let share = Instant::now() + TURN;
        Self {
            until: Some(self.until.map_or(share, |until| until.min(share))),
            ..*self
        }
    }

    pub(super) fn ended(&self) -> bool {
        self.stop.load(Relaxed) || self.until.is_some_and(|until| Instant::now() >= until)
    }
}

/// Why a folder is not offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Skip {
    /// There is nothing to tell, such as an empty folder or one that is not there.
    Nothing,
    /// The look ended before the answer.
    Ended,
    /// It stays, and the person learns why. The size is what was counted until then.
    Stays(CareReason, Option<u64>),
}

type Look<T> = std::result::Result<T, Skip>;

impl From<std::io::Error> for Skip {
    fn from(error: std::io::Error) -> Self {
        let denied = error.kind() == std::io::ErrorKind::PermissionDenied;
        let reason = if denied {
            CareReason::Denied
        } else {
            CareReason::Unreadable
        };
        Self::Stays(reason, None)
    }
}

/// What was read in a whole folder.
#[derive(Debug)]
pub(super) struct Facts {
    bytes: u64,
    latest: SystemTime,
    /// One of its files, which helps to recognise the folder again.
    sample: PathBuf,
}

/// Whether the name belongs to a nested repository, an environment file or a key.
fn private_name(lower: &str) -> bool {
    // The list of public certificate authorities that comes with Python packages is not a key.
    lower != "cacert.pem"
        && (matches!(
            lower,
            ".git" | ".hg" | ".svn" | ".env" | "id_rsa" | "id_ed25519" | "id_ecdsa"
        ) || lower.starts_with(".env.")
            || [".pem", ".key", ".p12", ".pfx", ".keystore", ".jks"]
                .iter()
                .any(|end| lower.ends_with(end)))
}

/// Read a whole folder without following links. With `private`, a nested repository, environment file
/// or key refuses the folder. The rest is still read, because its size helps the person to decide.
fn folder_facts(dir: &Path, private: bool, limit: &Limit) -> Look<Facts> {
    let mut found = false;
    let facts = read_folder(dir, limit, |lower| found |= private && private_name(lower));
    if found {
        return Err(Skip::Stays(CareReason::Private, facts.ok().map(|facts| facts.bytes)));
    }
    facts
}

fn read_folder(dir: &Path, limit: &Limit, mut name: impl FnMut(&str)) -> Look<Facts> {
    let mut stack = vec![dir.to_path_buf()];
    let mut total: u64 = 0;
    let mut newest: Option<(SystemTime, PathBuf)> = None;
    let mut visited = 0usize;
    while let Some(current) = stack.pop() {
        for entry in fs::read_dir(&current)? {
            if limit.ended() {
                return Err(Skip::Ended);
            }
            visited += 1;
            if visited > limit.entries {
                return Err(Skip::Stays(CareReason::Large, Some(total)));
            }
            let entry = entry?;
            name(&entry.file_name().to_string_lossy().to_ascii_lowercase());
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)?;
            if meta.is_symlink() {
                // Moving the folder moves the link and leaves its target alone.
                continue;
            }
            if !ordinary(&meta) || !meta.is_dir() && !meta.is_file() {
                return Err(Skip::Stays(CareReason::Unreadable, None));
            }
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let changed = meta.modified()?;
            if newest.as_ref().is_none_or(|(at, _)| changed > *at) {
                newest = Some((changed, path));
            }
            // A file that a package store also holds keeps its space when this name goes.
            #[cfg(unix)]
            if std::os::unix::fs::MetadataExt::nlink(&meta) > 1 {
                continue;
            }
            total = total
                .checked_add(meta.len())
                .filter(|n| *n <= super::super::MAX_BYTES)
                .ok_or(Skip::Stays(CareReason::Large, Some(total)))?;
        }
    }
    match newest {
        Some((latest, sample)) if total > 0 => Ok(Facts {
            bytes: total,
            latest,
            sample,
        }),
        _ => Err(Skip::Nothing),
    }
}

fn quiet_since(at: SystemTime, days: u64) -> bool {
    at.elapsed().is_ok_and(|age| age >= Duration::from_secs(days * 86_400))
}

/// Succeeds when nobody worked on the project: no source file at any depth and no commit is newer.
/// Build folders do not count, because they are looked at by themselves.
fn project_untouched_for_days(project_root: &Path, days: u64, limit: &Limit) -> Look<()> {
    const RECENT: Skip = Skip::Stays(CareReason::Recent, None);
    for name in ["index", "HEAD", "logs/HEAD", "FETCH_HEAD", "COMMIT_EDITMSG"] {
        match fs::symlink_metadata(project_root.join(".git").join(name)) {
            Ok(meta) if quiet_since(meta.modified()?, days) => {}
            Ok(_) => return Err(RECENT),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    let mut stack = vec![project_root.to_path_buf()];
    let mut visited = 0usize;
    let mut checked_any = false;
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            if limit.ended() {
                return Err(Skip::Ended);
            }
            visited += 1;
            let entry = entry?;
            if visited > 20_000 {
                return Err(Skip::Stays(CareReason::Large, None));
            }
            let name = entry.file_name();
            if name == ".git" || dir == project_root && PROJECT_BUILD_DIRS.iter().any(|sub| name == *sub) {
                continue;
            }
            let meta = entry.metadata()?;
            if meta.is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(entry.path());
                continue;
            }
            if !quiet_since(meta.modified()?, days) {
                return Err(RECENT);
            }
            checked_any = true;
        }
    }
    checked_any.then_some(()).ok_or(Skip::Nothing)
}

/// A folder that is not there, or is a file or a link, is no news. One that the system hides is.
fn reachable(folder: &Path) -> Look<()> {
    directory(folder).map_err(|status| match status {
        "Not allowed" => Skip::Stays(CareReason::Denied, None),
        _ => Skip::Nothing,
    })
}

/// Check one whole cache folder, such as one project in Xcode DerivedData, against its rule.
pub(super) fn eligible_cache_folder(rule: &Rule, place: &Path, folder: &Path, limit: &Limit) -> Look<Facts> {
    let name = folder.file_name().and_then(|name| name.to_str());
    if rule.pattern != Pattern::DisposableChildDirs
        || folder.parent() != Some(place)
        || name.is_none_or(|name| name.starts_with('.'))
        || is_trap_path(folder)
    {
        return Err(Skip::Nothing);
    }
    reachable(folder)?;
    quiet(folder_facts(folder, false, limit)?, rule.min_days)
}

fn quiet(facts: Facts, days: u64) -> Look<Facts> {
    if quiet_since(facts.latest, days) {
        Ok(facts)
    } else {
        Err(Skip::Stays(CareReason::Recent, Some(facts.bytes)))
    }
}

/// How long one folder is read before the next one has its turn. Those that need more come last.
const TURN: Duration = Duration::from_secs(1);

/// The folders of one source: what is offered, and what stays with the reason.
#[derive(Default)]
struct Review {
    picks: Vec<Pick>,
    excluded: Vec<CareExcluded>,
}

impl Review {
    /// Returns false when the look ended before the answer.
    fn settle(&mut self, source: &str, kind: Kind, name: &str, folder: &Path, look: Look<Facts>) -> bool {
        let target = look.and_then(|facts| {
            Target::new_folder(folder, facts.bytes, &facts.sample)
                .map_err(|_| Skip::Stays(CareReason::Unreadable, Some(facts.bytes)))
        });
        match target {
            Ok(target) => self.picks.push(Pick {
                id: ff_jobs::id(),
                source: source.into(),
                kind,
                target,
                keeper: None,
            }),
            Err(Skip::Nothing) => {}
            Err(Skip::Ended) => return false,
            Err(Skip::Stays(reason, bytes)) => self.excluded.push(CareExcluded {
                name: name.into(),
                reason,
                bytes,
            }),
        }
        true
    }

    fn finish(mut self, name: &str, status: &str) -> (Vec<Pick>, CareSource) {
        // The largest first, and those without a size last.
        self.excluded.sort_by_key(|folder| std::cmp::Reverse(folder.bytes));
        self.excluded.truncate(MAX_EXCLUDED);
        let source = CareSource {
            waiting: None,
            returns: None,
            excluded: self.excluded,
            name: name.into(),
            status: status.into(),
            count: self.picks.len(),
        };
        (self.picks, source)
    }
}

/// How many folders that stay are named for one source.
const MAX_EXCLUDED: usize = 32;

/// Offer the whole cache folders of this system. An app that uses one must be closed.
pub(super) fn discover_cache_folders(home: &Path, protected: bool, stop: &AtomicBool) -> (Vec<Pick>, Vec<CareSource>) {
    let rules = rules_for(System::current());
    review_cache_folders(home, protected, &rules, &Limit::new(stop, Duration::from_secs(5)))
}

/// One rule with the folders in its place.
struct Shelf {
    rule: &'static Rule,
    place: PathBuf,
    entries: Option<fs::ReadDir>,
    status: &'static str,
    review: Review,
    later: Vec<PathBuf>,
}

impl Shelf {
    fn open(home: &Path, rule: &'static Rule, protected: bool) -> Self {
        let place = home.join(rule.place);
        let mut entries = None;
        let status = if rule.needs_protected && !protected {
            "Permission needed"
        } else if let Err(status) = directory(&place) {
            status
        } else if tool(rule.name).map_or_else(
            || may_be_running(rule.app_processes),
            |tool| tool.activity() == ToolActivity::Open,
        ) {
            "In use or locked"
        } else if let Ok(found) = fs::read_dir(&place) {
            entries = Some(found);
            "Checked"
        } else {
            "Not allowed"
        };
        Self {
            rule,
            place,
            entries,
            status,
            review: Review::default(),
            later: vec![],
        }
    }

    fn look(&mut self, folder: &Path, limit: &Limit) -> bool {
        let look = eligible_cache_folder(self.rule, &self.place, folder, limit);
        let name = folder.file_name().map(super::super::super::label).unwrap_or_default();
        self.review
            .settle(self.rule.name, Kind::CacheFolder, &name, folder, look)
    }

    /// Look at the next folder of this place.
    fn step(&mut self, limit: &Limit) {
        let Some(entry) = self.entries.as_mut().and_then(Iterator::next) else {
            self.entries = None;
            return;
        };
        match entry {
            Ok(entry) if self.review.picks.len() < 256 => {
                let folder = entry.path();
                if !self.look(&folder, &limit.turn()) {
                    self.later.push(folder);
                }
            }
            _ => {
                self.status = "Partial";
                self.entries = None;
            }
        }
    }
}

/// The places take turns, so a full one does not use up the time of the others.
fn review_cache_folders(
    home: &Path,
    protected: bool,
    rules: &[&'static Rule],
    limit: &Limit,
) -> (Vec<Pick>, Vec<CareSource>) {
    let mut shelves: Vec<_> = rules
        .iter()
        .filter(|rule| rule.pattern == Pattern::DisposableChildDirs)
        .map(|rule| Shelf::open(home, rule, protected))
        .collect();
    while !limit.ended() && shelves.iter().any(|shelf| shelf.entries.is_some()) {
        for shelf in &mut shelves {
            shelf.step(limit);
        }
    }
    let (mut picks, mut sources) = (vec![], vec![]);
    for mut shelf in shelves {
        let late = std::mem::take(&mut shelf.later);
        let complete = late.iter().all(|folder| shelf.look(folder, limit));
        if shelf.entries.is_some() || !complete {
            shelf.status = "Partial";
        }
        let (found, source) = shelf.review.finish(shelf.rule.name, shelf.status);
        picks.extend(found);
        sources.push(source);
    }
    (picks, sources)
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

fn is_project(dir: &Path) -> bool {
    PROJECT_MANIFESTS
        .iter()
        .any(|m| fs::symlink_metadata(dir.join(m)).is_ok_and(|meta| ordinary(&meta) && meta.is_file()))
}

/// Check whether `build_dir` (e.g. `<project>/node_modules`) meets all Phase 2.4 safety rules.
/// Whether a build may be running is a question for `Rules::tool_use`.
pub(super) fn eligible_project_build_dir(build_dir: &Path, limit: &Limit) -> Look<Facts> {
    let (Some(project_root), Some(folder_name)) =
        (build_dir.parent(), build_dir.file_name().and_then(|name| name.to_str()))
    else {
        return Err(Skip::Nothing);
    };
    if !PROJECT_BUILD_DIRS.contains(&folder_name) || is_trap_path(build_dir) {
        return Err(Skip::Nothing);
    }
    reachable(build_dir)?;
    if !is_project(project_root) {
        return Err(Skip::Nothing);
    }
    // 1. Project untouched for 30 days.
    project_untouched_for_days(project_root, 30, limit)?;
    // 2. Git ignores the folder and tracks nothing inside it.
    if !git_ignores_folder(project_root, folder_name) {
        return Err(Skip::Stays(CareReason::Tracked, None));
    }
    match git_tracks_inside(project_root, folder_name) {
        Ok(false) => {}
        Ok(true) => return Err(Skip::Stays(CareReason::Tracked, None)),
        Err(()) => return Err(Skip::Stays(CareReason::Unreadable, None)),
    }
    // 3. Contents hold no nested repo, env file or key, and all items are older than 30 days.
    quiet(folder_facts(build_dir, true, limit)?, 30)
}

/// How many folders are opened in the search for projects.
const PROJECT_VISITS: usize = 5_000;
/// Enough to read one folder of the largest size and the usual others from a disk that was idle.
const PROJECT_TIME: Duration = Duration::from_secs(15);

/// Automatically scan common project roots under `home` (bounded) for safe build folders.
/// The starting folders take turns, and each one is searched from the top down.
pub(in super::super) fn discover_project_build_dirs(home: &Path, stop: &AtomicBool) -> (Vec<Pick>, CareSource) {
    let limit = Limit::new(stop, PROJECT_TIME);
    let mut review = Review::default();
    let mut later = Vec::new();
    let mut seen_roots = std::collections::HashSet::new();
    let mut roots: Vec<VecDeque<PathBuf>> = [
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
    .map(|p| VecDeque::from([p]))
    .collect();
    let mut visited = 0usize;
    let mut status = "Checked";
    if tool(PROJECTS).is_some_and(|tool| tool.activity() == ToolActivity::Open) {
        roots.clear();
        status = "In use or locked";
    }
    'search: while roots.iter().any(|waiting| !waiting.is_empty()) {
        for waiting in &mut roots {
            let Some(dir) = waiting.pop_front() else {
                continue;
            };
            if limit.ended() || visited >= PROJECT_VISITS {
                status = "Partial";
                break 'search;
            }
            visited += 1;
            if is_project(&dir) {
                for sub in PROJECT_BUILD_DIRS {
                    let build = dir.join(sub);
                    if !look_at_build(&mut review, &build, &limit.turn()) {
                        later.push(build);
                    }
                }
            } else if !folders_inside(&dir, waiting, &limit) {
                status = "Partial";
            }
        }
    }
    for build in later {
        if !look_at_build(&mut review, &build, &limit) {
            status = "Partial";
        }
    }
    review.finish(PROJECTS, status)
}

fn look_at_build(review: &mut Review, build: &Path, limit: &Limit) -> bool {
    let look = eligible_project_build_dir(build, limit);
    let shown = |path: Option<&Path>| path.and_then(Path::file_name).map(super::super::super::label);
    let project = shown(build.parent()).unwrap_or_else(|| "Project".into());
    let name = format!("{project} · {}", shown(Some(build)).unwrap_or_default());
    let source = format!("{PROJECTS} · {project}");
    review.settle(&source, Kind::ProjectFolder, &name, build, look)
}

/// Add the folders inside `dir` that can hold projects. Returns false when some may be missing.
fn folders_inside(dir: &Path, waiting: &mut VecDeque<PathBuf>, limit: &Limit) -> bool {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
    };
    for entry in entries {
        let Ok(entry) = entry else { return false };
        // No more can be visited than that.
        if limit.ended() || waiting.len() >= PROJECT_VISITS {
            return false;
        }
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') || PROJECT_BUILD_DIRS.contains(&name_str.as_ref()) || is_trap_path(&path) {
            continue;
        }
        if entry.metadata().is_ok_and(|m| ordinary(&m) && m.is_dir()) {
            waiting.push_back(path);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule_accepts_content(rule: &Rule, path: &Path) -> bool {
        Target::new(path).is_ok_and(|mut target| review_content(rule, &mut target))
    }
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
        out.extend_from_slice(&[0u8; 20]);
        let git_dir = project_root.join(".git");
        write_old(&git_dir.join("config"), b"[core]\n");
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
    }

    #[cfg(target_os = "linux")]
    fn thumbnail(uri: &str) -> Vec<u8> {
        let mut png = Vec::new();
        image::ImageEncoder::write_image(
            image::codecs::png::PngEncoder::new(&mut png),
            &[0],
            1,
            1,
            image::ExtendedColorType::L8,
        )
        .unwrap();
        let end = png.split_off(png.len() - 12);
        for data in [
            format!("Thumb::URI\0{uri}"),
            "Thumb::MTime\x00100000".into(),
            "Thumb::Size\x004".into(),
        ] {
            png.extend_from_slice(&(data.len() as u32).to_be_bytes());
            png.extend_from_slice(b"tEXt");
            png.extend_from_slice(data.as_bytes());
            png.extend_from_slice(&[0; 4]);
        }
        png.extend_from_slice(&end);
        png
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn thumbnail_decoys_cannot_use_another_files_key_or_a_thumbnail_as_the_original() {
        assert_eq!(
            thumbnail_key("file:///pictures/photo%201.jpg"),
            "c75bea5c5697986252e636a63ce73ce8.png"
        );
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let rule = RULES.iter().find(|r| r.pattern == Pattern::VerifiedThumbnails).unwrap();
        let root = home.join(rule.place);
        let dir = root.join("normal");
        let photo = home.join("photo.jpg");
        write_old(&photo, b"jpeg");
        let uri = format!("file://{}", photo.display());
        let decoy = dir.join(format!("{}.png", "a".repeat(32)));
        write_old(&decoy, &thumbnail(&uri));
        assert!(rule_accepts_file(rule, &root, &decoy));
        assert!(!rule_accepts_content(rule, &decoy));
        write_old(&decoy, &thumbnail(&format!("file://{}", decoy.display())));
        assert!(!rule_accepts_content(rule, &decoy));

        let elsewhere = tempfile::tempdir().unwrap();
        for path in [
            dir.join("other.png"),
            home.join(".thumbnails/large/other.png"),
            home.join(".config/secret"),
            elsewhere.path().join("outside.jpg"),
        ] {
            write_old(&path, b"jpeg");
            let uri = format!("file://{}", path.display());
            let thumb = dir.join(thumbnail_key(&uri));
            write_old(&thumb, &thumbnail(&uri));
            assert!(!rule_accepts_content(rule, &thumb));
        }
        for bad in [
            "file://host/photo",
            "file:////host/photo",
            "file:///%2e%2e/photo",
            "file:///a%2fb",
            "file:///a%ff",
            "file:///a%",
        ] {
            assert!(thumbnail_source(bad).is_none());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn thumbnail_release_needs_folder_consent_and_a_current_original_but_undo_does_not() {
        use crate::system_care::cleanup::{
            tests::{receipt_home, QuietShell},
            Cleanup,
        };
        use crate::{Broker, Command, Places, Settings};
        let Some(home) = receipt_home() else { return };
        let broker = Broker::new(
            std::sync::Arc::new(QuietShell),
            Places {
                worker: home.join("unused"),
                config: home.join("config"),
                cache: home.join("cache"),
                version: "test".into(),
            },
        )
        .unwrap();
        let consent = |yes| {
            let settings = Box::new(Settings {
                care_folder_choice: Some(yes),
                care_auto_release_days: Some(7),
                ..Default::default()
            });
            broker.run(Command::SetSettings { settings, review: None }).unwrap();
        };
        let photo = home.join("pictures/photo.jpg");
        write_old(&photo, b"jpeg");
        let uri = format!("file://{}", photo.display());
        let thumb = home.join(".cache/thumbnails/normal").join(thumbnail_key(&uri));
        let bytes = thumbnail(&uri);
        write_old(&thumb, &bytes);
        let cleanup = Cleanup::default();
        let scan = || cleanup.caches(&broker, false, &AtomicBool::new(false)).unwrap();
        let verified = "Thumbnail cache · verified";
        assert!(!scan().items.iter().any(|item| item.source == verified));
        consent(true);
        let plan = scan();
        let ids = vec![plan
            .items
            .iter()
            .find(|item| item.source == verified)
            .unwrap()
            .id
            .clone()];
        let result = cleanup.apply(&broker, &plan.plan, ids.clone()).unwrap();
        assert_eq!(result.outcomes[0].status, "moved");
        let check = |allowed| {
            let listing = cleanup.review(&broker).unwrap();
            let batch = &listing.batches[0];
            assert_eq!(batch.items[0].discardable, Some(allowed));
            assert_eq!(batch.expires.is_some(), allowed);
        };
        check(true);
        consent(false);
        check(false);
        assert_eq!(cleanup.release_expired(&broker, u64::MAX).unwrap(), 0);
        consent(true);
        fs::remove_file(&photo).unwrap();
        check(false);
        assert_eq!(
            cleanup
                .discard(&broker, &result.batch, &ids, "DELETE")
                .unwrap()
                .outcomes[0]
                .status,
            "skipped"
        );
        consent(false);
        cleanup.finish(&broker, &result.batch, &ids, false).unwrap();
        assert_eq!(fs::read(thumb).unwrap(), bytes);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_held_thumbnail_requires_the_same_current_original_without_links() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let rule = RULES.iter().find(|r| r.pattern == Pattern::VerifiedThumbnails).unwrap();
        let photo = home.join("pictures/photo 1.jpg");
        write_old(&photo, b"jpeg");
        let uri = format!("file://{}", photo.display()).replace(' ', "%20");
        let thumb = home.join(rule.place).join("normal").join(thumbnail_key(&uri));
        write_old(&thumb, &thumbnail(&uri));
        assert!(rule_accepts_content(rule, &thumb));
        let original = thumbnail_original(&thumb, &Target::new(&thumb).unwrap()).unwrap();
        let moved = home.join("held");
        fs::rename(&thumb, &moved).unwrap();
        let mut held = Target::new(&moved).unwrap();
        write_old(&thumb, b"not the held bytes");
        assert!(!verified_thumbnail(&thumb, &held));
        held.thumbnail_of = Some(Box::new(original));
        assert!(verified_thumbnail(&thumb, &held));
        let saved = home.join("saved");
        fs::rename(&photo, &saved).unwrap();
        write_old(&photo, b"fake");
        assert!(!verified_thumbnail(&thumb, &held));
        fs::remove_file(&photo).unwrap();
        fs::rename(saved, &photo).unwrap();
        fs::File::options()
            .write(true)
            .open(&photo)
            .unwrap()
            .set_modified(old_time() + Duration::from_secs(1))
            .unwrap();
        assert!(!verified_thumbnail(&thumb, &held));
        write_old(&photo, b"new size");
        assert!(!verified_thumbnail(&thumb, &held));
        fs::remove_file(&photo).unwrap();
        assert!(!verified_thumbnail(&thumb, &held));
        let other = home.join("elsewhere/photo 1.jpg");
        write_old(&other, b"jpeg");
        fs::hard_link(&other, &photo).unwrap();
        assert!(!verified_thumbnail(&thumb, &held));
        fs::remove_file(&photo).unwrap();
        std::os::unix::fs::symlink(&other, &photo).unwrap();
        assert!(!verified_thumbnail(&thumb, &held));
        fs::remove_file(&photo).unwrap();
        fs::remove_dir(home.join("pictures")).unwrap();
        std::os::unix::fs::symlink(home.join("elsewhere"), home.join("pictures")).unwrap();
        assert!(!verified_thumbnail(&thumb, &held));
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
        let (stop, whole) = (AtomicBool::new(false), Limit::whole());
        crate::system_care::activity::set_test_programs(&[]);

        // Untouched, git-ignored, untracked, clean build folder IS eligible!
        assert!(eligible_project_build_dir(&nm, &whole).is_ok());
        let (found, _) = discover_project_build_dirs(&home, &stop);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::ProjectFolder);
        assert!(found[0].kind.trashable() && !found[0].kind.discardable());
        assert_eq!(found[0].source, "Project builds · demo-app");

        // Tracking even one file inside node_modules vetoes it.
        write_git_index(&proj, &["package.json", "node_modules/pkg/index.js"]);
        assert_eq!(git_tracks_inside(&proj, "node_modules"), Ok(true));
        assert_eq!(
            eligible_project_build_dir(&nm, &whole).unwrap_err(),
            Skip::Stays(CareReason::Tracked, None)
        );

        // Restore clean git index, then add a secret .env inside node_modules -> must veto!
        write_git_index(&proj, &["package.json"]);
        write_old(&nm.join(".env"), b"SECRET=1");
        assert!(matches!(
            folder_facts(&nm, true, &whole),
            Err(Skip::Stays(CareReason::Private, Some(_)))
        ));
        fs::remove_file(nm.join(".env")).unwrap();

        // Add a nested .git repo inside node_modules -> must veto!
        fs::create_dir(nm.join(".git")).unwrap();
        assert!(matches!(
            folder_facts(&nm, true, &whole),
            Err(Skip::Stays(CareReason::Private, Some(_)))
        ));
        fs::remove_dir(nm.join(".git")).unwrap();

        // Add a private key inside node_modules -> must veto!
        write_old(&nm.join("cert.pem"), b"KEY");
        assert!(matches!(
            folder_facts(&nm, true, &whole),
            Err(Skip::Stays(CareReason::Private, Some(_)))
        ));
        fs::remove_file(nm.join("cert.pem")).unwrap();

        // Unignored folder is vetoed even when untracked.
        let build = proj.join("build");
        write_old(&build.join("out.o"), b"obj");
        assert!(!git_ignores_folder(&proj, "build"));
        assert_eq!(
            eligible_project_build_dir(&build, &whole).unwrap_err(),
            Skip::Stays(CareReason::Tracked, None)
        );
    }

    #[test]
    fn a_change_deep_in_the_source_or_a_new_commit_keeps_the_build_folder() {
        let d = tempfile::Builder::new().prefix("care-active-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let proj = home.join("Projects/active");
        let whole = Limit::whole();
        let recent = Skip::Stays(CareReason::Recent, None);
        write_old(&proj.join("package.json"), b"{}");
        write_old(&proj.join(".gitignore"), b"/dist/\n");
        write_git_index(&proj, &["package.json"]);
        write_old(&proj.join("dist/app.js"), b"built");
        write_old(&proj.join("src/pages/home.ts"), b"old source");
        assert!(eligible_project_build_dir(&proj.join("dist"), &whole).is_ok());

        // Only a file far below the project changed.
        fs::write(proj.join("src/pages/home.ts"), b"written yesterday").unwrap();
        assert_eq!(
            eligible_project_build_dir(&proj.join("dist"), &whole).unwrap_err(),
            recent
        );

        write_old(&proj.join("src/pages/home.ts"), b"old source");
        assert!(eligible_project_build_dir(&proj.join("dist"), &whole).is_ok());
        fs::create_dir_all(proj.join(".git/logs")).unwrap();
        fs::write(proj.join(".git/logs/HEAD"), b"a new commit").unwrap();
        assert_eq!(
            eligible_project_build_dir(&proj.join("dist"), &whole).unwrap_err(),
            recent
        );
    }

    #[test]
    fn a_tracked_folder_is_found_under_another_spelling_and_an_unknown_index_refuses() {
        let d = tempfile::Builder::new().prefix("care-index-").tempdir().unwrap();
        let proj = d.path().canonicalize().unwrap();
        write_git_index(&proj, &["Build/notes.txt"]);
        assert_eq!(git_tracks_inside(&proj, "build"), Ok(true));
        write_git_index(&proj, &["builder/notes.txt"]);
        assert_eq!(git_tracks_inside(&proj, "build"), Ok(false));

        // A split index names only some files. The rest is in another file.
        let path = proj.join(".git/index");
        let whole = fs::read(&path).unwrap();
        let mut split = whole[..whole.len() - 20].to_vec();
        split.extend_from_slice(b"link\0\0\0\x04abcd");
        split.extend_from_slice(&[0; 20]);
        fs::write(&path, split).unwrap();
        assert_eq!(git_tracks_inside(&proj, "build"), Err(()));

        // A file that ends before its checksum refuses too.
        for length in 12..20 {
            let mut short = b"DIRC\0\0\0\x02\0\0\0\0".to_vec();
            short.resize(length, 0);
            fs::write(&path, short).unwrap();
            assert_eq!(git_tracks_inside(&proj, "build"), Err(()), "{length} bytes");
        }

        fs::write(&path, &whole).unwrap();
        fs::write(proj.join(".git/config"), "[extensions]\n\tobjectFormat = sha256\n").unwrap();
        assert_eq!(git_tracks_inside(&proj, "build"), Err(()));
    }

    #[test]
    fn an_exception_in_the_ignore_file_keeps_the_folder() {
        let d = tempfile::Builder::new().prefix("care-ignore-").tempdir().unwrap();
        let proj = d.path().canonicalize().unwrap();
        for (text, ignored) in [
            ("build/\n", true),
            ("build\n!build/keep.txt\n", false),
            ("build/\n!*.txt\n", false),
            ("build/\n!docs/readme.txt\n", true),
            ("# build\n", false),
        ] {
            fs::write(proj.join(".gitignore"), text).unwrap();
            assert_eq!(git_ignores_folder(&proj, "build"), ignored, "{text:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_inside_a_build_folder_stay_links_and_their_targets_stay() {
        let d = tempfile::Builder::new().prefix("care-links-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let outside = home.join("outside.js");
        write_old(&outside, b"a file of the person");
        let folder = home.join("node_modules");
        write_old(&folder.join("pkg/cli.js"), b"tool");
        std::os::unix::fs::symlink(&outside, folder.join("linked.js")).unwrap();
        let whole = Limit::whole();
        let bytes = folder_facts(&folder, true, &whole).unwrap().bytes;
        assert_eq!(bytes, 4, "a link adds nothing");
        fs::create_dir(home.join("store")).unwrap();
        write_old(&home.join("store/shared.js"), b"kept by the package store");
        fs::hard_link(home.join("store/shared.js"), folder.join("shared.js")).unwrap();
        assert_eq!(
            folder_facts(&folder, true, &whole).unwrap().bytes,
            4,
            "a shared file frees nothing"
        );

        let target = Target::new_folder(&folder, bytes, &folder.join("pkg/cli.js")).unwrap();
        let holder = ff_export::transfer::Root::new(&{
            let path = home.join("held");
            fs::create_dir(&path).unwrap();
            path
        })
        .unwrap();
        let held = target.placed(&holder, "project-0".into());
        super::super::super::move_file::move_dir(&target, &held).unwrap();
        assert!(!folder.exists() && held.path().join("linked.js").is_symlink());
        assert_eq!(fs::read(&outside).unwrap(), b"a file of the person");
        super::super::super::move_file::move_dir(&held, &target).unwrap();
        assert_eq!(fs::read(folder.join("pkg/cli.js")).unwrap(), b"tool");
    }

    #[test]
    fn only_results_that_a_tool_makes_again_match_a_build_cache() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let hash = "a".repeat(64);
        let output = "b".repeat(64);
        for name in ["Go build cache", "golangci-lint cache"] {
            let rule = rule_by_name(name).unwrap();
            let root = home.join(rule.place);
            let action = root.join(format!("aa/{hash}-a"));
            let record = format!("v1 {hash} {output} {:20} {:20}\n", 123, 456);
            write_old(&action, record.as_bytes());
            assert!(rule_accepts_file(rule, &root, &action));
            assert!(rule_accepts_content(rule, &action));
            write_old(&action, record.replace(&hash, &output).as_bytes());
            assert!(!rule_accepts_content(rule, &action));
            write_old(&action, record.replace("123", "abc").as_bytes());
            assert!(!rule_accepts_content(rule, &action));
            // Go never makes these again: they are inputs that a long run found.
            assert!(!rule_accepts_file(
                rule,
                &root,
                &root.join(format!("fuzz/example.org/pkg/FuzzRead/{}", &hash[..16]))
            ));
            assert!(!rule_accepts_file(rule, &root, &root.join("README")));
        }

        let gradle = rule_by_name("Gradle build cache").unwrap();
        let dir = home.join(gradle.place);
        write_old(&dir.join("build-cache-1.lock"), b"lock");
        let file = dir.join(&hash[..32]);
        write_old(&file, b"notes that happen to have a hash-shaped name");
        assert!(!rule_accepts_content(gradle, &file));

        let temp = RULES.iter().find(|r| r.name == "Windows temp files").unwrap();
        let root = Path::new("/home/demo/Temp");
        assert!(rule_accepts_file(temp, root, &root.join("app/x1.tmp")));
        for name in ["Offer.docx", "archive/photo.jpg", "notes.txt", "backup.zip", "main.rs"] {
            assert!(!rule_accepts_file(temp, root, &root.join(name)), "{name}");
        }
    }

    #[test]
    fn a_whole_cache_folder_is_offered_only_from_its_own_place_and_when_it_is_quiet() {
        let d = tempfile::Builder::new().prefix("care-derived-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let rule = RULES.iter().find(|r| r.name == "Xcode · DerivedData").unwrap();
        let place = home.join(rule.place);
        let folder = place.join("Example-abc");
        write_old(&folder.join("Build/app.o"), b"object");
        let whole = Limit::whole();
        assert_eq!(eligible_cache_folder(rule, &place, &folder, &whole).unwrap().bytes, 6);
        assert!(eligible_cache_folder(rule, &place, &folder.join("Build"), &whole).is_err());
        assert!(eligible_cache_folder(rule, &place, &place, &whole).is_err());
        fs::write(folder.join("Build/new.o"), b"new").unwrap();
        assert_eq!(
            eligible_cache_folder(rule, &place, &folder, &whole).unwrap_err(),
            Skip::Stays(CareReason::Recent, Some(9))
        );
    }

    #[test]
    fn each_rule_that_deletes_at_once_only_covers_what_rebuilds_itself() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().canonicalize().unwrap().join("x");
        fs::write(&path, b"x").unwrap();
        let target = Target::new(&path).unwrap();
        for rule in RULES {
            if rule.pattern == Pattern::DisposableChildDirs || rule.pattern == Pattern::OldInstallers {
                assert_eq!(rule.disposal, Disposal::Trash, "{}", rule.name);
                assert!(rule.kind.trashable() && !rule.kind.discardable(), "{}", rule.name);
            }
            let pick = Pick {
                id: ff_jobs::id(),
                target: target.clone(),
                keeper: None,
                kind: rule.kind,
                source: rule.name.into(),
            };
            if super::super::released_later(&pick) {
                assert_eq!(
                    (rule.risk, rule.disposal),
                    (Risk::Rebuilds, Disposal::OneClickDelete),
                    "{}",
                    rule.name
                );
            }
            // An app that keeps its cache open must be named, or the file must be a finished report.
            if rule.kind == Kind::Chromium {
                assert!(!rule.app_processes.is_empty(), "{}", rule.name);
            }
        }
    }

    #[test]
    fn logs_reports_and_temporary_files_wait_for_a_choice_and_a_typed_word() {
        for rule in RULES {
            if matches!(
                rule.pattern,
                Pattern::OldLogs | Pattern::CrashReports | Pattern::TemporaryFiles
            ) {
                assert_eq!(
                    (rule.risk, rule.disposal),
                    (Risk::Review, Disposal::TypedDelete),
                    "{}",
                    rule.name
                );
            }
        }
    }

    #[test]
    fn music_for_offline_use_is_never_a_cache() {
        for rule in RULES {
            assert!(!rule.name.contains("Spotify") && !rule.place.to_lowercase().contains("spotify"));
        }
        let rule = RULES.iter().find(|r| r.pattern == Pattern::FlatpakDrawing).unwrap();
        let root = Path::new("/home/demo/.var/app");
        assert!(rule_accepts_file(
            rule,
            root,
            &root.join("org.example.App/cache/fontconfig/a.cache-9")
        ));
        for file in [
            "com.spotify.Client/cache/spotify/Data/00/song.file",
            "org.example.App/cache/downloads/film",
            "org.example.App/data/fontconfig/a",
            "org.example.App/config/cache/fontconfig/a",
        ] {
            assert!(!rule_accepts_file(rule, root, &root.join(file)), "{file}");
        }
        for name in ["Diagnostic reports", "Windows crash dumps", "Windows error reports"] {
            let rule = RULES.iter().find(|r| r.name == name).unwrap();
            assert_eq!(
                (rule.risk, rule.disposal),
                (Risk::Review, Disposal::TypedDelete),
                "{name}"
            );
        }
    }

    /// A project that nobody touched, with one build folder that Git ignores.
    fn quiet_project(project: &Path, folder: &str) -> PathBuf {
        write_old(&project.join("package.json"), b"{}");
        write_old(&project.join(".gitignore"), format!("{folder}/\n").as_bytes());
        write_git_index(project, &["package.json"]);
        let build = project.join(folder);
        write_old(&build.join("pkg/index.js"), b"made up");
        build
    }

    #[test]
    fn many_folders_in_documents_do_not_hide_the_other_places() {
        let d = tempfile::Builder::new().prefix("care-share-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        crate::system_care::activity::set_test_programs(&[]);
        for index in 0..600 {
            fs::create_dir_all(home.join(format!("Documents/folder {index}/a/b"))).unwrap();
        }
        quiet_project(&home.join("Projects/shop"), "node_modules");
        quiet_project(&home.join("Work/group/site"), "dist");
        let (found, source) = discover_project_build_dirs(&home, &AtomicBool::new(false));
        let mut names: Vec<_> = found.iter().map(|pick| pick.source.as_str()).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            ["Project builds · shop", "Project builds · site"],
            "{}",
            source.status
        );
    }

    #[test]
    fn a_folder_that_stays_is_named_with_its_reason_and_the_largest_comes_first() {
        let d = tempfile::Builder::new().prefix("care-reasons-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        crate::system_care::activity::set_test_programs(&[]);
        let project = |name: &str| home.join("Projects").join(name);
        let keys = quiet_project(&project("shop"), "node_modules");
        write_old(&keys.join("pkg/test/server.pem"), &[0; 500]);
        // The list of public authorities is no key, so this one is offered.
        let public = quiet_project(&project("python"), ".venv");
        write_old(&public.join("lib/certifi/cacert.pem"), b"public");
        let fresh = quiet_project(&project("fresh"), "target");
        fs::write(fresh.join("new.o"), b"new").unwrap();
        quiet_project(&project("active"), "dist");
        fs::write(project("active").join("notes.md"), b"today").unwrap();
        quiet_project(&project("kept"), "build");
        write_git_index(&project("kept"), &["build/pkg/index.js"]);

        let (found, source) = discover_project_build_dirs(&home, &AtomicBool::new(false));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].source, "Project builds · python");
        assert_eq!((source.status.as_str(), source.count), ("Checked", 1));
        let mut rows: Vec<_> = source
            .excluded
            .iter()
            .map(|row| (row.name.as_str(), row.reason, row.bytes))
            .collect();
        assert_eq!(rows[0], ("shop · node_modules", CareReason::Private, Some(507)));
        assert_eq!(rows[1], ("fresh · target", CareReason::Recent, Some(10)));
        rows[2..].sort_by_key(|row| row.0);
        assert_eq!(
            rows[2..],
            [
                ("active · dist", CareReason::Recent, None),
                ("kept · build", CareReason::Tracked, None)
            ]
        );
    }

    #[test]
    fn a_folder_above_the_limit_says_so_with_a_lower_bound_and_a_key_is_never_hidden_by_it() {
        let d = tempfile::Builder::new().prefix("care-large-").tempdir().unwrap();
        let folder = d.path().canonicalize().unwrap().join("node_modules");
        for index in 0..8 {
            write_old(&folder.join(format!("{index}.js")), b"1234");
        }
        let limit = |entries| Limit {
            entries,
            ..Limit::whole()
        };
        assert_eq!(folder_facts(&folder, true, &limit(8)).unwrap().bytes, 32);
        assert_eq!(
            folder_facts(&folder, true, &limit(7)).unwrap_err(),
            Skip::Stays(CareReason::Large, Some(28))
        );
        fs::create_dir(folder.join("a")).unwrap();
        write_old(&folder.join("a/id_rsa"), b"key");
        assert_eq!(
            folder_facts(&folder, true, &limit(10)).unwrap_err(),
            Skip::Stays(CareReason::Private, Some(35))
        );
        assert_eq!(
            Limit::whole().entries,
            Limit::new(&AtomicBool::new(false), TURN).entries
        );
    }

    #[test]
    fn a_stop_or_the_end_of_the_time_ends_every_long_look() {
        let d = tempfile::Builder::new().prefix("care-stop-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        crate::system_care::activity::set_test_programs(&[]);
        let project = home.join("Projects/shop");
        let build = quiet_project(&project, "node_modules");
        let stop = AtomicBool::new(true);
        for limit in [
            Limit {
                stop: &stop,
                ..Limit::whole()
            },
            Limit::new(&AtomicBool::new(false), Duration::ZERO),
        ] {
            assert_eq!(
                project_untouched_for_days(&project, 30, &limit).unwrap_err(),
                Skip::Ended
            );
            assert_eq!(folder_facts(&build, true, &limit).unwrap_err(), Skip::Ended);
            // Time that ran out is no reason to call a folder large.
            let mut review = Review::default();
            assert!(!look_at_build(&mut review, &build, &limit));
            assert!(review.picks.is_empty() && review.excluded.is_empty());
        }
        let (found, source) = discover_project_build_dirs(&home, &stop);
        assert_eq!((found.len(), source.status.as_str()), (0, "Partial"));

        // The same folder is ready to move until the person stops.
        let mut review = Review::default();
        assert!(look_at_build(&mut review, &build, &Limit::whole()));
        stop.store(false, Relaxed);
        let mut rules = super::super::Rules::for_picks(&review.picks, Default::default(), &stop);
        assert!(rules.eligible(&review.picks[0]));
        stop.store(true, Relaxed);
        assert!(!rules.eligible(&review.picks[0]));
    }

    #[test]
    fn places_with_whole_cache_folders_take_turns_and_say_what_stays() {
        let d = tempfile::Builder::new().prefix("care-shelves-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        crate::system_care::activity::set_test_programs(&[]);
        let rules = rules_for(System::Mac);
        let place = |name: &str| home.join(rules.iter().find(|rule| rule.name == name).unwrap().place);
        for index in 0..300 {
            write_old(
                &place("Xcode · DerivedData").join(format!("App-{index}/a.o")),
                b"object",
            );
        }
        write_old(&place("CocoaPods cache").join("Release/a.h"), b"header");
        fs::create_dir_all(place("CocoaPods cache").join("Busy")).unwrap();
        fs::write(place("CocoaPods cache").join("Busy/b.h"), b"new").unwrap();
        let (found, sources) = review_cache_folders(&home, true, &rules, &Limit::whole());
        let row = |name: &str| sources.iter().find(|source| source.name == name).unwrap();
        assert_eq!(found.len(), 257);
        assert_eq!(
            (
                row("Xcode · DerivedData").status.as_str(),
                row("Xcode · DerivedData").count
            ),
            ("Partial", 256)
        );
        let pods = row("CocoaPods cache");
        assert_eq!((pods.status.as_str(), pods.count), ("Checked", 1));
        assert_eq!(pods.excluded[0].name, "Busy");
        assert_eq!(
            (pods.excluded[0].reason, pods.excluded[0].bytes),
            (CareReason::Recent, Some(3))
        );
        assert_eq!(row("Yarn downloads").status, "Missing");
    }

    #[test]
    fn a_build_folder_that_changed_after_it_was_offered_stays() {
        let d = tempfile::Builder::new().prefix("care-changed-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        crate::system_care::activity::set_test_programs(&[]);
        let build = quiet_project(&home.join("Projects/shop"), "node_modules");
        let (found, _) = discover_project_build_dirs(&home, &AtomicBool::new(false));
        let eligible = || super::super::eligible_at(&home, &found[0]);
        assert!(eligible());
        write_old(&build.join("late.key"), b"key");
        assert!(!eligible());
        fs::remove_file(build.join("late.key")).unwrap();
        assert!(eligible());
        // Another folder under the same name is not the one that the person saw.
        fs::rename(&build, home.join("aside")).unwrap();
        quiet_project(&home.join("Projects/shop"), "node_modules");
        assert!(!eligible());
    }
}
