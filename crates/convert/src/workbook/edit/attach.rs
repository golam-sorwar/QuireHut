//! Links and comments of cells. A comment lives in a part of its own, with a drawing that gives it a place.
use super::{metadata::part, structure::Change, *};
use crate::ooxml::{HEAD, REL};

const TYPES: &str = "[Content_Types].xml";
/// The order in which a worksheet lists its parts. A file in another order is refused by Excel.
const ORDER: [&str; 39] = [
    "sheetPr",
    "dimension",
    "sheetViews",
    "sheetFormatPr",
    "cols",
    "sheetData",
    "sheetCalcPr",
    "sheetProtection",
    "protectedRanges",
    "scenarios",
    "autoFilter",
    "sortState",
    "dataConsolidate",
    "customSheetViews",
    "mergeCells",
    "phoneticPr",
    "conditionalFormatting",
    "dataValidations",
    "hyperlinks",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
    "customProperties",
    "cellWatches",
    "ignoredErrors",
    "smartTags",
    "drawing",
    "legacyDrawing",
    "legacyDrawingHF",
    "drawingHF",
    "picture",
    "oleObjects",
    "controls",
    "webPublishItems",
    "tableParts",
    "extLst",
];
/// The place of a part in that order. A newer Excel wraps some parts, such as the controls of a form, so that an older
/// one can pass over them. What is in the wrapper decides.
fn rank(part: El) -> Option<usize> {
    let known = |e: El| ORDER.iter().position(|name| e.is(name));
    if !part.is("AlternateContent") {
        return known(part);
    }
    let ways = part.children().filter(|c| c.is_element());
    ways.flat_map(|way| way.children().filter(|c| c.is_element()))
        .find_map(known)
}
/// Puts a part of a worksheet in place of the one it has, or where the format wants it. An empty text removes it.
pub(super) fn place(src: &str, root: El, name: &str, xml: String) -> Result<String> {
    if let Some(old) = root.kid(name) {
        return patch(src, vec![(old.range(), xml)]);
    }
    let own = ORDER.iter().position(|o| *o == name);
    let later = |c: &El| c.is_element() && rank(*c).is_some_and(|r| Some(r) > own);
    let at = match root.children().find(later) {
        Some(next) => next.range().start,
        None => src.rfind("</").ok_or_else(unsupported)?,
    };
    patch(src, vec![(at..at, xml)])
}

struct Parts {
    /// The list of relations of the sheet, and where it is.
    rels: String,
    path: String,
    comments: Option<String>,
    drawing: Option<String>,
}
pub(crate) fn beside(sheet: &str) -> Result<String> {
    let (dir, file) = sheet.rsplit_once('/').ok_or_else(unsupported)?;
    Ok(format!("{dir}/_rels/{file}.rels"))
}
pub(super) fn full(target: &str) -> Result<String> {
    if let Some(root) = target.strip_prefix('/') {
        return Ok(root.to_owned());
    }
    let rest = target.strip_prefix("../").ok_or_else(unsupported)?;
    if rest.contains("..") {
        return Err(unsupported());
    }
    Ok(format!("xl/{rest}"))
}
/// Where the relations of a part are kept, and the list, which is empty for a part without any.
pub(super) fn beside_sheet(
    book: &mut Book,
    changed: &HashMap<String, String>,
    sheet: &str,
) -> Result<(String, String)> {
    let path = beside(sheet)?;
    // The names of a package may have capital letters, and a changed part takes the place of the one with its name.
    let own = book.pack.written(&path);
    let known = changed.contains_key(&path) || own.is_some();
    let path = own.unwrap_or(path);
    let rels = if known {
        part(book, changed, &path)?
    } else {
        format!(r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>"#)
    };
    Ok((path, rels))
}
/// Takes a part out of the workbook, with its kind and the relations of its own. Gives back what the file has of it.
pub(super) fn forget(book: &mut Book, changed: &mut HashMap<String, String>, path: &str) -> Result<Vec<String>> {
    forget_all(book, changed, &[path])
}
/// The same for several parts, which reads the list of all parts only once.
pub(super) fn forget_all(
    book: &mut Book,
    changed: &mut HashMap<String, String>,
    paths: &[&str],
) -> Result<Vec<String>> {
    let types = part(book, changed, TYPES)?;
    let own: HashSet<String> = paths.iter().map(|p| format!("/{p}").to_ascii_lowercase()).collect();
    let doc = tree(&types)?;
    let kinds = doc.root_element().kids("Override");
    let gone = kinds
        .filter(|o| o.at("PartName").is_some_and(|p| own.contains(&p.to_ascii_lowercase())))
        .map(|o| (o.range(), String::new()));
    changed.insert(TYPES.into(), patch(&types, gone.collect())?);
    let mut removed = vec![];
    for path in paths {
        for name in [path.to_string(), beside(path)?] {
            changed.remove(&name);
            // One that was only made in this change is not in the file yet.
            if let Some(name) = book.pack.written(&name) {
                changed.remove(&name);
                removed.push(name);
            }
        }
    }
    Ok(removed)
}
fn parts(book: &mut Book, changed: &HashMap<String, String>, sheet: &str) -> Result<Parts> {
    let (path, rels) = beside_sheet(book, changed, sheet)?;
    let mut found = Parts {
        path,
        comments: None,
        drawing: None,
        rels: String::new(),
    };
    let doc = tree(&rels)?;
    for rel in doc.root_element().kids("Relationship") {
        let kind = rel.at("Type").ok_or_else(unsupported)?.rsplit('/').next().unwrap_or("");
        let slot = match kind {
            "comments" => &mut found.comments,
            "vmlDrawing" => &mut found.drawing,
            "threadedComment" => {
                return Err(FfError::invalid(
                    "This sheet has a conversation from a newer Excel. Its comments stay as they are.",
                ))
            }
            _ => continue,
        };
        if slot.replace(full(rel.at("Target").ok_or_else(unsupported)?)?).is_some() {
            return Err(unsupported());
        }
    }
    found.rels = rels;
    Ok(found)
}
/// Every part beside a sheet that may move with its rows and columns: links, comments, pictures, charts, tables and
/// saved views, nothing else.
pub(super) fn movable(book: &mut Book, changed: &HashMap<String, String>, sheet: &str) -> Result<bool> {
    let found = parts(book, changed, sheet)?;
    let doc = tree(&found.rels)?;
    let known = doc.root_element().kids("Relationship").all(|rel| {
        let kind = rel.at("Type").and_then(|t| t.rsplit('/').next());
        matches!(
            kind,
            Some("hyperlink" | "comments" | "vmlDrawing" | "drawing" | "table" | views::KIND)
        )
    });
    Ok(known && found.comments.is_some() == found.drawing.is_some())
}
pub(super) fn relate(rels: &str, kind: &str, target: &str, outside: bool) -> Result<(String, String)> {
    let doc = tree(rels)?;
    let root = doc.root_element();
    let id = (1..)
        .map(|n| format!("rQh{n}"))
        .find(|id| !root.kids("Relationship").any(|r| r.at("Id") == Some(id)))
        .ok_or_else(unsupported)?;
    let mode = if outside { r#" TargetMode="External""# } else { "" };
    // Newer parts have a kind with an address of its own.
    let kind = match kind.contains("://") {
        true => kind.to_owned(),
        false => format!("{REL}/{kind}"),
    };
    let item = format!(
        r#"<Relationship Id="{id}" Type="{kind}" Target="{}"{mode}/>"#,
        x(target)
    );
    Ok((
        patch(rels, vec![(root.range(), append_to(rels, root, &item, &[])?)])?,
        id,
    ))
}
/// Whether a link may be written: a web page, a letter or a place in this workbook.
pub fn checked(address: &str) -> Result<()> {
    let lower = address.to_ascii_lowercase();
    let known = ["https://", "http://", "mailto:"]
        .iter()
        .any(|s| lower.starts_with(s) && lower.len() > s.len())
        && !address.contains(char::is_whitespace);
    let inside = address.strip_prefix('#').is_some_and(|s| !s.is_empty());
    if (known || inside) && address.len() <= 2048 && !address.chars().any(char::is_control) {
        return Ok(());
    }
    Err(FfError::invalid(
        "Enter a web address, an email address or a place such as #Sheet1!A1.",
    ))
}
pub(super) fn link(
    book: &mut Book,
    changed: &mut HashMap<String, String>,
    sheet: &str,
    at: Coord,
    address: &str,
) -> Result<()> {
    let src = part(book, changed, sheet)?;
    let doc = tree(&src)?;
    let root = doc.root_element();
    let mut kept = String::new();
    let mut count = 0;
    for old in root.kids("hyperlinks").flat_map(|l| l.kids("hyperlink")) {
        let [r, c, b, d] = old
            .at("ref")
            .and_then(crate::builtin::xlsx::area)
            .ok_or_else(unsupported)?;
        if (r + 1..=b + 1).contains(&at.0) && (c + 1..=d + 1).contains(&at.1) {
            if (r, c) != (b, d) {
                return Err(FfError::invalid(
                    "This cell shares its link with others. The link stays as it is.",
                ));
            }
            continue;
        }
        count += 1;
        kept.push_str(&src[old.range()]);
    }
    if count >= 65_530 {
        return Err(large());
    }
    if !address.is_empty() {
        checked(address)?;
        let cell = super::address(at);
        if let Some(inside) = address.strip_prefix('#') {
            kept.push_str(&format!(r#"<hyperlink ref="{cell}" location="{}"/>"#, x(inside)));
        } else {
            let found = parts(book, changed, sheet)?;
            let (rels, id) = relate(&found.rels, "hyperlink", address, true)?;
            kept.push_str(&format!(r#"<hyperlink xmlns:r="{REL}" ref="{cell}" r:id="{id}"/>"#));
            changed.insert(found.path, rels);
        }
    }
    let list = if kept.is_empty() {
        String::new()
    } else {
        format!("<hyperlinks>{kept}</hyperlinks>")
    };
    // The prefixes of a list are those of the sheet, and stay known there.
    if let Some(old) = root.kid("hyperlinks") {
        if old.namespaces().count() != root.namespaces().count() {
            return Err(unsupported());
        }
    }
    let next = place(&src, root, "hyperlinks", list)?;
    changed.insert(sheet.to_owned(), next);
    Ok(())
}

fn shape(at: Coord, id: usize, spaces: &str) -> String {
    let (row, column) = (at.0 - 1, at.1 - 1);
    let (left, top) = (column + 1, row.saturating_sub(1));
    let (right, bottom) = (left + 2, top + 5);
    format!(
        r##"<v:shape{spaces} id="_x0000_s{id}" type="#_x0000_t202" style="position:absolute;margin-left:80pt;margin-top:5pt;width:120pt;height:70pt;z-index:1;visibility:hidden" fillcolor="#ffffe1" o:insetmode="auto"><v:fill color2="#ffffe1"/><v:shadow on="t" color="black" obscured="t"/><v:path o:connecttype="none"/><v:textbox style="mso-direction-alt:auto"><div style="text-align:left"></div></v:textbox><x:ClientData ObjectType="Note"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{left}, 15, {top}, 2, {right}, 15, {bottom}, 4</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>{row}</x:Row><x:Column>{column}</x:Column></x:ClientData></v:shape>"##
    )
}
/// The shape of each comment with the cell it belongs to.
fn shapes<'a, 'i>(root: El<'a, 'i>) -> Result<Vec<(El<'a, 'i>, El<'a, 'i>, Coord)>> {
    let mut list = Vec::new();
    for shape in root.kids("shape") {
        let Some(data) = shape.kid("ClientData").filter(|d| d.at("ObjectType") == Some("Note")) else {
            return Err(unsupported());
        };
        let number = |name| {
            data.kid(name)
                .and_then(|n| n.words().trim().parse::<usize>().ok())
                .filter(|n| *n < 1_048_576)
                .ok_or_else(unsupported)
        };
        list.push((shape, data, (number("Row")? + 1, number("Column")? + 1)));
    }
    Ok(list)
}
pub(super) fn note(
    book: &mut Book,
    changed: &mut HashMap<String, String>,
    sheet: &str,
    at: Coord,
    text: &str,
) -> Result<()> {
    if text.encode_utf16().count() > 8000 || text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t')) {
        return Err(FfError::invalid("A comment can have up to 8,000 characters."));
    }
    let found = parts(book, changed, sheet)?;
    let cell = address(at);
    let (list, drawing) = match (found.comments, found.drawing) {
        (Some(list), Some(drawing)) => (list, drawing),
        (None, None) if text.is_empty() => return Ok(()),
        (None, None) => {
            let src = part(book, changed, sheet)?;
            let doc = tree(&src)?;
            if doc.root_element().kid("legacyDrawing").is_some() {
                return Err(unsupported());
            }
            let names: HashSet<String> = book
                .pack
                .names()
                .iter()
                .map(|n| n.to_lowercase())
                .chain(changed.keys().map(|n| n.to_lowercase()))
                .collect();
            let n = (1..100_000)
                .find(|n| {
                    !names.contains(&format!("xl/comments{n}.xml"))
                        && !names.contains(&format!("xl/drawings/vmldrawing{n}.vml"))
                })
                .ok_or_else(large)?;
            let (list, drawing) = (format!("xl/comments{n}.xml"), format!("xl/drawings/vmlDrawing{n}.vml"));
            let (rels, _) = relate(&found.rels, "comments", &format!("../comments{n}.xml"), false)?;
            let (rels, id) = relate(&rels, "vmlDrawing", &format!("../drawings/vmlDrawing{n}.vml"), false)?;
            changed.insert(found.path, rels);
            let types = part(book, changed, TYPES)?;
            let doc_types = tree(&types)?;
            let root = doc_types.root_element();
            let mut extra = format!(
                r#"<Override PartName="/{list}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml"/>"#
            );
            if !root
                .kids("Default")
                .any(|d| d.at("Extension").is_some_and(|e| e.eq_ignore_ascii_case("vml")))
            {
                extra.insert_str(
                    0,
                    r#"<Default Extension="vml" ContentType="application/vnd.openxmlformats-officedocument.vmlDrawing"/>"#,
                );
            }
            let types = patch(&types, vec![(root.range(), append_to(&types, root, &extra, &[])?)])?;
            changed.insert(TYPES.into(), types);
            let mark = format!(r#"<legacyDrawing xmlns:r="{REL}" r:id="{id}"/>"#);
            let next = place(&src, doc.root_element(), "legacyDrawing", mark)?;
            changed.insert(sheet.to_owned(), next);
            changed.insert(
                list.clone(),
                format!(
                    r#"{HEAD}<comments xmlns="{NS}"><authors><author></author></authors><commentList/></comments>"#
                ),
            );
            changed.insert(
                drawing.clone(),
                r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout><v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/><v:path gradientshapeok="t" o:connecttype="rect"/></v:shapetype></xml>"##.into(),
            );
            (list, drawing)
        }
        _ => return Err(unsupported()),
    };
    let src = part(book, changed, &list)?;
    let doc = tree(&src)?;
    let root = doc.root_element();
    let group = root.kid("commentList").ok_or_else(unsupported)?;
    if root.lookup_namespace_uri(None) != Some(NS) {
        return Err(unsupported());
    }
    let own = group.kids("comment").find(|c| c.at("ref") == Some(&cell));
    let mut changes = Vec::new();
    if !text.is_empty() {
        let body = format!(r#"<text><r><t xml:space="preserve">{}</t></r></text>"#, escaped(text)?);
        if let Some(old) = own {
            // The author and everything else about the comment stay.
            let words = old.kid("text").ok_or_else(unsupported)?;
            changes.push((words.range(), body));
        } else {
            let item = format!(r#"<comment ref="{cell}" authorId="0">{body}</comment>"#);
            if root.kid("authors").and_then(|a| a.kid("author")).is_none() {
                return Err(unsupported());
            }
            changes.push((group.range(), append_to(&src, group, &item, &[])?));
        }
    } else if let Some(old) = own {
        changes.push((old.range(), String::new()));
    } else {
        return Ok(());
    }
    let next = patch(&src, changes)?;
    changed.insert(list, next);
    if own.is_some() && !text.is_empty() {
        // The words changed and the place did not.
        return Ok(());
    }
    let src = part(book, changed, &drawing)?;
    let doc = tree(&src)?;
    let root = doc.root_element();
    let list = shapes(root)?;
    let next = if text.is_empty() {
        let gone = list
            .iter()
            .filter(|(_, _, c)| *c == at)
            .map(|(shape, ..)| (shape.range(), String::new()))
            .collect();
        patch(&src, gone)?
    } else {
        let id = (1025..)
            .find(|n| !src.contains(&format!("_x0000_s{n}\"")))
            .ok_or_else(large)?;
        let end = src.rfind("</").ok_or_else(unsupported)?;
        // Other programs give these spaces names of their own. Then the shape says itself what it means.
        let mut spaces = String::new();
        for (prefix, space) in [("v", "vml"), ("o", "office:office"), ("x", "office:excel")] {
            let space = format!("urn:schemas-microsoft-com:{space}");
            if root.lookup_namespace_uri(Some(prefix)) != Some(&space) {
                spaces.push_str(&format!(r#" xmlns:{prefix}="{space}""#));
            }
        }
        patch(&src, vec![(end..end, shape(at, id, &spaces))])?
    };
    changed.insert(drawing, next);
    Ok(())
}

/// Moves links, comments, pictures, charts and saved views along with the rows and columns of their sheet.
pub(super) fn shift(book: &mut Book, changed: &mut HashMap<String, String>, sheet: &str, change: Change) -> Result<()> {
    super::figure::shift(book, changed, sheet, change)?;
    views::shift(book, changed, sheet, change)?;
    let found = parts(book, changed, sheet)?;
    let (Some(list), Some(drawing)) = (found.comments, found.drawing) else {
        return Ok(());
    };
    let moved = |(r, c): Coord| -> Result<Option<Coord>> {
        Ok(if change.row {
            change.remap(r)?.map(|r| (r, c))
        } else {
            change.remap(c)?.map(|c| (r, c))
        })
    };
    let src = part(book, changed, &list)?;
    let doc = tree(&src)?;
    let mut changes = Vec::new();
    for item in doc.root_element().kids("commentList").flat_map(|l| l.kids("comment")) {
        let node = item.attribute_node("ref").ok_or_else(unsupported)?;
        let (r, c) = crate::builtin::xlsx::cell_at(node.value()).ok_or_else(unsupported)?;
        match moved((r + 1, c + 1))? {
            Some(at) => changes.push((node.range(), format!(r#"ref="{}""#, address(at)))),
            None => changes.push((item.range(), String::new())),
        }
    }
    let next = patch(&src, changes)?;
    changed.insert(list, next);
    let src = part(book, changed, &drawing)?;
    let doc = tree(&src)?;
    let mut changes = Vec::new();
    let write = |node: El, text: String| -> Result<(std::ops::Range<usize>, String)> {
        let raw = &src[node.range()];
        let start = raw.find('>').ok_or_else(unsupported)? + 1;
        let end = raw.rfind("</").ok_or_else(unsupported)?;
        Ok((node.range().start + start..node.range().start + end, text))
    };
    for (shape, data, at) in shapes(doc.root_element())? {
        let Some(next) = moved(at)? else {
            changes.push((shape.range(), String::new()));
            continue;
        };
        if next == at {
            continue;
        }
        let (name, old, new) = if change.row {
            ("Row", at.0, next.0)
        } else {
            ("Column", at.1, next.1)
        };
        changes.push(write(data.kid(name).ok_or_else(unsupported)?, (new - 1).to_string())?);
        if let Some(anchor) = data.kid("Anchor") {
            let mut numbers: Vec<i64> = anchor
                .words()
                .split(',')
                .map(|n| n.trim().parse().map_err(|_| unsupported()))
                .collect::<Result<_>>()?;
            if numbers.len() != 8 {
                return Err(unsupported());
            }
            let first = usize::from(change.row) * 2;
            for i in [first, first + 4] {
                numbers[i] = (numbers[i] + new as i64 - old as i64).max(0);
            }
            let text: Vec<_> = numbers.iter().map(i64::to_string).collect();
            changes.push(write(anchor, text.join(", "))?);
        }
    }
    let next = patch(&src, changes)?;
    changed.insert(drawing, next);
    Ok(())
}
