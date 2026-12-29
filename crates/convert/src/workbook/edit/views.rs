//! Writes saved filter views in the form of newer versions of Excel, and moves them with rows and columns. A view that
//! is not understood here is never written again: it keeps its bytes, or the change is refused.
use super::{
    attach::{beside_sheet, full, place, relate},
    metadata::{part, remove_item},
    structure::Change,
    *,
};
use crate::ooxml::HEAD;
use crate::workbook::views::{self, day_parts, pattern, Filter, View, VIEWS};

const TYPES: &str = "[Content_Types].xml";
pub(super) const KIND: &str = "namedSheetView";
const RELATION: &str = "http://schemas.microsoft.com/office/2019/04/relationships/namedSheetView";
const CONTENT: &str = "application/vnd.ms-excel.namedsheetviews+xml";
const SPACE: &str = "http://schemas.microsoft.com/office/spreadsheetml/2019/namedsheetviews";
/// The name spaces of the number that joins a filter with its views, and of the list of those an old program may skip.
const REVISION: &str = "http://schemas.microsoft.com/office/spreadsheetml/2014/revision";
const COMPATIBLE: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

fn taken() -> FfError {
    FfError::invalid("Another view of this sheet has this name. Choose a different one.")
}
/// The part with the views of a sheet, when it has one.
fn part_of(rels: &str) -> Result<Option<(String, String)>> {
    let doc = tree(rels)?;
    let mut found = doc
        .root_element()
        .kids("Relationship")
        .filter(|r| r.at("Type").is_some_and(|t| t.rsplit('/').next() == Some(KIND)));
    let Some(rel) = found.next() else { return Ok(None) };
    if found.next().is_some() || rel.at("TargetMode") == Some("External") {
        return Err(unsupported());
    }
    let id = rel.at("Id").ok_or_else(unsupported)?.to_owned();
    Ok(Some((id, full(rel.at("Target").ok_or_else(unsupported)?)?)))
}
/// A second number for something that belongs to a view, always the same one for the same view.
fn beside_id(id: &str) -> String {
    let turned = |c: char| match c.to_digit(16) {
        Some(n) => char::from_digit(15 - n, 16).unwrap_or('0').to_ascii_uppercase(),
        None => c,
    };
    let (first, rest) = id.split_at(9);
    first.chars().map(turned).collect::<String>() + rest
}
/// Makes sure that the sheet has a filter for its cells with a number the views can name, and returns the number.
fn filtered(src: &str, area: [usize; 4], fresh: String) -> Result<(String, String)> {
    let cells = format!("{}:{}", address((area[0], area[1])), address((area[2], area[3])));
    let doc = tree(src)?;
    let root = doc.root_element();
    if root.kid("tableParts").is_some() {
        return Err(unsupported());
    }
    if let Some(own) = root.kid("autoFilter") {
        let same = own
            .at("ref")
            .and_then(crate::builtin::xlsx::area)
            .map(|a| a.map(|n| n + 1))
            == Some(area);
        if !same || own.children().any(|c| c.is_element()) {
            return Err(FfError::invalid(
                "This sheet has another filter. The view was not saved.",
            ));
        }
        if let Some(id) = own.attribute((REVISION, "uid")).filter(|id| views::is_id(id)) {
            return Ok((src.to_owned(), id.to_owned()));
        }
        if own.attribute((REVISION, "uid")).is_some() {
            return Err(unsupported());
        }
    }
    let tag = root.range().start + "<worksheet".len();
    if !src[..tag].ends_with("<worksheet") {
        return Err(unsupported());
    }
    let mut spaces = String::new();
    let mut name = |space: &str, usual: &str| -> Result<String> {
        if let Some(known) = root.lookup_prefix(space).filter(|p| !p.is_empty()) {
            return Ok(known.to_owned());
        }
        if root.lookup_namespace_uri(Some(usual)).is_some() {
            return Err(unsupported());
        }
        spaces.push_str(&format!(r#" xmlns:{usual}="{space}""#));
        Ok(usual.to_owned())
    };
    let revision = name(REVISION, "xr")?;
    let mut changes = vec![];
    match root.attribute_node((COMPATIBLE, "Ignorable")) {
        Some(list) if list.value().split_ascii_whitespace().any(|p| p == revision) => {}
        Some(list) => {
            let end = list.range().end - 1;
            changes.push((end..end, format!(" {revision}")));
        }
        None => {
            let compatible = name(COMPATIBLE, "mc")?;
            spaces.push_str(&format!(r#" {compatible}:Ignorable="{revision}""#));
        }
    }
    changes.push((tag..tag, spaces));
    let next = patch(src, changes)?;
    let doc = tree(&next)?;
    let root = doc.root_element();
    let named = format!("{revision}:uid");
    let next = match root.kid("autoFilter") {
        Some(own) => patch(
            &next,
            vec![(
                own.range(),
                append_to(&next, own, "", &[(&named, Some(fresh.clone()))])?,
            )],
        )?,
        None => place(
            &next,
            root,
            "autoFilter",
            format!(r#"<autoFilter ref="{cells}" {named}="{fresh}"/>"#),
        )?,
    };
    Ok((next, fresh))
}
fn listed(f: &Filter) -> Result<String> {
    let mut items = String::new();
    for word in f.values.iter().filter(|w| !w.is_empty()) {
        items.push_str(&format!(r#"<x:filter val="{}"/>"#, x(word)));
    }
    for day in &f.days {
        let parts = day_parts(day).ok_or_else(invalid)?;
        let said: String = ["year", "month", "day"]
            .iter()
            .zip(&parts)
            .map(|(k, n)| format!(r#"{k}="{n}" "#))
            .collect();
        let whole = ["year", "month", "day"][parts.len() - 1];
        items.push_str(&format!(r#"<x:dateGroupItem {said}dateTimeGrouping="{whole}"/>"#));
    }
    let blank = f.op == "empty" || f.values.iter().any(String::is_empty);
    let blank = if blank { r#" blank="1""# } else { "" };
    Ok(format!("<x:filters{blank}>{items}</x:filters>"))
}
fn ruled(rules: &[&Filter]) -> Result<String> {
    let mut out = String::new();
    for f in rules {
        let (how, value) = match f.op.as_str() {
            "contains" => ("", x(&pattern(&f.value))),
            "filled" => (r#" operator="notEqual""#, " ".into()),
            "greater" => (r#" operator="greaterThan""#, x(&f.value)),
            "less" => (r#" operator="lessThan""#, x(&f.value)),
            _ => return Err(invalid()),
        };
        out.push_str(&format!(r#"<x:customFilter{how} val="{value}"/>"#));
    }
    let both = if rules.len() > 1 { r#" and="1""# } else { "" };
    Ok(format!("<x:customFilters{both}>{out}</x:customFilters>"))
}
fn render(id: &str, name: &str, view: &View, filter: &str) -> Result<String> {
    let [top, left, bottom, right] = view.area;
    let mut columns: BTreeMap<usize, Vec<&Filter>> = BTreeMap::new();
    for f in &view.filters {
        columns.entry(f.col).or_default().push(f);
    }
    let mut body = String::new();
    for (col, rules) in columns {
        let said = match rules[..] {
            [f] if matches!(f.op.as_str(), "any" | "empty") => listed(f)?,
            _ => ruled(&rules)?,
        };
        let at = col - left;
        body.push_str(&format!(
            r#"<columnFilter colId="{at}"><filter colId="{at}">{said}</filter></columnFilter>"#
        ));
    }
    if !view.sort.is_empty() {
        body.push_str("<sortRules>");
        for s in &view.sort {
            let down = if s.desc { r#" descending="1""# } else { "" };
            let cells = format!("{}:{}", address((top + 1, s.col)), address((bottom, s.col)));
            body.push_str(&format!(
                r#"<sortRule colId="{}"><sortCondition{down} ref="{cells}"/></sortRule>"#,
                s.col - left
            ));
        }
        body.push_str("</sortRules>");
    }
    let cells = format!("{}:{}", address((top, left)), address((bottom, right)));
    Ok(format!(
        r#"<namedSheetView xmlns="{SPACE}" xmlns:x="{NS}" name="{}" id="{id}"><nsvFilter filterId="{filter}" ref="{cells}" tableId="0">{body}</nsvFilter></namedSheetView>"#,
        x(name)
    ))
}
/// Adds a view, writes it again, gives it another name, or takes it away when neither is said. A part that has no view
/// left goes from the file.
pub(super) fn put(
    book: &mut Book,
    changed: &mut HashMap<String, String>,
    sheet: &str,
    id: &str,
    name: Option<&str>,
    view: Option<&View>,
) -> Result<Vec<String>> {
    if !views::is_id(id) || view.is_some() && name.is_none() {
        return Err(invalid());
    }
    if let Some(name) = name {
        views::named(name)?;
    }
    let (rels_path, rels) = beside_sheet(book, changed, sheet)?;
    let known = part_of(&rels)?;
    let src = match &known {
        Some((_, target)) => part(book, changed, target)?,
        None => format!(r#"{HEAD}<namedSheetViews xmlns="{SPACE}"/>"#),
    };
    let doc = tree(&src)?;
    let root = doc.root_element();
    if !root.is("namedSheetViews") || root.lookup_namespace_uri(None) != Some(SPACE) {
        return Err(unsupported());
    }
    let list: Vec<_> = root.kids("namedSheetView").collect();
    let mut own = list.iter().filter(|v| v.at("id") == Some(id));
    let old = own.next().copied();
    if own.next().is_some() {
        return Err(unsupported());
    }
    if let Some(name) = name {
        let same =
            |v: &&El| v.at("id") != Some(id) && v.at("name").is_some_and(|n| views::word(n) == views::word(name));
        if list.iter().any(|v| same(&v)) {
            return Err(taken());
        }
    }
    let next = if let (Some(name), Some(view)) = (name, view) {
        view.check()?;
        if old.is_none() && list.len() >= VIEWS {
            return Err(FfError::invalid("A sheet can have up to 100 views. Delete one first."));
        }
        let (text, filter) = filtered(&part(book, changed, sheet)?, view.area, beside_id(id))?;
        changed.insert(sheet.to_owned(), text);
        let item = render(id, name, view, &filter)?;
        match old {
            Some(old) => patch(&src, vec![(old.range(), item)])?,
            // Before a part for extensions, which comes last.
            None => match (list.last(), root.kid("extLst")) {
                (None, None) => patch(&src, vec![(root.range(), append_to(&src, root, &item, &[])?)])?,
                (Some(last), _) => patch(&src, vec![(last.range().end..last.range().end, item)])?,
                (None, Some(more)) => patch(&src, vec![(more.range().start..more.range().start, item)])?,
            },
        }
    } else {
        let old = old.ok_or_else(|| FfError::invalid("This view is no longer in the workbook."))?;
        match name {
            Some(name) => {
                let at = old.attribute_node("name").ok_or_else(unsupported)?;
                patch(&src, vec![(at.range(), format!(r#"name="{}""#, x(name)))])?
            }
            None if list.len() == 1 && root.kid("extLst").is_none() => {
                let (rid, target) = known.ok_or_else(unsupported)?;
                changed.insert(rels_path, remove_item(&rels, "Id", &rid)?);
                let types = part(book, changed, TYPES)?;
                changed.insert(TYPES.into(), remove_item(&types, "PartName", &format!("/{target}"))?);
                changed.remove(&target);
                let in_file = book.pack.names().contains(&target.to_lowercase());
                return Ok(if in_file { vec![target] } else { vec![] });
            }
            None => patch(&src, vec![(old.range(), String::new())])?,
        }
    };
    let target = match known {
        Some((_, target)) => target,
        None => {
            let target = figure::free(book, changed, "xl/namedSheetViews/namedSheetView")?;
            let (rels, _) = relate(&rels, RELATION, &target.replacen("xl/", "../", 1), false)?;
            changed.insert(rels_path, rels);
            let item = format!(r#"<Override PartName="/{target}" ContentType="{CONTENT}"/>"#);
            let types = part(book, changed, TYPES)?;
            changed.insert(TYPES.into(), metadata::add_item(&types, &item)?);
            target
        }
    };
    changed.insert(target, next);
    Ok(vec![])
}
fn cells(area: &str, change: Change, headings: bool) -> Result<Option<String>> {
    let old = crate::builtin::xlsx::area(area).ok_or_else(unsupported)?.map(|n| n + 1);
    let next = views::moved(old, change, headings)?;
    Ok(next.map(|[a, b, c, d]| match area.contains(':') {
        true => format!("{}:{}", address((a, b)), address((c, d))),
        false => address((a, b)),
    }))
}
/// The numbers of the columns of a filter, which count from its first cell, after a change.
fn renumbered(node: El, from: &str, to: &str, change: Change) -> Result<Option<usize>> {
    let left = |s: &str| crate::builtin::xlsx::area(s).map(|a| a[1] + 1).ok_or_else(unsupported);
    let old: usize = node.at("colId").and_then(|s| s.parse().ok()).ok_or_else(unsupported)?;
    let next = if change.row {
        Some(left(from)? + old)
    } else {
        change.remap(left(from)? + old)?
    };
    next.map(|n| n.checked_sub(left(to)?).ok_or_else(unsupported))
        .transpose()
}
/// The filter of a sheet with the rules of its columns.
pub(super) fn moved_filter(src: &str, node: El, change: Change) -> Result<String> {
    let area = node.at("ref").ok_or_else(unsupported)?;
    let Some(next) = cells(area, change, true)? else {
        return Ok(String::new());
    };
    let mut changes = vec![];
    for child in node.children().filter(|c| c.is_element()) {
        if child.is("filterColumn") {
            renumber(&mut changes, child, child, area, &next, change)?;
        } else if child.is("sortState") {
            moved_refs(&mut changes, child, child, change)?;
            for one in child.kids("sortCondition") {
                moved_refs(&mut changes, one, one, change)?;
            }
        }
    }
    let at = node.attribute_node("ref").ok_or_else(unsupported)?;
    changes.push((at.range(), format!(r#"ref="{next}""#)));
    let start = node.range().start;
    let own = changes
        .into_iter()
        .map(|(r, t)| (r.start - start..r.end - start, t))
        .collect();
    patch(&src[node.range()], own)
}
type Changes = Vec<(std::ops::Range<usize>, String)>;
/// Changes the number of a column in `node`. A column that is gone takes `whole` with it.
fn renumber(changes: &mut Changes, node: El, whole: El, from: &str, to: &str, change: Change) -> Result<()> {
    let at = node.attribute_node("colId").ok_or_else(unsupported)?;
    match renumbered(node, from, to, change)? {
        Some(n) => changes.push((at.range(), format!(r#"colId="{n}""#))),
        None => changes.push((whole.range(), String::new())),
    }
    Ok(())
}
fn moved_refs(changes: &mut Changes, node: El, whole: El, change: Change) -> Result<()> {
    let at = node.attribute_node("ref").ok_or_else(unsupported)?;
    match cells(at.value(), change, false)? {
        Some(next) => changes.push((at.range(), format!(r#"ref="{next}""#))),
        None => changes.push((whole.range(), String::new())),
    }
    Ok(())
}
/// Moves the views of a sheet along with its rows and columns.
pub(super) fn shift(book: &mut Book, changed: &mut HashMap<String, String>, sheet: &str, change: Change) -> Result<()> {
    let (_, rels) = beside_sheet(book, changed, sheet)?;
    let Some((_, target)) = part_of(&rels)? else {
        return Ok(());
    };
    let src = part(book, changed, &target)?;
    let doc = tree(&src)?;
    let mut changes = vec![];
    for filter in doc.root_element().descendants().filter(|n| n.is("nsvFilter")) {
        // Without cells, or for a table, nothing here says which columns are meant.
        let area = filter.at("ref").ok_or_else(unsupported)?;
        if filter.kid("extLst").is_some() || filter.at("tableId").is_some_and(|t| t != "0") {
            return Err(unsupported());
        }
        let headings = crate::builtin::xlsx::area(area).map(|a| a[0] + 1);
        let next = cells(area, change, true)?.filter(|_| !(change.row && change.delete && headings == Some(change.at)));
        let Some(next) = next else {
            return Err(FfError::invalid(
                "A saved view needs these headings. Delete the views of this sheet first.",
            ));
        };
        let at = filter.attribute_node("ref").ok_or_else(unsupported)?;
        changes.push((at.range(), format!(r#"ref="{next}""#)));
        for column in filter.kids("columnFilter") {
            if renumbered(column, area, &next, change)?.is_none() {
                changes.push((column.range(), String::new()));
                continue;
            }
            renumber(&mut changes, column, column, area, &next, change)?;
            for own in column.kids("filter") {
                renumber(&mut changes, own, own, area, &next, change)?;
            }
        }
        for rule in filter.kids("sortRules").flat_map(|l| l.kids("sortRule")) {
            if renumbered(rule, area, &next, change)?.is_none() {
                changes.push((rule.range(), String::new()));
                continue;
            }
            renumber(&mut changes, rule, rule, area, &next, change)?;
            let how = rule.kid("sortCondition").ok_or_else(unsupported)?;
            moved_refs(&mut changes, how, how, change)?;
        }
    }
    let next = patch(&src, changes)?;
    changed.insert(target, next);
    Ok(())
}
