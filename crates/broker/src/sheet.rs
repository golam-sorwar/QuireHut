//! Keep one worker per open workbook. A new request includes the full view
//! description so the usual viewer retry can reopen a stopped worker.
pub(crate) mod draft;
pub(crate) mod kept;
pub(crate) mod pictures;
use crate::{
    store::{Allowed, FileRef},
    Broker,
};
use ff_core::{FfError, Result};
use ff_jobs::Viewer;
use std::{path::Path, sync::Arc};

fn workbook_factor(path: &Path) -> Option<u64> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "csv" | "tsv" => Some(5),
        "xlsx" | "xlsm" | "ods" => Some(16),
        _ => None,
    }
}

pub(crate) fn validate_job(kind: &str, grant: Option<&Allowed>) -> Result<()> {
    match (kind, grant) {
        ("table.shape", None) => Ok(()),
        ("table.shape", Some(Allowed::File(path)))
            if path.extension().is_some_and(|s| s.eq_ignore_ascii_case("csv")) =>
        {
            Ok(())
        }
        ("table.export", Some(Allowed::File(path)))
            if path.extension().and_then(|v| v.to_str()).is_some_and(|ext| {
                ["csv", "xlsx", "json", "md", "html", "sql", "pdf"]
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e))
            }) =>
        {
            Ok(())
        }
        ("table.xlsx" | "table.chart", Some(Allowed::File(path)))
            if path.extension().is_some_and(|s| s.eq_ignore_ascii_case("xlsx")) =>
        {
            Ok(())
        }
        ("table.xlsx", _) => Err(FfError::invalid("Choose a new .xlsx file for this calculation.")),
        ("table.csv", Some(Allowed::File(path))) if path.extension().is_some_and(|s| s.eq_ignore_ascii_case("csv")) => {
            Ok(())
        }
        ("table.csv", _) => Err(FfError::invalid("Choose a .csv file for the visible rows.")),
        (
            "table.open" | "table.preview" | "table.view" | "table.window" | "table.cell" | "table.position"
            | "table.find" | "table.change" | "table.history" | "table.draft" | "table.selection" | "table.summary"
            | "table.link" | "table.picture",
            None,
        ) => Ok(()),
        _ => Err(FfError::invalid(
            "This spreadsheet action is unavailable. Reopen the sheet and try again.",
        )),
    }
}

/// Refuses what would need more memory than is free.
fn room(file: &FileRef, factor: u64) -> Result<()> {
    let size = file.identity.len.div_ceil(1 << 20);
    let need = size.saturating_mul(factor).saturating_add(64);
    if let Some(free) = ff_jobs::memory::free() {
        let available = free.saturating_sub(128);
        if need > available {
            return Err(FfError::MemoryBudget {
                needed_mib: need,
                budget_mib: available,
            });
        }
    }
    Ok(())
}

/// The workbook of an action. Extra files are limited to picture insertion, combining tables and an earlier workbook.
pub(crate) fn workbook<'a>(kind: &str, handles: &'a [String], params: &serde_json::Value) -> Option<&'a String> {
    match handles {
        [one] => Some(one),
        [one, _]
            if kind == "table.change" && (params["step"]["op"] == "picture" || params["operation"] == "earlier") =>
        {
            Some(one)
        }
        [one, ..] if kind == "table.shape" && handles.len() <= 65 => Some(one),
        _ => None,
    }
}

impl Broker {
    pub(crate) fn table_worker(&self, handle: &str, file: &FileRef, preview: bool) -> Result<Arc<Viewer>> {
        let factor = workbook_factor(&file.path)
            .filter(|_| !file.copy)
            .ok_or_else(|| FfError::invalid("Choose a CSV, TSV, XLSX, XLSM or ODS file."))?;
        file.identity.check(&file.path)?;
        let mut jobs = self.tables.lock().unwrap_or_else(|e| e.into_inner());
        // The ODS adapter parses the archive even for a first-window preview.
        let opening_ods =
            !jobs.contains_key(handle) && file.path.extension().is_some_and(|s| s.eq_ignore_ascii_case("ods"));
        // A workbook that is in memory already must stay usable when other programs take the rest.
        let loaded = jobs.get(handle).is_some_and(|w| w.loaded());
        if !loaded && (!preview || opening_ods) {
            room(file, factor)?;
        }
        if jobs.len() >= 24 && !jobs.contains_key(handle) {
            return Err(FfError::invalid("Close another workbook first."));
        }
        Ok(jobs
            .entry(handle.to_owned())
            .or_insert_with(|| Arc::new(Viewer::new(self.program.clone(), self.scratch.clone())))
            .clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_table_copy_requires_a_csv_file_and_reads_cannot_use_save_grants() {
        let csv = Allowed::File("orders.CSV".into());
        assert!(validate_job("table.csv", Some(&csv)).is_ok());
        assert!(validate_job("table.csv", None).is_err());
        assert!(validate_job("table.csv", Some(&Allowed::File("orders.csv.xlsx".into()))).is_err());
        assert!(validate_job("table.csv", Some(&Allowed::Folder("orders.csv".into()))).is_err());
        assert!(validate_job("table.window", Some(&csv)).is_err());
        assert!(validate_job("table.unknown", None).is_err());
        assert!(validate_job("table.window", None).is_ok());
        assert!(validate_job("table.export", Some(&csv)).is_ok());
        assert!(validate_job("table.export", Some(&Allowed::File("orders.exe".into()))).is_err());
        assert!(validate_job("table.export", None).is_err());
        for command in ["table.change", "table.draft", "table.history"] {
            assert!(validate_job(command, None).is_ok());
            assert!(validate_job(command, Some(&csv)).is_err());
        }
    }
    #[test]
    fn only_a_picture_or_an_earlier_workbook_brings_a_second_file_to_a_table_change() {
        let two = ["a".to_owned(), "b".to_owned()];
        let picture = serde_json::json!({"operation":"layout","step":{"op":"picture"}});
        assert!(workbook("table.change", &two, &picture).is_some());
        assert!(workbook("table.history", &two, &picture).is_none());
        assert!(workbook("table.change", &two, &serde_json::json!({"operation":"earlier"})).is_some());
        assert!(workbook("table.change", &two, &serde_json::json!({"operation":"putBack"})).is_none());
        assert!(workbook("table.change", &two, &serde_json::json!({"step":{"op":"chart"}})).is_none());
        assert!(workbook("table.open", &two[..1], &serde_json::json!({})).is_some());
    }
    #[test]
    fn combining_tables_still_accepts_up_to_sixty_four_additional_files() {
        let handles: Vec<_> = (0..66).map(|id| id.to_string()).collect();
        let params = serde_json::json!({});
        assert_eq!(workbook("table.shape", &handles[..65], &params), handles.first());
        assert!(workbook("table.shape", &handles, &params).is_none());
        assert!(workbook("table.shape", &[], &params).is_none());
        assert!(workbook("table.picture", &handles[..2], &params).is_none());
    }
    #[test]
    fn table_permissions_match_the_workbook_readers() {
        for name in ["orders.csv", "List.TsV"] {
            assert_eq!(workbook_factor(Path::new(name)), Some(5));
        }
        for name in ["costs.XLSX", "Report.Xlsm", "Schedule.ods"] {
            assert_eq!(workbook_factor(Path::new(name)), Some(16));
        }
        for name in ["Book.xls", "Book.xlsm.exe", "Book.ods.bak", "List.json", "csv"] {
            assert_eq!(workbook_factor(Path::new(name)), None);
        }
    }
}

// Keep the replacement path separate from ordinary exports. A file-picker
// grant and an explicit choice are both needed to touch the original.
impl Broker {
    pub(crate) fn blank_sheet(&self) -> Result<crate::Reply> {
        use ff_core::protocol::{Answer, Ask};
        // A separate stable recovery slot for each new workbook in this session.
        let mut next = 1u32;
        let folder = loop {
            let candidate = self.scratch.join(format!("new-sheet-{next}"));
            match std::fs::create_dir(&candidate) {
                Ok(()) => break candidate,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && next < 10000 => next += 1,
                Err(e) => return Err(e.into()),
            }
        };
        let dest = folder.join("Untitled.xlsx");
        let run = || {
            let (Answer::Tool(serde_json::Value::Bool(true)), _) = self.compares.ask(
                None,
                Ask::RunTool {
                    kind: "sheet.new".into(),
                    inputs: vec![],
                    params: serde_json::json!({}),
                    out: Some(dest.clone()),
                },
            )?
            else {
                return Err(FfError::WorkerCrashed);
            };
            let f = self
                .add(vec![dest.clone()])
                .pop()
                .filter(|f| f.error.is_none())
                .ok_or(FfError::WorkerCrashed)?;
            Ok(crate::Reply::Json(serde_json::json!(f)))
        };
        let result = run();
        if result.is_err() {
            let _ = std::fs::remove_file(dest);
            let _ = std::fs::remove_dir(folder);
        }
        result
    }
    pub(crate) fn sheet_edit(
        &self,
        kind: &str,
        handles: &[String],
        params: serde_json::Value,
        grant: Option<&str>,
    ) -> Result<crate::Reply> {
        use crate::{Reply, Visit};
        use ff_core::{
            protocol::{Answer, Ask},
            recipe::Conflict,
        };
        use ff_export::{publish, Outcome};
        let [handle] = handles else {
            return Err(FfError::PermissionDenied);
        };
        let file = self.file(handle)?;
        if file.path.starts_with(&self.scratch) && params["replace"] == true {
            return Err(FfError::PermissionDenied);
        }
        if file.copy || matches!(kind, "sheet.edit" | "table.save") != grant.is_some() {
            return Err(FfError::PermissionDenied);
        }
        file.identity.check(&file.path)?;
        let replace = params["replace"] == true;
        let target = grant.map(|g| self.allowed(g)).transpose()?;
        let dest = match &target {
            Some(Allowed::File(to)) => {
                validate_edit(&file.path, to, replace)?;
                if !replace {
                    crate::store::keep_original(to, &[(file.path.clone(), file.identity.clone())])?;
                }
                Some(to)
            }
            None if !replace => None,
            _ => return Err(FfError::PermissionDenied),
        };
        let live = if kind == "table.save" {
            // A larger workbook is written while it is read. A smaller one is taken apart in memory, and running out
            // of it there would cost the changes.
            if file.identity.len <= 32 << 20 {
                room(&file, workbook_factor(&file.path).unwrap_or(16))?;
            }
            Some(self.table_worker(handle, &file, false)?)
        } else {
            None
        };
        let staged = dest.map(|_| self.scratch.join(ff_jobs::id()));
        let perform = || -> Result<Reply> {
            let request = Ask::RunTool {
                kind: kind.into(),
                inputs: vec![Self::input(&file)],
                params,
                out: staged.clone(),
            };
            let (Answer::Tool(mut val), _) = live.as_deref().unwrap_or(&self.compares).ask(None, request)? else {
                return Err(FfError::WorkerCrashed);
            };
            file.identity.check(&file.path)?;
            let (Some(to), Some(tmp)) = (dest, &staged) else {
                return Ok(Reply::Json(val));
            };
            let dir = to.parent().ok_or(FfError::PermissionDenied)?;
            let name = to
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(FfError::PermissionDenied)?;
            let guards = [(file.path.clone(), file.identity.clone())];
            let conflict = if replace {
                let (stem, ext) = name.rsplit_once('.').ok_or(FfError::PermissionDenied)?;
                let backup = format!("{stem} (backup).{ext}");
                let Outcome::Saved(path) = publish(&file.path, dir, &backup, Conflict::Number, &guards)? else {
                    return Err(FfError::InputChanged);
                };
                val["backup"] = serde_json::json!(path.file_name().unwrap_or_default().to_string_lossy());
                self.history.add(&[path], Visit::Saved);
                Conflict::Replace
            } else {
                Conflict::Ask
            };
            publish(tmp, dir, name, conflict, &guards)?;
            self.history.add(std::slice::from_ref(to), Visit::Saved);
            self.sheet_kept_follow(&file.path, to);
            // The page opens or checks the new file by its handle. It never learns where it is.
            let saved = self.add(vec![to.clone()]).pop();
            val[if replace { "file" } else { "copy" }] = serde_json::json!(saved);
            Ok(Reply::Json(val))
        };
        let result = perform();
        if let Some(tmp) = staged {
            let _ = std::fs::remove_file(tmp);
        }
        result
    }
}
fn validate_edit(source: &Path, to: &Path, replace: bool) -> Result<()> {
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let expected = match ext.as_str() {
        "xlsx" | "xlsm" => ext.as_str(),
        "csv" | "tsv" | "ods" if !replace => "xlsx",
        _ => return Err(FfError::PermissionDenied),
    };
    if !to.extension().is_some_and(|s| s.eq_ignore_ascii_case(expected)) {
        return Err(FfError::invalid(format!("Save the spreadsheet as a .{expected} file.")));
    }
    if replace && (source != to || !source.symlink_metadata()?.is_file()) {
        return Err(FfError::invalid("Choose the original workbook or use Save a copy."));
    }
    Ok(())
}
#[cfg(test)]
mod edit_checks {
    use super::*;
    #[test]
    fn workbook_destinations_preserve_the_file_type_and_require_the_exact_original() {
        let x = Path::new("book.xlsm");
        let y = Path::new("copy.xlsx");
        let csv = Path::new("table.csv");
        assert!(validate_edit(x, y, false).is_err());
        assert!(validate_edit(csv, y, false).is_ok());
        let ods = Path::new("source.ods");
        assert!(validate_edit(ods, y, false).is_ok());
        assert!(validate_edit(ods, ods, true).is_err());
        assert!(validate_edit(csv, csv, true).is_err());
        assert!(validate_edit(y, Path::new("other.xlsx"), true).is_err());
        assert!(validate_edit(x, Path::new("other.XLSM"), false).is_ok());
    }
}
