//! What a file says about itself beside its text: title, author and the like. Nothing is ever filled in here.
use super::{append, bad, rels, set, tree, x, xml, Node, Parts, Result, HEAD, REL, TYPES};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct About {
    pub title: String,
    pub subject: String,
    pub author: String,
    pub keywords: String,
    pub category: String,
    pub remarks: String,
    pub changed_by: String,
    pub company: String,
    pub manager: String,
    /// How many details of another program there are. They can only be kept or all be removed.
    pub custom: usize,
}
const ROOT: &str = "_rels/.rels";
const CORE: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const APP: &str = "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";
const CUSTOM: &str = "http://schemas.openxmlformats.org/officeDocument/2006/custom-properties";
const LONGEST: usize = 1024;

/// The part that the file names for this. It need not have the usual name.
fn find(parts: &Parts, kind: &str) -> Option<String> {
    let doc = tree(xml(parts, ROOT).ok()?).ok()?;
    let rel = doc.root_element().children().find(|n| {
        n.attribute("Type").is_some_and(|t| t.ends_with(kind)) && n.attribute("TargetMode") != Some("External")
    })?;
    let name = rel.attribute("Target")?.trim_start_matches('/').to_owned();
    parts.iter().any(|p| p.0 == name).then_some(name)
}
fn child<'a, 'b>(root: Node<'a, 'b>, space: &str, name: &str) -> Option<Node<'a, 'b>> {
    root.children().find(|n| n.has_tag_name((space, name)))
}
fn said(parts: &Parts, part: Option<&String>, space: &str, name: &str) -> String {
    let words = part.and_then(|p| {
        let doc = tree(xml(parts, p).ok()?).ok()?;
        let n = child(doc.root_element(), space, name)?;
        Some(n.text().unwrap_or_default().trim().to_owned())
    });
    words.unwrap_or_default()
}
pub(super) fn read(parts: &Parts) -> About {
    let core = find(parts, "/core-properties");
    let app = find(parts, "/extended-properties");
    let main = |space, name| said(parts, core.as_ref(), space, name);
    let more = |name| said(parts, app.as_ref(), APP, name);
    let custom = find(parts, "/custom-properties").and_then(|p| {
        Some(
            tree(xml(parts, &p).ok()?)
                .ok()?
                .root_element()
                .children()
                .filter(Node::is_element)
                .count(),
        )
    });
    About {
        title: main(DC, "title"),
        subject: main(DC, "subject"),
        author: main(DC, "creator"),
        keywords: main(CORE, "keywords"),
        category: main(CORE, "category"),
        remarks: main(DC, "description"),
        changed_by: main(CORE, "lastModifiedBy"),
        company: more("Company"),
        manager: more("Manager"),
        custom: custom.unwrap_or(0),
    }
}
/// Puts words into one element, or takes the element away, also where a file has it more than once. Everything beside
/// it keeps its bytes.
fn put(raw: &str, space: &str, name: &str, value: &str) -> Result<String> {
    let doc = tree(raw)?;
    let root = doc.root_element();
    let new = if value.is_empty() {
        String::new()
    } else {
        format!(r#"<{name} xmlns="{space}">{}</{name}>"#, x(value))
    };
    let same: Vec<_> = root.children().filter(|n| n.has_tag_name((space, name))).collect();
    if !same.is_empty() {
        let mut out = raw.to_owned();
        for (i, n) in same.iter().enumerate().rev() {
            out.replace_range(n.range(), if i == 0 { &new } else { "" });
        }
        return Ok(out);
    }
    let range = root.range();
    let own = &raw[range.clone()];
    if let Some(open) = own.strip_suffix("/>") {
        let tag = own[1..]
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .ok_or_else(bad)?;
        return Ok(format!(
            "{}{open}>{new}</{tag}>{}",
            &raw[..range.start],
            &raw[range.end..]
        ));
    }
    let at = range.start + own.rfind("</").ok_or_else(bad)?;
    Ok(format!("{}{new}{}", &raw[..at], &raw[at..]))
}
fn part(parts: &mut Parts, kind: &str, name: &str, content: &str, blank: String) -> Result<String> {
    if let Some(found) = find(parts, kind) {
        return Ok(found);
    }
    if parts.iter().any(|p| p.0.eq_ignore_ascii_case(name)) || xml(parts, TYPES)?.contains(&format!("\"/{name}\"")) {
        return Err(bad());
    }
    if !super::has(parts, ROOT) {
        set(parts, ROOT, rels(&[]));
    }
    let base = if kind == "/core-properties" {
        "http://schemas.openxmlformats.org/package/2006/relationships/metadata"
    } else {
        REL
    };
    let id = (1..)
        .map(|n| format!("rAbout{n}"))
        .find(|id| !xml(parts, ROOT).unwrap_or_default().contains(&format!("\"{id}\"")));
    append(
        parts,
        ROOT,
        "Relationships",
        &format!(
            r#"<Relationship Id="{}" Type="{base}{kind}" Target="{name}"/>"#,
            id.ok_or_else(bad)?
        ),
    )?;
    append(
        parts,
        TYPES,
        "Types",
        &format!(r#"<Override PartName="/{name}" ContentType="{content}"/>"#),
    )?;
    set(parts, name, blank);
    Ok(name.to_owned())
}
/// Says whether anything has changed.
pub(super) fn write(parts: &mut Parts, about: &About) -> Result<bool> {
    let old = read(parts);
    if *about == old {
        return Ok(false);
    }
    let core = [
        (DC, "title", &old.title, &about.title),
        (DC, "subject", &old.subject, &about.subject),
        (DC, "creator", &old.author, &about.author),
        (CORE, "keywords", &old.keywords, &about.keywords),
        (CORE, "category", &old.category, &about.category),
        (DC, "description", &old.remarks, &about.remarks),
        (CORE, "lastModifiedBy", &old.changed_by, &about.changed_by),
    ];
    let app = [
        (APP, "Company", &old.company, &about.company),
        (APP, "Manager", &old.manager, &about.manager),
    ];
    let changed = |list: &[(&str, &str, &String, &String)]| list.iter().any(|(_, _, was, now)| was != now);
    for (_, _, was, now) in core.iter().chain(&app) {
        if was != now && (now.len() > LONGEST || now.chars().any(char::is_control)) {
            return Err(super::FfError::invalid(
                "Use up to 1,024 characters on one line for each detail.",
            ));
        }
    }
    let mut apply = |list: &[(&str, &str, &String, &String)], kind, name, content, blank| -> Result<()> {
        let name = part(parts, kind, name, content, blank)?;
        let mut raw = xml(parts, &name)?.to_owned();
        for (space, tag, was, now) in list {
            if was != now {
                raw = put(&raw, space, tag, now)?;
            }
        }
        tree(&raw)?;
        set(parts, &name, raw);
        Ok(())
    };
    if changed(&core) {
        apply(
            &core,
            "/core-properties",
            "docProps/core.xml",
            "application/vnd.openxmlformats-package.core-properties+xml",
            format!(r#"{HEAD}<cp:coreProperties xmlns:cp="{CORE}"></cp:coreProperties>"#),
        )?;
    }
    if changed(&app) {
        apply(
            &app,
            "/extended-properties",
            "docProps/app.xml",
            "application/vnd.openxmlformats-officedocument.extended-properties+xml",
            format!(r#"{HEAD}<Properties xmlns="{APP}"></Properties>"#),
        )?;
    }
    if about.custom != old.custom {
        let name = find(parts, "/custom-properties")
            .filter(|_| about.custom == 0)
            .ok_or_else(bad)?;
        set(
            parts,
            &name,
            format!(r#"{HEAD}<Properties xmlns="{CUSTOM}"></Properties>"#),
        );
    }
    if read(parts) != *about {
        return Err(bad());
    }
    Ok(true)
}
