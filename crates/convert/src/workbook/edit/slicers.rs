//! The buttons of Excel that filter a table. A workbook lists each of them in its index, in a part that says which column
//! it filters, in a part of the sheet that shows it and in the drawing of that sheet. All of them go together, because
//! Excel repairs a file in which one of them leads nowhere.
use super::{
    attach::{beside_sheet, forget_all, full},
    metadata::{self, part, unrelated},
    *,
};

/// Slicers of a workbook.
const MOST: usize = 1000;

/// What a slicer filters. The buttons themselves are parts of a sheet.
struct Cache {
    /// Its relation in the index of the workbook.
    id: String,
    path: String,
    name: String,
    column: Option<u32>,
}
fn number(node: El, name: &str) -> Option<u32> {
    node.at(name)?.trim().parse().ok()
}
fn caches(book: &mut Book, changed: &HashMap<String, String>, table: u32) -> Result<Vec<Cache>> {
    let rels = part(book, changed, metadata::RELS)?;
    let doc = tree(&rels)?;
    let all = doc.root_element().kids("Relationship");
    let mut out = vec![];
    for (i, rel) in all
        .filter(|r| r.at("Type").is_some_and(|t| t.ends_with("/slicerCache")))
        .enumerate()
    {
        if i >= MOST {
            return Err(large());
        }
        let target = rel.at("Target").ok_or_else(unsupported)?;
        let path = match target.strip_prefix('/') {
            Some(path) => path.to_owned(),
            None => format!("xl/{target}"),
        };
        let src = part(book, changed, &path)?;
        let doc = tree(&src)?;
        let own = |n: &El| n.is("tableSlicerCache") && number(*n, "tableId") == Some(table);
        if let Some(own) = doc.descendants().find(own) {
            out.push(Cache {
                id: rel.at("Id").ok_or_else(unsupported)?.to_owned(),
                name: doc.root_element().at("name").ok_or_else(unsupported)?.to_owned(),
                column: number(own, "column"),
                path,
            });
        }
    }
    Ok(out)
}
/// Whether a slicer filters the table with this number by one of these columns, which have numbers of their own too.
pub(super) fn filters(
    book: &mut Book,
    changed: &HashMap<String, String>,
    table: u32,
    columns: &[Option<u32>],
) -> Result<bool> {
    let all = caches(book, changed, table)?;
    Ok(all.iter().any(|c| columns.contains(&c.column)))
}
type Ranges = Vec<std::ops::Range<usize>>;
fn without(src: &str, gone: Ranges) -> Result<String> {
    patch(src, gone.into_iter().map(|r| (r, String::new())).collect())
}
/// The entries that go from the extensions of a sheet or of the workbook. A list that would be empty goes as a whole.
fn listed(root: El, name: &str, gone: &[&str]) -> Ranges {
    let Some(all) = root.kid("extLst") else { return vec![] };
    let (mut out, mut stay) = (vec![], false);
    for ext in all.children().filter(|e| e.is_element()) {
        let items: Vec<El> = ext.descendants().filter(|n| n.is(name)).collect();
        let own = items
            .iter()
            .filter(|n| n.rel("id").is_some_and(|id| gone.contains(&id)));
        let own: Ranges = own.map(|n| n.range()).collect();
        if !own.is_empty() && own.len() == items.len() {
            out.push(ext.range());
        } else {
            stay = true;
            out.extend(own);
        }
    }
    if stay || out.is_empty() {
        out
    } else {
        vec![all.range()]
    }
}
/// Takes the slicers of a table out of the workbook. Gives back the parts that are no longer in it.
pub(super) fn remove(book: &mut Book, changed: &mut HashMap<String, String>, table: u32) -> Result<Vec<String>> {
    let gone = caches(book, changed, table)?;
    let mut removed = vec![];
    if gone.is_empty() {
        return Ok(removed);
    }
    let names: Vec<&str> = gone.iter().map(|c| c.name.as_str()).collect();
    for (_, sheet) in book.sheets.clone() {
        removed.extend(on_sheet(book, changed, &sheet, &names)?);
    }
    let index = part(book, changed, metadata::INDEX)?;
    let doc = tree(&index)?;
    let root = doc.root_element();
    let ids: Vec<&str> = gone.iter().map(|c| c.id.as_str()).collect();
    let mut ranges = listed(root, "slicerCache", &ids);
    // Excel keeps a name without a place for each of them. One that leads to cells is a name of the person.
    if let Some(list) = root.kid("definedNames") {
        let own = list.kids("definedName");
        let own: Ranges = own
            .filter(|n| n.at("name").is_some_and(|n| names.contains(&n)))
            .filter(|n| n.at("localSheetId").is_none() && n.words().trim() == "#N/A")
            .map(|n| n.range())
            .collect();
        if !own.is_empty() && own.len() == list.kids("definedName").count() {
            ranges.push(list.range());
        } else {
            ranges.extend(own);
        }
    }
    changed.insert(metadata::INDEX.into(), without(&index, ranges)?);
    let rels = part(book, changed, metadata::RELS)?;
    changed.insert(metadata::RELS.into(), unrelated(&rels, &ids)?);
    let paths: Vec<&str> = gone.iter().map(|c| c.path.as_str()).collect();
    removed.extend(forget_all(book, changed, &paths)?);
    Ok(removed)
}
/// Takes the buttons that belong to these caches away from a sheet.
fn on_sheet(
    book: &mut Book,
    changed: &mut HashMap<String, String>,
    sheet: &str,
    caches: &[&str],
) -> Result<Vec<String>> {
    let (path, rels) = beside_sheet(book, changed, sheet)?;
    // The names of the buttons, and the parts that keep none.
    let (mut names, mut parts) = (HashSet::new(), vec![]);
    let list = tree(&rels)?;
    for rel in list.root_element().kids("Relationship") {
        if !rel.at("Type").is_some_and(|t| t.ends_with("/slicer")) {
            continue;
        }
        let file = full(rel.at("Target").ok_or_else(unsupported)?)?;
        let src = part(book, changed, &file)?;
        let doc = tree(&src)?;
        let items: Vec<El> = doc.root_element().kids("slicer").collect();
        let own = |n: &&El| n.at("cache").is_some_and(|c| caches.contains(&c));
        let own: Vec<&El> = items.iter().filter(own).collect();
        if own.is_empty() {
            continue;
        }
        names.extend(own.iter().filter_map(|n| n.at("name")).map(str::to_owned));
        if own.len() == items.len() {
            parts.push((rel.at("Id").ok_or_else(unsupported)?, file));
        } else {
            let ranges = own.iter().map(|n| n.range()).collect();
            changed.insert(file, without(&src, ranges)?);
        }
    }
    let mut removed = vec![];
    if !parts.is_empty() {
        let src = part(book, changed, sheet)?;
        let ids: Vec<&str> = parts.iter().map(|(id, _)| *id).collect();
        let ranges = listed(tree(&src)?.root_element(), "slicer", &ids);
        changed.insert(sheet.to_owned(), without(&src, ranges)?);
        changed.insert(path, unrelated(&rels, &ids)?);
        let files: Vec<&str> = parts.iter().map(|(_, file)| file.as_str()).collect();
        removed.extend(forget_all(book, changed, &files)?);
    }
    if names.is_empty() {
        return Ok(removed);
    }
    let Some(drawing) = figure::drawing(book, changed, sheet, false)? else {
        return Ok(removed);
    };
    let src = part(book, changed, &drawing)?;
    let doc = tree(&src)?;
    let root = doc.root_element();
    // In a group only the buttons go. Elsewhere their place goes with them, and so does what older programs show there.
    fn place<'a>(n: El<'a, 'a>, root: El<'a, 'a>) -> Option<El<'a, 'a>> {
        let mut up = n.ancestors();
        up.find(|a| a.parent().is_some_and(|p| p == root || p.is("grpSp")))
    }
    let mut next: Vec<El> = doc
        .descendants()
        .filter(|n| n.is("slicer") && n.at("name").is_some_and(|n| names.contains(n)))
        .filter_map(|n| place(n, root))
        .collect();
    let (mut gone, mut ranges) = (HashSet::new(), Ranges::new());
    while let Some(n) = next.pop() {
        if !gone.insert(n.id()) {
            continue;
        }
        ranges.push(n.range());
        // A group without anything in it goes as well.
        if let Some(group) = n.parent().filter(|p| p.is("grpSp")) {
            let mut shapes = group
                .children()
                .filter(|c| c.is_element() && !["nvGrpSpPr", "grpSpPr", "extLst"].iter().any(|name| c.is(name)));
            if shapes.all(|c| gone.contains(&c.id())) {
                next.extend(place(group, root));
            }
        }
    }
    ranges.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
    let mut end = 0;
    ranges.retain(|r| {
        let outside = r.start >= end;
        end = end.max(r.end);
        outside
    });
    if !ranges.is_empty() {
        let next = without(&src, ranges)?;
        changed.insert(drawing, next);
    }
    Ok(removed)
}
