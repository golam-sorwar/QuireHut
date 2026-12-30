//! Renders a recording studio plan into a finished take.
use super::Progress;
use ff_core::{capture::StudioPlan, protocol::Work, FfError, Result};

pub fn render(_work: &Work, plan: &StudioPlan, _progress: &Progress<'_>) -> Result<Vec<ff_core::protocol::Produced>> {
    plan.check()?;
    Err(FfError::unsupported("rendering a take is not supported yet"))
}
