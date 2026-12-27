//! Keep one worker per open workbook. A new request includes the full view
//! description so the usual viewer retry can reopen a stopped worker.
pub(crate) mod draft;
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
        ("table.xlsx", Some(Allowed::File(path)))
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
            | "table.find" | "table.selection" | "table.summary" | "table.link",
            None,
        ) => Ok(()),
        _ => Err(FfError::invalid(
            "This spreadsheet action is unavailable. Reopen the sheet and try again.",
        )),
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
        if !preview || opening_ods {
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
        if file.copy || (kind == "sheet.edit") != grant.is_some() {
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
        let staged = dest.map(|_| self.scratch.join(ff_jobs::id()));
        let perform = || -> Result<Reply> {
            let request = Ask::RunTool {
                kind: kind.into(),
                inputs: vec![Self::input(&file)],
                params,
                out: staged.clone(),
            };
            let (Answer::Tool(mut val), _) = self.compares.ask(None, request)? else {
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
            if replace {
                val["file"] = serde_json::json!(self.add(vec![to.clone()]).pop());
            }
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
        "csv" | "tsv" if !replace => "xlsx",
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
        assert!(validate_edit(csv, csv, true).is_err());
        assert!(validate_edit(y, Path::new("other.xlsx"), true).is_err());
        assert!(validate_edit(x, Path::new("other.XLSM"), false).is_ok());
    }
}
