//! User choices and a removable offline guide. Browser and Writing
//! Assistant are part of the application, so neither offers code removal.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
// Keep schema 1 readable on downgrade: builds with this suffix record an explicit Browser choice.
const OPT_IN: &str = "+browser-opt-in";
const GUIDE: &str = include_str!("browser-guide.txt");
const FILE: &str = "registry";
const UNAVAILABLE: &str = "Feature settings could not be read. Check your account permissions.";
const DAMAGED: &str = "Feature settings are damaged and could not be read. Reset feature settings to restore defaults.";
const WRITE_ERROR: &str = "Could not save this change. Check permissions and free space, then try again.";

// A single rename commits both the choices and the guide. The fixed header
// keeps the exact logical cost of installing the guide equal to its byte count.
const HEADER: usize = 512;
const MAX_RECORD: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Ready,
    Disabled,
    Setup,
    Removed,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum BrowserStatus {
    Unavailable,
    Disabled,
    Ready,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Choices {
    schema: u8,
    version: String,
    browser: State,
    writing_assistant: State,
    sample_guide: State,
}

struct Record {
    choices: Choices,
    payload: Vec<u8>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    browser: BrowserStatus,
    writing: State,
    guide: &'static str,
    guide_bytes: usize,
    guide_source_bytes: usize,
    guide_text: Option<&'static str>,
    version: &'static str,
}

impl Record {
    fn fresh() -> Self {
        Self {
            choices: Choices {
                schema: 1,
                version: VERSION.to_owned(),
                browser: State::Disabled,
                writing_assistant: State::Setup,
                sample_guide: State::Ready,
            },
            payload: GUIDE.as_bytes().to_vec(),
        }
    }

    fn read(path: &Path) -> Result<Self, String> {
        Self::decode(&Self::bytes(path)?)
    }

    fn bytes(path: &Path) -> Result<Vec<u8>, String> {
        let metadata = fs::symlink_metadata(path).map_err(|_| DAMAGED)?;
        if !metadata.is_file() || linked(&metadata) || metadata.len() > MAX_RECORD as u64 {
            return Err(DAMAGED.into());
        }
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|file| file.take(MAX_RECORD as u64 + 1).read_to_end(&mut bytes))
            .map_err(|_| UNAVAILABLE)?;
        if bytes.len() > MAX_RECORD {
            return Err(DAMAGED.into());
        }
        Ok(bytes)
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let choices: Choices = serde_json::from_slice(bytes.get(..HEADER).ok_or(DAMAGED)?).map_err(|_| DAMAGED)?;
        if choices.schema != 1
            || choices.version.is_empty()
            || !matches!(choices.browser, State::Ready | State::Disabled)
            || choices.writing_assistant == State::Removed
            || choices.sample_guide == State::Setup
            || (choices.sample_guide == State::Removed && bytes.len() != HEADER)
        {
            return Err(DAMAGED.into());
        }
        Ok(Self {
            choices,
            payload: bytes[HEADER..].to_vec(),
        })
    }

    fn write(&self, dir: &Path) -> Result<(), String> {
        let mut bytes = serde_json::to_vec(&self.choices).map_err(|_| DAMAGED)?;
        if bytes.len() > HEADER || self.payload.len() > MAX_RECORD - HEADER {
            return Err(DAMAGED.into());
        }
        bytes.resize(HEADER, b' ');
        bytes.extend_from_slice(&self.payload);
        Self::replace(dir, &bytes)
    }

    fn replace(dir: &Path, bytes: &[u8]) -> Result<(), String> {
        let mut stage = tempfile::NamedTempFile::new_in(dir).map_err(|_| WRITE_ERROR)?;
        let mut check = Vec::with_capacity(bytes.len());
        stage
            .write_all(bytes)
            .and_then(|()| stage.as_file().sync_all())
            .and_then(|()| stage.rewind())
            .and_then(|()| stage.as_file().take(bytes.len() as u64 + 1).read_to_end(&mut check))
            .map_err(|_| WRITE_ERROR)?;
        if check != bytes {
            return Err(WRITE_ERROR.into());
        }
        stage.persist(dir.join(FILE)).map_err(|_| WRITE_ERROR)?;
        Ok(())
    }

    fn stamp(&mut self) {
        self.choices.version = VERSION.to_owned();
        if self.choices.browser == State::Ready {
            self.choices.version.push_str(OPT_IN);
        }
    }

    fn snapshot(&self) -> Snapshot {
        let guide = match self.choices.sample_guide {
            State::Removed => "removed",
            _ if self.payload != GUIDE.as_bytes() => "repair",
            State::Ready => "ready",
            _ => "disabled",
        };
        Snapshot {
            browser: if !crate::browser::available() {
                BrowserStatus::Unavailable
            } else if self.choices.browser == State::Ready {
                BrowserStatus::Ready
            } else {
                BrowserStatus::Disabled
            },
            writing: self.choices.writing_assistant,
            guide,
            guide_bytes: self.payload.len(),
            guide_source_bytes: GUIDE.len(),
            // Never hand unverified disk content to the interface.
            guide_text: (guide == "ready").then_some(GUIDE),
            version: VERSION,
        }
    }

    fn change(&mut self, id: &str, action: &str) -> Result<(), String> {
        use State::{Disabled, Ready, Removed, Setup};
        let guide = self.snapshot().guide;
        let c = &mut self.choices;
        match (id, action) {
            ("browser", "enable") if c.browser == Disabled && crate::browser::available() => c.browser = Ready,
            ("browser", "disable") if c.browser == Ready => c.browser = Disabled,
            ("writing-assistant", "enable") if matches!(c.writing_assistant, Setup | Disabled) => {
                c.writing_assistant = Ready
            }
            ("writing-assistant", "disable") if c.writing_assistant != Disabled => c.writing_assistant = Disabled,
            ("sample-guide", "disable") if guide == "ready" => c.sample_guide = Disabled,
            ("sample-guide", "enable") if guide == "disabled" => c.sample_guide = Ready,
            ("sample-guide", "remove") if guide != "removed" => {
                self.payload.clear();
                c.sample_guide = Removed;
            }
            ("sample-guide", "reinstall") if guide == "removed" => {
                self.payload = GUIDE.as_bytes().to_vec();
                c.sample_guide = Ready;
            }
            ("sample-guide", "repair") if guide == "repair" => self.payload = GUIDE.as_bytes().to_vec(),
            _ => return Err("This change is unavailable. Reopen Manage Features and try again.".into()),
        }
        self.stamp();
        Ok(())
    }
}

fn linked(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Refuse junctions and all other reparse points as well as symlinks.
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.is_symlink()
}

/// The path is supplied once by the shell. No operation accepts file names.
pub struct Registry(Mutex<PathBuf>);

impl Registry {
    pub fn new(root: PathBuf) -> Self {
        Self(Mutex::new(root))
    }

    pub fn status(&self) -> Result<Snapshot, String> {
        self.transaction(None)
    }

    pub fn writing_ready(&self) -> bool {
        self.status().is_ok_and(|s| s.writing == State::Ready)
    }

    pub fn browser_ready(&self) -> bool {
        self.status().is_ok_and(|s| s.browser == BrowserStatus::Ready)
    }

    pub fn change(&self, id: &str, action: &str) -> Result<Snapshot, String> {
        self.transaction(Some((id, action)))
    }

    // Save before allowing the helper to discard work or enable Writing. Keep
    // other readers out until the pipe succeeds or the old choices are restored.
    pub fn change_with_browser(
        &self,
        change: Option<(&str, &str)>,
        commit: impl FnOnce() -> Result<(), &'static str>,
    ) -> Result<Snapshot, String> {
        let reset = change.is_none();
        let root = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let dir = root.join("features");
        for path in [&*root, &dir] {
            let meta = fs::symlink_metadata(path).map_err(|_| UNAVAILABLE)?;
            if !meta.is_dir() || linked(&meta) {
                return Err(UNAVAILABLE.into());
            }
        }
        // An oversized damaged record can be reset without ever reading it.
        // Keep a link to that file until the helper confirms its exit.
        let file = dir.join(FILE);
        let mut oversized = None;
        let before = match fs::symlink_metadata(&file) {
            Ok(meta) if !meta.is_file() || linked(&meta) => return Err(UNAVAILABLE.into()),
            Ok(meta) if reset && meta.len() > MAX_RECORD as u64 => {
                let backup = tempfile::tempdir_in(&dir).map_err(|_| WRITE_ERROR)?;
                fs::hard_link(&file, backup.path().join(FILE)).map_err(|_| WRITE_ERROR)?;
                oversized = Some(backup);
                None
            }
            Ok(_) => Some(Record::bytes(&file)?),
            Err(e) if reset && e.kind() == ErrorKind::NotFound => None,
            Err(_) => return Err(UNAVAILABLE.into()),
        };
        let next = if let Some((id, action)) = change {
            let mut next = Record::decode(before.as_deref().ok_or(DAMAGED)?)?;
            next.change(id, action)?;
            next
        } else {
            Record::fresh()
        };
        next.write(&dir)?;
        if let Err(error) = commit() {
            let restored = if let Some(backup) = oversized {
                let result = fs::rename(backup.path().join(FILE), &file);
                if result.is_err() {
                    let _ = backup.keep();
                }
                result.is_ok()
            } else if let Some(bytes) = before {
                Record::replace(&dir, &bytes).is_ok()
            } else {
                fs::remove_file(file).is_ok()
            };
            if !restored {
                return Err("Could not restore the previous feature settings. Choose Retry to check them.".into());
            }
            return Err(error.into());
        }
        Ok(next.snapshot())
    }

    pub fn reset_feature_settings(&self) -> Result<Snapshot, String> {
        let root = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let dir = root.join("features");
        fs::create_dir_all(&*root).map_err(|_| WRITE_ERROR)?;
        let base = fs::symlink_metadata(&*root).map_err(|_| UNAVAILABLE)?;
        if !base.is_dir() || linked(&base) {
            return Err(UNAVAILABLE.into());
        }
        let _idle = crate::browser_process::idle_browser(&root)?;
        let fresh = Record::fresh();
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() && !linked(&m) => {
                let file = dir.join(FILE);
                match fs::symlink_metadata(&file) {
                    Ok(meta) if linked(&meta) || !meta.is_file() => return Err(UNAVAILABLE.into()),
                    Ok(_) => {}
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(_) => return Err(UNAVAILABLE.into()),
                }
                fresh.write(&dir)?;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let mut builder = tempfile::Builder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    builder.permissions(fs::Permissions::from_mode(0o700));
                }
                let stage = builder
                    .prefix(".features-")
                    .tempdir_in(&*root)
                    .map_err(|_| WRITE_ERROR)?;
                fresh.write(stage.path())?;
                fs::rename(stage.path(), &dir).map_err(|_| WRITE_ERROR)?;
                let _ = stage.keep();
            }
            _ => return Err(UNAVAILABLE.into()),
        }
        Ok(fresh.snapshot())
    }

    fn transaction(&self, change: Option<(&str, &str)>) -> Result<Snapshot, String> {
        let root = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let dir = root.join("features");
        fs::create_dir_all(&*root).map_err(|_| WRITE_ERROR)?;
        let base = fs::symlink_metadata(&*root).map_err(|_| UNAVAILABLE)?;
        if !base.is_dir() || linked(&base) {
            return Err(UNAVAILABLE.into());
        }
        let _idle = match change {
            Some(("browser", "disable") | ("writing-assistant", _)) => crate::browser_process::idle_browser(&root)?,
            _ => None,
        };
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() && !linked(&m) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {
                // Commit first use as a whole. A missing file in an existing
                // directory must never reset a previously disabled feature.
                let mut builder = tempfile::Builder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    builder.permissions(fs::Permissions::from_mode(0o700));
                }
                let stage = builder
                    .prefix(".features-")
                    .tempdir_in(&*root)
                    .map_err(|_| WRITE_ERROR)?;
                Record::fresh().write(stage.path())?;
                fs::rename(stage.path(), &dir).map_err(|_| WRITE_ERROR)?;
                let _ = stage.keep();
            }
            _ => return Err(UNAVAILABLE.into()),
        }
        let mut record = Record::read(&dir.join(FILE))?;
        // A preview can share a release's version. Only replace an exact copy
        // of the sample guide or a Browser guide of an earlier release.
        let previous = match record.payload.len() {
            4393 => Some("8277e55caabda3637c275686aa22406ccdb2bae149ce887ab8ea96bccf79464b"),
            2424 => Some("7fb47966da74dc49b705896020f8bcc802658f0f729d728411698370d3e460e8"),
            2601 => Some("9ab5f4f42fd7abe1c19031022df44ccc2402dc5760ef54bd7b16fff9408602d9"),
            2695 => Some("d683c774de7ef2103482c52dad39e579eb35c8dfec12aec12eff0fb0cc7e6c1d"),
            _ => None,
        };
        let upgrade = previous.is_some_and(|hash| {
            Sha256::digest(&record.payload)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
                == hash
        });
        let expected_version = if record.choices.browser == State::Ready {
            format!("{VERSION}{OPT_IN}")
        } else {
            VERSION.to_owned()
        };
        let sync = upgrade || record.choices.version != expected_version;
        // Repair validates the copy still on disk after a failed upgrade.
        if upgrade && change != Some(("sample-guide", "repair")) {
            record.payload = GUIDE.as_bytes().to_vec();
        }
        if sync && change != Some(("sample-guide", "repair")) {
            record.stamp();
        }
        if let Some((id, action)) = change {
            record.change(id, action)?;
            record.write(&dir)?;
        } else if sync && record.write(&dir).is_err() {
            // Keep the installed choices usable on read-only storage. Show
            // Repair instead of claiming the new guide was committed.
            record = Record::read(&dir.join(FILE))?;
        }
        Ok(record.snapshot())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Registry, PathBuf) {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("Test profile বাংলা");
        let file = root.join("features").join(FILE);
        let registry = Registry::new(root);
        registry.status().unwrap();
        (home, registry, file)
    }

    #[test]
    fn the_two_tools_have_independent_choices_and_their_code_cannot_be_removed() {
        let (_home, registry, file) = setup();
        let state = serde_json::to_value(registry.status().unwrap()).unwrap();
        assert_eq!(state["writing"], "setup");
        assert_eq!(
            state["browser"],
            if crate::browser::available() {
                "disabled"
            } else {
                "unavailable"
            }
        );
        assert_eq!(state["guideText"], GUIDE);
        assert!(!registry.browser_ready());
        let enabled = registry.change("writing-assistant", "enable").unwrap();
        assert!(enabled.writing == State::Ready && !registry.browser_ready());
        let bytes = fs::read(&file).unwrap();
        for (id, action) in [
            ("../browser", "enable"),
            ("browser", "remove"),
            ("writing-assistant", "remove"),
            ("sample-guide", "download"),
        ] {
            assert!(registry.change(id, action).is_err());
        }
        assert_eq!(fs::read(&file).unwrap(), bytes);
        if !crate::browser::available() {
            assert!(registry.change("browser", "enable").is_err());
            assert_eq!(fs::read(file).unwrap(), bytes);
            return;
        }
        registry.change("browser", "enable").unwrap();
        registry.change("writing-assistant", "disable").unwrap();
        assert!(registry.browser_ready());
        registry.change("browser", "disable").unwrap();
        assert!(!registry.browser_ready());
    }

    #[test]
    fn saved_browser_choice_syncs_across_version_updates() {
        #[cfg(target_os = "macos")]
        assert!(crate::browser::available());
        let (_home, registry, file) = setup();
        let mut old = Record::fresh();
        old.choices.version = "1.3.0".into();
        old.choices.browser = State::Ready;
        old.choices.writing_assistant = State::Ready;
        old.write(file.parent().unwrap()).unwrap();
        assert_eq!(registry.browser_ready(), crate::browser::available());
        assert!(registry.writing_ready());
        let synced = Record::read(&file).unwrap();
        assert_eq!(synced.choices.version, format!("{VERSION}{OPT_IN}"));
        assert!(synced.choices.browser == State::Ready);

        registry.change("sample-guide", "remove").unwrap();
        assert!(Record::read(&file).unwrap().choices.browser == State::Ready);
        if crate::browser::available() {
            registry.change("browser", "disable").unwrap();
            assert!(!registry.browser_ready());
            let mut disabled_old = Record::read(&file).unwrap();
            disabled_old.choices.version = "1.3.1".into();
            disabled_old.write(file.parent().unwrap()).unwrap();
            assert!(!registry.browser_ready());
            assert_eq!(Record::read(&file).unwrap().choices.version, VERSION);
            registry.change("browser", "enable").unwrap();
            assert!(registry.browser_ready());
        }
        registry.reset_feature_settings().unwrap();
        assert!(!registry.browser_ready());
    }

    #[test]
    fn removal_frees_the_payload_bytes_and_survives_a_version_change() {
        let (_home, registry, file) = setup();
        let size = || fs::metadata(&file).unwrap().len();
        let installed = size();
        let disabled = registry.change("sample-guide", "disable").unwrap();
        assert!(disabled.guide_text.is_none());
        assert_eq!(size(), installed);
        registry.change("sample-guide", "enable").unwrap();
        let removed = registry.change("sample-guide", "remove").unwrap();
        assert_eq!(removed.guide_bytes, 0);
        assert_eq!(installed - size(), GUIDE.len() as u64);
        assert_eq!(removed.guide_source_bytes, GUIDE.len());
        let dir = file.parent().unwrap();
        let mut old = Record::read(&file).unwrap();
        old.choices.version = "1.1.0".into();
        old.write(dir).unwrap();
        let restarted = Registry::new(dir.parent().unwrap().to_owned());
        assert_eq!(restarted.status().unwrap().guide, "removed");
        assert!(restarted.change("sample-guide", "enable").is_err());
        assert!(restarted.change("sample-guide", "repair").is_err());
        let restored = restarted.change("sample-guide", "reinstall").unwrap();
        assert_eq!(restored.guide_text, Some(GUIDE));
        assert_eq!(size(), installed);
        assert!(!restarted.browser_ready());
    }

    #[test]
    fn only_the_verified_previous_guide_upgrades_and_never_enables_a_tool() {
        for guide in [
            include_bytes!("sample-guide.txt").as_slice(),
            include_bytes!("browser-guide-1.3.0.txt").as_slice(),
            include_bytes!("browser-guide-1.5.0.txt").as_slice(),
        ] {
            check_guide_upgrade(guide);
        }
    }

    fn check_guide_upgrade(guide: &[u8]) {
        let (_home, registry, file) = setup();
        let dir = file.parent().unwrap();
        registry.change("writing-assistant", "disable").unwrap();
        let mut previous = Record::read(&file).unwrap();
        previous.payload = guide.to_vec();
        previous.choices.version = "1.3.0".into();
        previous.choices.browser = State::Disabled;
        previous.choices.sample_guide = State::Disabled;
        previous.write(dir).unwrap();
        let updated = registry.status().unwrap();
        assert_eq!(updated.guide, "disabled");
        assert!(updated.guide_text.is_none());
        assert_eq!(Record::read(&file).unwrap().payload, GUIDE.as_bytes());
        assert!(!registry.browser_ready() && !registry.writing_ready());

        // A failed automatic write leaves this same guide on disk and offers Repair.
        previous.write(dir).unwrap();
        assert_eq!(registry.change("sample-guide", "repair").unwrap().guide, "disabled");
        assert_eq!(Record::read(&file).unwrap().payload, GUIDE.as_bytes());
        assert!(!registry.browser_ready() && !registry.writing_ready());

        previous.choices.browser = State::Ready;
        previous.choices.sample_guide = State::Ready;
        previous.write(dir).unwrap();
        assert_eq!(registry.status().unwrap().guide_text, Some(GUIDE));
        assert_eq!(registry.browser_ready(), crate::browser::available());
        previous.payload[0] ^= 1;
        previous.write(dir).unwrap();
        let damaged = registry.status().unwrap();
        assert_eq!(damaged.guide, "repair");
        assert!(damaged.guide_text.is_none());
        assert_eq!(Record::read(&file).unwrap().payload, previous.payload);
    }

    #[test]
    fn repair_checks_the_whole_guide_and_keeps_it_disabled() {
        let (_home, registry, file) = setup();
        registry.change("sample-guide", "disable").unwrap();
        let mut contents = fs::read(&file).unwrap();
        contents[HEADER] ^= 1;
        fs::write(&file, contents).unwrap();
        let damaged = registry.status().unwrap();
        assert!(damaged.guide_text.is_none());
        assert_eq!(damaged.guide, "repair");
        assert!(registry.change("sample-guide", "enable").is_err());
        assert_eq!(registry.change("sample-guide", "repair").unwrap().guide, "disabled");
        assert_eq!(
            registry.change("sample-guide", "enable").unwrap().guide_text,
            Some(GUIDE)
        );
    }

    #[test]
    fn interrupted_writes_and_broken_records_never_turn_features_back_on() {
        let (_home, registry, file) = setup();
        fs::write(file.with_extension("tmp"), b"unfinished").unwrap();
        assert!(!registry.browser_ready());
        let mut incompatible = Record::read(&file).unwrap();
        incompatible.choices.schema = 2;
        incompatible.write(file.parent().unwrap()).unwrap();
        assert!(registry.status().is_err());
        for malformed in [vec![0; MAX_RECORD + 1], b"{".to_vec()] {
            fs::write(&file, &malformed).unwrap();
            assert!(registry.change("browser", "enable").is_err());
            assert_eq!(fs::read(&file).unwrap(), malformed);
        }
        fs::remove_file(&file).unwrap();
        assert!(!registry.browser_ready());
        assert!(!file.exists());
    }

    #[cfg(unix)]
    #[test]
    fn links_cannot_redirect_a_feature_change() {
        use std::os::unix::fs::symlink;
        let (home, registry, file) = setup();
        let target = home.path().join("other");
        fs::rename(&file, &target).unwrap();
        let original = fs::read(&target).unwrap();
        symlink(&target, &file).unwrap();
        assert!(!registry.browser_ready());
        assert!(registry.change("sample-guide", "remove").is_err());
        assert_eq!(fs::read(&target).unwrap(), original);
        let dir = file.parent().unwrap();
        let other = home.path().join("other-dir");
        fs::rename(dir, &other).unwrap();
        symlink(&other, dir).unwrap();
        assert!(registry.status().is_err());
    }

    #[test]
    fn a_running_browser_can_reset_a_damaged_record_and_cancel_without_changing_it() {
        let (_home, registry, file) = setup();
        for original in [Some(b"{".to_vec()), Some(vec![9; MAX_RECORD + 1]), None] {
            if let Some(bytes) = &original {
                fs::write(&file, bytes).unwrap();
            } else {
                fs::remove_file(&file).unwrap();
            }
            assert_eq!(
                registry.change_with_browser(None, || Err("cancelled")).err().as_deref(),
                Some("cancelled")
            );
            assert_eq!(fs::read(&file).ok(), original);
            registry.change_with_browser(None, || Ok(())).unwrap();
            assert_eq!(registry.status().unwrap().guide_text, Some(GUIDE));
            assert!(!registry.browser_ready());
        }
    }

    #[test]
    fn reset_feature_settings_recovers_damaged_and_missing_records() {
        let (_home, registry, file) = setup();
        for malformed in [vec![0; MAX_RECORD + 1], b"{".to_vec(), b"bad".to_vec()] {
            fs::write(&file, &malformed).unwrap();
            assert!(registry.status().is_err());
            let recovered = serde_json::to_value(registry.reset_feature_settings().unwrap()).unwrap();
            assert_ne!(recovered["browser"], "ready");
            assert_eq!(recovered["writing"], "setup");
            assert_eq!(recovered["guide"], "ready");
            assert_eq!(recovered["guideText"], GUIDE);
        }
        fs::remove_file(&file).unwrap();
        assert!(registry.status().is_err());
        let recovered = serde_json::to_value(registry.reset_feature_settings().unwrap()).unwrap();
        assert_ne!(recovered["browser"], "ready");
        assert!(file.exists());
    }

    #[cfg(unix)]
    #[test]
    fn reset_feature_settings_refuses_symlinks() {
        use std::os::unix::fs::symlink;
        let (home, registry, file) = setup();
        let target = home.path().join("protected-target");
        fs::write(&target, b"keep-me").unwrap();
        fs::remove_file(&file).unwrap();
        symlink(&target, &file).unwrap();
        assert!(registry.reset_feature_settings().is_err());
        assert_eq!(fs::read(&target).unwrap(), b"keep-me");
        let dir = file.parent().unwrap();
        let other = home.path().join("other-dir");
        fs::rename(dir, &other).unwrap();
        symlink(&other, dir).unwrap();
        assert!(registry.reset_feature_settings().is_err());
    }
}
