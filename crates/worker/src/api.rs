use ff_core::{protocol::Input, FfError, Result};
use serde_json::Value;
use std::path::Path;
pub(crate) fn run(_kind: &str, _inputs: &[Input], _params: &Value, _out: Option<&Path>) -> Result<Value> {
    Err(FfError::invalid("Choose a supported action."))
}
