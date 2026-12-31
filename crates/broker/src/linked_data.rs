//! Earlier values of linked data, kept on this computer so that a refresh can be taken back.
use crate::{Broker, Reply};
use ff_core::{FfError, LinkedSnapshot, Result};
use serde::Deserialize;
use std::path::Path;
use ts_rs::TS;

pub(crate) const FILE: &str = "linked-data.json";

/// `key` is the key of the link, which stays the same when its source is changed.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(
    tag = "act",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[ts(export)]
pub enum LinkedDataAsk {
    /// Keeps the values from before a refresh.
    Keep {
        key: String,
        snapshot: LinkedSnapshot,
    },
    /// Kept snapshots of a link, from the newest.
    List {
        key: String,
    },
    Forget {
        key: String,
    },
}

impl Broker {
    pub(crate) fn linked_data(&self, _ask: LinkedDataAsk) -> Result<Reply> {
        Err(FfError::invalid("Earlier values can’t be kept yet."))
    }
}

pub(crate) fn clear(config: &Path) -> Result<()> {
    crate::sheet::kept::remove(&config.join(FILE))
}
