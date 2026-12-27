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
pub enum ApiStudioAsk {
    Open {
        handle: String,
    },
    Save {
        grant: String,
        project: ff_core::ApiProject,
    },
    Stop {},
}
impl Broker {
    pub(crate) fn api_studio(&self, _ask: ApiStudioAsk) -> Result<Reply> {
        Err(FfError::invalid("Choose a supported action."))
    }
}
