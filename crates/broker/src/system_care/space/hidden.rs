//! A second, disjoint view of the same accepted files. Labels always come from
//! this vocabulary. No path, token or personal filename enters a hidden row.
use super::{combined, family, photo, selection, CareFolder, CareRow, CareSlice, CareSpaceFacts, Scope, MAX_BYTES};
use ff_core::{FfError, Result};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs::Metadata,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use ts_rs::TS;

#[derive(Debug, Default, Serialize, TS)]
#[ts(export)]
pub(super) struct CareHiddenPlace {
    kind: String,
    name: String,
    category: String,
    allocated: u64,
    logical: u64,
    files: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    modified: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    folder: Option<String>,
}

// Folder reveal has a smaller vocabulary than measurement. Only a fixed,
// independently revalidated path is eligible, never a renderer-supplied path.
pub(super) fn location(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "extensions" => ".vscode/extensions",
        "models" => ".ollama/models",
        "languages" => ".rustup/toolchains",
        "vm" => "VirtualBox VMs",
        #[cfg(target_os = "macos")]
        "build" => "Library/Developer/Xcode/DerivedData",
        #[cfg(target_os = "macos")]
        "cache" => "Library/Caches",
        #[cfg(target_os = "macos")]
        "logs" => "Library/Logs",
        #[cfg(target_os = "macos")]
        "backups" => "Library/Application Support/MobileSync/Backup",
        #[cfg(target_os = "macos")]
        "simulators" => "Library/Developer/CoreSimulator",
        #[cfg(target_os = "macos")]
        "android" => "Library/Android",
        #[cfg(target_os = "macos")]
        "appData" => "Library/Application Support",
        #[cfg(windows)]
        "backups" => "Apple/MobileSync/Backup",
        #[cfg(windows)]
        "temporary" => "AppData/Local/Temp",
        #[cfg(windows)]
        "appData" => "AppData",
        #[cfg(windows)]
        "android" => "AppData/Local/Android",
        #[cfg(target_os = "linux")]
        "appData" => ".local/share",
        #[cfg(target_os = "linux")]
        "flatpak" => ".local/share/flatpak/runtime",
        #[cfg(target_os = "linux")]
        "cache" => ".cache",
        _ => return None,
    })
}

fn title(kind: &str) -> &'static str {
    match kind {
        "codeCache" => "VS Code · compiled scripts",
        "codiumCache" => "VSCodium · compiled scripts",
        "cursorCache" => "Cursor · compiled scripts",
        "windsurfCache" => "Windsurf · compiled scripts",
        "cache" => "App caches",
        "build" => "Xcode build files",
        "packages" => "Package downloads",
        "logs" => "App logs and crash reports",
        "attachments" => "Copies of mail attachments",
        "temporary" => "Temporary app files",
        "backups" => "Phone and tablet backups",
        "simulators" => "Phone simulators",
        "android" => "Android tools and test phones",
        "models" => "AI models",
        "languages" => "Language versions",
        "projects" => "Hidden parts of projects",
        "installer" => "macOS installers",
        "extensions" => "Editor extensions",
        "docker" => "Docker",
        "vm" => "Virtual computers",
        "wsl" => "Linux on Windows",
        "messages" => "Messages",
        "mail" => "Mail",
        "photos" => "Photos library",
        "media" => "Offline media",
        "chat" => "Chat and meeting apps",
        "office" => "Office apps",
        "notes" => "Notes",
        "appData" => "App data",
        "flatpak" => "Flatpak runtimes",
        "snap" => "Snap packages",
        "windowsOld" => "Previous Windows",
        "windowsInstaller" => "Windows Installer",
        "sound" => "Sound libraries and plug-ins",
        "phoneUpdates" => "iPhone and iPad updates",
        "system" => "System files",
        "memory" => "Memory and sleep files",
        "systemTemp" => "Temporary system files",
        "search" => "Search index",
        "appleAssets" => "Apple models and wallpapers",
        "updates" => "System updates",
        "linuxSystem" => "Linux packages and logs",
        "history" => "Project history",
        _ => "Other hidden folders",
    }
}

fn protected(name: &str) -> bool {
    matches!(
        name,
        ".ssh"
            | ".gnupg"
            | ".aws"
            | ".azure"
            | ".kube"
            | ".netrc"
            | ".npmrc"
            | ".env"
            | ".secrets"
            | ".password-store"
            | "keychains"
            | "keychain"
            | "credentials"
            | "wallet"
            | "cookies"
            | "cookies.sqlite"
            | "logins.json"
            | "login data"
            | "passwords"
            | "secrets"
            | "accounts"
            | "keyrings"
            | "private keys"
            | "id_rsa"
            | "id_ed25519"
            | "password"
            | "passwd"
            | "signins.sqlite"
            | "key4.db"
            | "protect"
            | "vault"
    ) || name.starts_with(".env.")
        || name.ends_with(".key")
        || name.ends_with(".pem")
        || name.ends_with(".p12")
        || name.ends_with(".keychain-db")
}

pub(super) fn invisible(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 2 != 0
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        meta.st_flags() & 0x8000 != 0
    }
    #[cfg(target_os = "linux")]
    {
        let _ = meta;
        false
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Area {
    pub(super) category: &'static str,
    kind: &'static str,
    system: bool,
    private: bool,
}

impl Area {
    pub(super) fn root(category: &'static str) -> Self {
        let kind = match category {
            "" | "Apps" => "",
            "Previous Windows" => "windowsOld",
            "Sound libraries and plug-ins" => "sound",
            "Snap packages" => "snap",
            "Flatpak runtimes" => "flatpak",
            "Boot files" | "System logs" | "Package downloads" => "linuxSystem",
            "Memory and sleep files" => "memory",
            "Search index" => "search",
            "System updates" => "updates",
            "Temporary system files" => "systemTemp",
            "Apple models and wallpapers" => "appleAssets",
            _ => "system",
        };
        Self {
            category,
            kind,
            system: !category.is_empty(),
            private: false,
        }
    }

    pub(super) fn reason(self) -> &'static str {
        if self.kind.is_empty() {
            self.category
        } else {
            title(self.kind)
        }
    }

    pub(super) fn excludes(self, name: &str) -> bool {
        self.system && matches!(name, "users" | "home" | "profiles" | "documents and settings")
    }

    fn set(self, category: &'static str, kind: &'static str) -> Self {
        Self { category, kind, ..self }
    }

    pub(super) fn child(self, path: &Path, name: &str, meta: &Metadata) -> Self {
        if self.private || protected(name) {
            let category = if self.category.is_empty() {
                "Other hidden folders"
            } else {
                self.category
            };
            return Self {
                private: true,
                ..self.set(category, "other")
            };
        }
        if self.system {
            if name.starts_with("install macos") && name.ends_with(".app") {
                return self.set("Installers", "installer");
            }
            if self.category == "System" && name == "installer" && path.parent() == Some(Path::new("")) && cfg!(windows)
            {
                return self.set("Windows Installer", "windowsInstaller");
            }
            if matches!(name, "softwaredistribution" | "winsxs" | "updates") {
                return self.set("System updates", "updates");
            }
            if matches!(name, "temp" | "tmp") && self.category == "System" {
                return self.set("Temporary system files", "systemTemp");
            }
            if name.contains("mobileasset_uaf") || name.contains("wallpaper") || name.contains("mobileasset_generative")
            {
                return self.set("Apple models and wallpapers", "appleAssets");
            }
            return self;
        }
        if name == ".git" || name == ".hg" || name == ".svn" || self.kind == "history" {
            return self.set("Projects", "history");
        }
        if matches!(
            name,
            "node_modules"
                | ".venv"
                | ".tox"
                | ".next"
                | ".nuxt"
                | ".turbo"
                | ".pytest_cache"
                | "__pycache__"
                | ".parcel-cache"
                | ".build"
        ) || (self.category == "Projects" && matches!(name, "target" | "venv" | "dist" | "build" | ".gradle"))
        {
            return self.set("Projects", "projects");
        }
        if photo(name) {
            return self.set("Pictures", "photos");
        }
        if name.starts_with("install macos") && name.ends_with(".app") {
            return self.set("Installers", "installer");
        }
        if name.ends_with(".pvm")
            || name.ends_with(".vmwarevm")
            || name.ends_with(".utm")
            || name.ends_with(".vdi")
            || name.ends_with(".vmdk")
        {
            return self.set("Virtual machines", "vm");
        }
        if name.ends_with(".vhdx") && (self.kind == "wsl" || self.category == "App data") {
            return self.set("Virtual machines", "wsl");
        }
        if meta.is_dir() {
            let normalized = path.to_string_lossy().to_ascii_lowercase();
            #[cfg(windows)]
            let normalized = normalized.replace('\\', "/");
            if let Some((category, kind)) = known(&normalized) {
                return self.set(category, kind);
            }
            if self.category == "App data" {
                let kind = match name {
                    "com.apple.mail" => "mail",
                    "com.apple.notes" | "group.com.apple.notes" => "notes",
                    "com.apple.messages" | "com.apple.ichat" => "messages",
                    "group.com.docker" | "com.docker.docker" | "docker" | "containers-storage" => "docker",
                    "slack"
                    | "zoom.us"
                    | "discord"
                    | "teams"
                    | "whatsapp"
                    | "telegram desktop"
                    | "com.tinyspeck.slackmacgap"
                    | "us.zoom.xos" => "chat",
                    "com.microsoft.word"
                    | "com.microsoft.excel"
                    | "com.microsoft.powerpoint"
                    | "ubf8t346g9.office"
                    | "office" => "office",
                    "spotify"
                    | "com.apple.tv"
                    | "com.apple.podcasts"
                    | "group.com.apple.podcasts"
                    | "com.apple.music" => "media",
                    _ => self.kind,
                };
                return self.set(self.category, kind);
            }
        }
        if self.category.is_empty() {
            return if meta.is_dir() || name.starts_with('.') || invisible(meta) {
                self.set("Other hidden folders", "other")
            } else {
                self.set("Other files", "")
            };
        }
        if self.kind.is_empty() && (name.starts_with('.') || invisible(meta) || name.ends_with(".app")) {
            return self.set(self.category, "other");
        }
        self
    }
}

/// A link into a review, never a reason to select a file. Use only map labels.
pub(in crate::system_care) fn review_area(relative: &Path) -> Option<String> {
    let normalized = relative.to_str()?.to_ascii_lowercase();
    #[cfg(windows)]
    let normalized = normalized.replace('\\', "/");
    let mut path = normalized.as_str();
    loop {
        if let Some((category, kind)) = known(path) {
            return (matches!(kind, "packages" | "cache") || kind.ends_with("Cache"))
                .then(|| format!("{kind}|{category}"));
        }
        path = path.rsplit_once('/')?.0;
    }
}

// Exact home-relative prefixes are matched on entering each directory. Their
// classification is inherited by descendants until a more specific match.
fn known(path: &str) -> Option<(&'static str, &'static str)> {
    if let Some(parent) = path.strip_suffix("/code cache/js") {
        let profile = if cfg!(target_os = "macos") {
            "library/application support/"
        } else if cfg!(windows) {
            "appdata/roaming/"
        } else {
            ".config/"
        };
        let kind = match parent.strip_prefix(profile)? {
            "code" => "codeCache",
            "vscodium" => "codiumCache",
            "cursor" => "cursorCache",
            "windsurf" => "windsurfCache",
            _ => return None,
        };
        return Some(("App caches", kind));
    }
    Some(match path {
        "downloads" => ("Downloads", ""),
        "desktop" => ("Desktop", ""),
        "documents" => ("Documents", ""),
        "pictures" => ("Pictures", ""),
        "movies" | "videos" => ("Movies", ""),
        "music" => ("Music", ""),
        "projects" | "developer" | "code" | "repos" | "src" | "workspace" | "workspaces" | "development" | "github" => {
            ("Projects", "")
        }
        "applications" | "appdata/local/programs" | ".local/share/flatpak/app" => ("Apps", ""),
        "library" => ("Other hidden folders", "other"),
        "library/application support"
        | "library/containers"
        | "library/group containers"
        | "library/preferences"
        | "library/saved application state"
        | "library/webkit"
        | "appdata"
        | ".local/share"
        | ".var/app"
        | ".config"
        | "snap" => ("App data", "appData"),
        "library/caches" => ("App caches", "cache"),
        ".cache" => ("Local cache", "cache"),
        ".cargo/registry/cache" => ("Cargo downloads", "packages"),
        ".nuget/packages" => ("NuGet packages", "packages"),
        ".gradle/caches" => ("Gradle caches", "packages"),
        ".npm/_cacache" | "appdata/local/npm-cache" => ("npm cache", "packages"),
        "appdata/local/pip/cache" | ".cache/pip" | "library/caches/pip" => ("pip cache", "packages"),
        "library/caches/homebrew"
        | "library/caches/yarn"
        | "library/pnpm/store"
        | ".cache/yarn"
        | ".m2/repository"
        | ".pnpm-store"
        | ".cache/pnpm"
        | ".local/share/pnpm/store"
        | ".cache/uv"
        | ".cache/go-build"
        | "go/pkg/mod/cache/download"
        | ".gradle/wrapper/dists"
        | ".pub-cache"
        | "appdata/local/pnpm/store" => ("Package downloads", "packages"),
        "appdata/local/microsoft/edge/user data/default/cache" => ("Edge cache", "cache"),
        "appdata/local/google/chrome/user data/default/cache" => ("Chrome cache", "cache"),
        "appdata/local/temp" => ("App temporary files", "temporary"),
        "library/logs" | "appdata/local/crashdumps" | ".local/state/log" => ("App data", "logs"),
        "library/audio"
        | "library/sounds"
        | "library/application support/garageband"
        | "library/application support/logic"
        | "music/audio music apps"
        | "music/garageband"
        | "music/logic"
        | ".vst"
        | ".vst3"
        | ".lv2"
        | "appdata/roaming/steinberg" => ("Sound libraries and plug-ins", "sound"),
        "library/itunes/iphone software updates"
        | "library/itunes/ipad software updates"
        | "appdata/roaming/apple computer/itunes/iphone software updates"
        | "appdata/roaming/apple computer/itunes/ipad software updates" => ("Phone updates", "phoneUpdates"),
        "library/safari" | "library/safari sandbox broker" => ("App data", "appData"),
        "library/messages" => ("App data", "messages"),
        "library/mail" => ("App data", "mail"),
        "library/containers/com.apple.mail/data/library/mail downloads" | "library/mail downloads" => {
            ("App data", "attachments")
        }
        "library/application support/mobilesync/backup"
        | "apple/mobilesync/backup"
        | "appdata/roaming/apple computer/mobilesync/backup" => ("Phone backups", "backups"),
        "library/developer/xcode/deriveddata" => ("Developer tools", "build"),
        "library/developer/coresimulator" | "library/developer/xcode/ios devicesupport" => {
            ("Developer tools", "simulators")
        }
        "library/android" | ".android" | "android/sdk" | "appdata/local/android" => ("Developer tools", "android"),
        "library/developer" | ".cargo" | ".gradle" => ("Developer tools", "other"),
        ".rustup/toolchains"
        | ".nvm/versions"
        | ".pyenv/versions"
        | ".rbenv/versions"
        | ".asdf/installs"
        | ".volta/tools"
        | ".local/share/mise/installs"
        | ".local/share/uv/python"
        | ".sdkman/candidates"
        | "appdata/roaming/nvm" => ("Developer tools", "languages"),
        ".vscode/extensions" | ".vscode-insiders/extensions" | ".cursor/extensions" | ".vscode-server/extensions" => {
            ("Developer tools", "extensions")
        }
        ".ollama/models" => ("Ollama models", "models"),
        ".lmstudio/models" | ".cache/lm-studio/models" => ("LM Studio models", "models"),
        ".cache/huggingface"
        | ".cache/torch"
        | ".cache/whisper"
        | "library/application support/com.nomic-ai.gpt4all" => ("AI models", "models"),
        "library/containers/com.docker.docker"
        | "library/group containers/group.com.docker"
        | ".docker"
        | ".local/share/containers"
        | "appdata/local/docker"
        | "appdata/roaming/docker" => ("Virtual machines", "docker"),
        "appdata/local/wsl" | "appdata/local/lxss" => ("Virtual machines", "wsl"),
        "virtualbox vms"
        | "virtual machines"
        | "parallels"
        | "documents/parallels"
        | "documents/virtual machines"
        | "library/containers/com.utmapp.utm"
        | ".local/share/libvirt" => ("Virtual machines", "vm"),
        "music/music/media"
        | "music/itunes/itunes media"
        | "movies/tv"
        | "movies/apple tv"
        | "movies/itunes"
        | "movies/.offline"
        | "music/.offline"
        | "movies/.tv"
        | "music/.music" => ("App data", "media"),
        ".local/share/flatpak/runtime" => ("Flatpak runtimes", "flatpak"),
        ".trash" | ".local/share/trash/files" => ("Trash", "other"),
        _ => return None,
    })
}

#[derive(Default)]
pub(super) struct Ledger {
    places: BTreeMap<(&'static str, &'static str), CareHiddenPlace>,
    rows: BTreeMap<&'static str, CareRow>,
    visible: u64,
    choices: selection::Choices,
}

impl Ledger {
    pub(super) fn add(&mut self, area: Area, home: &Path, relative: &Path, meta: &Metadata, allocated: u64) {
        let logical = meta.len();
        let modified = meta
            .modified()
            .ok()
            .and_then(|date| date.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|date| date.as_millis() as u64)
            .filter(|n| *n <= MAX_BYTES);
        let row = self.rows.entry(area.category).or_insert_with(|| CareRow {
            name: area.category.into(),
            directory: true,
            allocated: Some(0),
            ..Default::default()
        });
        row.files += 1;
        row.logical += logical;
        *row.allocated.get_or_insert(0) += allocated;
        let group = if area.kind.is_empty() {
            self.visible += allocated;
            if !area.system
                && logical > 0
                && matches!(
                    area.category,
                    "Downloads" | "Desktop" | "Documents" | "Projects" | "Movies" | "Pictures" | "Music"
                )
            {
                self.choices
                    .offer(area.category, home, relative, meta, allocated, modified);
            }
            family(relative)
        } else {
            let item = self
                .places
                .entry((area.kind, area.category))
                .or_insert_with(|| CareHiddenPlace {
                    kind: area.kind.into(),
                    name: title(area.kind).into(),
                    category: area.category.into(),
                    folder: location(area.kind).map(str::to_string),
                    ..Default::default()
                });
            if area.system || item.folder.as_ref().is_some_and(|p| !relative.starts_with(p)) {
                item.folder = None;
            }
            item.modified = item.modified.max(modified);
            item.files += 1;
            item.logical += logical;
            item.allocated += allocated;
            title(area.kind)
        };
        combined(
            row.breakdown.get_or_insert_default(),
            CareSlice {
                name: group.into(),
                logical,
                allocated: Some(allocated),
                files: 1,
                modified,
                ..Default::default()
            },
        );
    }

    pub(super) fn finish(
        mut self,
        total: &mut CareFolder,
        facts: &mut CareSpaceFacts,
        home: &Scope,
        stop: &AtomicBool,
        revision: usize,
        access: super::Access,
    ) -> Result<()> {
        let mut places: Vec<_> = self.places.into_values().collect();
        places.sort_by_key(|r| std::cmp::Reverse(r.allocated));
        for place in &mut places {
            if let Some(path) = &place.folder {
                if access.omits(Path::new(path)) || !matches!(super::approved(&home.path, path), Ok(Some(_))) {
                    place.folder = None;
                }
            }
        }
        if stop.load(Ordering::Relaxed) {
            return Err(FfError::Cancelled);
        }
        self.choices.publish(home, &mut self.rows, revision)?;
        facts.hidden = Some(places);
        facts.visible = Some(self.visible);
        for mut row in self.rows.into_values() {
            row.breakdown
                .get_or_insert_default()
                .sort_by_key(|s| std::cmp::Reverse(s.allocated));
            total.rows.push(row);
        }
        Ok(())
    }
}
