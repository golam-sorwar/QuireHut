//! Paragraphs of the file in another order. The writer reads the file once from the front to the end, so the file is
//! laid out in the new order first. Only whole paragraphs, tables and objects move, with every byte they have.
use super::{
    bad, body, identify, package, page, paragraph, set, tree, unpack, xml, FfError, Node, Result, Review, MAIN, W,
};
use std::collections::HashMap;

/// What begins at one place and ends at another. The two must not change sides.
const PAIRS: [(&str, &str); 5] = [
    ("bookmarkStart", "bookmarkEnd"),
    ("commentRangeStart", "commentRangeEnd"),
    ("moveFromRangeStart", "moveFromRangeEnd"),
    ("moveToRangeStart", "moveToRangeEnd"),
    ("permStart", "permEnd"),
];
/// The end of every paragraph. What stands between two of them goes with the later one.
fn ends(body: Node<'_, '_>) -> Vec<usize> {
    body.children().filter(paragraph).map(|n| n.range().end).collect()
}
/// For every paragraph, whether something of the one before it goes on here.
pub(super) fn tied(body: Node<'_, '_>) -> Vec<bool> {
    let ends = ends(body);
    let place = |n: Node<'_, '_>| ends.partition_point(|end| *end <= n.range().start);
    let mut out = vec![false; ends.len()];
    let mut join = |from: usize, to: usize| {
        for at in from + 1..=to.min(ends.len().saturating_sub(1)) {
            out[at] = true;
        }
    };
    let mut open: HashMap<(usize, &str), usize> = HashMap::new();
    let mut fields = vec![];
    for n in body.descendants().filter(|n| n.tag_name().namespace() == Some(W)) {
        let name = n.tag_name().name();
        if name == "fldChar" {
            match n.attribute((W, "fldCharType")) {
                Some("begin") => fields.push(place(n)),
                Some("end") => {
                    if let Some(from) = fields.pop() {
                        join(from, place(n));
                    }
                }
                _ => {}
            }
            continue;
        }
        let id = n.attribute((W, "id")).unwrap_or_default();
        for (kind, (start, end)) in PAIRS.iter().enumerate() {
            if name == *start {
                open.insert((kind, id), place(n));
            } else if name == *end {
                if let Some(from) = open.remove(&(kind, id)) {
                    join(from, place(n));
                }
            }
        }
    }
    out
}

/// The file and the paragraphs with their new numbers, or nothing when the order is that of the file.
pub(super) fn arrange(source: &[u8], review: &Review) -> Result<Option<(Vec<u8>, Review)>> {
    let wanted: Vec<usize> = review.blocks.iter().filter_map(|b| b.source).collect();
    if wanted.windows(2).all(|w| w[0] < w[1]) {
        return Ok(None);
    }
    let mut parts = unpack(source)?;
    let src = xml(&parts, MAIN)?.to_owned();
    let doc = tree(&src)?;
    let body = body(&doc)?;
    let nodes: Vec<_> = body.children().filter(paragraph).collect();
    let mut known = vec![false; nodes.len()];
    for i in &wanted {
        // The same paragraph twice would double what it holds.
        if std::mem::replace(known.get_mut(*i).ok_or_else(bad)?, true) {
            return Err(bad());
        }
    }
    // A paragraph that was removed stays behind the one it followed, where the writer passes over it.
    let mut order = wanted;
    for i in (0..nodes.len()).filter(|i| !known[*i]) {
        let at = i
            .checked_sub(1)
            .and_then(|before| order.iter().position(|n| *n == before))
            .map_or(0, |n| n + 1);
        order.insert(at, i);
    }
    let tied = tied(body);
    let mut most = None;
    for (at, i) in order.iter().enumerate() {
        let before = at.checked_sub(1).map(|n| order[n]);
        let apart = tied[*i] && before != i.checked_sub(1)
            || tied.get(i + 1) == Some(&true) && order.get(at + 1) != Some(&(i + 1));
        // What stands before the end of a section has to stay there, or it would get other pages.
        let section = page::of(nodes[*i]).is_some() && (*i != at || most > Some(*i));
        if apart || section {
            return Err(FfError::invalid(
                "A section, a bookmark or a comment goes over the end of the part that was moved. Undo the move, or move all of it.",
            ));
        }
        most = most.max(Some(*i));
    }
    let first = body.first_child().ok_or_else(bad)?.range().start;
    let ends = ends(body);
    let start = |i: usize| i.checked_sub(1).map_or(first, |n| ends[n]);
    let mut out = src[..first].to_owned();
    let mut moved = vec![(0, 0); nodes.len()];
    for (at, i) in order.iter().enumerate() {
        moved[*i] = (at, out.len());
        out.push_str(&src[start(*i)..ends[*i]]);
    }
    out.push_str(&src[*ends.last().ok_or_else(bad)?..]);
    let origin = |place: usize| -> Result<usize> {
        let i = ends.partition_point(|end| *end <= place);
        let from = moved.get(i).filter(|_| place >= first).ok_or_else(bad)?.1;
        Ok(from + place - start(i))
    };
    let mut blocks = review.blocks.clone();
    for b in &mut blocks {
        for place in [&mut b.source, &mut b.like].into_iter().flatten() {
            *place = moved.get(*place).ok_or_else(bad)?.0;
        }
        for place in std::iter::once(&mut b.origin)
            .chain(b.runs.iter_mut().map(|r| &mut r.origin))
            .flatten()
        {
            *place = origin(*place)?;
        }
    }
    tree(&out)?;
    set(&mut parts, MAIN, out);
    let file = package(&parts)?;
    let review = Review {
        setup: None,
        book: review.book.clone(),
        about: Default::default(),
        revision: identify(Some(&file)),
        blocks,
        comments: review.comments,
        notes: vec![],
        styles: None,
    };
    Ok(Some((file, review)))
}
