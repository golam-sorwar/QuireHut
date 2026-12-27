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
pub enum RemindersAsk {
    List {},
    Save { reminder: ff_core::Reminder },
}
impl Broker {
    pub(crate) fn reminders(&self, _ask: RemindersAsk) -> Result<Reply> {
        Err(FfError::invalid("Choose a supported action."))
    }
}
