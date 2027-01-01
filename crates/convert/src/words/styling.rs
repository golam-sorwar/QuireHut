//! Changes the looks of the paragraph styles themselves, so that every paragraph with the style follows.
use super::{
    append, bad, format, has, rels, set, tree, xml, Block, FfError, Node, Parts, Result, HEAD, REL, RELS, TYPES, W,
};
use std::collections::BTreeMap;

/// By heading level. 0 is the usual text.
pub type Styling = BTreeMap<u8, format::Appearance>;
const SHEET: &str = "word/styles.xml";

fn style<'a, 'b>(root: Node<'a, 'b>, level: u8) -> Option<Node<'a, 'b>> {
    let known = || {
        let all = root.children();
        all.filter(|n| n.has_tag_name((W, "style")) && n.attribute((W, "type")) == Some("paragraph"))
    };
    if level == 0 {
        // LibreOffice doesn't always say which style is the usual one.
        let usual = known().find(|n| matches!(n.attribute((W, "default")), Some("1" | "true" | "on")));
        return usual.or_else(|| known().find(|n| n.attribute((W, "styleId")) == Some("Normal")));
    }
    let id = format!("Heading{level}");
    known().find(|n| n.attribute((W, "styleId")) == Some(&id))
}
/// The levels whose style cannot be changed here. Another part than the usual one can hold the styles, and Word in
/// another language gives its headings names of their own for the text. A second style with the same name would change
/// all of them in one program and none in another.
pub(super) fn fixed(parts: &Parts) -> Result<Vec<u8>> {
    let mut named = vec![];
    if has(parts, RELS) {
        let doc = tree(xml(parts, RELS)?)?;
        let rels = doc.root_element().children();
        for r in rels.filter(|r| r.attribute("Type").is_some_and(|t| t.ends_with("/styles"))) {
            let target = r.attribute("Target").unwrap_or_default().trim_start_matches("/word/");
            named.push(target == "styles.xml" && r.attribute("TargetMode").is_none());
        }
    }
    let usual = match named[..] {
        [] => !has(parts, SHEET),
        [own] => own && xml(parts, SHEET).is_ok(),
        _ => false,
    };
    if !usual {
        return Ok((0..=9).collect());
    }
    if !has(parts, SHEET) {
        return Ok(vec![]);
    }
    let doc = tree(xml(parts, SHEET)?)?;
    let root = doc.root_element();
    let names: Vec<_> = root
        .children()
        .filter(|n| n.has_tag_name((W, "style")))
        .filter_map(|n| {
            n.children()
                .find(|c| c.has_tag_name((W, "name")))?
                .attribute((W, "val"))
        })
        .map(|name| name.trim().to_lowercase())
        .collect();
    let taken = |level: u8| match level {
        0 => names.iter().any(|n| n == "normal"),
        _ => names.contains(&format!("heading {level}")),
    };
    Ok((0..=9)
        .filter(|level| style(root, *level).is_none() && taken(*level))
        .collect())
}
/// Says whether anything has changed.
pub(super) fn write(parts: &mut Parts, wanted: &Styling) -> Result<bool> {
    if wanted.values().all(|look| *look == format::Appearance::default()) {
        return Ok(false);
    }
    let fixed = fixed(parts)?;
    if wanted
        .iter()
        .any(|(level, look)| fixed.contains(level) && *look != format::Appearance::default())
    {
        return Err(FfError::invalid(
            "A style of this document cannot be changed here. Undo the change under “Change styles” and save again.",
        ));
    }
    if !has(parts, SHEET) {
        if !has(parts, RELS) {
            set(parts, RELS, rels(&[]));
        }
        if xml(parts, RELS)?.contains("\"rStyleSheet\"") || xml(parts, TYPES)?.contains("/word/styles.xml") {
            return Err(bad());
        }
        append(
            parts,
            RELS,
            "Relationships",
            &format!(r#"<Relationship Id="rStyleSheet" Type="{REL}/styles" Target="styles.xml"/>"#),
        )?;
        append(
            parts,
            TYPES,
            "Types",
            r#"<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>"#,
        )?;
        set(parts, SHEET, format!(r#"{HEAD}<w:styles xmlns:w="{W}"></w:styles>"#));
    }
    for (level, look) in wanted {
        if *look == format::Appearance::default() {
            continue;
        }
        if *level > 9 || look.page_break.is_some() || look.highlight.is_some() || look.position.is_some() {
            return Err(bad());
        }
        let raw = xml(parts, SHEET)?.to_owned();
        let doc = tree(&raw)?;
        let root = doc.root_element();
        if root.lookup_namespace_uri(Some("w")) != Some(W) {
            return Err(bad());
        }
        let Some(node) = style(root, *level) else {
            let (id, name, more) = match level {
                0 => ("Normal".to_owned(), "Normal".to_owned(), r#" w:default="1""#),
                n => (format!("Heading{n}"), format!("heading {n}"), ""),
            };
            if root.children().any(|n| n.attribute((W, "styleId")) == Some(&id)) {
                return Err(bad());
            }
            let outline = (*level > 0).then(|| format!(r#"<w:pPr><w:outlineLvl w:val="{}"/></w:pPr>"#, level - 1));
            let new = format!(
                r#"<w:style w:type="paragraph"{more} w:styleId="{id}"><w:name w:val="{name}"/><w:qFormat/>{}</w:style>"#,
                outline.unwrap_or_default()
            );
            append(parts, SHEET, "w:styles", &new)?;
            // It exists now, so the same step fills it.
            write(parts, &BTreeMap::from([(*level, look.clone())]))?;
            continue;
        };
        let scratch = Block {
            format: Some(look.clone()),
            ..Default::default()
        };
        let (para, run) = format::properties(&scratch, None, "", None, false)?;
        let old = |name: &str| node.children().find(|n| n.has_tag_name((W, name)));
        let mut text = [String::new(), String::new()];
        for (i, (name, new)) in [("pPr", para), ("rPr", run)].into_iter().enumerate() {
            let source = format!(r#"<w:x xmlns:w="{W}">{new}</w:x>"#);
            let fresh = tree(&source)?;
            let mut changes = vec![];
            for n in fresh.root_element().children().flat_map(|n| n.children()) {
                let tag = n.tag_name().name();
                let raw = if matches!(tag, "spacing" | "ind") && name == "pPr" {
                    // The style can say more in the same element, such as the room above, and that stays.
                    let mut gone: Vec<&str> = n.attributes().map(|a| a.name()).collect();
                    for (new, others) in [
                        ("before", ["beforeLines", "beforeAutospacing"]),
                        ("after", ["afterLines", "afterAutospacing"]),
                        ("left", ["start", "leftChars"]),
                        ("right", ["end", "rightChars"]),
                        ("firstLine", ["hanging", "firstLineChars"]),
                        ("hanging", ["firstLine", "hangingChars"]),
                    ] {
                        if gone.contains(&new) {
                            gone.extend(others);
                        }
                    }
                    let added: String = n
                        .attributes()
                        .map(|a| format!(" w:{}=\"{}\"", a.name(), a.value()))
                        .collect();
                    format::attributes(old(name), tag, &gone, &added)
                } else {
                    source[n.range()].to_owned()
                };
                changes.push((tag.to_owned(), raw));
            }
            let changes = changes.iter().map(|(tag, raw)| (tag.as_str(), raw.clone())).collect();
            text[i] = format::rewrite(&raw, old(name), name, changes);
        }
        let own = &raw[node.range()];
        let open = own.find('>').ok_or_else(bad)?;
        if own[..=open].ends_with("/>") {
            return Err(bad());
        }
        let mut out = own[..=open].to_owned();
        let [para, run] = text;
        let mut late = String::new();
        for n in node.children() {
            let piece = &raw[n.range()];
            match n.tag_name().name() {
                "pPr" | "rPr" if n.tag_name().namespace() == Some(W) => {}
                "tblPr" | "trPr" | "tcPr" | "tblStylePr" => late.push_str(piece),
                _ => out.push_str(piece),
            }
        }
        out.push_str(&format!("{para}{run}{late}</w:style>"));
        let sheet = format!("{}{out}{}", &raw[..node.range().start], &raw[node.range().end..]);
        tree(&sheet)?;
        set(parts, SHEET, sheet);
    }
    Ok(true)
}
