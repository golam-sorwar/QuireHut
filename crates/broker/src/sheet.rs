//! Keep one worker per open workbook. A new request includes the full view
//! description so the usual viewer retry can reopen a stopped worker.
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
