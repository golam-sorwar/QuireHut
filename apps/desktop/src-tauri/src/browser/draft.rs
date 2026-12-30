//! One recoverable draft per Browser data folder. Lock a separate file:
//! replacing the draft must not release the writer's lock.
use super::library;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};

const FILE: &str = "draft.json";
const LOCK: &str = "draft.lock";
pub(super) const MAX_BYTES: usize = 1024 * 1024;
// The toolbar and Studio must be able to acknowledge this exact revision.
const REVISIONS: std::ops::Range<u64> = 1..1 << 53;
// A JSON escape can take six bytes for one byte of text.
const MAX_RECORD: u64 = (MAX_BYTES * 6 + 256) as u64;
const UNAVAILABLE: &str = "Draft recovery is unavailable. Check the Browser data folder and try again.";
const UNREADABLE: &str = "Browser cannot read the saved draft. The copy was left in place.";
const CHANGED: &str = "The draft changed. Keep Browser open and check your text.";
const FAILED: &str = "The draft could not be saved. Keep Browser open and try again.";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Draft {
    version: u8,
    pub revision: u64,
    pub transfer_id: String,
    pub text: String,
}

impl Draft {
    pub(super) fn new(revision: u64, text: &str) -> Result<Self> {
        if !REVISIONS.contains(&revision) || text.is_empty() {
            return Err(CHANGED);
        }
        if text.len() > MAX_BYTES {
            return Err("The draft is too long to recover. Copy your text before closing Browser.");
        }
        Ok(Self {
            version: 1,
            revision,
            transfer_id: crate::browser_process::transfer_id().map_err(|_| FAILED)?,
            text: text.to_owned(),
        })
    }

    fn matches(&self, revision: u64, text: &str) -> bool {
        self.revision == revision && self.text == text
    }

    // Either Send or the checkpoint can be first to assign this edit an ID.
    fn for_edit(revision: u64, text: &str, existing: Option<&Self>) -> Result<Self> {
        match existing.filter(|d| d.matches(revision, text)) {
            Some(d) => Ok(d.clone()),
            None => Self::new(revision, text),
        }
    }
}

#[derive(Default)]
pub(super) struct Pad {
    store: Option<DraftStore>,
    enabled: bool,
    sent: Option<Draft>,
    // None until sent under the current recovery preference. Keep the transfer
    // ID for retries even when the old receipt can no longer authorise removal.
    receipt: Option<Receipt>,
    // Opening a store, even on a save retry, does not grant permission to
    // replace or discard a record the toolbar has not reconciled yet.
    reconciled: Option<(u64, String)>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Receipt {
    Unconfirmed,
    Opened,
    Durable,
    Closed,
}

impl Pad {
    pub(super) fn configure(&mut self, root: Option<&Path>, enabled: bool) -> Result<()> {
        if enabled != self.enabled && self.receipt != Some(Receipt::Closed) {
            self.receipt = None;
        }
        self.enabled = enabled;
        if !enabled || self.store.is_none() {
            self.reconciled = None;
            self.store = DraftStore::open(root, enabled)?;
        }
        Ok(())
    }

    pub(super) fn show(&self, toolbar: &wry::WebView, notice: &str, restore: bool) {
        let saved = self.store.as_ref().and_then(DraftStore::saved).filter(|_| restore);
        let _ = toolbar.evaluate_script(&format!(
            "window.draftRecovery?.({}, {}, {})",
            self.enabled,
            serde_json::json!(saved),
            serde_json::json!(notice)
        ));
    }

    pub(super) fn reconcile(&mut self, revision: u64, id: String) {
        if self
            .store
            .as_ref()
            .and_then(DraftStore::saved)
            .is_some_and(|d| d.revision == revision && d.transfer_id == id)
        {
            self.reconciled = Some((revision, id));
        }
    }

    pub(super) fn unseen(&self) -> bool {
        self.reconciled.is_none() && self.store.as_ref().and_then(DraftStore::saved).is_some()
    }

    pub(super) fn report_checkpoint(&self, toolbar: &wry::WebView, attempted: u64, deferred: bool) {
        let saved = self.reconciled.as_ref().map_or(0, |(revision, _)| *revision);
        let _ = toolbar.evaluate_script(&format!("window.draftCheckpoint?.({attempted},{saved},{deferred})"));
    }

    pub(super) fn save(&mut self, root: Option<&Path>, revision: u64, text: &str) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }
        self.configure(root, true)?;
        if self.unseen() {
            return Err(CHANGED);
        }
        let store = self.store.as_mut().ok_or(UNAVAILABLE)?;
        if !text.is_empty() {
            let saved = store.checkpoint(revision, text, self.sent.as_ref())?;
            self.reconciled = Some((revision, saved.transfer_id.clone()));
        }
        Ok(())
    }

    pub(super) fn send(&mut self, revision: u64, text: &str) -> Result<String> {
        if !self.sent.as_ref().is_some_and(|d| d.matches(revision, text)) {
            let saved = self
                .store
                .as_ref()
                .and_then(DraftStore::saved)
                .filter(|_| self.reconciled.is_some());
            self.sent = Some(Draft::for_edit(revision, text, saved)?);
        } else if self.receipt == Some(Receipt::Closed) {
            return Err(CHANGED);
        }
        let sent = self.sent.as_ref().ok_or(CHANGED)?;
        self.receipt = Some(Receipt::Unconfirmed);
        crate::browser_process::encode_draft(text, &sent.transfer_id, revision)
    }

    pub(super) fn show_sent(&mut self, revision: u64) -> Result<String> {
        let sent = self.sent.as_ref().filter(|d| d.revision == revision).ok_or(CHANGED)?;
        if !matches!(self.receipt, Some(Receipt::Opened | Receipt::Durable)) {
            return Err(CHANGED);
        }
        self.receipt = Some(Receipt::Unconfirmed);
        crate::browser_process::encode_draft(&sent.text, &sent.transfer_id, revision)
    }

    pub(super) fn receipt(&mut self, id: &str, revision: u64, outcome: Receipt) -> bool {
        // Changing recovery revokes permission to clear a copy, not the fact
        // that the matching document has since closed.
        if self.receipt == Some(Receipt::Closed) || (self.receipt.is_none() && outcome != Receipt::Closed) {
            return false;
        }
        if self
            .sent
            .as_ref()
            .is_some_and(|d| d.revision == revision && d.transfer_id == id)
        {
            self.receipt = Some(match outcome {
                Receipt::Durable if !self.enabled => Receipt::Opened,
                other => other,
            });
            return true;
        }
        false
    }

    pub(super) fn acknowledge(&mut self, revision: u64) -> Result<()> {
        if let (Some(store), Some(sent)) = (&mut self.store, &self.sent) {
            if self.receipt == Some(Receipt::Durable) && sent.revision == revision && store.saved() == Some(sent) {
                return self.discard(revision);
            }
        }
        Ok(())
    }

    pub(super) fn discard(&mut self, revision: u64) -> Result<()> {
        if let (Some(store), Some((saved, id))) = (&mut self.store, &self.reconciled) {
            if revision == *saved {
                store.remove_confirmed(revision, id)?;
                self.reconciled = None;
            }
        }
        Ok(())
    }
}

fn open_file(path: &Path, lock: bool) -> Result<Option<File>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !library::linked(&meta) && meta.len() <= MAX_RECORD => (),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if !lock {
                return Ok(None);
            }
        }
        _ => return Err(UNAVAILABLE),
    }
    let mut options = File::options();
    options.read(true).write(lock).create(lock).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
        #[cfg(target_os = "linux")]
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    if lock {
        use std::os::windows::fs::OpenOptionsExt;
        // Other writers may try the lock, but cannot replace its file.
        options.share_mode(0x1 | 0x2);
    }
    let file = options.open(path).map_err(|_| UNAVAILABLE)?;
    let meta = file.metadata().map_err(|_| UNAVAILABLE)?;
    if !meta.is_file() || library::linked(&meta) || meta.len() > MAX_RECORD {
        return Err(UNAVAILABLE);
    }
    Ok(Some(file))
}

fn read(dir: &Path) -> Result<Option<Draft>> {
    let Some(file) = open_file(&dir.join(FILE), false)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    file.take(MAX_RECORD + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNAVAILABLE)?;
    if bytes.len() as u64 > MAX_RECORD || !bytes.trim_ascii_start().starts_with(b"{") {
        return Err(UNREADABLE);
    }
    let draft: Draft = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
    if draft.version != 1
        || !REVISIONS.contains(&draft.revision)
        || draft.transfer_id.len() != 32
        || !draft.transfer_id.bytes().all(|c| c.is_ascii_hexdigit())
        || draft.text.is_empty()
        || draft.text.len() > MAX_BYTES
    {
        return Err(UNREADABLE);
    }
    Ok(Some(draft))
}

pub(super) struct DraftStore {
    dir: PathBuf,
    _lock: File,
    saved: Option<Draft>,
    // Do not let a delayed save recreate a draft after discard.
    revision: u64,
}

impl DraftStore {
    /// Drop the store when recovery turns off. No lock, read or cleanup while off.
    pub(super) fn open(root: Option<&Path>, enabled: bool) -> Result<Option<Self>> {
        if !enabled {
            return Ok(None);
        }
        let dir = root.ok_or(UNAVAILABLE)?;
        library::directory(dir, true).map_err(|_| UNAVAILABLE)?;
        let lock = open_file(&dir.join(LOCK), true)?.ok_or(UNAVAILABLE)?;
        lock.try_lock().map_err(|e| match e {
            fs::TryLockError::WouldBlock => "Another Browser window is using the saved draft. Close it and try again.",
            fs::TryLockError::Error(_) => UNAVAILABLE,
        })?;
        let saved = read(dir)?;
        Ok(Some(Self {
            dir: dir.to_owned(),
            _lock: lock,
            revision: saved.as_ref().map_or(0, |draft| draft.revision),
            saved,
        }))
    }

    pub(super) fn saved(&self) -> Option<&Draft> {
        self.saved.as_ref()
    }

    fn check_writer(&self) -> Result<()> {
        if !library::directory(&self.dir, false).map_err(|_| UNAVAILABLE)? {
            return Err(UNAVAILABLE);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let held = self._lock.metadata().map_err(|_| UNAVAILABLE)?;
            let now = fs::symlink_metadata(self.dir.join(LOCK)).map_err(|_| UNAVAILABLE)?;
            if library::linked(&now) || (held.dev(), held.ino()) != (now.dev(), now.ino()) {
                return Err(CHANGED);
            }
        }
        Ok(())
    }

    fn check(&self) -> Result<()> {
        self.check_writer()?;
        if read(&self.dir)? != self.saved {
            return Err(CHANGED);
        }
        Ok(())
    }

    /// Retry the same revision without changing its transfer ID. A later edit
    /// needs a new revision even when it restores the original words.
    fn checkpoint(&mut self, revision: u64, text: &str, sent: Option<&Draft>) -> Result<&Draft> {
        if revision <= self.revision {
            self.check()?;
            return self.saved().filter(|d| d.matches(revision, text)).ok_or(CHANGED);
        }
        let draft = Draft::for_edit(revision, text, sent)?;
        let bytes = serde_json::to_vec(&draft).map_err(|_| FAILED)?;
        self.check_writer()?;
        let mut stage = tempfile::NamedTempFile::new_in(&self.dir).map_err(|_| FAILED)?;
        stage.write_all(&bytes).map_err(|_| FAILED)?;
        self.publish(stage, &bytes)?;
        self.revision = revision;
        Ok(self.saved.insert(draft))
    }

    fn publish(&self, mut stage: tempfile::NamedTempFile, bytes: &[u8]) -> Result<()> {
        let mut copy = Vec::with_capacity(bytes.len());
        stage
            .as_file()
            .sync_all()
            .and_then(|()| stage.rewind())
            .and_then(|()| stage.as_file().take(bytes.len() as u64 + 1).read_to_end(&mut copy))
            .map_err(|_| FAILED)?;
        if copy != bytes {
            return Err(FAILED);
        }
        self.check()?;
        stage.persist(self.dir.join(FILE)).map_err(|_| FAILED)?;
        Ok(())
    }

    /// Outside discard, only a durable receipt for the still-current edit
    /// authorises removal. Sending or opening the document is not a receipt.
    pub(super) fn remove_confirmed(&mut self, revision: u64, transfer_id: &str) -> Result<()> {
        let draft = self.saved().ok_or(CHANGED)?;
        if draft.revision != revision || draft.transfer_id != transfer_id {
            return Err(CHANGED);
        }
        self.check()?;
        fs::remove_file(self.dir.join(FILE)).map_err(|_| "The saved draft could not be removed. Try again.")?;
        self.saved = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> (tempfile::TempDir, PathBuf) {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap().join("Browser বাংলা");
        (home, dir)
    }

    fn open(dir: &Path) -> DraftStore {
        DraftStore::open(Some(dir), true).unwrap().unwrap()
    }

    impl DraftStore {
        fn save(&mut self, revision: u64, text: &str) -> Result<&Draft> {
            self.checkpoint(revision, text, None)
        }
    }

    #[test]
    fn recovery_off_neither_creates_nor_reads_or_clears_a_copy() {
        let (_home, dir) = root();
        assert!(DraftStore::open(Some(&dir), false).unwrap().is_none());
        assert!(!dir.exists());
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join(FILE), b"unreadable").unwrap();
        assert!(DraftStore::open(Some(&dir), false).unwrap().is_none());
        assert_eq!(fs::read(dir.join(FILE)).unwrap(), b"unreadable");
        assert!(!dir.join(LOCK).exists());
    }

    #[test]
    fn retry_after_a_locked_store_waits_for_the_exact_record_before_replacing_it() {
        let (_home, dir) = root();
        let mut writer = open(&dir);
        let id = writer.save(1, "unseen").unwrap().transfer_id.clone();
        let mut pad = Pad::default();
        assert!(pad.configure(Some(&dir), true).is_err());
        assert!(pad.save(Some(&dir), 2, "local").is_err());
        drop(writer);
        assert_eq!(pad.save(Some(&dir), 3, "retry"), Err(CHANGED));
        assert!(pad.unseen());
        pad.reconcile(2, id.clone());
        pad.reconcile(1, "wrong".into());
        assert_eq!(pad.save(Some(&dir), 4, "later"), Err(CHANGED));
        pad.discard(1).unwrap();
        assert_eq!(read(&dir).unwrap().unwrap().text, "unseen");
        pad.reconcile(1, id);
        pad.save(Some(&dir), 4, "later").unwrap();
        pad.discard(1).unwrap();
        assert_eq!(read(&dir).unwrap().unwrap().text, "later");
    }

    #[test]
    fn retrying_a_failed_checkpoint_after_send_keeps_the_transfer_across_restart() {
        let (_home, dir) = root();
        let writer = open(&dir);
        let mut pad = Pad::default();
        assert!(pad.configure(Some(&dir), true).is_err());
        assert!(pad.save(Some(&dir), 2, "draft").is_err());
        let sent = pad.send(2, "draft").unwrap();
        drop(writer);
        pad.save(Some(&dir), 2, "draft").unwrap();
        drop(pad);

        let mut reopened = Pad::default();
        reopened.configure(Some(&dir), true).unwrap();
        let saved = read(&dir).unwrap().unwrap();
        reopened.reconcile(saved.revision, saved.transfer_id);
        assert_eq!(reopened.send(saved.revision, &saved.text).unwrap(), sent);
    }

    #[test]
    fn a_different_edit_cannot_inherit_a_pending_transfer_or_its_receipt() {
        for (revision, text) in [(2, "changed"), (3, "draft")] {
            let (_home, dir) = root();
            let mut pad = Pad::default();
            assert!(pad.configure(None, true).is_err());
            assert!(pad.save(None, 2, "draft").is_err());
            pad.send(2, "draft").unwrap();
            let id = pad.sent.as_ref().unwrap().transfer_id.clone();
            pad.save(Some(&dir), revision, text).unwrap();
            assert!(pad.receipt(&id, 2, Receipt::Durable));
            pad.acknowledge(2).unwrap();
            assert_eq!(pad.save(Some(&dir), 2, "draft"), Err(CHANGED));
            let saved = read(&dir).unwrap().unwrap();
            assert_ne!(saved.transfer_id, id);
            assert_eq!(saved.revision, revision);
            assert_eq!(saved.text, text);
        }
    }

    #[test]
    fn closing_studio_revokes_a_delayed_acknowledgement_until_a_new_edit() {
        let (_home, dir) = root();
        let mut pad = Pad::default();
        pad.configure(Some(&dir), true).unwrap();
        pad.save(Some(&dir), 1, "A").unwrap();
        pad.send(1, "A").unwrap();
        let id = read(&dir).unwrap().unwrap().transfer_id;
        assert!(pad.receipt(&id, 1, Receipt::Durable));
        assert!(pad.receipt(&id, 1, Receipt::Closed));
        assert!(!pad.receipt(&id, 1, Receipt::Durable));
        pad.acknowledge(1).unwrap();
        assert_eq!(read(&dir).unwrap().unwrap().text, "A");
        assert!(pad.show_sent(1).is_err());
        assert!(pad.send(1, "A").is_err());
        assert!(pad.send(2, "B").is_ok());
        let next = pad.sent.as_ref().unwrap().transfer_id.clone();
        pad.configure(Some(&dir), false).unwrap();
        assert!(!pad.receipt(&next, 2, Receipt::Durable));
        assert!(!pad.receipt(&id, 1, Receipt::Closed));
        assert!(pad.receipt(&next, 2, Receipt::Closed));
        assert!(pad.send(2, "B").is_err());
    }

    #[test]
    fn a_restored_unchanged_draft_can_be_deliberately_discarded() {
        let (_home, dir) = root();
        let id = open(&dir).save(7, "restored").unwrap().transfer_id.clone();
        let mut pad = Pad::default();
        pad.configure(Some(&dir), true).unwrap();
        pad.reconcile(7, id);
        pad.discard(7).unwrap();
        drop(pad);
        assert!(open(&dir).saved().is_none());
    }

    #[test]
    fn turning_recovery_off_revokes_discard_and_stale_receipts_even_at_the_same_revision() {
        let (_home, dir) = root();
        let mut pad = Pad::default();
        pad.configure(Some(&dir), true).unwrap();
        pad.save(Some(&dir), 1, "A").unwrap();
        let frame = pad.send(1, "A").unwrap();
        let id = read(&dir).unwrap().unwrap().transfer_id;
        assert!(pad.show_sent(1).is_err());
        assert!(pad.receipt(&id, 1, Receipt::Durable));
        assert!(pad.show_sent(2).is_err());
        pad.configure(Some(&dir), false).unwrap();
        pad.save(Some(&dir), 2, "B").unwrap();
        pad.configure(Some(&dir), true).unwrap();
        pad.discard(0).unwrap();
        pad.discard(1).unwrap();
        pad.reconcile(1, id.clone());
        pad.acknowledge(1).unwrap();
        assert_eq!(read(&dir).unwrap().unwrap().text, "A");
        assert!(!pad.receipt(&id, 1, Receipt::Durable));
        assert!(pad.show_sent(1).is_err());
        assert_eq!(pad.send(1, "A").unwrap(), frame);
        assert!(pad.receipt(&id, 1, Receipt::Opened));
        assert_eq!(pad.show_sent(1).unwrap(), frame);
        assert!(pad.receipt(&id, 1, Receipt::Unconfirmed));
        assert!(pad.show_sent(1).is_err());
        pad.acknowledge(1).unwrap();
        assert_eq!(read(&dir).unwrap().unwrap().text, "A");

        pad.configure(Some(&dir), false).unwrap();
        fs::remove_file(dir.join(FILE)).unwrap();
        open(&dir).save(1, "elsewhere").unwrap();
        pad.configure(Some(&dir), true).unwrap();
        pad.reconcile(1, id);
        pad.discard(1).unwrap();
        assert_eq!(read(&dir).unwrap().unwrap().text, "elsewhere");
    }

    #[test]
    fn one_writer_preserves_exact_words_and_the_same_transfer_across_retries_and_restart() {
        let (_home, dir) = root();
        let mut store = open(&dir);
        let text = "  বাংলা\nمرحبا\t水 🇯🇵 e\u{301}\n";
        let first = store.save(1, text).unwrap().clone();
        assert_eq!(store.save(1, text).unwrap().transfer_id, first.transfer_id);
        let second = store.save(7, text).unwrap().clone();
        assert_ne!(first.transfer_id, second.transfer_id);
        assert!(DraftStore::open(Some(&dir), true).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for name in [FILE, LOCK] {
                assert_eq!(fs::metadata(dir.join(name)).unwrap().permissions().mode() & 0o077, 0);
            }
        }
        drop(store);
        let mut reopened = open(&dir);
        assert_eq!(reopened.saved().unwrap().text, text);
        assert_eq!(reopened.save(7, text).unwrap().transfer_id, second.transfer_id);
        assert!(reopened.save(7, "different").is_err());
        assert!(reopened.save(6, "older").is_err());
    }

    #[test]
    fn only_the_confirmed_revision_can_be_removed_and_late_messages_cannot_recreate_it() {
        let (_home, dir) = root();
        let mut store = open(&dir);
        let old = store.save(1, "sent").unwrap().transfer_id.clone();
        let id = store.save(2, "edited").unwrap().transfer_id.clone();
        assert!(store.remove_confirmed(1, &old).is_err());
        assert!(store.remove_confirmed(1, &id).is_err());
        assert!(store.remove_confirmed(2, &old).is_err());
        assert_eq!(read(&dir).unwrap().unwrap().text, "edited");
        store.remove_confirmed(2, &id).unwrap();
        assert!(store.save(2, "edited").is_err());
        assert!(!dir.join(FILE).exists());
        let latest = store.save(3, "another draft").unwrap().transfer_id.clone();
        assert!(store.remove_confirmed(2, &id).is_err());
        store.remove_confirmed(3, &latest).unwrap();
        assert!(store.save(3, "another draft").is_err());
        assert!(!dir.join(FILE).exists());
    }

    #[test]
    fn a_short_write_fails_readback_without_replacing_the_last_good_copy() {
        let (_home, dir) = root();
        let mut store = open(&dir);
        store.save(1, "original").unwrap();
        let bytes = serde_json::to_vec(&Draft::new(2, "retry").unwrap()).unwrap();
        let mut stage = tempfile::NamedTempFile::new_in(&dir).unwrap();
        stage.write_all(&bytes[..bytes.len() - 1]).unwrap();
        assert_eq!(store.publish(stage, &bytes), Err(FAILED));
        assert_eq!(read(&dir).unwrap().unwrap().text, "original");
        store.save(2, "retry").unwrap();
        assert_eq!(read(&dir).unwrap().unwrap().text, "retry");
    }

    #[test]
    fn an_interrupted_write_and_an_oversized_edit_leave_the_previous_copy_intact() {
        let (_home, dir) = root();
        let mut store = open(&dir);
        let text = "🚀".repeat(MAX_BYTES / 4);
        store.save(1, &text).unwrap();
        assert!(store.save(2, &format!("{text}x")).is_err());
        assert!(store.save(2, "").is_err());
        let mut partial = tempfile::NamedTempFile::new_in(&dir).unwrap();
        partial.write_all(b"{\"version\":1,").unwrap();
        drop(partial.keep().unwrap());
        drop(store);
        assert_eq!(open(&dir).saved().unwrap().text, text);
    }

    #[test]
    fn a_changed_file_stops_publication_and_removal_until_the_original_is_back() {
        let (_home, dir) = root();
        let mut store = open(&dir);
        let id = store.save(1, "original").unwrap().transfer_id.clone();
        let path = dir.join(FILE);
        let original = fs::read(&path).unwrap();
        let other = serde_json::to_vec(&Draft::new(2, "elsewhere").unwrap()).unwrap();
        fs::write(&path, &other).unwrap();
        assert!(store.save(3, "retry").is_err());
        assert!(store.remove_confirmed(1, &id).is_err());
        assert_eq!(fs::read(&path).unwrap(), other);
        assert_eq!(store.saved().unwrap().text, "original");
        fs::write(&path, original).unwrap();
        store.save(3, "retry").unwrap();
        drop(store);
        assert_eq!(open(&dir).saved().unwrap().text, "retry");
    }

    #[test]
    fn malformed_and_newer_records_are_not_treated_as_empty_slots() {
        let (_home, dir) = root();
        fs::create_dir(&dir).unwrap();
        let path = dir.join(FILE);
        let valid = serde_json::to_value(Draft::new(1, "test").unwrap()).unwrap();
        for (field, value) in [
            ("version", "2"),
            ("revision", "0"),
            ("revision", "9007199254740992"),
            ("transferId", "\"bad\""),
            ("extra", "true"),
        ] {
            let mut record = valid.clone();
            record[field] = serde_json::from_str(value).unwrap();
            let bytes = serde_json::to_vec(&record).unwrap();
            fs::write(&path, &bytes).unwrap();
            assert!(DraftStore::open(Some(&dir), true).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        fs::write(&path, b"{\xff").unwrap();
        assert!(DraftStore::open(Some(&dir), true).is_err());
        File::create(&path).unwrap().set_len(MAX_RECORD + 1).unwrap();
        assert!(DraftStore::open(Some(&dir), true).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn replacing_the_lock_does_not_give_the_old_writer_access() {
        let (_home, dir) = root();
        let mut old = open(&dir);
        let id = old.save(1, "kept").unwrap().transfer_id.clone();
        fs::remove_file(dir.join(LOCK)).unwrap();
        let new = open(&dir);
        assert!(old.save(2, "late").is_err());
        assert!(old.remove_confirmed(1, &id).is_err());
        assert_eq!(new.saved().unwrap().text, "kept");
        drop(new);
        fs::remove_file(dir.join(FILE)).unwrap();
        std::os::unix::fs::symlink(dir.join(LOCK), dir.join(FILE)).unwrap();
        assert!(DraftStore::open(Some(&dir), true).is_err());
    }
}
