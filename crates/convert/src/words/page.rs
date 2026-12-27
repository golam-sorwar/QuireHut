//! Single-section settings for a newly created document. Keep existing sections opaque.
use super::{append, bad, has, rels, set, tree, x, Parts, Result, HEAD, REL, RELS, TYPES, W};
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

pub(super) fn render(parts: &mut Parts, paper: &Paper) -> Result<String> {
    let (mut width, mut height) = match paper.size.as_str() {
        "A4" => (11906, 16838),
        "Letter" => (12240, 15840),
        "Legal" => (12240, 20160),
        _ => return Err(bad()),
    };
    if !(15..=45).contains(&paper.margin) {
        return Err(bad());
    }
    let orientation = if paper.landscape {
        std::mem::swap(&mut width, &mut height);
        "landscape"
    } else {
        "portrait"
    };
    let margin = (u32::from(paper.margin) * 7200 + 63) / 127;
    let header = edge(parts, true, &paper.header, false)?;
    let footer = edge(parts, false, &paper.footer, paper.numbers)?;
    Ok(format!(
        r#"<w:sectPr>{header}{footer}<w:pgSz w:w="{width}" w:h="{height}" w:orient="{orientation}"/><w:pgMar w:top="{margin}" w:right="{margin}" w:bottom="{margin}" w:left="{margin}" w:header="360" w:footer="360" w:gutter="0"/></w:sectPr>"#
    ))
}
