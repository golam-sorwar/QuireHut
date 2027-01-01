//! Reviewed folder synchronisation with verified staging, non-destructive conflict handling
//! and crash-safe checkpoint resume.
//!
//! Deletions are disabled by default and require explicit confirmation both when planning and
//! when executing. Every copy is staged to a sibling temporary file, fsynced, verified by
//! SHA-256 against its source, and atomically renamed into place.
use crate::{
    disk, fold,
    folder_diff::{
        compare_folders, hex_digest, open_regular_nofollow, shown_rel, FolderCompareOptions, FolderDiffEntry,
        FolderDiffStatus, InaccessiblePath, Side,
    },
    names::{ext, stem},
    publish::{place, staged_name, Identity, Outcome, Staged},
    transfer::{check_copy, verify_saved, Root},
};
use ff_core::{recipe::Conflict, FfError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

const COPY_BUF_SIZE: usize = 1 << 18;
const MAX_CONFLICT_COPY_ATTEMPTS: usize = 10_000;

/// Sync direction mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncDirection {
    /// Propagates changes from left to right without modifying left.
    OneWayUpdate,
    /// Reconciles changes in both directions with explicit conflict review.
    TwoWayReviewed,
}

/// How conflicting edits on both sides are resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncConflictPolicy {
    /// Emit `SyncActionKind::Conflict` for review without modifying either side.
    Preview,
    /// Preserve both conflicting versions by creating `<stem> (conflict copy).<ext>`.
    KeepBoth,
    /// Overwrite the right file with the left file on conflict.
    PreferLeft,
    /// Overwrite the left file with the right file on conflict.
    PreferRight,
    /// Leave conflicting files untouched.
    Skip,
}

/// Action planned for a single relative path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncActionKind {
    CopyLeftToRight,
    CopyRightToLeft,
    KeepBoth,
    DeleteLeft,
    DeleteRight,
    Conflict,
    Skip,
}

/// Prior known state of a relative path from an earlier completed sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncBaselineEntry {
    pub size: u64,
    pub modified_secs: Option<i64>,
    pub modified_nanos: Option<u32>,
    pub sha256: Option<String>,
}

/// Options controlling how a sync plan is built.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncOptions {
    pub direction: SyncDirection,
    pub conflict_policy: SyncConflictPolicy,
    /// Compare file contents by SHA-256 while planning (enabled by default for safety).
    pub compare_content: bool,
    /// Exclusion patterns forwarded to folder comparison.
    pub exclude: Vec<String>,
    /// Include dot-prefixed entries.
    pub include_hidden: bool,
    /// Whether deletions may be considered at all. Defaults to `false`.
    pub allow_deletes: bool,
    /// Explicit confirmation required before any delete action is emitted or executed. Defaults to `false`.
    pub confirm_deletes: bool,
    /// Optional snapshot from a previous sync for distinguishing single-sided vs both-sided edits.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub baseline: BTreeMap<String, SyncBaselineEntry>,
}

impl Default for SyncOptions {
    fn default() -> Self {
        Self {
            direction: SyncDirection::OneWayUpdate,
            conflict_policy: SyncConflictPolicy::Preview,
            compare_content: true,
            exclude: Vec::new(),
            include_hidden: true,
            allow_deletes: false,
            confirm_deletes: false,
            baseline: BTreeMap::new(),
        }
    }
}

/// Planned action and recorded source/destination identities for one relative path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPlanItem {
    pub relative_path: String,
    pub action: SyncActionKind,
    pub reason: String,
    pub bytes_to_transfer: u64,
    pub left_identity: Option<Identity>,
    pub right_identity: Option<Identity>,
    pub left_sha256: Option<String>,
    pub right_sha256: Option<String>,
    /// True when a deletion was requested (`allow_deletes`) but withheld pending `confirm_deletes`.
    pub requires_delete_confirmation: bool,
    /// Proposed non-destructive conflict copy path when `action == SyncActionKind::KeepBoth`.
    pub conflict_copy_path: Option<String>,
}

/// A live anchor for each deletion and the files that must still be readable before deleting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct MirrorSource {
    anchor: (String, Identity),
    files: Vec<String>,
}

/// Reviewed plan produced by [`plan_sync`] and consumed by [`execute_sync`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPlan {
    pub plan_id: String,
    pub left_root: PathBuf,
    pub right_root: PathBuf,
    pub direction: SyncDirection,
    pub conflict_policy: SyncConflictPolicy,
    pub items: Vec<SyncPlanItem>,
    pub total_bytes_to_copy: u64,
    pub copy_count: usize,
    pub conflict_count: usize,
    pub keep_both_count: usize,
    pub delete_count: usize,
    #[serde(default)]
    pub large_delete: bool,
    #[serde(default)]
    source_checks: [Option<MirrorSource>; 2],
    pub pending_delete_count: usize,
    pub skipped_count: usize,
    /// True whenever deletions were requested without explicit confirmation.
    pub delete_confirmation_required: bool,
    /// True only when both `allow_deletes` and `confirm_deletes` were enabled.
    pub deletes_confirmed: bool,
    pub inaccessible: Vec<InaccessiblePath>,
    pub warnings: Vec<String>,
}

/// Persisted record of one completed, verified sync action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletedSyncEntry {
    pub relative_path: String,
    pub action: SyncActionKind,
    pub sha256: Option<String>,
    pub bytes_copied: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved_paths: Vec<String>,
}

/// Crash-safe checkpoint persisted after every completed file so interrupted syncs resume cleanly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCheckpoint {
    pub plan_id: String,
    pub left_root: PathBuf,
    pub right_root: PathBuf,
    pub completed: BTreeMap<String, CompletedSyncEntry>,
}

/// Execution status of one planned item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncItemStatus {
    Copied,
    KeptBoth,
    Deleted,
    ResumedAlreadyDone,
    Skipped,
    Conflict,
    Failed,
}

/// Result of executing one item in a [`SyncPlan`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncItemResult {
    pub relative_path: String,
    pub action: SyncActionKind,
    pub status: SyncItemStatus,
    pub bytes_copied: u64,
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved_paths: Vec<String>,
    pub detail: Option<String>,
}

/// Summary report returned by [`execute_sync`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncExecutionReport {
    pub plan_id: String,
    pub items: Vec<SyncItemResult>,
    pub copied_count: usize,
    pub kept_both_count: usize,
    pub deleted_count: usize,
    pub resumed_from_checkpoint: usize,
    pub skipped_count: usize,
    pub conflict_count: usize,
    pub failed_count: usize,
    pub remaining_count: usize,
    pub bytes_copied: u64,
    pub cancelled: bool,
}

/// Builds a reviewed synchronisation plan without modifying either folder.
pub fn plan_sync(left_root: &Path, right_root: &Path, options: &SyncOptions) -> Result<SyncPlan> {
    let left_canon = fs::canonicalize(left_root)?;
    let right_canon = fs::canonicalize(right_root)?;
    if !left_canon.is_dir() || !right_canon.is_dir() {
        return Err(FfError::invalid("both sync locations must be existing folders"));
    }
    if left_canon == right_canon || left_canon.starts_with(&right_canon) || right_canon.starts_with(&left_canon) {
        return Err(FfError::invalid(
            "choose two separate folders; one sync folder cannot be inside the other",
        ));
    }

    let roots = (Root::new(&left_canon)?, Root::new(&right_canon)?);
    let compare = compare_folders(
        &left_canon,
        &right_canon,
        &FolderCompareOptions {
            compare_content: options.compare_content,
            verify_duplicates: false,
            exclude: options.exclude.clone(),
            include_hidden: options.include_hidden,
            ..Default::default()
        },
    )?;

    let deletes_confirmed = options.allow_deletes && options.confirm_deletes;
    let mut items = Vec::new();
    let mut warnings = compare.warnings;
    let keys = SyncPathKeys::from_entries(&compare.entries);
    let mut total_bytes_to_copy = 0u64;
    let mut copy_count = 0usize;
    let mut conflict_count = 0usize;
    let mut keep_both_count = 0usize;
    let mut delete_count = 0usize;
    let mut pending_delete_count = 0usize;
    let mut skipped_count = 0usize;

    for entry in &compare.entries {
        if entry.status == FolderDiffStatus::Identical {
            continue;
        }
        let Some(item) = build_plan_item(&left_canon, &right_canon, entry, options, &keys, &mut warnings) else {
            continue;
        };

        items.push(item);
    }
    // A name collision or skipped conflict cannot vouch for a missing volume.
    let actionable: HashSet<_> = items
        .iter()
        .filter(|i| {
            matches!(
                i.action,
                SyncActionKind::CopyLeftToRight | SyncActionKind::CopyRightToLeft | SyncActionKind::KeepBoth
            )
        })
        .map(|i| i.relative_path.as_str())
        .collect();
    // Metadata and hidden trees survive even when a volume has disappeared.
    let source_checks = [Side::Left, Side::Right].map(|side| {
        let deleting = if side == Side::Left {
            SyncActionKind::DeleteRight
        } else {
            SyncActionKind::DeleteLeft
        };
        if !items.iter().any(|i| i.action == deleting) {
            return None;
        }
        let root = if side == Side::Left { &left_canon } else { &right_canon };
        let mut files = Vec::new();
        for entry in &compare.entries {
            let present = if side == Side::Left {
                entry.left_size
            } else {
                entry.right_size
            };
            if present.is_none() {
                continue;
            }
            // One-sided files need no content comparison, so they may not have been opened yet.
            if open_regular_nofollow(&root.join(&entry.relative_path)).is_err() {
                if warnings.len() < 1000 {
                    warnings.push(format!("deletion blocked: could not read {}", entry.relative_path));
                }
                return None;
            }
            files.push(entry.relative_path.clone());
        }
        let anchor = compare.entries.iter().find_map(|e| {
            let present = if side == Side::Left { e.left_size } else { e.right_size };
            present?;
            if e.status != FolderDiffStatus::Identical && !actionable.contains(e.relative_path.as_str()) {
                return None;
            }
            let rel = &e.relative_path;
            if rel.split('/').any(|part| {
                part.starts_with('.')
                    || part.eq_ignore_ascii_case("thumbs.db")
                    || part.eq_ignore_ascii_case("desktop.ini")
                    || part.eq_ignore_ascii_case("$RECYCLE.BIN")
                    || part.eq_ignore_ascii_case("System Volume Information")
            }) {
                return None;
            }
            let path = root.join(rel);
            let meta = fs::symlink_metadata(&path).ok()?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 6 != 0 {
                    return None;
                }
            }
            if !meta.is_file() || open_regular_nofollow(&path).is_err() {
                return None;
            }
            Some((rel.clone(), Identity::of(&path).ok()?))
        })?;
        Some(MirrorSource { anchor, files })
    });
    let safety = DeleteSafety {
        left: blocked_source(
            &compare.inaccessible,
            &compare.skipped_symlinks,
            Side::Left,
            source_checks[0].is_some(),
        ),
        right: blocked_source(
            &compare.inaccessible,
            &compare.skipped_symlinks,
            Side::Right,
            source_checks[1].is_some(),
        ),
    };

    drop(actionable);
    // A mirror refused for lack of a usable source must not copy metadata either.
    let blocked_left = source_checks[0].is_none() && items.iter().any(|i| i.action == SyncActionKind::DeleteRight);
    let blocked_right = source_checks[1].is_none() && items.iter().any(|i| i.action == SyncActionKind::DeleteLeft);
    for item in &mut items {
        let blocked = match item.action {
            SyncActionKind::CopyLeftToRight if blocked_left => safety.left,
            SyncActionKind::CopyRightToLeft if blocked_right => safety.right,
            SyncActionKind::DeleteLeft => safety.right,
            SyncActionKind::DeleteRight => safety.left,
            _ => None,
        };
        if let Some(why) = blocked {
            item.bytes_to_transfer = 0;
            item.reason = format!("deletion blocked: {why}");
            if warnings.len() < 1000 {
                warnings.push(format!("{}: {}", item.relative_path, item.reason));
            }
            item.action = SyncActionKind::Skip;
        }
        total_bytes_to_copy = total_bytes_to_copy.saturating_add(item.bytes_to_transfer);
        if item.requires_delete_confirmation {
            pending_delete_count += 1;
        }
        match item.action {
            SyncActionKind::CopyLeftToRight | SyncActionKind::CopyRightToLeft => copy_count += 1,
            SyncActionKind::KeepBoth => keep_both_count += 1,
            SyncActionKind::DeleteLeft | SyncActionKind::DeleteRight => delete_count += 1,
            SyncActionKind::Conflict => conflict_count += 1,
            SyncActionKind::Skip => skipped_count += 1,
        }
    }

    let mut large_delete = false;
    for (action, total, side) in [
        (SyncActionKind::DeleteLeft, compare.summary.left_files, "left"),
        (SyncActionKind::DeleteRight, compare.summary.right_files, "right"),
    ] {
        let count = items.iter().filter(|item| item.action == action).count();
        if count > total / 2 {
            large_delete = true;
            warnings.insert(
                0,
                format!(
                    "This would delete {count} of {total} files on the {side}. Check the source before proceeding."
                ),
            );
        }
    }
    let delete_confirmation_required = pending_delete_count > 0;
    roots.0.check()?;
    roots.1.check()?;
    let plan_id = compute_plan_id(&roots, options.direction, &items, &source_checks)?;

    Ok(SyncPlan {
        plan_id,
        left_root: left_canon,
        right_root: right_canon,
        direction: options.direction,
        conflict_policy: options.conflict_policy,
        items,
        total_bytes_to_copy,
        copy_count,
        conflict_count,
        keep_both_count,
        delete_count,
        large_delete,
        source_checks,
        pending_delete_count,
        skipped_count,
        delete_confirmation_required,
        deletes_confirmed,
        inaccessible: compare.inaccessible,
        warnings,
    })
}

/// Executes a reviewed [`SyncPlan`] using verified staging and optional checkpoint resume.
pub fn execute_sync(
    plan: &SyncPlan,
    checkpoint_path: Option<&Path>,
    cancel: &dyn Fn() -> bool,
) -> Result<SyncExecutionReport> {
    if !plan.left_root.is_dir() || !plan.right_root.is_dir() {
        return Err(FfError::Io {
            detail: "one of the sync folders is no longer available".into(),
        });
    }

    let roots = (Root::new(&plan.left_root)?, Root::new(&plan.right_root)?);
    if compute_plan_id(&roots, plan.direction, &plan.items, &plan.source_checks)? != plan.plan_id {
        return Err(FfError::InputChanged);
    }
    let mut checkpoint = match checkpoint_path {
        Some(path) if path.exists() => load_checkpoint(path, plan)?,
        _ => SyncCheckpoint {
            plan_id: plan.plan_id.clone(),
            left_root: plan.left_root.clone(),
            right_root: plan.right_root.clone(),
            completed: BTreeMap::new(),
        },
    };

    let mut report = SyncExecutionReport {
        plan_id: plan.plan_id.clone(),
        items: Vec::with_capacity(plan.items.len()),
        copied_count: 0,
        kept_both_count: 0,
        deleted_count: 0,
        resumed_from_checkpoint: 0,
        skipped_count: 0,
        conflict_count: 0,
        failed_count: 0,
        remaining_count: 0,
        bytes_copied: 0,
        cancelled: false,
    };

    let receipt_path = checkpoint_path.map(|path| path.with_added_extension("stage"));
    if let Some(path) = &receipt_path {
        // Uncertain ownership always leaves a partial file in place.
        let _ = recover_stage(plan, &roots, path, cancel);
    }

    // A mirror is not safe to prune until its copies have succeeded.
    let deletion =
        |item: &&SyncPlanItem| matches!(item.action, SyncActionKind::DeleteLeft | SyncActionKind::DeleteRight);
    let ordered = plan
        .items
        .iter()
        .filter(|item| !deletion(item))
        .chain(plan.items.iter().filter(deletion));
    let mut checked = false;
    let mut preserved = HashSet::new();
    for (idx, item) in ordered.enumerate() {
        if cancel() {
            report.cancelled = true;
            report.remaining_count = plan.items.len().saturating_sub(idx);
            break;
        }

        roots.0.check()?;
        roots.1.check()?;
        let already_done = checkpoint
            .completed
            .get(&item.relative_path)
            .filter(|done| done.action == item.action && checkpoint_entry_still_present(&roots, item, done, cancel))
            .cloned();
        if let Some(done) = already_done {
            report.resumed_from_checkpoint += 1;
            report.items.push(SyncItemResult {
                relative_path: item.relative_path.clone(),
                action: item.action,
                status: SyncItemStatus::ResumedAlreadyDone,
                bytes_copied: 0,
                sha256: done.sha256,
                saved_paths: done.saved_paths,
                detail: Some("already verified in checkpoint".into()),
            });
            continue;
        }

        if cancel() {
            report.cancelled = true;
            report.remaining_count = plan.items.len().saturating_sub(idx);
            break;
        }
        let deleting = deletion(&item);
        if deleting && !checked && report.failed_count == 0 && report.conflict_count == 0 {
            // Keep both may have reused an existing conflict copy that the preview marked as surplus.
            // Include copies already verified by a previous run of this plan.
            for kept in report.items.iter().filter(|r| r.action == SyncActionKind::KeepBoth) {
                preserved.extend(kept.saved_paths.iter().map(|name| fold::rel_key(name)));
            }
            checked = plan
                .source_checks
                .iter()
                .zip([&plan.left_root, &plan.right_root])
                .all(|(source, root)| {
                    source.as_ref().is_none_or(|s| {
                        s.files
                            .iter()
                            .all(|rel| !cancel() && open_regular_nofollow(&root.join(rel)).is_ok())
                    })
                });
        }
        // A changed pair or an incomplete copy requires a new review before deletion.
        let blocked = deleting && (!checked || report.failed_count != 0 || report.conflict_count != 0);
        let retained = match item.action {
            SyncActionKind::DeleteLeft => preserved.contains(&fold::rel_key(&format!("left:{}", item.relative_path))),
            SyncActionKind::DeleteRight => preserved.contains(&fold::rel_key(&format!("right:{}", item.relative_path))),
            _ => false,
        };
        let outcome = if retained {
            Ok(SyncItemResult {
                relative_path: item.relative_path.clone(),
                action: item.action,
                status: SyncItemStatus::Skipped,
                bytes_copied: 0,
                sha256: None,
                saved_paths: Vec::new(),
                detail: Some("kept as the conflict copy".into()),
            })
        } else if blocked || checkpoint.completed.contains_key(&item.relative_path) {
            Err(FfError::InputChanged)
        } else {
            match recover_completed_item(plan, item, cancel) {
                Ok(Some(recovered)) => Ok(recovered),
                Ok(None) => execute_item(plan, item, receipt_path.as_deref(), cancel),
                Err(e) => Err(e),
            }
        };
        match outcome {
            Err(FfError::Cancelled) => {
                report.cancelled = true;
                report.remaining_count = plan.items.len().saturating_sub(idx);
                break;
            }
            Ok(result) => {
                let record_in_checkpoint = matches!(
                    result.status,
                    SyncItemStatus::Copied | SyncItemStatus::KeptBoth | SyncItemStatus::Deleted
                ) || (result.status == SyncItemStatus::ResumedAlreadyDone
                    && !checkpoint.completed.contains_key(&item.relative_path));
                match result.status {
                    SyncItemStatus::Copied => {
                        report.copied_count += 1;
                        report.bytes_copied = report.bytes_copied.saturating_add(result.bytes_copied);
                    }
                    SyncItemStatus::KeptBoth => {
                        report.kept_both_count += 1;
                        report.bytes_copied = report.bytes_copied.saturating_add(result.bytes_copied);
                    }
                    SyncItemStatus::Deleted => report.deleted_count += 1,
                    SyncItemStatus::ResumedAlreadyDone => report.resumed_from_checkpoint += 1,
                    SyncItemStatus::Skipped => report.skipped_count += 1,
                    SyncItemStatus::Conflict => report.conflict_count += 1,
                    SyncItemStatus::Failed => report.failed_count += 1,
                }

                if record_in_checkpoint {
                    checkpoint.completed.insert(
                        item.relative_path.clone(),
                        CompletedSyncEntry {
                            relative_path: item.relative_path.clone(),
                            action: item.action,
                            sha256: result.sha256.clone(),
                            bytes_copied: result.bytes_copied,
                            saved_paths: result.saved_paths.clone(),
                        },
                    );
                    if let Some(path) = checkpoint_path {
                        save_checkpoint(path, &checkpoint)?;
                    }
                }
                report.items.push(result);
            }
            Err(err) => {
                let is_conflict = matches!(err, FfError::InputChanged | FfError::DestinationExists);
                let status = if is_conflict {
                    report.conflict_count += 1;
                    SyncItemStatus::Conflict
                } else {
                    report.failed_count += 1;
                    SyncItemStatus::Failed
                };
                report.items.push(SyncItemResult {
                    relative_path: item.relative_path.clone(),
                    action: item.action,
                    status,
                    bytes_copied: 0,
                    sha256: None,
                    saved_paths: Vec::new(),
                    detail: Some(err.to_string()),
                });
            }
        }
    }

    Ok(report)
}

struct SyncPathKeys {
    left: HashMap<String, Vec<String>>,
    right: HashMap<String, Vec<String>>,
}

impl SyncPathKeys {
    fn from_entries(entries: &[FolderDiffEntry]) -> Self {
        let mut keys = Self {
            left: HashMap::new(),
            right: HashMap::new(),
        };
        for entry in entries {
            let key = fold::rel_key(&entry.relative_path);
            if entry.left_size.is_some() {
                keys.left
                    .entry(key.clone())
                    .or_default()
                    .push(entry.relative_path.clone());
            }
            if entry.right_size.is_some() {
                keys.right.entry(key).or_default().push(entry.relative_path.clone());
            }
        }
        keys
    }

    fn has_other(&self, side: Side, rel: &str) -> bool {
        let map = match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
        };
        map.get(&fold::rel_key(rel))
            .is_some_and(|paths| paths.iter().any(|path| path != rel))
    }
}

#[derive(Clone, Copy)]
struct DeleteSafety {
    left: Option<&'static str>,
    right: Option<&'static str>,
}

fn blocked_source(
    inaccessible: &[InaccessiblePath],
    skipped: &[crate::folder_diff::SkippedSymlink],
    side: Side,
    has_source: bool,
) -> Option<&'static str> {
    if inaccessible.iter().any(|p| p.side == side) {
        Some("the source folder could not be read completely")
    } else if !has_source {
        Some("the source folder has no visible, readable files after exclusions")
    } else if skipped.iter().any(|p| p.side == side) {
        Some("the source folder holds links that were not followed")
    } else {
        None
    }
}

fn build_plan_item(
    left_root: &Path,
    right_root: &Path,
    entry: &FolderDiffEntry,
    options: &SyncOptions,
    keys: &SyncPathKeys,
    warnings: &mut Vec<String>,
) -> Option<SyncPlanItem> {
    let has_left = entry.left_size.is_some();
    let has_right = entry.right_size.is_some();

    let left_identity = if has_left {
        match Identity::of(&left_root.join(&entry.relative_path)) {
            Ok(id) => Some(id),
            Err(e) => {
                warnings.push(format!("left: could not inspect {} ({e})", entry.relative_path));
                return None;
            }
        }
    } else {
        None
    };

    let right_identity = if has_right {
        match Identity::of(&right_root.join(&entry.relative_path)) {
            Ok(id) => Some(id),
            Err(e) => {
                warnings.push(format!("right: could not inspect {} ({e})", entry.relative_path));
                return None;
            }
        }
    } else {
        None
    };

    let left_size = entry.left_size.unwrap_or(0);
    let right_size = entry.right_size.unwrap_or(0);
    let baseline = options.baseline.get(&entry.relative_path);

    let mut decision = match (options.direction, has_left, has_right) {
        (SyncDirection::OneWayUpdate, true, false) => PlanDecision {
            action: SyncActionKind::CopyLeftToRight,
            reason: "new file on left".into(),
            bytes: left_size,
            requires_delete_confirmation: false,
        },
        (SyncDirection::OneWayUpdate, false, true) => {
            if !options.allow_deletes {
                PlanDecision {
                    action: SyncActionKind::Skip,
                    reason: "file only on right kept (deletions disabled)".into(),
                    bytes: 0,
                    requires_delete_confirmation: false,
                }
            } else if !options.confirm_deletes {
                PlanDecision {
                    action: SyncActionKind::Skip,
                    reason: "deletion on right requires explicit confirmation".into(),
                    bytes: 0,
                    requires_delete_confirmation: true,
                }
            } else {
                PlanDecision {
                    action: SyncActionKind::DeleteRight,
                    reason: "confirmed deletion of file removed from left".into(),
                    bytes: 0,
                    requires_delete_confirmation: false,
                }
            }
        }
        (SyncDirection::OneWayUpdate, true, true) => {
            let right_newer = is_strictly_newer(
                entry.right_modified_secs,
                entry.right_modified_nanos,
                entry.left_modified_secs,
                entry.left_modified_nanos,
            );
            match options.conflict_policy {
                SyncConflictPolicy::KeepBoth => PlanDecision {
                    action: SyncActionKind::KeepBoth,
                    reason: "preserve both versions with a conflict copy on right".into(),
                    bytes: left_size,
                    requires_delete_confirmation: false,
                },
                SyncConflictPolicy::Skip => PlanDecision {
                    action: SyncActionKind::Skip,
                    reason: "changed file skipped by conflict policy".into(),
                    bytes: 0,
                    requires_delete_confirmation: false,
                },
                SyncConflictPolicy::PreferRight => PlanDecision {
                    action: SyncActionKind::Skip,
                    reason: "kept right version by conflict policy".into(),
                    bytes: 0,
                    requires_delete_confirmation: false,
                },
                SyncConflictPolicy::Preview if right_newer => PlanDecision {
                    action: SyncActionKind::Conflict,
                    reason: "right file is newer than left; review before overwriting".into(),
                    bytes: 0,
                    requires_delete_confirmation: false,
                },
                SyncConflictPolicy::Preview | SyncConflictPolicy::PreferLeft => PlanDecision {
                    action: SyncActionKind::CopyLeftToRight,
                    reason: "update right file from left".into(),
                    bytes: left_size,
                    requires_delete_confirmation: false,
                },
            }
        }
        (SyncDirection::TwoWayReviewed, true, false) => {
            if let Some(base) = baseline {
                if side_changed_vs_baseline(
                    entry.left_size,
                    entry.left_modified_secs,
                    entry.left_modified_nanos,
                    entry.left_sha256.as_deref(),
                    base,
                ) {
                    resolve_modify_delete_conflict(options, true, left_size, "modified on left while deleted on right")
                } else if !options.allow_deletes {
                    PlanDecision {
                        action: SyncActionKind::Skip,
                        reason: "deleted on right; kept on left because deletions are disabled".into(),
                        bytes: 0,
                        requires_delete_confirmation: false,
                    }
                } else if !options.confirm_deletes {
                    PlanDecision {
                        action: SyncActionKind::Skip,
                        reason: "deletion on left requires explicit confirmation".into(),
                        bytes: 0,
                        requires_delete_confirmation: true,
                    }
                } else {
                    PlanDecision {
                        action: SyncActionKind::DeleteLeft,
                        reason: "confirmed deletion propagated from right".into(),
                        bytes: 0,
                        requires_delete_confirmation: false,
                    }
                }
            } else {
                PlanDecision {
                    action: SyncActionKind::CopyLeftToRight,
                    reason: "new file on left".into(),
                    bytes: left_size,
                    requires_delete_confirmation: false,
                }
            }
        }
        (SyncDirection::TwoWayReviewed, false, true) => {
            if let Some(base) = baseline {
                if side_changed_vs_baseline(
                    entry.right_size,
                    entry.right_modified_secs,
                    entry.right_modified_nanos,
                    entry.right_sha256.as_deref(),
                    base,
                ) {
                    resolve_modify_delete_conflict(
                        options,
                        false,
                        right_size,
                        "modified on right while deleted on left",
                    )
                } else if !options.allow_deletes {
                    PlanDecision {
                        action: SyncActionKind::Skip,
                        reason: "deleted on left; kept on right because deletions are disabled".into(),
                        bytes: 0,
                        requires_delete_confirmation: false,
                    }
                } else if !options.confirm_deletes {
                    PlanDecision {
                        action: SyncActionKind::Skip,
                        reason: "deletion on right requires explicit confirmation".into(),
                        bytes: 0,
                        requires_delete_confirmation: true,
                    }
                } else {
                    PlanDecision {
                        action: SyncActionKind::DeleteRight,
                        reason: "confirmed deletion propagated from left".into(),
                        bytes: 0,
                        requires_delete_confirmation: false,
                    }
                }
            } else {
                PlanDecision {
                    action: SyncActionKind::CopyRightToLeft,
                    reason: "new file on right".into(),
                    bytes: right_size,
                    requires_delete_confirmation: false,
                }
            }
        }
        (SyncDirection::TwoWayReviewed, true, true) => {
            if let Some(base) = baseline {
                let left_hash = entry.left_sha256.clone().or_else(|| {
                    (base.sha256.is_some() && entry.left_size == Some(base.size))
                        .then(|| crate::folder_diff::sha256_regular_file(&left_root.join(&entry.relative_path)).ok())
                        .flatten()
                });
                let right_hash = entry.right_sha256.clone().or_else(|| {
                    (base.sha256.is_some() && entry.right_size == Some(base.size))
                        .then(|| crate::folder_diff::sha256_regular_file(&right_root.join(&entry.relative_path)).ok())
                        .flatten()
                });
                let left_changed = side_changed_vs_baseline(
                    entry.left_size,
                    entry.left_modified_secs,
                    entry.left_modified_nanos,
                    left_hash.as_deref(),
                    base,
                );
                let right_changed = side_changed_vs_baseline(
                    entry.right_size,
                    entry.right_modified_secs,
                    entry.right_modified_nanos,
                    right_hash.as_deref(),
                    base,
                );
                match (left_changed, right_changed) {
                    (true, false) => PlanDecision {
                        action: SyncActionKind::CopyLeftToRight,
                        reason: "changed only on left since baseline".into(),
                        bytes: left_size,
                        requires_delete_confirmation: false,
                    },
                    (false, true) => PlanDecision {
                        action: SyncActionKind::CopyRightToLeft,
                        reason: "changed only on right since baseline".into(),
                        bytes: right_size,
                        requires_delete_confirmation: false,
                    },
                    _ => resolve_two_way_conflict(
                        options.conflict_policy,
                        left_size,
                        right_size,
                        "changed on both sides since baseline",
                    ),
                }
            } else {
                resolve_two_way_conflict(
                    options.conflict_policy,
                    left_size,
                    right_size,
                    "both sides contain different versions without a shared baseline",
                )
            }
        }
        (_, false, false) => return None,
    };

    let name_conflict = match decision.action {
        SyncActionKind::CopyLeftToRight | SyncActionKind::KeepBoth => {
            keys.has_other(Side::Right, &entry.relative_path) || keys.has_other(Side::Left, &entry.relative_path)
        }
        SyncActionKind::CopyRightToLeft => {
            keys.has_other(Side::Left, &entry.relative_path) || keys.has_other(Side::Right, &entry.relative_path)
        }
        SyncActionKind::DeleteRight => keys.has_other(Side::Left, &entry.relative_path),
        SyncActionKind::DeleteLeft => keys.has_other(Side::Right, &entry.relative_path),
        SyncActionKind::Conflict | SyncActionKind::Skip => false,
    };
    if name_conflict && !matches!(decision.action, SyncActionKind::Conflict | SyncActionKind::Skip) {
        let reason = "another file has a name that differs only by letter case or Unicode form".to_owned();
        if warnings.len() < 1000 {
            warnings.push(format!("{}: {}", entry.relative_path, reason));
        }
        decision = PlanDecision {
            action: SyncActionKind::Skip,
            reason,
            bytes: 0,
            requires_delete_confirmation: false,
        };
    }

    let conflict_copy_path = if decision.action == SyncActionKind::KeepBoth {
        Some(conflict_copy_rel_path(&entry.relative_path, 1))
    } else {
        None
    };

    Some(SyncPlanItem {
        relative_path: entry.relative_path.clone(),
        action: decision.action,
        reason: decision.reason,
        bytes_to_transfer: decision.bytes,
        left_identity,
        right_identity,
        left_sha256: entry.left_sha256.clone(),
        right_sha256: entry.right_sha256.clone(),
        requires_delete_confirmation: decision.requires_delete_confirmation,
        conflict_copy_path,
    })
}

struct PlanDecision {
    action: SyncActionKind,
    reason: String,
    bytes: u64,
    requires_delete_confirmation: bool,
}

fn resolve_modify_delete_conflict(
    options: &SyncOptions,
    exists_on_left: bool,
    existing_size: u64,
    why: &str,
) -> PlanDecision {
    let restore_action = if exists_on_left {
        SyncActionKind::CopyLeftToRight
    } else {
        SyncActionKind::CopyRightToLeft
    };
    let delete_action = if exists_on_left {
        SyncActionKind::DeleteLeft
    } else {
        SyncActionKind::DeleteRight
    };
    match options.conflict_policy {
        SyncConflictPolicy::Preview => PlanDecision {
            action: SyncActionKind::Conflict,
            reason: why.into(),
            bytes: 0,
            requires_delete_confirmation: false,
        },
        SyncConflictPolicy::KeepBoth => PlanDecision {
            action: restore_action,
            reason: format!("{why}; preserving modified file on both sides"),
            bytes: existing_size,
            requires_delete_confirmation: false,
        },
        SyncConflictPolicy::PreferLeft if exists_on_left => PlanDecision {
            action: restore_action,
            reason: format!("{why}; left version chosen"),
            bytes: existing_size,
            requires_delete_confirmation: false,
        },
        SyncConflictPolicy::PreferRight if !exists_on_left => PlanDecision {
            action: restore_action,
            reason: format!("{why}; right version chosen"),
            bytes: existing_size,
            requires_delete_confirmation: false,
        },
        SyncConflictPolicy::PreferLeft | SyncConflictPolicy::PreferRight => {
            if !options.allow_deletes {
                PlanDecision {
                    action: SyncActionKind::Skip,
                    reason: format!("{why}; kept modified file because deletions are disabled"),
                    bytes: 0,
                    requires_delete_confirmation: false,
                }
            } else if !options.confirm_deletes {
                PlanDecision {
                    action: SyncActionKind::Skip,
                    reason: format!("{why}; deletion requires explicit confirmation"),
                    bytes: 0,
                    requires_delete_confirmation: true,
                }
            } else {
                PlanDecision {
                    action: delete_action,
                    reason: format!("{why}; confirmed deletion chosen"),
                    bytes: 0,
                    requires_delete_confirmation: false,
                }
            }
        }
        SyncConflictPolicy::Skip => PlanDecision {
            action: SyncActionKind::Skip,
            reason: format!("{why}; skipped"),
            bytes: 0,
            requires_delete_confirmation: false,
        },
    }
}

fn resolve_two_way_conflict(policy: SyncConflictPolicy, left_size: u64, right_size: u64, why: &str) -> PlanDecision {
    match policy {
        SyncConflictPolicy::Preview => PlanDecision {
            action: SyncActionKind::Conflict,
            reason: why.into(),
            bytes: 0,
            requires_delete_confirmation: false,
        },
        SyncConflictPolicy::KeepBoth => PlanDecision {
            action: SyncActionKind::KeepBoth,
            reason: format!("{why}; both versions will be preserved"),
            bytes: left_size.saturating_add(right_size),
            requires_delete_confirmation: false,
        },
        SyncConflictPolicy::PreferLeft => PlanDecision {
            action: SyncActionKind::CopyLeftToRight,
            reason: format!("{why}; left version chosen"),
            bytes: left_size,
            requires_delete_confirmation: false,
        },
        SyncConflictPolicy::PreferRight => PlanDecision {
            action: SyncActionKind::CopyRightToLeft,
            reason: format!("{why}; right version chosen"),
            bytes: right_size,
            requires_delete_confirmation: false,
        },
        SyncConflictPolicy::Skip => PlanDecision {
            action: SyncActionKind::Skip,
            reason: format!("{why}; skipped"),
            bytes: 0,
            requires_delete_confirmation: false,
        },
    }
}

fn side_changed_vs_baseline(
    size: Option<u64>,
    modified_secs: Option<i64>,
    modified_nanos: Option<u32>,
    sha256: Option<&str>,
    base: &SyncBaselineEntry,
) -> bool {
    if size != Some(base.size) {
        return true;
    }
    if let (Some(curr), Some(prev)) = (sha256, base.sha256.as_deref()) {
        return curr != prev;
    }
    if let (Some(cs), Some(bs)) = (modified_secs, base.modified_secs) {
        return (cs, modified_nanos) != (bs, base.modified_nanos);
    }
    true
}

fn is_strictly_newer(a_secs: Option<i64>, a_nanos: Option<u32>, b_secs: Option<i64>, b_nanos: Option<u32>) -> bool {
    match (a_secs, b_secs) {
        (Some(as_), Some(bs)) => (as_, a_nanos.unwrap_or(0)) > (bs, b_nanos.unwrap_or(0)),
        _ => false,
    }
}

// Some volumes can identify the drive but have no file numbers.
fn stage_key(identity: &Identity) -> Option<(u64, u64)> {
    identity.file_key().filter(|key| key.1 != 0)
}

/// Only remove the exact file we created, even if its name was reused during a copy.
struct SyncStage {
    path: PathBuf,
    file: File,
}
impl SyncStage {
    fn create(path: PathBuf) -> Result<Self> {
        let file = File::create_new(&path)?;
        Ok(Self { path, file })
    }
}
impl Drop for SyncStage {
    fn drop(&mut self) {
        if let Ok(identity) = Identity::of_file(&self.file) {
            if stage_key(&identity).is_some()
                && self.path.symlink_metadata().is_ok_and(|m| m.is_file())
                && identity.check(&self.path).is_ok()
            {
                let _ = fs::remove_file(&self.path);
            }
        }
    }
}

/// Keep the receipt beside the private checkpoint, never among the user's files.
/// Its lock distinguishes an interrupted copy from a concurrent one.
#[derive(Serialize, Deserialize)]
struct StageReceipt {
    plan: String,
    to_left: bool,
    relative: String,
    name: String,
    key: (u64, u64),
}

impl StageReceipt {
    fn save(&self, path: &Path) -> Result<SyncStage> {
        let mut receipt = SyncStage::create(path.to_owned())?;
        receipt.file.try_lock().map_err(|_| FfError::InputChanged)?;
        serde_json::to_writer(&mut receipt.file, self).map_err(|_| FfError::invalid("sync receipt"))?;
        Ok(receipt)
    }
}

fn recover_stage(plan: &SyncPlan, roots: &(Root, Root), path: &Path, cancel: &dyn Fn() -> bool) -> Result<()> {
    let file = open_regular_nofollow(path)?;
    file.try_lock().map_err(|_| FfError::InputChanged)?;
    let record: StageReceipt =
        serde_json::from_reader((&file).take(64 * 1024)).map_err(|_| FfError::invalid("sync receipt"))?;
    if record.plan != plan.plan_id
        || !record
            .name
            .strip_prefix('.')
            .and_then(|s| s.strip_suffix(".tmp"))
            .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(FfError::InputChanged);
    }
    let item = plan
        .items
        .iter()
        .find(|i| i.relative_path == record.relative)
        .ok_or(FfError::InputChanged)?;
    let (src, dst, expected) = match (item.action, record.to_left) {
        (SyncActionKind::CopyRightToLeft | SyncActionKind::KeepBoth, true) => {
            (&roots.1, &roots.0, item.right_identity.as_ref())
        }
        (SyncActionKind::CopyLeftToRight | SyncActionKind::KeepBoth, false) => {
            (&roots.0, &roots.1, item.left_identity.as_ref())
        }
        _ => return Err(FfError::InputChanged),
    };
    let rel = validate_relative_path(&record.relative)?;
    let staged = rel.with_file_name(record.name);
    if staged == rel {
        return Err(FfError::InputChanged);
    }
    let expected = expected.ok_or(FfError::InputChanged)?;
    check_copy(src, &rel, expected)?;
    let mut input = open_regular_nofollow(&src.path.join(&rel))?;
    let mut partial = open_regular_nofollow(&dst.path.join(&staged))?;
    let identity = Identity::of_file(&partial)?;
    if stage_key(&identity) != Some(record.key) || identity.len > expected.len || identity.same_file(expected) {
        return Err(FfError::InputChanged);
    }
    check_copy(dst, &staged, &identity)?;
    // A changed file or a reused file number is not evidence that these bytes belong to us.
    let mut original = vec![0; COPY_BUF_SIZE];
    let mut copy = vec![0; COPY_BUF_SIZE];
    let mut left = identity.len;
    while left > 0 {
        if cancel() {
            return Err(FfError::Cancelled);
        }
        let n = left.min(COPY_BUF_SIZE as u64) as usize;
        input.read_exact(&mut original[..n])?;
        partial.read_exact(&mut copy[..n])?;
        if original[..n] != copy[..n] {
            return Err(FfError::InputChanged);
        }
        left -= n as u64;
    }
    check_copy(dst, &staged, &identity)?;
    safe_delete(&dst.path, &staged, Some(&identity))?;
    let _receipt = SyncStage {
        path: path.to_owned(),
        file,
    };
    Ok(())
}

fn recover_completed_item(
    plan: &SyncPlan,
    item: &SyncPlanItem,
    cancel: &dyn Fn() -> bool,
) -> Result<Option<SyncItemResult>> {
    let rel = validate_relative_path(&item.relative_path)?;
    let (src_root, dst_root, expected_src, expected_dst) = match item.action {
        SyncActionKind::CopyLeftToRight => (
            &plan.left_root,
            &plan.right_root,
            item.left_identity.as_ref(),
            item.right_identity.as_ref(),
        ),
        SyncActionKind::CopyRightToLeft => (
            &plan.right_root,
            &plan.left_root,
            item.right_identity.as_ref(),
            item.left_identity.as_ref(),
        ),
        _ => return Ok(None),
    };
    let src = src_root.join(&rel);
    let Ok(current_src) = Identity::of(&src) else {
        return Ok(None);
    };
    if expected_src.is_some_and(|expected| expected != &current_src) {
        return Ok(None);
    }
    let (digest, len) = match hash_file_cancellable(&src, current_src.len, cancel) {
        Ok(value) => value,
        Err(FfError::Cancelled) => return Err(FfError::Cancelled),
        Err(_) => return Ok(None),
    };
    if len != current_src.len || Identity::of(&src).ok().as_ref() != Some(&current_src) {
        return Ok(None);
    }
    let dst = dst_root.join(&rel);
    let Ok(meta) = fs::symlink_metadata(&dst) else {
        return Ok(None);
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Ok(None);
    }
    let Ok(dst_id) = Identity::of(&dst) else {
        return Ok(None);
    };
    if expected_dst.is_some_and(|expected| expected == &dst_id) {
        return Ok(None);
    }
    if dst_id.len != len || dst_id.same_file(&current_src) {
        return Ok(None);
    }
    let Ok((dst_digest, dst_len)) = hash_file_cancellable(&dst, dst_id.len, cancel) else {
        return Ok(None);
    };
    if dst_len != len || dst_digest != digest || Identity::of(&dst).ok().as_ref() != Some(&dst_id) {
        return Ok(None);
    }
    Ok(Some(SyncItemResult {
        relative_path: item.relative_path.clone(),
        action: item.action,
        status: SyncItemStatus::ResumedAlreadyDone,
        bytes_copied: 0,
        sha256: Some(hex_digest(&digest)),
        saved_paths: vec![item.relative_path.clone()],
        detail: Some("completed copy found after an interrupted run".into()),
    }))
}

fn source_digest_checked(path: &Path, expected: Option<&Identity>, cancel: &dyn Fn() -> bool) -> Result<(String, u64)> {
    let current = Identity::of(path)?;
    if expected.is_some_and(|value| value != &current) {
        return Err(FfError::InputChanged);
    }
    let (digest, len) = hash_file_cancellable(path, current.len, cancel)?;
    if len != current.len || Identity::of(path)? != current {
        return Err(FfError::InputChanged);
    }
    Ok((hex_digest(&digest), current.len))
}

fn find_conflict_copy(
    root: &Path,
    rel: &Path,
    expected_sha: &str,
    len: u64,
    cancel: &dyn Fn() -> bool,
) -> Result<Option<String>> {
    let parent = rel.parent().unwrap_or_else(|| Path::new(""));
    let dir = root.join(parent);
    let Some(base) = rel.file_name().and_then(|name| name.to_str()) else {
        return Ok(None);
    };
    for attempt in 1..=1000 {
        let candidate = conflict_copy_name(base, attempt);
        let path = dir.join(&candidate);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
                if meta.len() == len {
                    match hash_file_cancellable(&path, meta.len(), cancel) {
                        Ok((digest, size)) if size == len && hex_digest(&digest) == expected_sha => {
                            return Ok(Some(shown_rel(&parent.join(&candidate))));
                        }
                        Ok(_) => {}
                        Err(FfError::Cancelled) => return Err(FfError::Cancelled),
                        Err(_) => {}
                    }
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    Ok(None)
}

fn execute_item(
    plan: &SyncPlan,
    item: &SyncPlanItem,
    receipt: Option<&Path>,
    cancel: &dyn Fn() -> bool,
) -> Result<SyncItemResult> {
    let rel = validate_relative_path(&item.relative_path)?;

    match item.action {
        SyncActionKind::Skip => Ok(SyncItemResult {
            relative_path: item.relative_path.clone(),
            action: item.action,
            status: SyncItemStatus::Skipped,
            bytes_copied: 0,
            sha256: None,
            saved_paths: Vec::new(),
            detail: Some(item.reason.clone()),
        }),
        SyncActionKind::Conflict => Ok(SyncItemResult {
            relative_path: item.relative_path.clone(),
            action: item.action,
            status: SyncItemStatus::Conflict,
            bytes_copied: 0,
            sha256: None,
            saved_paths: Vec::new(),
            detail: Some(item.reason.clone()),
        }),
        SyncActionKind::CopyLeftToRight => {
            let src = plan.left_root.join(&rel);
            let copy = verified_copy(
                plan,
                receipt,
                &CopySpec {
                    src: &src,
                    expected_src: item.left_identity.as_ref(),
                    dst_root: &plan.right_root,
                    dst_rel: &rel,
                    expected_dst: item.right_identity.as_ref(),
                    mode: CopyMode::ReplaceIfExpected,
                },
                cancel,
            )?;
            Ok(SyncItemResult {
                relative_path: item.relative_path.clone(),
                action: item.action,
                status: SyncItemStatus::Copied,
                bytes_copied: copy.bytes,
                sha256: Some(copy.sha256),
                saved_paths: vec![copy.saved_rel],
                detail: None,
            })
        }
        SyncActionKind::CopyRightToLeft => {
            let src = plan.right_root.join(&rel);
            let copy = verified_copy(
                plan,
                receipt,
                &CopySpec {
                    src: &src,
                    expected_src: item.right_identity.as_ref(),
                    dst_root: &plan.left_root,
                    dst_rel: &rel,
                    expected_dst: item.left_identity.as_ref(),
                    mode: CopyMode::ReplaceIfExpected,
                },
                cancel,
            )?;
            Ok(SyncItemResult {
                relative_path: item.relative_path.clone(),
                action: item.action,
                status: SyncItemStatus::Copied,
                bytes_copied: copy.bytes,
                sha256: Some(copy.sha256),
                saved_paths: vec![copy.saved_rel],
                detail: None,
            })
        }
        SyncActionKind::KeepBoth => execute_keep_both(plan, item, &rel, receipt, cancel),
        SyncActionKind::DeleteLeft => {
            if !plan.deletes_confirmed || plan.delete_confirmation_required || item.requires_delete_confirmation {
                return Ok(SyncItemResult {
                    relative_path: item.relative_path.clone(),
                    action: item.action,
                    status: SyncItemStatus::Skipped,
                    bytes_copied: 0,
                    sha256: None,
                    saved_paths: Vec::new(),
                    detail: Some("deletion blocked: explicit confirmation is required".into()),
                });
            }
            let (source, identity) = &plan.source_checks[1].as_ref().ok_or(FfError::InputChanged)?.anchor;
            identity.check(&plan.right_root.join(source))?;
            let _guard = open_regular_nofollow(&plan.right_root.join(source)).map_err(|_| FfError::InputChanged)?;
            require_absent(&plan.right_root, &rel)?;
            safe_delete(&plan.left_root, &rel, item.left_identity.as_ref())?;
            Ok(SyncItemResult {
                relative_path: item.relative_path.clone(),
                action: item.action,
                status: SyncItemStatus::Deleted,
                bytes_copied: 0,
                sha256: None,
                saved_paths: Vec::new(),
                detail: None,
            })
        }
        SyncActionKind::DeleteRight => {
            if !plan.deletes_confirmed || plan.delete_confirmation_required || item.requires_delete_confirmation {
                return Ok(SyncItemResult {
                    relative_path: item.relative_path.clone(),
                    action: item.action,
                    status: SyncItemStatus::Skipped,
                    bytes_copied: 0,
                    sha256: None,
                    saved_paths: Vec::new(),
                    detail: Some("deletion blocked: explicit confirmation is required".into()),
                });
            }
            let (source, identity) = &plan.source_checks[0].as_ref().ok_or(FfError::InputChanged)?.anchor;
            identity.check(&plan.left_root.join(source))?;
            let _guard = open_regular_nofollow(&plan.left_root.join(source)).map_err(|_| FfError::InputChanged)?;
            require_absent(&plan.left_root, &rel)?;
            safe_delete(&plan.right_root, &rel, item.right_identity.as_ref())?;
            Ok(SyncItemResult {
                relative_path: item.relative_path.clone(),
                action: item.action,
                status: SyncItemStatus::Deleted,
                bytes_copied: 0,
                sha256: None,
                saved_paths: Vec::new(),
                detail: None,
            })
        }
    }
}

fn execute_keep_both(
    plan: &SyncPlan,
    item: &SyncPlanItem,
    rel: &Path,
    receipt: Option<&Path>,
    cancel: &dyn Fn() -> bool,
) -> Result<SyncItemResult> {
    let mut saved_paths = Vec::new();
    let mut total_bytes = 0u64;
    let mut last_sha = None;
    let mut needed = 0usize;
    let mut reused = 0usize;
    let mut copied = 0usize;

    if let Some(expected) = item.left_identity.as_ref() {
        needed += 1;
        let src_left = plan.left_root.join(rel);
        let (sha, len) = source_digest_checked(&src_left, Some(expected), cancel)?;
        last_sha = Some(sha.clone());
        if let Some(saved_rel) = find_conflict_copy(&plan.right_root, rel, &sha, len, cancel)? {
            reused += 1;
            saved_paths.push(format!("right:{saved_rel}"));
        } else {
            let copy = verified_copy(
                plan,
                receipt,
                &CopySpec {
                    src: &src_left,
                    expected_src: item.left_identity.as_ref(),
                    dst_root: &plan.right_root,
                    dst_rel: rel,
                    expected_dst: None,
                    mode: CopyMode::ConflictCopy,
                },
                cancel,
            )?;
            copied += 1;
            total_bytes = total_bytes.saturating_add(copy.bytes);
            last_sha = Some(copy.sha256);
            saved_paths.push(format!("right:{}", copy.saved_rel));
        }
    }

    if plan.direction == SyncDirection::TwoWayReviewed && item.right_identity.is_some() {
        needed += 1;
        let src_right = plan.right_root.join(rel);
        let (sha, len) = source_digest_checked(&src_right, item.right_identity.as_ref(), cancel)?;
        last_sha = Some(sha.clone());
        if let Some(saved_rel) = find_conflict_copy(&plan.left_root, rel, &sha, len, cancel)? {
            reused += 1;
            saved_paths.push(format!("left:{saved_rel}"));
        } else {
            let copy = verified_copy(
                plan,
                receipt,
                &CopySpec {
                    src: &src_right,
                    expected_src: item.right_identity.as_ref(),
                    dst_root: &plan.left_root,
                    dst_rel: rel,
                    expected_dst: None,
                    mode: CopyMode::ConflictCopy,
                },
                cancel,
            )?;
            copied += 1;
            total_bytes = total_bytes.saturating_add(copy.bytes);
            last_sha = Some(copy.sha256);
            saved_paths.push(format!("left:{}", copy.saved_rel));
        }
    }

    let all_reused = needed > 0 && reused == needed && copied == 0;
    Ok(SyncItemResult {
        relative_path: item.relative_path.clone(),
        action: item.action,
        status: if all_reused {
            SyncItemStatus::ResumedAlreadyDone
        } else {
            SyncItemStatus::KeptBoth
        },
        bytes_copied: total_bytes,
        sha256: last_sha,
        saved_paths,
        detail: Some("both versions preserved without overwriting originals".into()),
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CopyMode {
    ReplaceIfExpected,
    ConflictCopy,
}

struct CopySpec<'a> {
    src: &'a Path,
    expected_src: Option<&'a Identity>,
    dst_root: &'a Path,
    dst_rel: &'a Path,
    expected_dst: Option<&'a Identity>,
    mode: CopyMode,
}

struct CopyOutcome {
    saved_rel: String,
    bytes: u64,
    sha256: String,
}

fn verified_copy(
    plan: &SyncPlan,
    receipt: Option<&Path>,
    spec: &CopySpec<'_>,
    cancel: &dyn Fn() -> bool,
) -> Result<CopyOutcome> {
    if cancel() {
        return Err(FfError::Cancelled);
    }

    let root = Root::new(spec.dst_root)?;
    let mut src_file = open_regular_nofollow(spec.src)?;
    let src_id = Identity::of_file(&src_file)?;
    if spec.expected_src.is_some_and(|expected| expected != &src_id) {
        return Err(FfError::InputChanged);
    }

    let parent_rel = spec.dst_rel.parent().unwrap_or_else(|| Path::new(""));
    let base_name = spec
        .dst_rel
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| FfError::invalid("file name cannot be represented"))?;

    let dst_dir = ensure_safe_dir(spec.dst_root, parent_rel)?;

    if spec.mode == CopyMode::ReplaceIfExpected {
        let target = dst_dir.join(base_name);
        match fs::symlink_metadata(&target) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_file() {
                    return Err(FfError::invalid("only a regular file can be updated"));
                }
                let current_dst = Identity::of(&target)?;
                if current_dst.same_file(&src_id) {
                    return Err(FfError::invalid("source and destination refer to the same file"));
                }
                match spec.expected_dst {
                    Some(expected) if &current_dst == expected => {}
                    Some(_) => return Err(FfError::InputChanged),
                    None => return Err(FfError::DestinationExists),
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }

    disk::room(&dst_dir, src_id.len, false)?;

    let name = staged_name();
    let mut staged = SyncStage::create(dst_dir.join(&name))?;
    let out = &mut staged.file;
    let _record = receipt.and_then(|path| {
        let record = StageReceipt {
            plan: plan.plan_id.clone(),
            to_left: spec.dst_root == plan.left_root,
            relative: shown_rel(spec.dst_rel),
            name,
            key: stage_key(&Identity::of_file(out).ok()?)?,
        };
        record.save(path).ok()
    });
    let mut hasher = Sha256::new();
    let mut written = 0u64;
    let mut buf = vec![0u8; COPY_BUF_SIZE];

    loop {
        if cancel() {
            return Err(FfError::Cancelled);
        }
        let n = src_file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        written = written.saturating_add(n as u64);
        if written > src_id.len {
            return Err(FfError::InputChanged);
        }
        out.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
    }

    let expected_digest: [u8; 32] = hasher.finalize().into();
    if written != src_id.len || Identity::of_file(&src_file)? != src_id || Identity::of(spec.src)? != src_id {
        return Err(FfError::InputChanged);
    }

    preserve_metadata(&src_file, out, &src_id);
    out.sync_all()?;
    let staged_identity = Identity::of_file(out)?;

    let (readback_digest, readback_len) = hash_file_cancellable(&staged.path, src_id.len, cancel)?;
    if readback_digest != expected_digest || readback_len != src_id.len {
        return Err(FfError::verify("copied bytes read back differ from source"));
    }

    check_copy(
        &root,
        &parent_rel.join(staged.path.file_name().ok_or(FfError::InputChanged)?),
        &staged_identity,
    )?;
    src_id.check(spec.src)?;
    if let Some(expected) = spec.expected_dst {
        expected.check(&dst_dir.join(base_name))?;
    }
    let saved_path = match spec.mode {
        CopyMode::ReplaceIfExpected => {
            let conflict = if spec.expected_dst.is_some() {
                Conflict::Replace
            } else {
                Conflict::Ask
            };
            match place(&staged.path, &dst_dir, base_name, conflict)? {
                Outcome::Saved(p) => p,
                Outcome::Skipped => return Err(FfError::DestinationExists),
            }
        }
        CopyMode::ConflictCopy => place_conflict_copy(&staged.path, &dst_dir, base_name)?,
    };

    let saved_name = saved_path
        .file_name()
        .ok_or_else(|| FfError::verify("saved copy has no file name"))?;
    let saved_rel = shown_rel(&parent_rel.join(saved_name));

    Ok(CopyOutcome {
        saved_rel,
        bytes: src_id.len,
        sha256: hex_digest(&expected_digest),
    })
}

fn place_conflict_copy(staged: &Path, dst_dir: &Path, original_name: &str) -> Result<PathBuf> {
    for attempt in 1..=MAX_CONFLICT_COPY_ATTEMPTS {
        let candidate = conflict_copy_name(original_name, attempt);
        match place(staged, dst_dir, &candidate, Conflict::Ask) {
            Ok(Outcome::Saved(path)) => return Ok(path),
            Ok(Outcome::Skipped) | Err(FfError::DestinationExists) => continue,
            Err(e) => return Err(e),
        }
    }
    Err(FfError::DestinationExists)
}

fn conflict_copy_name(file_name: &str, attempt: usize) -> String {
    let s = stem(file_name);
    let e = ext(file_name);
    let suffix = if attempt <= 1 {
        " (conflict copy)".to_owned()
    } else {
        format!(" (conflict copy {attempt})")
    };
    if e.is_empty() {
        format!("{s}{suffix}")
    } else {
        format!("{s}{suffix}.{e}")
    }
}

fn conflict_copy_rel_path(relative_path: &str, attempt: usize) -> String {
    match relative_path.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/{}", conflict_copy_name(file, attempt)),
        None => conflict_copy_name(relative_path, attempt),
    }
}

/// Only a missing component proves absence. A link or unreadable path needs a new review.
fn require_absent(root: &Path, rel: &Path) -> Result<()> {
    let mut path = root.to_path_buf();
    for part in rel.components() {
        let Component::Normal(name) = part else {
            return Err(FfError::InputChanged);
        };
        path.push(name);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Ok(meta) if meta.is_dir() => {}
            _ => return Err(FfError::InputChanged),
        }
    }
    Err(FfError::InputChanged)
}

fn safe_delete(root: &Path, rel: &Path, expected: Option<&Identity>) -> Result<()> {
    let target = root.join(rel);
    let meta = match fs::symlink_metadata(&target) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            sync_dir(target.parent().unwrap_or(root));
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(FfError::invalid("only a regular file can be deleted"));
    }
    if let Some(exp) = expected {
        exp.check(&target)?;
    }
    fs::remove_file(&target)?;
    sync_dir(target.parent().unwrap_or(root));
    Ok(())
}

fn hash_file_cancellable(path: &Path, expected_len: u64, cancel: &dyn Fn() -> bool) -> Result<([u8; 32], u64)> {
    let mut file = open_regular_nofollow(path)?;
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buf = vec![0u8; COPY_BUF_SIZE];
    loop {
        if cancel() {
            return Err(FfError::Cancelled);
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok((hasher.finalize().into(), total));
        }
        total = total.saturating_add(n as u64);
        if total > expected_len {
            return Err(FfError::verify("staged file grew unexpectedly during verification"));
        }
        hasher.update(&buf[..n]);
    }
}

fn ensure_safe_dir(root: &Path, rel: &Path) -> Result<PathBuf> {
    let mut current = root.to_path_buf();
    for component in rel.components() {
        let Component::Normal(part) = component else {
            return Err(FfError::invalid("sync path cannot leave its root folder"));
        };
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(FfError::invalid("a symbolic link stands in the destination path"));
            }
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => {
                return Err(FfError::invalid(
                    "a file already exists where a destination folder is needed",
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current)?;
                sync_dir(current.parent().unwrap_or(root));
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(current)
}

fn validate_relative_path(rel: &str) -> Result<PathBuf> {
    if rel.is_empty() {
        return Err(FfError::invalid("relative sync path cannot be empty"));
    }
    let mut out = PathBuf::new();
    for part in rel.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains('\\') || part.contains('\0') {
            return Err(FfError::invalid("relative sync path contains an unsafe component"));
        }
        out.push(part);
    }
    Ok(out)
}

/// Feeds JSON to the digest piece by piece, so that a long plan is not held in memory twice.
struct PlanDigest(Sha256);

impl Write for PlanDigest {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Bind a preview to the selected folders and observed files, including their identities.
fn compute_plan_id(
    roots: &(Root, Root),
    direction: SyncDirection,
    items: &[SyncPlanItem],
    sources: &[Option<MirrorSource>; 2],
) -> Result<String> {
    let mut hasher = PlanDigest(Sha256::new());
    serde_json::to_writer(&mut hasher, &(roots, direction, items)).map_err(|_| FfError::invalid("sync plan"))?;
    if sources.iter().any(Option::is_some) {
        serde_json::to_writer(&mut hasher, sources).map_err(|_| FfError::invalid("sync plan"))?;
    }
    Ok(hex_digest(&hasher.0.finalize().into()))
}

fn load_checkpoint(path: &Path, plan: &SyncPlan) -> Result<SyncCheckpoint> {
    let bytes = fs::read(path)?;
    let checkpoint: SyncCheckpoint = serde_json::from_slice(&bytes)
        .map_err(|_| FfError::damaged("sync checkpoint file is damaged or unreadable"))?;
    if checkpoint.plan_id != plan.plan_id
        || checkpoint.left_root != plan.left_root
        || checkpoint.right_root != plan.right_root
    {
        return Err(FfError::invalid("checkpoint belongs to a different sync preview"));
    }
    Ok(checkpoint)
}

fn save_checkpoint(path: &Path, checkpoint: &SyncCheckpoint) -> Result<()> {
    let bytes =
        serde_json::to_vec_pretty(checkpoint).map_err(|_| FfError::invalid("could not serialise sync checkpoint"))?;
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    fs::create_dir_all(dir)?;
    let temp = dir.join(staged_name());
    let mut file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
    let staged = Staged(temp);
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&staged.0, path)?;
    sync_dir(dir);
    Ok(())
}

fn checkpoint_entry_still_present(
    roots: &(Root, Root),
    item: &SyncPlanItem,
    done: &CompletedSyncEntry,
    cancel: &dyn Fn() -> bool,
) -> bool {
    if done.relative_path != item.relative_path {
        return false;
    }
    let Ok(rel) = validate_relative_path(&item.relative_path) else {
        return false;
    };
    let (left, right) = roots;
    let absent =
        |root: &Root| fs::symlink_metadata(root.path.join(&rel)).is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
    let valid = |root: &Root, name: &Path, digest: Option<&str>| {
        digest.is_some_and(|sha| {
            verify_saved(root, name, sha, &mut |_| {
                if cancel() {
                    Err(FfError::Cancelled)
                } else {
                    Ok(())
                }
            })
            .is_ok()
        })
    };
    match done.action {
        SyncActionKind::CopyLeftToRight | SyncActionKind::CopyRightToLeft => {
            valid(left, &rel, done.sha256.as_deref()) && valid(right, &rel, done.sha256.as_deref())
        }
        SyncActionKind::DeleteLeft => absent(left),
        SyncActionKind::DeleteRight => absent(right),
        SyncActionKind::KeepBoth => {
            !done.saved_paths.is_empty()
                && done.saved_paths.iter().all(|entry| {
                    let Some((side, path)) = entry.split_once(':') else {
                        return false;
                    };
                    let Ok(saved) = validate_relative_path(path) else {
                        return false;
                    };
                    let (src, dst, identity) = match side {
                        "right" => (left, right, item.left_identity.as_ref()),
                        "left" => (right, left, item.right_identity.as_ref()),
                        _ => return false,
                    };
                    let Some(identity) = identity else { return false };
                    let source = src.path.join(&rel);
                    identity.check(&source).is_ok()
                        && hash_file_cancellable(&source, identity.len, cancel).is_ok_and(|(digest, size)| {
                            size == identity.len
                                && identity.check(&source).is_ok()
                                && valid(dst, &saved, Some(&hex_digest(&digest)))
                        })
                })
        }
        SyncActionKind::Conflict | SyncActionKind::Skip => false,
    }
}

fn preserve_metadata(_from: &File, to: &File, id: &Identity) {
    #[cfg(unix)]
    if let Ok(meta) = _from.metadata() {
        use std::os::unix::fs::PermissionsExt;
        let _ = to.set_permissions(fs::Permissions::from_mode(meta.permissions().mode() & 0o777));
    }
    if let Some(modified) = id.modified() {
        let _ = to.set_times(fs::FileTimes::new().set_modified(modified));
    }
}

fn sync_dir(_dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = File::open(_dir) {
        let _ = d.sync_all();
    }
}

#[cfg(test)]
mod tests;
