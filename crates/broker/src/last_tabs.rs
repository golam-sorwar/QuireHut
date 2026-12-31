//! The tabs of the last day of use, as a private list on this computer. It holds places and names, never contents.
use crate::{Broker, Reply};
use ff_core::{FfError, OpenedFile, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use ts_rs::TS;

pub(crate) const FILE: &str = "last-tabs.json";

/// A tab that is open now. A tab without a file is only the tool it shows.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct OpenTab {
    pub kind: String,
    pub tool: Option<String>,
    pub title: String,
    pub handle: Option<String>,
}

/// A tab of an earlier day. Its file is absent when it was moved, renamed or deleted.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EarlierTab {
    pub id: String,
    pub kind: String,
    pub tool: Option<String>,
    pub title: String,
    pub file: Option<OpenedFile>,
    pub missing: bool,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(
    tag = "act",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[ts(export)]
pub enum LastTabsAsk {
    /// Replaces the list of today. `day` is the local date of the person, such as `2027-01-31`.
    Keep {
        day: String,
        tabs: Vec<OpenTab>,
    },
    /// Tabs of the latest day before `day`.
    List {
        day: String,
    },
    Forget {},
}

impl Broker {
    pub(crate) fn last_tabs(&self, _ask: LastTabsAsk) -> Result<Reply> {
        Err(FfError::invalid("Earlier tabs can’t be kept yet."))
    }
}

pub(crate) fn clear(config: &Path) -> Result<()> {
    crate::sheet::kept::remove(&config.join(FILE))
}
