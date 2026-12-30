//! Word's existing review data. Only resolve run-level changes that can be
//! unwrapped in place, keeping all neighbouring formatting and range anchors.
use super::{bad, large, Block, Node, Result, W};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct Note {
    pub index: Option<usize>,
    pub author: String,
    pub date: Option<String>,
    pub text: String,
}

pub(super) fn notes(
    root: Option<Node<'_, '_>>,
    body: Node<'_, '_>,
    styles: &super::privacy::Styles,
) -> Result<Vec<Note>> {
    let Some(root) = root else {
        return Ok(vec![]);
    };
    let hidden = styles.hidden(root);
    let mut anchors = BTreeMap::new();
    for (i, p) in body.children().filter(super::paragraph).enumerate() {
        for n in p
            .descendants()
            .filter(|n| n.has_tag_name((W, "commentReference")) || n.has_tag_name((W, "commentRangeStart")))
        {
            if let Some(id) = n.attribute((W, "id")) {
                anchors.entry(id).or_insert(i);
            }
        }
    }
    let mut out = vec![];
    for note in root.children().filter(|n| n.has_tag_name((W, "comment"))) {
        if out.len() >= 4000 {
            return Err(large());
        }
        let mut text = String::new();
        for child in note.descendants() {
            if hidden.contains(child) {
                continue;
            }
            if child.has_tag_name((W, "t")) {
                text.push_str(child.text().unwrap_or_default())
            } else if child.has_tag_name((W, "tab")) && child.parent().is_some_and(|p| p.has_tag_name((W, "r"))) {
                text.push('\t')
            } else if child.has_tag_name((W, "br")) || child.has_tag_name((W, "p")) && !text.is_empty() {
                text.push('\n')
            }
        }
        out.push(Note {
            index: note.attribute((W, "id")).and_then(|id| anchors.get(id).copied()),
            author: note.attribute((W, "author")).unwrap_or_default().into(),
            date: note.attribute((W, "date")).map(str::to_owned),
            text,
        });
    }
    Ok(out)
}

fn change(n: &Node<'_, '_>) -> bool {
    n.has_tag_name((W, "ins")) || n.has_tag_name((W, "del"))
}
/// A change stands in the paragraph itself or in one of its links.
fn within(node: Node<'_, '_>, p: Node<'_, '_>) -> bool {
    let link = node.parent().filter(|n| n.has_tag_name((W, "hyperlink")));
    link.unwrap_or(node).parent() == Some(p)
}
pub(super) fn recognize(n: Node<'_, '_>, src: &str, block: &mut Block) {
    if !n.has_tag_name((W, "p")) || !n.descendants().any(|c| change(&c)) {
        return;
    }
    let mut author = None;
    let mut date = None;
    let mut budget = 0;
    for node in n.descendants().filter(change) {
        if !within(node, n) || !src[node.range()].starts_with("<w:") {
            return;
        }
        if node.children().filter(Node::is_element).any(|run| {
            !run.has_tag_name((W, "r"))
                || run.children().filter(Node::is_element).any(|t| {
                    !(t.has_tag_name((W, "rPr"))
                        || t.has_tag_name((W, "tab"))
                        || t.has_tag_name((W, "br"))
                        || t.has_tag_name((W, "footnoteReference"))
                        || t.has_tag_name((W, "endnoteReference"))
                        || if node.has_tag_name((W, "ins")) {
                            t.has_tag_name((W, "t"))
                        } else {
                            t.has_tag_name((W, "delText")) && src[t.range()].starts_with("<w:delText")
                        })
                })
        }) {
            return;
        }
        let name = node.attribute((W, "author")).unwrap_or_default();
        author = Some(if author.is_some_and(|a| a != name) {
            "Several reviewers"
        } else {
            name
        });
        date = date.or_else(|| node.attribute((W, "date")));
        budget += 1;
        if budget > 512 {
            return;
        }
    }
    let mut before = String::new();
    let mut text = String::new();
    for t in n.descendants().filter(Node::is_element) {
        let piece = if t.has_tag_name((W, "t")) || t.has_tag_name((W, "delText")) {
            t.text().unwrap_or_default()
        } else if t.has_tag_name((W, "tab")) {
            "\t"
        } else if t.has_tag_name((W, "br")) {
            "\n"
        } else {
            continue;
        };
        let parent = t.ancestors().find(change);
        if !parent.is_some_and(|p| p.has_tag_name((W, "ins"))) {
            before.push_str(piece)
        }
        if !parent.is_some_and(|p| p.has_tag_name((W, "del"))) {
            text.push_str(piece)
        }
    }
    if before == text {
        return;
    }
    block.text = text;
    block.before = Some(before);
    block.author = author.map(str::to_owned);
    block.date = date.map(str::to_owned);
}

pub(super) fn resolve(n: Node<'_, '_>, src: &str, accept: bool) -> Result<String> {
    let mut out = String::new();
    let mut at = n.range().start;
    let stays = |c: &Node<'_, '_>| accept == c.has_tag_name((W, "ins")) && c.children().any(|r| r.is_element());
    for change in n.descendants().filter(change) {
        if change.range().start < at {
            continue;
        }
        // A link goes together with the last of its words.
        let link = change.parent().filter(|p| {
            p.has_tag_name((W, "hyperlink"))
                && p.children()
                    .filter(Node::is_element)
                    .all(|c| self::change(&c) && !stays(&c))
        });
        if let Some(link) = link {
            out.push_str(&src[at..link.range().start]);
            at = link.range().end;
            continue;
        }
        out.push_str(&src[at..change.range().start]);
        if stays(&change) {
            for child in change.children().filter(Node::is_element) {
                let mut last = child.range().start;
                for t in child.descendants().filter(|t| t.has_tag_name((W, "delText"))) {
                    out.push_str(src.get(last..t.range().start).ok_or_else(bad)?);
                    out.push_str(
                        &src[t.range()]
                            .replace("<w:delText", "<w:t")
                            .replace("</w:delText>", "</w:t>"),
                    );
                    last = t.range().end;
                }
                out.push_str(&src[last..child.range().end]);
            }
        }
        at = change.range().end;
    }
    out.push_str(&src[at..n.range().end]);
    Ok(out)
}
