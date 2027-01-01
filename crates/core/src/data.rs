//! Shared data contracts for Data Studio, structured comparisons, local file operations,
//! templates, visual assets, developer tools and offline device transfers.
use crate::Warning;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

// ---- Q01-Q03: Watched-folder tracking and repeatable work ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum WatchFileState {
    Watching,
    Queued,
    Running,
    Done,
    BackingOff,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WatchFileStatus {
    pub rule_id: String,
    pub file_name: String,
    pub state: WatchFileState,
    pub job_id: Option<String>,
    pub attempts: u32,
    pub temporary: bool,
    pub error: Option<String>,
    pub warnings: Vec<Warning>,
}

// ---- D01-D06: Data Studio ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum DataSourceKind {
    #[default]
    Csv,
    Tsv,
    Xlsx,
    Json,
    Xml,
    Html,
    Markdown,
    Clipboard,
    PdfTable,
    OcrTable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum DataCellType {
    #[default]
    Text,
    Number,
    Decimal,
    Date,
    Boolean,
    Empty,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct DataImportOptions {
    pub sheet: Option<String>,
    pub delimiter: Option<char>,
    pub encoding: Option<String>,
    /// Zero-based row index of headers; `None` auto-detects row 0.
    pub header_row: Option<usize>,
    #[serde(default = "default_true")]
    pub has_header: bool,
    /// Dot-separated record path for nested JSON/XML (e.g. `data.items`).
    pub record_path: Option<String>,
    /// Date convention: `"1900"`, `"1904"`, `"dmy"`, `"mdy"`, `"ymd"`.
    pub date_convention: Option<String>,
}

impl Default for DataImportOptions {
    fn default() -> Self {
        Self {
            sheet: None,
            delimiter: None,
            encoding: None,
            header_row: None,
            has_header: true,
            record_path: None,
            date_convention: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DataColumnMeta {
    pub index: usize,
    pub name: String,
    pub inferred: DataCellType,
    pub empty_count: usize,
    pub has_leading_zeros: bool,
    pub has_long_digits: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DataRow {
    /// 1-based physical source row number (or record index).
    pub source_row: usize,
    /// Raw string values preserving leading zeros, long IDs, and empty cells.
    pub cells: Vec<String>,
    /// Optional formula expressions per cell (for XLSX inspection without evaluation).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formulas: Vec<Option<String>>,
    /// Column indices flagged as doubtful or ragged during lossy import.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub doubtful: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DataTable {
    pub source_name: String,
    pub source_kind: DataSourceKind,
    pub sheet_name: Option<String>,
    pub available_sheets: Vec<String>,
    pub delimiter: Option<char>,
    pub encoding: String,
    pub date_convention: String,
    pub headers: Vec<String>,
    pub columns: Vec<DataColumnMeta>,
    pub rows: Vec<DataRow>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ColumnMapping {
    pub left: String,
    pub right: String,
    #[serde(default)]
    pub is_key: bool,
    #[serde(default)]
    pub is_amount: bool,
    #[serde(default)]
    pub is_date: bool,
    #[serde(default)]
    pub is_currency: bool,
    #[serde(default)]
    pub is_phone: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ReconcileOptions {
    pub version: u32,
    pub mappings: Vec<ColumnMapping>,
    /// Explicit normalization flags; all default to false (exact comparison).
    pub trim: bool,
    pub ignore_case: bool,
    pub normalize_phone: bool,
    pub default_country_code: Option<String>,
    /// Explicit inclusive date tolerance in days.
    pub date_window_days: Option<u32>,
    /// Explicit inclusive decimal amount tolerance (e.g. `"0.01"`).
    pub amount_tolerance: Option<String>,
    /// Default currency label when no currency column is mapped (e.g. `"EUR"`).
    pub default_currency: Option<String>,
    pub require_matching_currency: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MatchStatus {
    Matched,
    Changed,
    LeftOnly,
    RightOnly,
    Ambiguous,
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FieldDiff {
    pub left_column: String,
    pub right_column: String,
    pub left_value: String,
    pub right_value: String,
    pub reason: String,
    pub delta: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RowLocation {
    pub side: String,
    pub row_index: usize,
    pub source_row: usize,
    pub sheet: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReconcileEntry {
    pub id: String,
    pub status: MatchStatus,
    pub key_values: Vec<String>,
    pub left_rows: Vec<RowLocation>,
    pub right_rows: Vec<RowLocation>,
    pub left_values: Vec<BTreeMap<String, String>>,
    pub right_values: Vec<BTreeMap<String, String>>,
    pub diffs: Vec<FieldDiff>,
    pub reason: String,
    pub currency: Option<String>,
    pub left_amount: Option<String>,
    pub right_amount: Option<String>,
    pub decision: Option<ManualDecision>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum DecisionAction {
    AcceptLeft,
    AcceptRight,
    MarkMatched,
    PairRows {
        left_source_row: usize,
        right_source_row: usize,
    },
    Ignore,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ManualDecision {
    pub entry_id: String,
    pub action: DecisionAction,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct CurrencyTotal {
    pub currency: String,
    pub left_total: String,
    pub right_total: String,
    pub difference: String,
    pub matched_total: String,
    pub changed_left_total: String,
    pub changed_right_total: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ReconcileSummary {
    pub left_total_rows: usize,
    pub right_total_rows: usize,
    pub left_accounted_rows: usize,
    pub right_accounted_rows: usize,
    pub matched: usize,
    pub changed: usize,
    pub left_only: usize,
    pub right_only: usize,
    pub ambiguous_groups: usize,
    pub ambiguous_left_rows: usize,
    pub ambiguous_right_rows: usize,
    pub invalid_left_rows: usize,
    pub invalid_right_rows: usize,
    pub currency_totals: Vec<CurrencyTotal>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReconcileReport {
    pub version: u32,
    pub left_source: String,
    pub right_source: String,
    pub options: ReconcileOptions,
    pub summary: ReconcileSummary,
    pub entries: Vec<ReconcileEntry>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "op", rename_all = "kebab-case", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum TransformStep {
    Sort {
        column: String,
        descending: bool,
        numeric: bool,
    },
    Filter {
        conditions: Vec<FilterCondition>,
        match_all: bool,
    },
    RemoveDuplicates {
        columns: Vec<String>,
        keep_last: bool,
    },
    SplitColumn {
        column: String,
        delimiter: String,
        into: Vec<String>,
    },
    MergeColumns {
        columns: Vec<String>,
        separator: String,
        into: String,
    },
    FindReplace {
        column: Option<String>,
        find: String,
        replace: String,
        case_sensitive: bool,
        regex: bool,
    },
    NormalizeDate {
        column: String,
        input_convention: String,
    },
    NormalizePhone {
        column: String,
        default_country_code: String,
    },
    Join {
        left_key: String,
        right_key: String,
        kind: JoinKind,
        prefix: String,
    },
    Append,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FilterCondition {
    pub column: String,
    pub op: FilterOp,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum FilterOp {
    Equals,
    NotEquals,
    Contains,
    StartsWith,
    EndsWith,
    GreaterThan,
    LessThan,
    Empty,
    NotEmpty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum JoinKind {
    Inner,
    Left,
    Full,
}

// ---- C01-C05: Structured & file comparison ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum DiffLineKind {
    #[default]
    Context,
    Added,
    Removed,
    Changed,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct TextDiffOptions {
    pub ignore_whitespace: bool,
    pub ignore_line_endings: bool,
    pub ignore_case: bool,
    pub left_encoding: Option<String>,
    pub right_encoding: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TextDiffLine {
    pub kind: DiffLineKind,
    pub left_line: Option<usize>,
    pub right_line: Option<usize>,
    pub left_text: String,
    pub right_text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StructuredDiffItem {
    pub path: String,
    pub kind: DiffLineKind,
    pub left_value: Option<String>,
    pub right_value: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileDiffReport {
    pub version: u32,
    pub kind: String,
    pub equal: bool,
    pub left_name: String,
    pub right_name: String,
    pub left_encoding: Option<String>,
    pub right_encoding: Option<String>,
    pub left_line_ending: Option<String>,
    pub right_line_ending: Option<String>,
    pub text_lines: Vec<TextDiffLine>,
    pub structured: Vec<StructuredDiffItem>,
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    pub warnings: Vec<Warning>,
}

// ---- F01-F05: Local file operations ----

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum RenameRule {
    Prefix {
        text: String,
    },
    Suffix {
        text: String,
    },
    Number {
        start: usize,
        pad: usize,
        separator: String,
        at_start: bool,
    },
    Replace {
        find: String,
        replace: String,
        case_sensitive: bool,
        regex: bool,
    },
    Case {
        mode: RenameCase,
    },
    Pattern {
        template: String,
    },
    DatePrefix {
        format: String,
    },
    Mapping {
        pairs: BTreeMap<String, String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum RenameCase {
    Lower,
    Upper,
    Title,
    Slug,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RenamePreviewItem {
    pub original_name: String,
    pub proposed_name: String,
    pub changed: bool,
    pub case_only: bool,
    pub cycle: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RenameUndoEntry {
    pub from: String,
    pub to: String,
    pub expected_len: u64,
    pub expected_mtime_secs: Option<i64>,
    pub expected_mtime_nanos: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RenameUndoManifest {
    pub version: u32,
    pub batch_id: String,
    pub entries: Vec<RenameUndoEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct OfficePreview {
    pub session: crate::Session,
    pub name: String,
    pub kind: String,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct NoteFile {
    pub id: String,
    pub title: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub links: Vec<String>,
    pub text: String,
    pub revision: String,
    pub modified: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct Reminder {
    pub id: String,
    pub title: String,
    pub date: String,
    pub time: Option<String>,
    pub zone: String,
    pub repeat: RepeatRule,
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub place: Option<String>,
    pub state: ReminderState,
    pub later_until: Option<u64>,
    pub shown: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub enum ReminderState {
    Waiting,
    Due,
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub enum RepeatRule {
    Once,
    Daily,
    Weekdays,
    Weekly,
    Monthly,
}

/// Sheet coordinates are one-based, inclusive and refer to source positions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct WorkbookSummary {
    pub name: String,
    pub kind: String,
    pub sheets: Vec<SheetInfo>,
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SheetInfo {
    pub name: String,
    pub hidden: bool,
    pub rows: usize,
    pub columns: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SheetContent {
    pub name: String,
    pub rows: Vec<SheetRow>,
    pub merged: Vec<[usize; 4]>,
    pub widths: Vec<f64>,
    pub hidden_rows: Vec<usize>,
    pub hidden_columns: Vec<usize>,
    pub frozen_rows: usize,
    pub frozen_columns: usize,
    pub heading: usize,
    pub looks: Vec<SheetLook>,
    pub delimiter: Option<String>,
    pub encoding: String,
    pub date_convention: String,
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SheetRow {
    pub row: usize,
    pub cells: Vec<SheetCell>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SheetCell {
    pub column: usize,
    pub text: String,
    pub raw: String,
    pub formula: Option<String>,
    pub kind: SheetKind,
    pub look: usize,
    pub doubtful: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub enum SheetKind {
    Text,
    Number,
    Date,
    Boolean,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SheetLook {
    pub font: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub colour: Option<String>,
    pub fill: Option<String>,
    pub align: String,
    pub underline: bool,
    pub strike: bool,
    pub valign: String,
    pub wrap: bool,
    /// Degrees the text turns to the left. 255 stands for letters under one another.
    pub turn: i32,
    /// Whether a yes or no is shown as a tick box.
    pub tick: bool,
    /// The lines at the top, right, bottom and left, such as `thin #000000`.
    pub edges: [Option<String>; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SheetSelection {
    pub sheet: String,
    pub first_row: usize,
    pub last_row: usize,
    pub first_column: usize,
    pub last_column: usize,
    pub heading: usize,
    pub include_hidden: bool,
    pub include_filtered: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SampleDefinition {
    pub seed: u32,
    pub tables: Vec<SampleTable>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SampleTable {
    pub name: String,
    pub rows: usize,
    pub fields: Vec<SampleField>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SampleField {
    pub name: String,
    pub kind: SampleKind,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub empty: u8,
    pub unique: bool,
    pub reference: Option<String>,
    pub choices: Vec<SampleChoice>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub enum SampleKind {
    Sequence,
    Uuid,
    Code,
    FirstName,
    LastName,
    Company,
    Email,
    Phone,
    Address,
    Text,
    Integer,
    Decimal,
    Price,
    Date,
    After,
    Boolean,
    Choice,
    Link,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SampleChoice {
    pub value: String,
    pub weight: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ApiProject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub format: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub folders: Option<Vec<Vec<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub checks: Option<Vec<Vec<ApiCheck>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub conversations: Option<Vec<ApiConversation>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub groups: Option<Vec<ApiFolder>>,
    pub name: String,
    pub environments: Vec<ApiEnvironment>,
    pub requests: Vec<ApiRequest>,
    pub samples: SampleDefinition,
    pub routes: Vec<MockRoute>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ApiEnvironment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub protected: Option<bool>,
    pub name: String,
    pub variables: Vec<ApiField>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub enum ApiField {
    Plain {
        name: String,
        value: String,
    },
    /// The value exists only during the current session.
    Secret {
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ApiRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sign_in: Option<ApiSignIn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fields: Option<Vec<ApiField>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub variables: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub timeout: Option<u16>,
    /// Checks that belong to this request, since format 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub checks: Option<Vec<ApiCheck>>,
    pub name: String,
    pub method: String,
    pub address: String,
    pub query: Vec<ApiField>,
    pub headers: Vec<ApiField>,
    pub body: String,
    pub format: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct MockRoute {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub when: Option<Vec<ApiMockRule>>,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub headers: Vec<ApiField>,
    pub delay: u32,
    pub body: String,
    pub table: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sequence: Option<Vec<MockStep>>,
}

/// One scripted answer of a sequence. The first call gets the first step,
/// and the last step repeats, so a run never meets a surprise after the script ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct MockStep {
    pub status: u16,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ApiCheck {
    pub kind: String,
    pub field: String,
    pub value: String,
}

/// A live conversation that a person chose to keep. It holds no secret values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ApiConversation {
    pub name: String,
    pub kind: ApiConversationKind,
    pub address: String,
    pub headers: Vec<ApiField>,
    /// The GraphQL subscription.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub variables: Option<String>,
    pub messages: Vec<ApiConversationMessage>,
    pub checks: Vec<ApiCheck>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ApiConversationKind {
    Ws,
    Sse,
    Graphql,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ApiConversationMessage {
    pub sent: bool,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ApiSignIn {
    pub kind: String,
    pub slot: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub header: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub token_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub authorize_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scope: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ApiFolder {
    pub path: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sign_in: Option<ApiSignIn>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ApiMockRule {
    pub source: String,
    pub field: String,
    pub equals: String,
}

#[test]
fn a_saved_secret_slot_cannot_contain_a_value() {
    let slot = serde_json::json!({"kind":"secret","name":"token"});
    let secret = serde_json::from_value::<ApiField>(slot.clone()).unwrap();
    assert_eq!(serde_json::to_value(secret).unwrap(), slot);
    let with_value = serde_json::json!({"kind":"secret","name":"token","value":"synthetic"});
    assert!(serde_json::from_value::<ApiField>(with_value).is_err());
}
