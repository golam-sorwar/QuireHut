//! Append ordinary Word comments without rewriting any existing note or its package links.
use super::{
    append, has, large, rels, set, tree, xml, FfError, Node, Parts, Result, COMMENTS, HEAD, REL, RELS, TYPES, W,
};
use roxmltree::Document;
use std::collections::{HashMap, HashSet};

const TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml";
const TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

fn protected() -> FfError {
    FfError::invalid("New comments cannot be saved safely in this file. Add them in Word instead.")
}

pub(super) fn open(parts: &Parts) -> Result<Option<Document<'_>>> {
    if !has(parts, COMMENTS) {
        return Ok(None);
    }
    let raw = xml(parts, COMMENTS)?;
    if raw.len() > 4 << 20 {
        return Err(large());
    }
    tree(raw).map(Some)
}

/// Threaded comments have extra records keyed by paragraph and person IDs. Never add half of a thread.
fn links(parts: &Parts, existing: bool) -> Result<()> {
    if parts.iter().any(|(path, _)| {
        let name = path.to_ascii_lowercase();
        name.starts_with("word/comments") && name != COMMENTS
            || name == "word/people.xml"
            || !existing && name == "word/_rels/comments.xml.rels"
    }) {
        return Err(protected());
    }
    let raw = xml(parts, TYPES)?;
    if raw.len() > 4 << 20 {
        return Err(large());
    }
    let types = tree(raw)?;
    let mut declared = false;
    if !types.root_element().has_tag_name((TYPES_NS, "Types")) {
        return Err(protected());
    }
    for n in types.root_element().children().filter(Node::is_element) {
        let path = n.attribute("PartName").unwrap_or_default();
        let kind = n.attribute("ContentType").unwrap_or_default();
        if path.eq_ignore_ascii_case("/word/comments.xml") || kind.contains(".comments") {
            if declared || !n.has_tag_name((TYPES_NS, "Override")) || path != "/word/comments.xml" || kind != TYPE {
                return Err(protected());
            }
            declared = true;
        }
    }
    if declared != existing {
        return Err(protected());
    }
    if !has(parts, RELS) {
        return if existing { Err(protected()) } else { Ok(()) };
    }
    let doc = tree(xml(parts, RELS)?)?;
    if !doc.root_element().has_tag_name((RELS_NS, "Relationships")) {
        return Err(protected());
    }
    let mut ids = HashSet::new();
    let mut linked = false;
    let relation = format!("{REL}/comments");
    for n in doc.root_element().children().filter(Node::is_element) {
        let id = n.attribute("Id").unwrap_or_default();
        if id.is_empty() || !ids.insert(id) || !existing && id == "rReviewNotes" {
            return Err(protected());
        }
        let kind = n.attribute("Type").unwrap_or_default();
        let target = n.attribute("Target").unwrap_or_default();
        if kind.contains("/comments")
            || kind.ends_with("/people")
            || target.eq_ignore_ascii_case("comments.xml")
            || target.eq_ignore_ascii_case("/word/comments.xml")
        {
            if linked
                || !n.has_tag_name((RELS_NS, "Relationship"))
                || kind != relation
                || !matches!(target, "comments.xml" | "/word/comments.xml")
                || !matches!(n.attribute("TargetMode"), None | Some("Internal"))
            {
                return Err(protected());
            }
            linked = true;
        }
    }
    if linked != existing {
        return Err(protected());
    }
    Ok(())
}

/// Every ID must occur in the main document, where the writer already finds the largest one.
/// A point has just a reference. A range has both ends followed by its reference.
pub(super) fn check(parts: &Parts, body: Node<'_, '_>, root: Option<Node<'_, '_>>) -> Result<()> {
    links(parts, root.is_some())?;
    enum Anchor {
        Missing,
        Started,
        Ended,
        Referenced,
    }
    let mut anchors = HashMap::new();
    if let Some(root) = root {
        if !root.has_tag_name((W, "comments"))
            || root.lookup_namespace_uri(Some("w")) != Some(W)
            || root
                .children()
                .any(|n| n.is_text() && !n.text().unwrap_or_default().trim().is_empty())
        {
            return Err(protected());
        }
        for note in root.children().filter(Node::is_element) {
            let id = note.attribute((W, "id")).ok_or_else(protected)?;
            let number = id.parse::<u32>().map_err(|_| protected())?;
            if !note.has_tag_name((W, "comment"))
                || !note.children().any(|n| n.has_tag_name((W, "p")))
                || number > 2_000_000_000
                || id != number.to_string()
                || anchors.insert(id, Anchor::Missing).is_some()
                || note
                    .descendants()
                    .skip(1)
                    .any(|n| n.tag_name().name().starts_with("comment"))
            {
                return Err(protected());
            }
        }
        if anchors.is_empty() {
            return Err(protected());
        }
    }
    for n in body
        .document()
        .descendants()
        .filter(|n| n.tag_name().name().starts_with("comment"))
    {
        if n.tag_name().namespace() != Some(W) || !body.range().contains(&n.range().start) {
            return Err(protected());
        }
        let id = n.attribute((W, "id")).ok_or_else(protected)?;
        let anchor = anchors.get_mut(id).ok_or_else(protected)?;
        let parent = n.parent().ok_or_else(protected)?;
        *anchor = match (n.tag_name().name(), &*anchor) {
            ("commentRangeStart", Anchor::Missing) if parent.has_tag_name((W, "p")) => Anchor::Started,
            ("commentRangeEnd", Anchor::Started) if parent.has_tag_name((W, "p")) => Anchor::Ended,
            ("commentReference", Anchor::Missing | Anchor::Ended)
                if parent.has_tag_name((W, "r")) && parent.parent().is_some_and(|p| p.has_tag_name((W, "p"))) =>
            {
                Anchor::Referenced
            }
            _ => return Err(protected()),
        };
    }
    if anchors.values().any(|a| !matches!(a, Anchor::Referenced)) {
        return Err(protected());
    }
    Ok(())
}

pub(super) fn add(parts: &mut Parts, body: Node<'_, '_>, notes: &str) -> Result<()> {
    let doc = open(parts)?;
    let root = doc.as_ref().map(Document::root_element);
    // The caller's copy of the availability flag is not authority to change a package.
    check(parts, body, root)?;
    if let Some(root) = root {
        let src = xml(parts, COMMENTS)?;
        if src.len() + notes.len() > 4 << 20 {
            return Err(large());
        }
        // A comment after the document element can itself contain the spelling of the closing tag.
        let range = root.range();
        let at = range.start + src[range].rfind("</").ok_or_else(protected)?;
        let mut data = src.to_owned();
        data.insert_str(at, notes);
        set(parts, COMMENTS, data);
        return Ok(());
    }
    set(
        parts,
        COMMENTS,
        format!(r#"{HEAD}<w:comments xmlns:w="{W}">{notes}</w:comments>"#),
    );
    append(
        parts,
        TYPES,
        "Types",
        &format!(r#"<Override PartName="/word/comments.xml" ContentType="{TYPE}"/>"#),
    )?;
    if !has(parts, RELS) {
        set(parts, RELS, rels(&[]))
    }
    append(
        parts,
        RELS,
        "Relationships",
        &format!(r#"<Relationship Id="rReviewNotes" Type="{REL}/comments" Target="comments.xml"/>"#),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::{blank, package, read, unpack, write, MAIN};

    const ANCHORED: &str = r#"<w:p><w:commentRangeStart w:id="81"/><w:r><w:t>Here</w:t></w:r><w:commentRangeEnd w:id="81"/><w:r><w:commentReference w:id="81"/></w:r></w:p>"#;
    const FIRST: &str = r#"<w:comment w:id='81' w:author='One &amp; Two' w:initials='OT' w:date='2025-04-01T07:00:00Z'><w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Keep this</w:t></w:r></w:p></w:comment>"#;

    fn fixture() -> Parts {
        let mut parts = blank();
        set(
            &mut parts,
            MAIN,
            format!(
                r#"<w:document xmlns:w="{W}"><w:body>{ANCHORED}<w:p><w:r><w:t>Next</w:t></w:r></w:p><w:p><w:r><w:t>Last</w:t></w:r></w:p></w:body></w:document>"#
            ),
        );
        set(
            &mut parts,
            COMMENTS,
            format!(r#"<w:comments xmlns:w="{W}">{FIRST}</w:comments><!-- </w:comments> -->"#),
        );
        append(
            &mut parts,
            TYPES,
            "Types",
            &format!(r#"<Override PartName='/word/comments.xml' ContentType='{TYPE}'/>"#),
        )
        .unwrap();
        append(
            &mut parts,
            RELS,
            "Relationships",
            &format!(r#"<Relationship Id='rId9' Type='{REL}/comments' Target='/word/comments.xml'/>"#),
        )
        .unwrap();
        set(
            &mut parts,
            "word/_rels/comments.xml.rels",
            rels(&[("rId7", "hyperlink", "https://example.org/")]),
        );
        parts
    }

    #[test]
    fn adding_comments_keeps_the_old_notes_anchors_and_package_links() {
        let parts = fixture();
        let original = package(&parts).unwrap();
        let mut review = read(Some(&original)).unwrap();
        assert!(review.comments && review.blocks[0].locked);
        assert_eq!(write(Some(&original), &review, true).unwrap(), original);
        review.blocks[1].author = Some("R & S".into());
        review.blocks[1].date = Some("2026-01-02T03:04:05Z".into());
        review.blocks[1].comment = Some("Why <this>?\nA\tB".into());
        review.blocks[2].comment = Some("Last note".into());
        let copy = write(Some(&original), &review, true).unwrap();
        let saved = unpack(&copy).unwrap();
        assert_eq!(parts.len(), saved.len());
        for part in parts
            .iter()
            .filter(|(name, _)| !matches!(name.as_str(), MAIN | COMMENTS))
        {
            assert!(saved.contains(part), "{} changed", part.0);
        }
        assert!(xml(&saved, MAIN).unwrap().contains(ANCHORED));
        let raw = xml(&saved, COMMENTS).unwrap();
        assert!(raw.contains(FIRST) && raw.ends_with("</w:comments><!-- </w:comments> -->"));
        let doc = tree(raw).unwrap();
        let ids: Vec<_> = doc
            .root_element()
            .children()
            .filter_map(|n| n.attribute((W, "id")))
            .collect();
        assert_eq!(ids.len(), 3);
        assert!(ids[1] != ids[2] && ids[1..].iter().all(|id| id.parse::<u32>().unwrap() > 81));
        let check = read(Some(&copy)).unwrap();
        assert!(check.comments);
        let notes = &check.notes;
        assert_eq!(notes.len(), 3);
        assert_eq!(notes[0].index, Some(0));
        assert_eq!(notes[0].author, "One & Two");
        assert_eq!(notes[0].text, "Keep this");
        assert_eq!(notes[1].index, Some(1));
        assert_eq!(notes[1].author, "R & S");
        assert_eq!(notes[1].date, review.blocks[1].date);
        assert_eq!(notes[1].text, "Why <this>?\nA\tB");
        assert_eq!(notes[2].index, Some(2));
        assert_eq!(notes[2].author, "Reviewer");
        assert_eq!(notes[2].text, "Last note");
        let clean = unpack(&write(Some(&original), &review, false).unwrap()).unwrap();
        assert_eq!(xml(&clean, COMMENTS).unwrap(), xml(&parts, COMMENTS).unwrap());
        assert_eq!(xml(&clean, MAIN).unwrap().matches("commentReference").count(), 1);
    }

    #[test]
    fn a_point_comment_stays_on_its_paragraph_when_a_new_one_goes_before_it() {
        let mut parts = fixture();
        let point = r#"<w:p><w:r><w:commentReference w:id="81"/></w:r></w:p>"#;
        let main = xml(&parts, MAIN).unwrap().replace(ANCHORED, point);
        set(&mut parts, MAIN, main);
        let file = package(&parts).unwrap();
        let mut state = read(Some(&file)).unwrap();
        assert!(state.comments);
        state.blocks.insert(
            0,
            crate::words::Block {
                text: "New paragraph".into(),
                comment: Some("New note".into()),
                ..Default::default()
            },
        );
        let copy = write(Some(&file), &state, true).unwrap();
        assert!(xml(&unpack(&copy).unwrap(), MAIN).unwrap().contains(point));
        let notes = read(Some(&copy)).unwrap().notes;
        assert_eq!(notes[0].index, Some(1));
        assert_eq!(notes[1].index, Some(0));
    }

    #[test]
    fn unfamiliar_comments_stay_read_only_even_if_the_caller_claims_otherwise() {
        let protected = |parts: Parts| {
            let file = package(&parts).unwrap();
            let mut state = read(Some(&file)).unwrap();
            assert!(!state.comments);
            assert_eq!(write(Some(&file), &state, true).unwrap(), file);
            state.blocks[1].text = "Changed words".into();
            let copy = unpack(&write(Some(&file), &state, true).unwrap()).unwrap();
            for part in parts.iter().filter(|(name, _)| name != MAIN) {
                assert!(copy.contains(part));
            }
            state.comments = true;
            state.blocks[1].comment = Some("Not safe".into());
            assert!(write(Some(&file), &state, true).is_err());
        };
        for (part, old, new) in [
            (COMMENTS, "w:id='81'", "w:id='-1'"),
            (COMMENTS, "w:id='81'", "w:id='82'"),
            (COMMENTS, "w:comments", "w:other"),
            (COMMENTS, FIRST, "<w:comment w:id='81'><w:other/></w:comment>"),
            (COMMENTS, FIRST, &format!("{FIRST}{FIRST}")),
            (MAIN, r#"<w:commentRangeEnd w:id="81"/>"#, ""),
            (MAIN, "commentReference", "other"),
            (
                RELS,
                "Target='/word/comments.xml'",
                "Target='comments.xml' TargetMode='External'",
            ),
            (RELS, "Target='/word/comments.xml'", "Target='elsewhere.xml'"),
            (RELS, "Id='rId9'", "Id='rStyles'"),
            (TYPES, TYPE, "application/xml"),
        ] {
            let mut parts = fixture();
            let changed = xml(&parts, part).unwrap().replace(old, new);
            set(&mut parts, part, changed);
            protected(parts);
        }
        for name in [
            "word/commentsExtended.xml",
            "word/commentsIds.xml",
            "word/commentsExtensible.xml",
            "word/people.xml",
        ] {
            let mut parts = fixture();
            set(&mut parts, name, "<extra/>".into());
            protected(parts);
        }
        for missing in [COMMENTS, RELS] {
            let mut parts = fixture();
            parts.retain(|(path, _)| path != missing);
            protected(parts);
        }
        let mut parts = blank();
        set(
            &mut parts,
            MAIN,
            format!(
                r#"<w:document xmlns:w="{W}"><w:body><w:p><w:commentRangeStart w:id="2"/></w:p><w:p/></w:body></w:document>"#
            ),
        );
        protected(parts);
    }
}
