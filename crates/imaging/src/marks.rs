//! Picture marks and frames whose values are ready before the drawing is.
use crate::Picture;
use ff_core::{FfError, Operation, Result};

/// Draws one of the newer marks, which are described but not drawn yet.
pub fn shape(_pic: &mut Picture, op: &Operation) -> Result<()> {
    let Operation::ShapeOverlay { .. } = op else {
        return Err(FfError::invalid("not a shape"));
    };
    Err(FfError::unsupported("this kind of mark is not supported yet"))
}

/// Puts a picture in a frame.
pub fn frame(_pic: &mut Picture, op: &Operation) -> Result<()> {
    let Operation::Frame { .. } = op else {
        return Err(FfError::invalid("not a frame"));
    };
    Err(FfError::unsupported("picture frames are not supported yet"))
}

/// Joins the pictures of a scrolling capture into one.
pub fn join_scroll(_pic: &mut Picture, op: &Operation) -> Result<()> {
    let Operation::JoinScroll { .. } = op else {
        return Err(FfError::invalid("not a scroll capture"));
    };
    Err(FfError::unsupported("joining scroll captures is not supported yet"))
}
