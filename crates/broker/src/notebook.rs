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
pub enum NotebookAsk {
    Choose {},
    List {},
    Read { id: String },
    Save { note: ff_core::NoteFile },
    Delete { id: String, revision: String },
    Restore { id: String },
}
impl Broker {
    pub(crate) fn notebook(&self, _ask: NotebookAsk) -> Result<Reply> {
        Err(FfError::invalid("Choose a supported action."))
    }
}
