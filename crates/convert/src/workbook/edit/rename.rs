//! A new sheet name is carried into the formulas, named ranges and links that use the sheet. Nothing else in them
//! changes. Objects that refer to the sheet in another way stop the change.
use super::*;
use std::ops::Range;

/// The longest formula a workbook can hold.
const FORMULA: usize = 8192;

/// Put new sheet names into a formula. Words in quotation marks, other workbooks and table columns stay as they are.
fn swap(src: &str, name_of: &dyn Fn(&str) -> Option<String>) -> Result<String> {
    let b = src.as_bytes();
    let word = |i: usize| {
        b.get(i)
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'\\' | b'?') || *c >= 0x80)
    };
    let run = |mut i: usize| {
        while word(i) {
            i += 1;
        }
        i
    };
    // Two names with a colon between them stand for all sheets from the first to the last.
    let renamed = |names: &str| {
        let mut hit = false;
        let names: Vec<String> = names
            .split(':')
            .map(|old| {
                name_of(old).map_or_else(
                    || old.to_owned(),
                    |new| {
                        hit = true;
                        new
                    },
                )
            })
            .collect();
        hit.then(|| written(&names))
    };
    let mut out = String::new();
    let (mut i, mut last) = (0, 0);
    while i < b.len() {
        let start = i;
        match b[i] {
            b'"' => i = closing(b, i)?,
            b'[' => i = bracket(b, i)?,
            b'#' => {
                // An error such as #REF! ends like a sheet name.
                i += 1;
                while b.get(i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'/') {
                    i += 1;
                }
                i += usize::from(i > start + 1 && matches!(b.get(i), Some(b'!' | b'?')));
            }
            b'\'' => {
                i = closing(b, i)?;
                let inner = src[start + 1..i - 1].replace("''", "'");
                if b.get(i) == Some(&b'!') && !inner.contains('[') {
                    if let Some(new) = renamed(&inner) {
                        out.push_str(&src[last..start]);
                        out.push_str(&new);
                        last = i;
                    }
                }
            }
            _ if word(i) => {
                i = run(i);
                let before = start.checked_sub(1).map(|at| b[at]);
                // A cell address before the colon starts a range of cells. Excel quotes a sheet with such a name.
                if b.get(i) == Some(&b':')
                    && !matches!(before, Some(b'!' | b'$'))
                    && crate::builtin::xlsx::cell_at(&src[start..i]).is_none()
                {
                    let end = run(i + 1);
                    if end > i + 1 && b.get(end) == Some(&b'!') {
                        i = end;
                    }
                }
                if b.get(i) == Some(&b'!') && before != Some(b']') {
                    if let Some(new) = renamed(&src[start..i]) {
                        out.push_str(&src[last..start]);
                        out.push_str(&new);
                        last = i;
                    }
                }
            }
            _ => i += 1,
        }
    }
    out.push_str(&src[last..]);
    Ok(out)
}
/// The place after a quoted part. A doubled mark inside stands for the mark itself.
pub(super) fn closing(b: &[u8], start: usize) -> Result<usize> {
    let mut i = start + 1;
    while i < b.len() {
        if b[i] == b[start] {
            if b.get(i + 1) != Some(&b[start]) {
                return Ok(i + 1);
            }
            i += 1;
        }
        i += 1;
    }
    Err(unsupported())
}
pub(super) fn bracket(b: &[u8], start: usize) -> Result<usize> {
    let (mut i, mut depth) = (start, 0usize);
    while i < b.len() {
        match b[i] {
            b'\'' => i += 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    Err(unsupported())
}
/// Quote a name that could be read as anything but a name.
fn written(names: &[String]) -> String {
    let plain = |s: &str| {
        let upper = s.to_ascii_uppercase();
        let relative = upper.starts_with(['R', 'C']) && upper.bytes().all(|b| b.is_ascii_digit() || b"RC".contains(&b));
        s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && crate::builtin::xlsx::cell_at(s).is_none()
            && !relative
            && !matches!(upper.as_str(), "TRUE" | "FALSE")
    };
    let all = names.join(":");
    if names.iter().all(|s| plain(s)) {
        all
    } else {
        format!("'{}'", all.replace('\'', "''"))
    }
}
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}
/// A formula as it reads after sheets were renamed, given as pairs of an old and a new name. A formula that can't be
/// read stays as it is.
pub fn rename_sheets(formula: &str, names: &[(String, String)]) -> String {
    if !formula.contains('!') {
        return formula.to_owned();
    }
    let new = |name: &str| {
        names
            .iter()
            .find(|(old, _)| same(old, name))
            .map(|(_, new)| new.clone())
    };
    swap(formula, &new).unwrap_or_else(|_| formula.to_owned())
}

fn refuse(has: &str) -> FfError {
    metadata::refused("renamed", has)
}
/// One formula in the file. Nothing is returned when it doesn't use the sheet.
pub(super) fn formula(src: &str, old: &str, new: &str) -> Result<Option<String>> {
    let upper = src.to_ascii_uppercase();
    if upper.contains("INDIRECT(") || upper.contains("SHEET(") {
        return Err(refuse(
            "a formula with INDIRECT or SHEET, which can name a sheet in text",
        ));
    }
    if !src.contains('!') {
        return Ok(None);
    }
    let name = old.to_lowercase();
    if src
        .split('"')
        .skip(1)
        .step_by(2)
        .any(|text| text.contains('!') && text.to_lowercase().contains(&name))
    {
        return Err(refuse("a formula that names this sheet in text"));
    }
    let next = swap(src, &|s| same(s, old).then(|| new.to_owned()))?;
    if next.len() > FORMULA {
        return Err(large());
    }
    Ok((next != src).then_some(next))
}
/// A formula as the text of an element. Quotation marks need no escape there, and stay as Excel writes them.
pub(super) fn text(formula: &str) -> String {
    x(formula).replace("&quot;", "\"")
}
/// Where the text of an element without other content stands in the source.
pub(super) fn text_range(src: &str, n: El) -> Result<Range<usize>> {
    let mut kids = n.children();
    let only = kids.next().filter(|c| c.is_text()).ok_or_else(unsupported)?;
    if kids.next().is_some() || src[n.range()].contains("<![") {
        return Err(unsupported());
    }
    Ok(only.range())
}
/// A worksheet or a table with the new name in its formulas and links.
fn sheet(src: &str, old: &str, new: &str) -> Result<Option<String>> {
    if !["!", "INDIRECT(", "SHEET(", "dataRef"].iter().any(|s| src.contains(s)) {
        return Ok(None);
    }
    let d = tree(src)?;
    let mut changes = Vec::new();
    for n in d.descendants().filter(|n| n.is_element()) {
        if n.is("dataRef") && n.at("sheet").is_some_and(|s| same(s, old)) {
            return Err(refuse("a summary of several sheets that uses this one"));
        }
        if let Some(link) = n.attribute_node("location") {
            if let Some(next) = formula(link.value(), old, new)? {
                changes.push((link.range(), format!(r#"location="{}""#, x(&next))));
            }
        }
        if matches!(
            n.tag_name().name(),
            "f" | "formula" | "formula1" | "formula2" | "calculatedColumnFormula" | "totalsRowFormula"
        ) {
            if let Some(next) = formula(&n.words(), old, new)? {
                changes.push((text_range(src, n)?, text(&next)));
            }
        }
    }
    if changes.is_empty() {
        Ok(None)
    } else {
        patch(src, changes).map(Some)
    }
}
/// Whether a part with its own way of writing references uses the sheet.
fn uses(text: &str, name: &str) -> bool {
    let mut words = String::new();
    if let Ok(d) = tree(text) {
        for n in d.descendants() {
            for a in n.attributes() {
                words.push_str(&format!("\"{}\"\n", a.value()));
            }
            if n.is_text() {
                words.push_str(n.text().unwrap_or_default());
                words.push('\n');
            }
        }
    } else {
        words = text
            .replace("&apos;", "'")
            .replace("&#39;", "'")
            .replace("&quot;", "\"")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&");
    }
    let words = words.to_lowercase().replace("''", "'");
    let name = name.to_lowercase();
    [
        format!("{name}!"),
        format!("{name}'!"),
        format!("{name}:"),
        format!("\"{name}\""),
    ]
    .iter()
    .any(|s| words.contains(s))
}
/// Carry a new name through the sheets and tables, after every other part was checked.
pub(super) fn carry(book: &mut Book, changed: &mut HashMap<String, String>, old: &str, new: &str) -> Result<()> {
    let sheets: Vec<String> = book.sheets.iter().map(|(_, path)| path.clone()).collect();
    let known: HashSet<String> = sheets.iter().map(|s| s.to_lowercase()).collect();
    let mut formulas = sheets;
    let mut charts = Vec::new();
    let mut budget = 256usize << 20;
    for path in book.pack.names() {
        let path = path.to_lowercase();
        if !path.starts_with("xl/") || known.contains(&path) || path.contains("/_rels/") {
            continue;
        }
        if path.starts_with("xl/tables/") {
            formulas.push(path);
            continue;
        }
        let harmless = [
            "xl/workbook.xml",
            "xl/sharedstrings.xml",
            "xl/styles.xml",
            "xl/calcchain.xml",
            "xl/metadata.xml",
            "xl/theme/",
            "xl/media/",
            "xl/comments",
            "xl/threadedcomments/",
            "xl/persons/",
            "xl/externallinks/",
            "xl/embeddings/",
            "xl/printersettings/",
        ];
        if harmless.iter().any(|s| path.starts_with(s)) {
            continue;
        }
        if path.ends_with(".bin") {
            return Err(refuse("macros or another part that can't be checked"));
        }
        let text = metadata::part(book, changed, &path)?;
        budget = budget.checked_sub(text.len()).ok_or_else(large)?;
        if path.starts_with("xl/charts/chart") {
            // A chart names its cells in formulas. One that uses the sheet in another way is not guessed at.
            // The new name can contain the old one, so another name stands in for it while the rest is checked.
            let rest = sheet(&text, old, "\u{e000}")?;
            let next = sheet(&text, old, new)?;
            if !uses(rest.as_ref().unwrap_or(&text), old) {
                if let Some(next) = next {
                    charts.push((path, next));
                }
                continue;
            }
        }
        if uses(&text, old) {
            return Err(refuse(if path.starts_with("xl/chart") {
                "a chart that uses this sheet"
            } else if path.starts_with("xl/pivot") {
                "a pivot table that uses this sheet"
            } else {
                "a shape, a control or a data connection that uses this sheet"
            }));
        }
    }
    for path in formulas {
        let text = metadata::part(book, changed, &path)?;
        budget = budget.checked_sub(text.len()).ok_or_else(large)?;
        if let Some(next) = sheet(&text, old, new)? {
            changed.insert(path, next);
        }
    }
    changed.extend(charts);
    Ok(())
}
