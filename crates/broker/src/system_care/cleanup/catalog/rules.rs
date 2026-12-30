//! Reviewed, data-driven cache rules for macOS, Windows and Linux, plus
//! safe automatic project build folder and old installer discovery.
//! Every rule names its place, file pattern, minimum age, app processes that
//! must be closed, risk, what comes back and how it is freed.

use super::{
    super::super::activity::{may_be_running, tool_activity, ToolActivity},
    local, ordinary, CareProgram, CareSource, Kind, Pick, Source, Target,
};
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
        risk: Risk::Rebuilds,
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

/// What the file itself must say, wherever it is now. Names and places are checked by `rule_accepts_file`.
pub(super) fn rule_accepts_content(rule: &Rule, file: &Path) -> bool {
    rule.pattern != Pattern::VerifiedThumbnails || thumbnail_original_exists(file)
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

/// Read a whole folder without following links. Returns its size and its newest file, or nothing if any part
/// could not be read. With `private`, a nested repository, environment file or key refuses the folder.
fn folder_facts(dir: &Path, private: bool, stop: &AtomicBool) -> Option<(u64, SystemTime)> {
    let mut stack = vec![dir.to_path_buf()];
    let mut total: u64 = 0;
    let mut latest: Option<SystemTime> = None;
    let mut visited = 0usize;
    while let Some(current) = stack.pop() {
        if stop.load(Relaxed) {
            return None;
        }
        for entry in fs::read_dir(&current).ok()? {
            visited += 1;
            if visited > 150_000 {
                return None;
            }
            let entry = entry.ok()?;
            let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
            // The list of public certificate authorities that comes with Python packages is not a key.
            let public = lower == "cacert.pem";
            if private
                && !public
                && (matches!(
                    lower.as_str(),
                    ".git" | ".hg" | ".svn" | ".env" | "id_rsa" | "id_ed25519" | "id_ecdsa"
                ) || lower.starts_with(".env.")
                    || [".pem", ".key", ".p12", ".pfx", ".keystore", ".jks"]
                        .iter()
                        .any(|end| lower.ends_with(end)))
            {
                return None;
            }
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).ok()?;
            if meta.is_symlink() {
                // Moving the folder moves the link and leaves its target alone.
                continue;
            }
            if !ordinary(&meta) {
                return None;
            }
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                let changed = meta.modified().ok()?;
                latest = Some(latest.map_or(changed, |at| at.max(changed)));
                // A file that a package store also holds keeps its space when this name goes.
                #[cfg(unix)]
                if std::os::unix::fs::MetadataExt::nlink(&meta) > 1 {
                    continue;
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

fn quiet_since(at: SystemTime, days: u64) -> bool {
    at.elapsed().is_ok_and(|age| age >= Duration::from_secs(days * 86_400))
}

/// Whether nobody worked on the project: no source file at any depth and no commit is newer.
/// Build folders do not count, because they are looked at by themselves.
fn project_untouched_for_days(project_root: &Path, days: u64) -> bool {
    for name in ["index", "HEAD", "logs/HEAD", "FETCH_HEAD", "COMMIT_EDITMSG"] {
        match fs::symlink_metadata(project_root.join(".git").join(name)) {
            Ok(meta) if meta.modified().is_ok_and(|at| quiet_since(at, days)) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return false,
        }
    }
    let mut stack = vec![project_root.to_path_buf()];
    let mut visited = 0usize;
    let mut checked_any = false;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            return false;
        };
        for entry in entries {
            visited += 1;
            let Ok(entry) = entry else { return false };
            if visited > 20_000 {
                return false;
            }
            let name = entry.file_name();
            if name == ".git" || dir == project_root && PROJECT_BUILD_DIRS.iter().any(|sub| name == *sub) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                return false;
            };
            if meta.is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(entry.path());
                continue;
            }
            if !meta.modified().is_ok_and(|at| quiet_since(at, days)) {
                return false;
            }
            checked_any = true;
        }
    }
    checked_any
}

/// Check one whole cache folder, such as one project in Xcode DerivedData, against its rule.
pub(super) fn eligible_cache_folder(rule: &Rule, place: &Path, folder: &Path, stop: &AtomicBool) -> Option<u64> {
    let name = folder.file_name()?.to_str()?;
    if rule.pattern != Pattern::DisposableChildDirs
        || folder.parent() != Some(place)
        || name.starts_with('.')
        || !local(folder)
        || is_trap_path(folder)
    {
        return None;
    }
    let (bytes, latest) = folder_facts(folder, false, stop)?;
    quiet_since(latest, rule.min_days).then_some(bytes)
}

/// Offer the whole cache folders of this system. An app that uses one must be closed.
pub(super) fn discover_cache_folders(home: &Path, protected: bool, stop: &AtomicBool) -> (Vec<Pick>, Vec<CareSource>) {
    let start = Instant::now();
    let (mut picks, mut sources) = (vec![], vec![]);
    for rule in rules_for(System::current()) {
        if rule.pattern != Pattern::DisposableChildDirs {
            continue;
        }
        let place = home.join(rule.place);
        let mut count = 0;
        let status = if rule.needs_protected && !protected {
            "Permission needed"
        } else if !local(&place) {
            "Missing"
        } else if tool(rule.name).map_or_else(
            || may_be_running(rule.app_processes),
            |tool| tool.activity() == ToolActivity::Open,
        ) {
            "In use or locked"
        } else if let Ok(entries) = fs::read_dir(&place) {
            let mut status = "Checked";
            for entry in entries {
                let Ok(entry) = entry else {
                    status = "Partial";
                    break;
                };
                if stop.load(Relaxed) || start.elapsed() > Duration::from_secs(5) || count >= 256 {
                    status = "Partial";
                    break;
                }
                let folder = entry.path();
                let found = eligible_cache_folder(rule, &place, &folder, stop)
                    .zip(first_regular_file(&folder))
                    .and_then(|(bytes, sample)| Target::new_folder(&folder, bytes, &sample).ok());
                if let Some(target) = found {
                    count += 1;
                    picks.push(Pick {
                        id: ff_jobs::id(),
                        source: rule.name.into(),
                        kind: Kind::CacheFolder,
                        target,
                        keeper: None,
                    });
                }
            }
            status
        } else {
            "Not allowed"
        };
        sources.push(CareSource {
            waiting: None,
            returns: None,
            name: rule.name.into(),
            status: status.into(),
            count,
        });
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

/// Check whether `build_dir` (e.g. `<project>/node_modules`) meets all Phase 2.4 safety rules.
/// Whether a build may be running is a question for `Rules::tool_use`.
pub(super) fn eligible_project_build_dir(build_dir: &Path, stop: &AtomicBool) -> Option<u64> {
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
    // 3. Contents hold no nested repo, env file or key, and all items are older than 30 days.
    let (bytes, latest) = folder_facts(build_dir, true, stop)?;
    quiet_since(latest, 30).then_some(bytes)
}

/// Automatically scan common project roots under `home` (bounded) for safe build folders.
pub(in super::super) fn discover_project_build_dirs(home: &Path, stop: &AtomicBool) -> (Vec<Pick>, CareSource) {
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
    if tool(PROJECTS).is_some_and(|tool| tool.activity() == ToolActivity::Open) {
        roots.clear();
        status = "In use or locked";
    }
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
                .map(super::super::super::label)
                .unwrap_or_else(|| "Project".into());
            for sub in PROJECT_BUILD_DIRS {
                let candidate = dir.join(sub);
                if let Some(bytes) = eligible_project_build_dir(&candidate, stop) {
                    if let Some(sample) = first_regular_file(&candidate) {
                        if let Ok(target) = Target::new_folder(&candidate, bytes, &sample) {
                            picks.push(Pick {
                                id: ff_jobs::id(),
                                source: format!("{PROJECTS} · {project_name}"),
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
        for (at, entry) in entries.flatten().enumerate() {
            if at == 1024 {
                status = "Partial";
                break;
            }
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
        returns: None,
        name: PROJECTS.into(),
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
        assert!(rule_accepts_content(thumb_rule, &thumb_file));
        fs::remove_file(&orig_photo).unwrap();
        assert!(!rule_accepts_content(thumb_rule, &thumb_file));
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
        crate::system_care::activity::set_test_programs(&[]);

        // Untouched, git-ignored, untracked, clean build folder IS eligible!
        assert!(eligible_project_build_dir(&nm, &stop).is_some());
        let (found, _) = discover_project_build_dirs(&home, &stop);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::ProjectFolder);
        assert!(found[0].kind.trashable() && !found[0].kind.discardable());
        assert_eq!(found[0].source, "Project builds · demo-app");

        // Tracking even one file inside node_modules vetoes it.
        write_git_index(&proj, &["package.json", "node_modules/pkg/index.js"]);
        assert_eq!(git_tracks_inside(&proj, "node_modules"), Ok(true));
        assert!(eligible_project_build_dir(&nm, &stop).is_none());

        // Restore clean git index, then add a secret .env inside node_modules -> must veto!
        write_git_index(&proj, &["package.json"]);
        write_old(&nm.join(".env"), b"SECRET=1");
        assert!(folder_facts(&nm, true, &stop).is_none());
        fs::remove_file(nm.join(".env")).unwrap();

        // Add a nested .git repo inside node_modules -> must veto!
        fs::create_dir(nm.join(".git")).unwrap();
        assert!(folder_facts(&nm, true, &stop).is_none());
        fs::remove_dir(nm.join(".git")).unwrap();

        // Add a private key inside node_modules -> must veto!
        write_old(&nm.join("cert.pem"), b"KEY");
        assert!(folder_facts(&nm, true, &stop).is_none());
        fs::remove_file(nm.join("cert.pem")).unwrap();

        // Unignored folder is vetoed even when untracked.
        let build = proj.join("build");
        write_old(&build.join("out.o"), b"obj");
        assert!(!git_ignores_folder(&proj, "build"));
        assert!(eligible_project_build_dir(&build, &stop).is_none());
    }

    #[test]
    fn a_change_deep_in_the_source_or_a_new_commit_keeps_the_build_folder() {
        let d = tempfile::Builder::new().prefix("care-active-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let proj = home.join("Projects/active");
        let stop = AtomicBool::new(false);
        write_old(&proj.join("package.json"), b"{}");
        write_old(&proj.join(".gitignore"), b"/dist/\n");
        write_git_index(&proj, &["package.json"]);
        write_old(&proj.join("dist/app.js"), b"built");
        write_old(&proj.join("src/pages/home.ts"), b"old source");
        assert!(eligible_project_build_dir(&proj.join("dist"), &stop).is_some());

        // Only a file far below the project changed.
        fs::write(proj.join("src/pages/home.ts"), b"written yesterday").unwrap();
        assert!(eligible_project_build_dir(&proj.join("dist"), &stop).is_none());

        write_old(&proj.join("src/pages/home.ts"), b"old source");
        assert!(eligible_project_build_dir(&proj.join("dist"), &stop).is_some());
        fs::create_dir_all(proj.join(".git/logs")).unwrap();
        fs::write(proj.join(".git/logs/HEAD"), b"a new commit").unwrap();
        assert!(eligible_project_build_dir(&proj.join("dist"), &stop).is_none());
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
        let stop = AtomicBool::new(false);
        let (bytes, _) = folder_facts(&folder, true, &stop).unwrap();
        assert_eq!(bytes, 4, "a link adds nothing");
        fs::create_dir(home.join("store")).unwrap();
        write_old(&home.join("store/shared.js"), b"kept by the package store");
        fs::hard_link(home.join("store/shared.js"), folder.join("shared.js")).unwrap();
        assert_eq!(
            folder_facts(&folder, true, &stop).unwrap().0,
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
        let go = RULES.iter().find(|r| r.name == "Go build cache").unwrap();
        let root = Path::new("/home/demo/.cache/go-build");
        let hash = "a".repeat(64);
        assert!(rule_accepts_file(go, root, &root.join(format!("aa/{hash}-d"))));
        // Go never makes these again: they are inputs that a long run found.
        assert!(!rule_accepts_file(
            go,
            root,
            &root.join(format!("fuzz/example.org/pkg/FuzzRead/{}", &hash[..16]))
        ));
        assert!(!rule_accepts_file(go, root, &root.join("README")));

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
        let stop = AtomicBool::new(false);
        assert_eq!(eligible_cache_folder(rule, &place, &folder, &stop), Some(6));
        assert!(eligible_cache_folder(rule, &place, &folder.join("Build"), &stop).is_none());
        assert!(eligible_cache_folder(rule, &place, &place, &stop).is_none());
        fs::write(folder.join("Build/new.o"), b"new").unwrap();
        assert!(eligible_cache_folder(rule, &place, &folder, &stop).is_none());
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
}
