//! Edit one section without disturbing other settings or complex running heads.
use super::{append, bad, has, rels, set, tree, x, Parts, Result, HEAD, REL, RELS, TYPES, W};
use super::{privacy::Styles, xml, Node};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Paper {
    pub size: String,
    pub landscape: bool,
    pub margin: u16,
    pub header: String,
    pub footer: String,
    pub numbers: bool,
}

fn edge(parts: &mut Parts, header: bool, text: &str, numbers: bool) -> Result<String> {
    if text.is_empty() && !numbers {
        return Ok(String::new());
    }
    if text.chars().count() > 120 || text.chars().any(char::is_control) {
        return Err(bad());
    }
    if !has(parts, RELS) {
        set(parts, RELS, rels(&[]));
    }
    let (kind, tag) = if header { ("header", "hdr") } else { ("footer", "ftr") };
    let path = format!("word/{kind}1.xml");
    let id = format!("rPaper{kind}");
    if has(parts, &path) || xml(parts, TYPES)?.contains(&path) || xml(parts, RELS)?.contains(&id) {
        return Err(bad());
    }
    let number = if numbers {
        r#"<w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple>"#
    } else {
        ""
    };
    let gap = if !text.is_empty() && numbers { "  " } else { "" };
    let data = format!(
        r#"{HEAD}<w:{tag} xmlns:w="{W}"><w:p><w:r><w:t xml:space="preserve">{}{gap}</w:t></w:r>{number}</w:p></w:{tag}>"#,
        x(text)
    );
    tree(&data)?;
    set(parts, &path, data);
    append(
        parts,
        TYPES,
        "Types",
        &format!(
            r#"<Override PartName="/{path}" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml"/>"#
        ),
    )?;
    append(
        parts,
        RELS,
        "Relationships",
        &format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{kind}1.xml"/>"#),
    )?;
    Ok(format!(
        r#"<w:{kind}Reference xmlns:r="{REL}" w:type="default" r:id="{id}"/>"#
    ))
}

fn dimensions(paper: &Paper) -> Result<(u32, u32, u32)> {
    let (width, height) = match paper.size.as_str() {
        "A4" => (11906, 16838),
        "Letter" => (12240, 15840),
        "Legal" => (12240, 20160),
        _ => return Err(bad()),
    };
    if !(15..=45).contains(&paper.margin) {
        return Err(bad());
    }
    let margin = (u32::from(paper.margin) * 7200 + 63) / 127;
    Ok(if paper.landscape {
        (height, width, margin)
    } else {
        (width, height, margin)
    })
}
/// The room for text between the margins.
pub(super) fn room(paper: &Paper) -> Result<u32> {
    let (width, _, margin) = dimensions(paper)?;
    Ok(width - 2 * margin)
}

pub(super) fn render(parts: &mut Parts, paper: &Paper) -> Result<String> {
    let (width, height, margin) = dimensions(paper)?;
    let orientation = if paper.landscape { "landscape" } else { "portrait" };
    let header = edge(parts, true, &paper.header, false)?;
    let footer = edge(parts, false, &paper.footer, paper.numbers)?;
    Ok(format!(
        r#"<w:sectPr>{header}{footer}<w:pgSz w:w="{width}" w:h="{height}" w:orient="{orientation}"/><w:pgMar w:top="{margin}" w:right="{margin}" w:bottom="{margin}" w:left="{margin}" w:header="360" w:footer="360" w:gutter="0"/></w:sectPr>"#
    ))
}

fn path(parts: &Parts, reference: Node<'_, '_>, kind: &str) -> Option<String> {
    if reference.attribute((W, "type")) != Some("default") {
        return None;
    }
    let id = reference.attribute((REL, "id"))?;
    let rels = tree(xml(parts, RELS).ok()?).ok()?;
    let rel = rels.root_element().children().find(|r| r.attribute("Id") == Some(id))?;
    if rel.attribute("TargetMode").is_some() || !rel.attribute("Type")?.ends_with(&format!("/{kind}")) {
        return None;
    }
    let name = rel.attribute("Target")?.trim_start_matches("/word/");
    if !name
        .strip_prefix(kind)?
        .strip_suffix(".xml")?
        .bytes()
        .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    Some(format!("word/{name}"))
}

fn current_edge(parts: &Parts, reference: Node<'_, '_>, kind: &str, styles: &Styles) -> Option<(String, bool)> {
    let path = path(parts, reference, kind)?;
    let raw = xml(parts, &path).ok()?;
    if raw.len() > 1 << 20 {
        return None;
    }
    let doc = tree(raw).ok()?;
    let root = doc.root_element();
    let hidden = styles.hidden(root);
    let mut paragraphs = root.children().filter(Node::is_element);
    let p = paragraphs.next()?;
    if !p.has_tag_name((W, "p")) || paragraphs.next().is_some() || p.descendants().any(|n| hidden.contains(n)) {
        return None;
    }
    let mut text = String::new();
    let mut number = false;
    for node in p.children().filter(Node::is_element) {
        if node.has_tag_name((W, "pPr")) {
            continue;
        }
        if node.has_tag_name((W, "fldSimple")) && node.attribute((W, "instr"))?.trim() == "PAGE" && kind == "footer" {
            number = true;
            continue;
        }
        if !node.has_tag_name((W, "r")) {
            return None;
        }
        for child in node.children().filter(Node::is_element) {
            if child.has_tag_name((W, "t")) {
                text.push_str(child.text().unwrap_or_default());
            } else if !child.has_tag_name((W, "rPr")) {
                return None;
            }
        }
    }
    if number && text.ends_with("  ") {
        text.truncate(text.len() - 2);
    }
    if text.chars().count() > 120 || text.chars().any(char::is_control) {
        return None;
    }
    Some((text, number))
}

pub(super) fn read(parts: &Parts, body: Node<'_, '_>, styles: &Styles) -> Option<Paper> {
    let mut sections = body.descendants().filter(|n| n.has_tag_name((W, "sectPr")));
    let mut paper = Paper {
        size: "A4".into(),
        landscape: false,
        margin: 25,
        header: String::new(),
        footer: String::new(),
        numbers: false,
    };
    let Some(section) = sections.next() else {
        return Some(paper);
    };
    if sections.next().is_some() || section.parent() != Some(body) {
        return None;
    }
    for n in section.children().filter(Node::is_element) {
        if n.has_tag_name((W, "headerReference")) {
            paper.header = current_edge(parts, n, "header", styles)?.0;
        } else if n.has_tag_name((W, "footerReference")) {
            (paper.footer, paper.numbers) = current_edge(parts, n, "footer", styles)?;
        } else if n.has_tag_name((W, "pgSz")) {
            let w = n.attribute((W, "w"))?.parse::<u32>().ok()?;
            let h = n.attribute((W, "h"))?.parse::<u32>().ok()?;
            paper.landscape = w > h;
            paper.size = match (w.min(h), w.max(h)) {
                (11890..=11920, 16825..=16855) => "A4",
                (12240, 15840) => "Letter",
                (12240, 20160) => "Legal",
                _ => return None,
            }
            .into();
        } else if n.has_tag_name((W, "pgMar")) {
            let top = n.attribute((W, "top"))?.parse::<u16>().ok()?;
            paper.margin = ((u32::from(top) * 127 + 3600) / 7200).clamp(15, 45) as u16;
        }
    }
    Some(paper)
}

fn update_edge(
    parts: &mut Parts,
    old: Option<Node<'_, '_>>,
    src: &str,
    header: bool,
    text: &str,
    numbers: bool,
    changed: bool,
) -> Result<String> {
    let Some(reference) = old else {
        return edge(parts, header, text, numbers);
    };
    if changed {
        let kind = if header { "header" } else { "footer" };
        let path = path(parts, reference, kind).ok_or_else(bad)?;
        if text.chars().count() > 120 || text.chars().any(char::is_control) {
            return Err(bad());
        }
        let raw = xml(parts, &path)?;
        let doc = tree(raw)?;
        let p = doc
            .root_element()
            .children()
            .find(|p| p.has_tag_name((W, "p")))
            .ok_or_else(bad)?;
        let props = p
            .children()
            .find(|n| n.has_tag_name((W, "pPr")))
            .map_or("", |n| &raw[n.range()]);
        let style = p
            .children()
            .find(|n| n.has_tag_name((W, "r")))
            .and_then(|r| r.children().find(|n| n.has_tag_name((W, "rPr"))))
            .map_or("", |n| &raw[n.range()]);
        let field = if numbers {
            r#"<w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple>"#
        } else {
            ""
        };
        let gap = if numbers && !text.is_empty() { "  " } else { "" };
        let result = format!(
            "{}<w:p>{props}{}{field}</w:p>{}",
            &raw[..p.range().start],
            super::run(&format!("{text}{gap}"), style, false),
            &raw[p.range().end..]
        );
        tree(&result)?;
        set(parts, &path, result);
    }
    Ok(src[reference.range()].to_owned())
}

pub(super) fn update(
    parts: &mut Parts,
    paper: &Paper,
    old: &Paper,
    section: Option<Node<'_, '_>>,
    src: &str,
) -> Result<String> {
    let Some(section) = section else {
        return render(parts, paper);
    };
    let find = |name: &str| section.children().find(|n| n.has_tag_name((W, name)));
    let header = update_edge(
        parts,
        find("headerReference"),
        src,
        true,
        &paper.header,
        false,
        paper.header != old.header,
    )?;
    let footer = update_edge(
        parts,
        find("footerReference"),
        src,
        false,
        &paper.footer,
        paper.numbers,
        paper.footer != old.footer || paper.numbers != old.numbers,
    )?;
    let dimensions = render(
        parts,
        &Paper {
            header: String::new(),
            footer: String::new(),
            numbers: false,
            ..paper.clone()
        },
    )?;
    let template = format!(r#"<root xmlns:w="{W}">{dimensions}</root>"#);
    let doc = tree(&template)?;
    let part = |tag: &str, changed: bool| -> Result<&str> {
        if let Some(old) = find(tag).filter(|_| !changed) {
            return Ok(&src[old.range()]);
        }
        let node = doc.descendants().find(|n| n.has_tag_name((W, tag))).ok_or_else(bad)?;
        Ok(&template[node.range()])
    };
    let size = part("pgSz", paper.landscape != old.landscape || paper.size != old.size)?;
    let margin = part("pgMar", paper.margin != old.margin)?;
    let mut before = String::new();
    let mut after = String::new();
    for child in section.children() {
        match child.tag_name().name() {
            "headerReference" | "footerReference" | "pgSz" | "pgMar" => {}
            "footnotePr" | "endnotePr" | "type" => before.push_str(&src[child.range()]),
            _ => after.push_str(&src[child.range()]),
        }
    }
    let open = src[section.range()]
        .split_once('>')
        .ok_or_else(bad)?
        .0
        .trim_end_matches('/');
    Ok(format!(
        "{open}>{header}{footer}{before}{size}{margin}{after}</w:sectPr>"
    ))
}
