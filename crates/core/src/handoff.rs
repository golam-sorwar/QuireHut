//! What moves between studios, what linked data looked like before, and what a backup holds. Plain data.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Where something can be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum HandOffTarget {
    Note,
    Reminder,
    Document,
    Linked,
    Letters,
    Api,
    Spreadsheet,
    Mock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum HandOffShape {
    Text,
    Table,
    Picture,
    /// The saved file itself, or chosen rows of it.
    File,
    /// Only a link to the source.
    Link,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum HandOffScope {
    Selected,
    Visible,
    All,
}

/// The place something came from, by name only. It never holds a path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct HandOffSource {
    pub name: String,
    pub revision: Option<String>,
    pub page: Option<u32>,
    pub sheet: Option<String>,
    pub cells: Option<String>,
}

/// How much would move. It is known and checked before anything is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct HandOffSize {
    pub rows: usize,
    pub columns: usize,
    pub bytes: usize,
}

/// One transfer between studios. The content stays with the page that sends it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct HandOff {
    pub id: String,
    pub target: HandOffTarget,
    pub shape: HandOffShape,
    pub source: HandOffSource,
    pub size: HandOffSize,
    pub scope: Option<HandOffScope>,
}

/// The values of linked data as they were at one time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct LinkedSnapshot {
    pub id: String,
    /// Milliseconds since 1970.
    pub taken: u64,
    pub source: HandOffSource,
    pub rows: Vec<Vec<String>>,
}

/// One cell that differs. Row and column count from zero. A side without the cell has no value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct LinkedCellChange {
    pub row: usize,
    pub column: usize,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct LinkedDifference {
    pub cells: Vec<LinkedCellChange>,
    pub added_rows: usize,
    pub removed_rows: usize,
    /// Cells that differ and are not listed, because the list has a limit.
    pub more: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BackupKind {
    Note,
    Picture,
    Attachment,
    ApiProject,
    Reminders,
}

/// How an entry of a backup stands against what is there now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BackupState {
    /// Only the backup has it.
    New,
    /// Both hold the same bytes.
    Same,
    /// Both have it, and they differ.
    Conflict,
}

/// What a person wants for an entry that differs. Keeping both is the usual choice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BackupChoice {
    #[default]
    KeepBoth,
    KeepCurrent,
    UseBackup,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct BackupEntry {
    /// Place inside the backup, with `/` between folders.
    pub name: String,
    pub kind: BackupKind,
    pub bytes: u64,
    /// SHA-256 of the content.
    pub digest: String,
    pub title: Option<String>,
    pub state: Option<BackupState>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct BackupContents {
    pub format: u32,
    pub entries: Vec<BackupEntry>,
    /// Files that could not be read and are not in the backup.
    pub unread: usize,
    /// Pictures and attachments that notes name and that were not found.
    pub missing: usize,
}
