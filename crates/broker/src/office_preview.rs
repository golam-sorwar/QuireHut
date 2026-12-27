use crate::{Broker, Reply};
use ff_core::{FfError, Result};
use serde::Deserialize;
use ts_rs::TS;

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(
    tag = "act",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[ts(export)]
pub enum OfficePreviewAsk {
    Open { handle: String },
    Cancel { handle: String },
}
impl Broker {
    pub(crate) fn office_preview(&self, _ask: OfficePreviewAsk) -> Result<Reply> {
        Err(FfError::invalid("Choose a supported action."))
    }
}
