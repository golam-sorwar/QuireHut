//! Making, changing and removing the tables of a sheet. A heading and its cell are always written together, and a
//! change that a formula would not survive is refused before anything is written.
use super::{
    attach::{beside_sheet, forget, full, place, relate},
    metadata::{add_item, part, remove_item},
    structure::Change,
    *,
};
use crate::{
    builtin::pack::on,
    ooxml::HEAD,
    workbook::tables::{known_look, no_heading, renamed, unique, Table},
};

const TYPES: &str = "[Content_Types].xml";
const KIND: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";
/// Tables of one sheet.
const MOST: usize = 500;

/// What a person can choose for a table. What is not given stays as it is.
#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub(crate) struct Wish {
    pub name: Option<String>,
    /// The name of a ready-made look, or an empty text for none.
    pub look: Option<String>,
    pub bands: Option<bool>,
    pub first: Option<bool>,
    pub last: Option<bool>,
}
struct Found {
    path: String,
    src: String,
    table: Table,
}
type Changed = HashMap<String, String>;
/// Words for cells, which stand in the same step as the table they belong to.
type Words = BTreeMap<Coord, String>;

fn say(text: &str) -> FfError {
    FfError::invalid(text)
}
/// A name as an attribute of the file. A new line in it is written as a code.
fn attribute(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.char_indices() {
        let code = name
            .get(i + 2..i + 6)
            .is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
        match c {
            '\n' => out.push_str("_x000a_"),
            '_' if code && name[i..].starts_with("_x") && name[i + 6..].starts_with('_') => out.push_str("_x005F_"),
            c => out.push(c),
        }
    }
    x(&out)
}
/// The tables of a sheet with the parts they are in. One that can't be read stops the change.
fn all(book: &mut Book, changed: &Changed, sheet: &str) -> Result<Vec<Found>> {
    let (_, rels) = beside_sheet(book, changed, sheet)?;
    let mut out = vec![];
    for rel in tree(&rels)?.root_element().kids("Relationship") {
        if rel.at("Type").is_some_and(|t| t.ends_with("/table")) {
            let path = full(rel.at("Target").ok_or_else(unsupported)?)?;
            let src = part(book, changed, &path)?;
            let table = Table::read(tree(&src)?.root_element()).ok_or_else(unsupported)?;
            out.push(Found { path, src, table });
        }
        if out.len() > MOST {
            return Err(large());
        }
    }
    Ok(out)
}
fn found(book: &mut Book, changed: &Changed, sheet: &str, name: &str) -> Result<Found> {
    let list = all(book, changed, sheet)?;
    let at = list.iter().position(|f| f.table.name.eq_ignore_ascii_case(name));
    at.and_then(|at| list.into_iter().nth(at))
        .ok_or_else(|| say("This table is not there any more. Open the sheet again."))
}
/// A formula with the names of a table and of its columns as they are now.
struct Names<'a> {
    table: &'a str,
    /// The new name. An empty one marks each use, so that it can be told whether there is any.
    to: &'a str,
    columns: &'a [(String, String)],
}
impl Names<'_> {
    /// A name inside of brackets, in which some signs have a mark before them.
    fn column(&self, src: &str) -> String {
        let mut plain = String::new();
        let mut signs = src.chars();
        while let Some(c) = signs.next() {
            plain.extend(if c == '\'' { signs.next() } else { Some(c) });
        }
        let low = plain.to_lowercase();
        let Some((_, new)) = self.columns.iter().find(|(old, _)| old.to_lowercase() == low) else {
            return src.to_owned();
        };
        let mut out = String::new();
        for c in new.chars() {
            if matches!(c, '[' | ']' | '#' | '\'') {
                out.push('\'');
            }
            out.push(c);
        }
        out
    }
    /// What stands in the brackets behind the name of the table.
    fn inner(&self, src: &str) -> Result<String> {
        if !src.starts_with(['[', '#', '@']) {
            return Ok(self.column(src));
        }
        let (mut out, mut i) = (String::new(), 0);
        while let Some(c) = src[i..].chars().next() {
            if c == '[' {
                let end = rename::bracket(src.as_bytes(), i)?;
                out.push_str(&format!("[{}]", self.column(&src[i + 1..end - 1])));
                i = end;
            } else if i == 0 && c == '@' && !src.starts_with("@[") {
                return Ok(format!("@{}", self.column(&src[1..])));
            } else {
                out.push(c);
                i += c.len_utf8();
            }
        }
        Ok(out)
    }
    fn formula(&self, src: &str) -> Result<String> {
        let low = self.table.to_lowercase();
        if !src.to_lowercase().contains(&low) {
            return Ok(src.to_owned());
        }
        let b = src.as_bytes();
        let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?');
        let (mut out, mut i) = (String::new(), 0);
        while let Some(c) = src[i..].chars().next() {
            let start = i;
            i = match c {
                '"' | '\'' => rename::closing(b, i)?,
                '[' => rename::bracket(b, i)?,
                c if word(c) => i + src[i..].find(|c| !word(c)).unwrap_or(src.len() - i),
                c => i + c.len_utf8(),
            };
            let one = &src[start..i];
            let next = b.get(i);
            if !word(c) || one.to_lowercase() != low || matches!(next, Some(b'!' | b'(')) {
                out.push_str(one);
                continue;
            }
            out.push_str(self.to);
            if next == Some(&b'[') {
                let end = rename::bracket(b, i)?;
                out.push_str(&format!("[{}]", self.inner(&src[i + 1..end - 1])?));
                i = end;
            }
        }
        Ok(out)
    }
    /// The same for every formula of a part.
    fn part(&self, src: &str) -> Result<Option<String>> {
        if !src.to_lowercase().contains(&self.table.to_lowercase()) {
            return Ok(None);
        }
        let doc = tree(src)?;
        let mut changes = vec![];
        for n in doc.descendants().filter(|n| n.is_element()) {
            let kind = n.tag_name().name();
            if !FORMULAS.contains(&kind) {
                continue;
            }
            let old = n.words();
            let new = self.formula(&old)?;
            if new != old {
                changes.push((rename::text_range(src, n)?, rename::text(&new)));
            }
        }
        (!changes.is_empty()).then(|| patch(src, changes)).transpose()
    }
    /// And for every formula of the workbook.
    fn carry(&self, book: &mut Book, changed: &mut Changed) -> Result<()> {
        for path in parts(book, changed) {
            let src = part(book, changed, &path)?;
            if let Some(new) = self.part(&src)? {
                changed.insert(path, new);
            }
        }
        Ok(())
    }
}
const FORMULAS: [&str; 7] = [
    "f",
    "formula",
    "formula1",
    "formula2",
    "calculatedColumnFormula",
    "totalsRowFormula",
    "definedName",
];
/// The parts that can have formulas with the name of a table.
fn parts(book: &mut Book, changed: &Changed) -> Vec<String> {
    let names = book.pack.names();
    let mut list: Vec<_> = names.iter().filter_map(|n| book.pack.written(n)).collect();
    list.extend(changed.keys().cloned());
    list.retain(|p| {
        let p = p.to_lowercase();
        let place = ["xl/worksheets/", "xl/tables/", "xl/charts/", "xl/pivotcache/"];
        p == metadata::INDEX || p.ends_with(".xml") && place.iter().any(|s| p.starts_with(s))
    });
    list.sort();
    list.dedup();
    list
}
/// Whether a formula or a summary uses the table, or one of these columns of it.
fn used(book: &mut Book, changed: &Changed, table: &Table, columns: &[&String]) -> Result<bool> {
    let columns: Vec<_> = columns.iter().map(|c| ((*c).clone(), "\u{e000}".to_owned())).collect();
    // The name of a whole table does not count when only a column goes.
    let to = if columns.is_empty() { "\u{e000}" } else { &table.name };
    let names = Names {
        table: &table.name,
        to,
        columns: &columns,
    };
    let source = |text: &str| -> Result<bool> {
        let doc = tree(text)?;
        let hit = doc
            .descendants()
            .any(|n| n.is("worksheetSource") && n.at("name").is_some_and(|n| n.eq_ignore_ascii_case(&table.name)));
        Ok(hit)
    };
    for path in parts(book, changed) {
        let src = part(book, changed, &path)?;
        if names.part(&src)?.is_some_and(|s| s.contains('\u{e000}')) {
            return Ok(true);
        }
        if path.to_lowercase().starts_with("xl/pivotcache/") && source(&src)? {
            return Ok(true);
        }
    }
    Ok(false)
}
struct Cell {
    text: String,
    /// It is a word already, so that it stays as it is.
    word: bool,
    formula: bool,
}
/// The cells of a row from one column to another.
fn row_of(book: &mut Book, src: &str, row: usize, from: usize, to: usize) -> Result<Vec<Cell>> {
    let mut out: Vec<_> = (from..=to)
        .map(|_| Cell {
            text: String::new(),
            word: false,
            formula: false,
        })
        .collect();
    let doc = tree(src)?;
    let (mut r, mut c) = (0, 0);
    let mut strings = None;
    for line in doc.root_element().kid("sheetData").ok_or_else(missing)?.kids("row") {
        r = row_number(line, r)?;
        if r != row {
            continue;
        }
        for cell in line.kids("c") {
            c = column_number(cell, r, c)?;
            let Some(slot) = c.checked_sub(from).and_then(|i| out.get_mut(i)) else {
                continue;
            };
            let raw = cell.kid("v").and_then(|v| v.text()).unwrap_or("");
            slot.formula = cell.kid("f").is_some();
            slot.word = matches!(cell.at("t"), Some("s" | "str" | "inlineStr"));
            slot.text = match cell.at("t") {
                Some("inlineStr") => cell.kid("is").map(calculate::inline_text).unwrap_or_default(),
                Some("s") => {
                    let list = match &mut strings {
                        Some(list) => list,
                        none => none.insert(calculate::import_strings(book)?),
                    };
                    let word = raw.parse::<usize>().ok().and_then(|i| list.get(i));
                    word.ok_or_else(unsupported)?.clone()
                }
                Some("b") => if on(raw) { "TRUE" } else { "FALSE" }.to_owned(),
                _ => raw.to_owned(),
            };
        }
    }
    Ok(out)
}
/// Writes words into cells and leaves the look of the cells as it is.
fn write(book: &mut Book, changed: &mut Changed, sheet: &str, words: Words) -> Result<()> {
    if words.is_empty() {
        return Ok(());
    }
    let src = part(book, changed, sheet)?;
    let edits = words
        .into_iter()
        .map(|((row, column), value)| {
            let edit = Edit {
                row,
                column,
                kind: Some("text".into()),
                value,
                ..Default::default()
            };
            ((row, column), edit)
        })
        .collect();
    let next = update_sheet(&src, &edits, &HashMap::new(), &mut styles::Styles::known(None))?;
    changed.insert(sheet.to_owned(), next);
    Ok(())
}
/// The headings for some columns, and the cells that have to say so.
fn headings(
    book: &mut Book,
    changed: &Changed,
    sheet: &str,
    [row, from, to]: [usize; 3],
    shown: &[String],
    taken: &[String],
) -> Result<(Vec<String>, Words)> {
    let src = part(book, changed, sheet)?;
    let cells = row_of(book, &src, row, from, to)?;
    if cells.iter().any(|c| c.formula) {
        return Err(no_heading());
    }
    // A day or an amount is written as it is shown.
    let word = |(i, c): (usize, &Cell)| match shown.get(i).filter(|w| !c.word && !w.trim().is_empty()) {
        Some(word) if !c.text.is_empty() => word.clone(),
        _ => c.text.clone(),
    };
    let names = unique(cells.iter().enumerate().map(word).collect(), taken);
    let differ = names.iter().zip(&cells).enumerate();
    let words = differ
        .filter(|(_, (name, cell))| !cell.word || **name != cell.text)
        .map(|(i, (name, _))| ((row, from + i), name.clone()))
        .collect();
    Ok((names, words))
}
/// Refuses cells that a table can't have.
fn free(book: &mut Book, changed: &Changed, sheet: &str, area: [usize; 4], own: &str) -> Result<()> {
    let (_, rels) = beside_sheet(book, changed, sheet)?;
    let summary = tree(&rels)?
        .root_element()
        .kids("Relationship")
        .any(|r| r.at("Type").is_some_and(|t| t.ends_with("/pivotTable")));
    if summary {
        return Err(say(
            "This sheet has a summary table of Excel. Make the table on another sheet.",
        ));
    }
    let others = all(book, changed, sheet)?;
    if others.iter().any(|f| f.table.name != own && f.table.meets(area)) {
        return Err(say("Some of these cells are in a table already. Choose other cells."));
    }
    let src = part(book, changed, sheet)?;
    let doc = tree(&src)?;
    let root = doc.root_element();
    let [a, b, c, d] = area;
    let meets = |n: El| -> Result<bool> {
        let [r, k, s, l] = n
            .at("ref")
            .and_then(crate::builtin::xlsx::area)
            .ok_or_else(unsupported)?;
        Ok(r < c && s + 1 >= a && k < d && l + 1 >= b)
    };
    for n in root.kids("mergeCells").flat_map(|m| m.kids("mergeCell")) {
        if meets(n)? {
            return Err(say("Some of these cells are merged. Take them apart first."));
        }
    }
    let lists = root.kid("sheetData").ok_or_else(missing)?.descendants();
    for n in lists.filter(|n| n.is("f") && matches!(n.at("t"), Some("array" | "dataTable"))) {
        if meets(n)? {
            return Err(say(
                "A formula here fills several cells. A table can't have such a formula.",
            ));
        }
    }
    Ok(())
}
fn look_checked(look: &str) -> Result<()> {
    if look.is_empty() || known_look(look) {
        return Ok(());
    }
    Err(invalid())
}
fn style(look: &str, [bands, first, last]: [bool; 3], columns: bool) -> String {
    let named = if look.is_empty() {
        String::new()
    } else {
        format!(r#" name="{}""#, x(look))
    };
    let on = |v: bool| if v { 1 } else { 0 };
    format!(
        r#"<tableStyleInfo{named} showFirstColumn="{}" showLastColumn="{}" showRowStripes="{}" showColumnStripes="{}"/>"#,
        on(first),
        on(last),
        on(bands),
        on(columns)
    )
}
fn span([a, b, c, d]: [usize; 4]) -> String {
    format!("{}:{}", address((a, b)), address((c, d)))
}
/// A name that no table and no name of the workbook has.
fn name_free(book: &mut Book, changed: &Changed, name: &str) -> Result<bool> {
    let index = part(book, changed, metadata::INDEX)?;
    let doc = tree(&index)?;
    let names = doc
        .root_element()
        .kids("definedNames")
        .flat_map(|l| l.kids("definedName"));
    let low = name.to_lowercase();
    if names.filter_map(|n| n.at("name")).any(|n| n.to_lowercase() == low) {
        return Ok(false);
    }
    for path in parts(book, changed) {
        if path.to_lowercase().starts_with("xl/tables/") {
            let src = part(book, changed, &path)?;
            let doc = tree(&src)?;
            let root = doc.root_element();
            let own = |k: &str| root.at(k).is_some_and(|n| n.to_lowercase() == low);
            if own("displayName") || own("name") {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
fn name_checked(book: &mut Book, changed: &Changed, name: &str) -> Result<()> {
    page::name_checked(name)?;
    if name_free(book, changed, name)? {
        return Ok(());
    }
    Err(say(
        "Another table or name in this workbook is called that. Choose another name.",
    ))
}
/// Makes a table of these cells. The first row has the headings. `shown` is what a person sees in them.
pub(super) fn create(
    book: &mut Book,
    changed: &mut Changed,
    sheet: &str,
    mut area: [usize; 4],
    wish: &Wish,
    shown: &[String],
) -> Result<()> {
    // A table has at least one row below its headings.
    if area[0] == area[2] {
        area[2] += 1;
    }
    let [a, b, c, d] = area;
    rules::range((a, b), (c, d))?;
    if closed(tree(&part(book, changed, sheet)?)?.root_element()) {
        return Err(protected());
    }
    free(book, changed, sheet, area, "")?;
    let look = wish.look.as_deref().unwrap_or("TableStyleMedium2");
    look_checked(look)?;
    let name = match wish.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => {
            name_checked(book, changed, name)?;
            name.to_owned()
        }
        None => {
            let mut n = 1;
            while !name_free(book, changed, &format!("Table{n}"))? {
                n += 1;
            }
            format!("Table{n}")
        }
    };
    let src = part(book, changed, sheet)?;
    let doc = tree(&src)?;
    let root = doc.root_element();
    // The filter of the sheet and that of a table can't share cells.
    if let Some(filter) = root.kid("autoFilter") {
        let [r, k, s, l] = filter
            .at("ref")
            .and_then(crate::builtin::xlsx::area)
            .ok_or_else(unsupported)?;
        if r < c && s + 1 >= a && k < d && l + 1 >= b {
            if filter.has_children() || root.kid("sortState").is_some() {
                return Err(say(
                    "Excel filters some of these cells. Take that filter away in Excel first.",
                ));
            }
            changed.insert(sheet.to_owned(), patch(&src, vec![(filter.range(), String::new())])?);
            unnamed(book, changed, sheet, "_xlnm._FilterDatabase")?;
        }
    }
    let (names, words) = headings(book, changed, sheet, [a, b, d], shown, &[])?;
    write(book, changed, sheet, words)?;
    let mut taken: HashSet<String> = book.pack.names().iter().map(|n| n.to_lowercase()).collect();
    taken.extend(changed.keys().map(|n| n.to_lowercase()));
    let file = (1..100_000)
        .map(|n| format!("table{n}.xml"))
        .find(|f| !taken.contains(&format!("xl/tables/{f}")))
        .ok_or_else(large)?;
    let mut id = 0;
    for path in parts(book, changed) {
        if path.to_lowercase().starts_with("xl/tables/") {
            let src = part(book, changed, &path)?;
            let old = tree(&src)?.root_element().at("id").and_then(|i| i.parse::<u32>().ok());
            id = id.max(old.ok_or_else(unsupported)?);
        }
    }
    let id = id.checked_add(1).ok_or_else(large)?;
    let columns: String = names
        .iter()
        .enumerate()
        .map(|(i, n)| format!(r#"<tableColumn id="{}" name="{}"/>"#, i + 1, attribute(n)))
        .collect();
    let marks = [
        wish.bands.unwrap_or(true),
        wish.first == Some(true),
        wish.last == Some(true),
    ];
    let (whole, name) = (span(area), x(&name));
    changed.insert(
        format!("xl/tables/{file}"),
        format!(
            r#"{HEAD}<table xmlns="{NS}" id="{id}" name="{name}" displayName="{name}" ref="{whole}" totalsRowShown="0"><autoFilter ref="{whole}"/><tableColumns count="{}">{columns}</tableColumns>{}</table>"#,
            names.len(),
            style(look, marks, false),
        ),
    );
    let over = format!(r#"<Override PartName="/xl/tables/{file}" ContentType="{KIND}"/>"#);
    let types = add_item(&part(book, changed, TYPES)?, &over)?;
    changed.insert(TYPES.into(), types);
    let (path, rels) = beside_sheet(book, changed, sheet)?;
    let (rels, id) = relate(&rels, "table", &format!("../tables/{file}"), false)?;
    changed.insert(path, rels);
    let src = part(book, changed, sheet)?;
    let doc = tree(&src)?;
    let root = doc.root_element();
    let own = format!(r#"<tablePart xmlns:r="{}" r:id="{id}"/>"#, crate::ooxml::REL);
    let next = match root.kid("tableParts") {
        Some(list) => {
            let count = list.kids("tablePart").count() + 1;
            patch(
                &src,
                vec![(
                    list.range(),
                    append_to(&src, list, &own, &[("count", Some(count.to_string()))])?,
                )],
            )?
        }
        None => place(
            &src,
            root,
            "tableParts",
            format!(r#"<tableParts count="1">{own}</tableParts>"#),
        )?,
    };
    changed.insert(sheet.to_owned(), next);
    Ok(())
}
/// Takes away a name that Excel keeps for itself on a sheet, such as the one for its filter. One that a person can see
/// stays.
fn unnamed(book: &mut Book, changed: &mut Changed, sheet: &str, name: &str) -> Result<()> {
    let place = book.sheets.iter().position(|(_, p)| p == sheet).ok_or_else(missing)?;
    let index = part(book, changed, metadata::INDEX)?;
    let doc = tree(&index)?;
    let Some(list) = doc.root_element().kid("definedNames") else {
        return Ok(());
    };
    let own = |n: &El| {
        n.at("name").is_some_and(|n| n.eq_ignore_ascii_case(name))
            && (name.starts_with("_xlnm.") || n.at("hidden").is_some_and(on))
            && n.at("localSheetId").and_then(|i| i.parse().ok()) == Some(place)
    };
    let gone: Vec<_> = list.kids("definedName").filter(own).map(|n| n.range()).collect();
    if gone.is_empty() {
        return Ok(());
    }
    let ranges = if gone.len() == list.kids("definedName").count() {
        vec![list.range()]
    } else {
        gone
    };
    let next = patch(&index, ranges.into_iter().map(|r| (r, String::new())).collect())?;
    changed.insert(metadata::INDEX.into(), next);
    Ok(())
}
/// The element of a column with another name.
fn column_named(src: &str, column: El, name: &str) -> Result<String> {
    let old = column.attribute_node("name").ok_or_else(unsupported)?.range();
    let own = column.range();
    let mut out = src[own.clone()].to_owned();
    out.replace_range(
        old.start - own.start..old.end - own.start,
        &format!(r#"name="{}""#, attribute(name)),
    );
    Ok(out)
}
/// Gives a table another name, look or size.
pub(super) fn change(
    book: &mut Book,
    changed: &mut Changed,
    sheet: &str,
    name: &str,
    wish: &Wish,
    area: Option<[usize; 4]>,
    shown: &[String],
) -> Result<()> {
    if closed(tree(&part(book, changed, sheet)?)?.root_element()) {
        return Err(protected());
    }
    let mut own = found(book, changed, sheet, name)?;
    if let Some(area) = area.filter(|a| *a != own.table.area) {
        own.src = resized(book, changed, sheet, &own, area, shown)?;
    }
    let marks = own.table.marks;
    let next = [
        wish.bands.unwrap_or(marks[0]),
        wish.first.unwrap_or(marks[1]),
        wish.last.unwrap_or(marks[2]),
    ];
    let look = wish.look.as_deref().unwrap_or(&own.table.look);
    if next != marks || look != own.table.look {
        if look != own.table.look {
            look_checked(look)?;
        }
        let doc = tree(&own.src)?;
        let root = doc.root_element();
        let old = root.kid("tableStyleInfo");
        let stripes = old.and_then(|s| s.at("showColumnStripes")).is_some_and(on);
        let at = match old.or(root.kid("extLst")) {
            Some(n) if old.is_some() => n.range(),
            Some(n) => n.range().start..n.range().start,
            None => {
                let end = own.src.rfind("</").ok_or_else(unsupported)?;
                end..end
            }
        };
        own.src = patch(&own.src, vec![(at, style(look, next, stripes))])?;
    }
    let wanted = wish.name.as_deref().map(str::trim).filter(|n| *n != own.table.name);
    if let Some(new) = wanted {
        if !new.eq_ignore_ascii_case(&own.table.name) {
            name_checked(book, changed, new)?;
        }
        let doc = tree(&own.src)?;
        let root = doc.root_element();
        let names = [("name", Some(new.to_owned())), ("displayName", Some(new.to_owned()))];
        own.src = patch(&own.src, vec![(root.range(), append_to(&own.src, root, "", &names)?)])?;
    }
    changed.insert(own.path, own.src);
    if let Some(new) = wanted {
        for path in parts(book, changed) {
            let src = part(book, changed, &path)?;
            if path.to_lowercase().starts_with("xl/pivotcache/") && src.contains(&own.table.name) {
                return Err(say(
                    "A summary table of Excel uses this table. Its name stays as it is.",
                ));
            }
        }
        let names = Names {
            table: &own.table.name,
            to: new,
            columns: &[],
        };
        names.carry(book, changed)?;
    }
    Ok(())
}
/// The part of a table with other cells. The headings stay in their row.
fn resized(
    book: &mut Book,
    changed: &mut Changed,
    sheet: &str,
    own: &Found,
    mut area: [usize; 4],
    shown: &[String],
) -> Result<String> {
    if own.table.linked || !own.table.heads || own.table.totals {
        return Err(say(
            "The size of a table with a row of totals can be changed in Excel only.",
        ));
    }
    let old = own.table.area;
    if area[0] == area[2] {
        area[2] += 1;
    }
    let [a, b, c, d] = area;
    rules::range((a, b), (c, d))?;
    if a != old[0] || !own.table.meets(area) {
        return Err(say(
            "The headings stay in their row, and the new cells have to share some with the old ones.",
        ));
    }
    free(book, changed, sheet, area, &own.table.name)?;
    let stay = |column: usize| (old[1]..=old[3]).contains(&column);
    let gone: Vec<&String> = (old[1]..=old[3])
        .filter(|c| !(b..=d).contains(c))
        .filter_map(|c| own.table.columns.get(c - old[1]))
        .collect();
    if !gone.is_empty() && used(book, changed, &own.table, &gone)? {
        return Err(in_use());
    }
    let doc = tree(&own.src)?;
    let root = doc.root_element();
    let list = root.kid("tableColumns").ok_or_else(unsupported)?;
    let items: Vec<El> = list.kids("tableColumn").collect();
    let left: Vec<El> = (old[1]..)
        .zip(&items)
        .filter(|(c, _)| !(b..=d).contains(c))
        .map(|(_, i)| *i)
        .collect();
    unsliced(book, changed, root, &left)?;
    let same = [old[1], old[3]] == [b, d];
    if !same && (filtered(root) || root.kid("sortState").is_some()) {
        return Err(filter_first());
    }
    let mut changes = vec![];
    if !same {
        let mut taken: Vec<String> = (b..=d)
            .filter(|c| stay(*c))
            .filter_map(|c| own.table.columns.get(c - old[1]).cloned())
            .collect();
        let mut next = String::new();
        let mut words = Words::new();
        let mut id = ids(&items)?;
        for column in b..=d {
            if stay(column) {
                next.push_str(&own.src[items.get(column - old[1]).ok_or_else(unsupported)?.range()]);
                continue;
            }
            let said = shown.get(column - b).map_or(&[][..], std::slice::from_ref);
            let (names, cells) = headings(book, changed, sheet, [a, column, column], said, &taken)?;
            words.extend(cells);
            id += 1;
            for name in names {
                next.push_str(&format!(r#"<tableColumn id="{id}" name="{}"/>"#, attribute(&name)));
                taken.push(name);
            }
        }
        write(book, changed, sheet, words)?;
        changes.push((
            list.range(),
            format!(r#"<tableColumns count="{}">{next}</tableColumns>"#, d - b + 1),
        ));
    }
    let whole = span(area);
    changes.push((
        root.attribute_node("ref").ok_or_else(unsupported)?.range(),
        format!(r#"ref="{whole}""#),
    ));
    for n in root.kids("autoFilter") {
        let at = n.attribute_node("ref").ok_or_else(unsupported)?.range();
        changes.push((at, format!(r#"ref="{whole}""#)));
    }
    patch(&own.src, changes)
}
fn ids(items: &[El]) -> Result<u32> {
    let list = items.iter().map(|i| i.at("id").and_then(|v| v.parse::<u32>().ok()));
    list.collect::<Option<Vec<_>>>()
        .and_then(|l| l.into_iter().max())
        .filter(|n| *n < u32::MAX - 16_384)
        .ok_or_else(unsupported)
}
fn filtered(root: El) -> bool {
    root.kid("autoFilter").is_some_and(|f| f.kid("filterColumn").is_some())
}
fn filter_first() -> FfError {
    say("Excel filters or sorts this table by its columns. Clear that in Excel before changing its columns.")
}
fn in_use() -> FfError {
    say("A formula or a summary uses this part of the table. Change that first.")
}
/// Refuses to take away columns that a slicer filters by.
fn unsliced(book: &mut Book, changed: &Changed, root: El, columns: &[El]) -> Result<()> {
    if columns.is_empty() {
        return Ok(());
    }
    let number = |n: El| n.at("id").and_then(|i| i.trim().parse().ok());
    let columns: Vec<Option<u32>> = columns.iter().map(|c| number(*c)).collect();
    if slicers::filters(book, changed, number(root).ok_or_else(unsupported)?, &columns)? {
        return Err(say(
            "A slicer of Excel filters by this part of the table. Take that slicer away in Excel first.",
        ));
    }
    Ok(())
}
/// Takes away the query that fills a table. The connection it uses belongs to the workbook and stays.
fn unlinked(book: &mut Book, changed: &mut Changed, sheet: &str, table: &str) -> Result<Vec<String>> {
    let (_, rels) = beside_sheet(book, changed, table)?;
    let mut removed = vec![];
    for rel in tree(&rels)?.root_element().kids("Relationship") {
        if !rel.at("Type").is_some_and(|t| t.ends_with("/queryTable")) {
            continue;
        }
        let path = full(rel.at("Target").ok_or_else(unsupported)?)?;
        // One that is damaged goes all the same.
        let src = part(book, changed, &path).unwrap_or_default();
        let name = tree(&src)
            .ok()
            .and_then(|d| Some(d.root_element().at("name")?.to_owned()));
        if let Some(name) = name {
            let cells = Table {
                name,
                ..Default::default()
            };
            if !used(book, changed, &cells, &[])? {
                unnamed(book, changed, sheet, &cells.name)?;
            }
        }
        removed.extend(forget(book, changed, &path)?);
    }
    Ok(removed)
}
/// Makes ordinary cells of a table. Their contents stay. Gives back the parts that are no longer in the workbook.
pub(super) fn remove(book: &mut Book, changed: &mut Changed, sheet: &str, name: &str) -> Result<Vec<String>> {
    let own = found(book, changed, sheet, name)?;
    if used(book, changed, &own.table, &[])? {
        return Err(in_use());
    }
    let src = part(book, changed, sheet)?;
    let doc = tree(&src)?;
    let root = doc.root_element();
    if closed(root) {
        return Err(protected());
    }
    let (path, rels) = beside_sheet(book, changed, sheet)?;
    let list_of = tree(&rels)?;
    let mut id = None;
    for rel in list_of.root_element().kids("Relationship") {
        if rel.at("Type").is_some_and(|t| t.ends_with("/table")) && full(rel.at("Target").unwrap_or(""))? == own.path {
            id = rel.at("Id");
        }
    }
    let id = id.ok_or_else(unsupported)?;
    let list = root.kid("tableParts").ok_or_else(unsupported)?;
    let kept: String = list
        .kids("tablePart")
        .filter(|t| t.rel("id") != Some(id))
        .map(|t| &src[t.range()])
        .collect();
    let count = list.kids("tablePart").count() - 1;
    let next = if count == 0 {
        String::new()
    } else {
        let start = opening(&src, list, &[("count", Some(count.to_string()))])?;
        format!("{start}{kept}</tableParts>")
    };
    changed.insert(sheet.to_owned(), patch(&src, vec![(list.range(), next)])?);
    changed.insert(path, remove_item(&rels, "Id", id)?);
    let number = tree(&own.src)?
        .root_element()
        .at("id")
        .and_then(|i| i.trim().parse().ok());
    let mut removed = slicers::remove(book, changed, number.ok_or_else(unsupported)?)?;
    removed.extend(unlinked(book, changed, sheet, &own.path)?);
    removed.extend(forget(book, changed, &own.path)?);
    Ok(removed)
}
/// Whether a table has some of these cells.
pub(super) fn meets(book: &mut Book, changed: &Changed, sheet: &str, area: [usize; 4]) -> Result<bool> {
    Ok(all(book, changed, sheet)?.iter().any(|f| f.table.meets(area)))
}
/// Carries new headings from the cells into the tables, and makes words of what was typed there.
pub(super) fn typed(
    book: &mut Book,
    changed: &mut Changed,
    sheet: &str,
    edits: &mut BTreeMap<Coord, Edit>,
) -> Result<()> {
    if edits.values().all(|e| e.kind.is_none()) {
        return Ok(());
    }
    let src = part(book, changed, sheet)?;
    if !src.contains("tableParts") {
        return Ok(());
    }
    for mut own in all(book, changed, sheet)? {
        // An earlier table of this sheet can have had new names for this one.
        own.src = part(book, changed, &own.path)?;
        let [a, b, _, d] = own.table.area;
        if !own.table.heads {
            continue;
        }
        let mut new = BTreeMap::new();
        for (&(_, column), edit) in edits.range_mut((a, b)..=(a, d)) {
            let Some(kind) = edit.kind.as_deref() else { continue };
            if matches!(kind, "formula" | "clear" | "error") {
                return Err(no_heading());
            }
            edit.kind = Some("text".into());
            new.insert(column - b, edit.value.clone());
        }
        new.retain(|i, word| own.table.columns.get(*i) != Some(word));
        if new.is_empty() {
            continue;
        }
        let names = renamed(&own.table.columns, &new)?;
        let doc = tree(&own.src)?;
        let list = doc.root_element().kid("tableColumns").ok_or_else(unsupported)?;
        let mut changes = vec![];
        for (i, column) in list
            .kids("tableColumn")
            .enumerate()
            .filter(|(i, _)| new.contains_key(i))
        {
            changes.push((column.range(), column_named(&own.src, column, &names[i])?));
        }
        changed.insert(own.path.clone(), patch(&own.src, changes)?);
        let pairs: Vec<_> = new
            .iter()
            .map(|(&i, word)| (own.table.columns[i].clone(), word.clone()))
            .collect();
        let names = Names {
            table: &own.table.name,
            to: &own.table.name,
            columns: &pairs,
        };
        names.carry(book, changed)?;
    }
    Ok(())
}
/// The tables after a row or a column was added, moved or taken away. It is called after the cells moved.
pub(super) fn shift(book: &mut Book, changed: &mut Changed, (sheet, path): (&str, &str), change: Change) -> Result<()> {
    let own = all(book, changed, path)?;
    let known: HashSet<String> = own.iter().map(|f| f.path.to_lowercase()).collect();
    // A formula of a table counts from its first row. One that would change is not guessed at.
    for file in parts(book, changed) {
        let low = file.to_lowercase();
        if !low.starts_with("xl/tables/") {
            continue;
        }
        let src = part(book, changed, &file)?;
        let doc = tree(&src)?;
        for f in doc.descendants() {
            if f.is("calculatedColumnFormula") || f.is("totalsRowFormula") {
                let old = f.words();
                if change.scoped(&old, sheet, known.contains(&low))? != old {
                    return Err(say(
                        "A column of a table is calculated from these cells. Change that formula first.",
                    ));
                }
            }
        }
    }
    let mut words = Words::new();
    for f in own {
        if let Some(next) = shifted(book, changed, &f, change, &mut words)? {
            changed.insert(f.path, next);
        }
    }
    write(book, changed, path, words)
}
fn shifted(book: &mut Book, changed: &Changed, f: &Found, change: Change, words: &mut Words) -> Result<Option<String>> {
    let area = f.table.area;
    let [first, last] = f.table.body();
    let at = change.at;
    let (lo, hi) = if change.row {
        (area[0], area[2])
    } else {
        (area[1], area[3])
    };
    let inside = |n: usize| (lo..=hi).contains(&n);
    let fixed = || {
        say("This row or column belongs to a table. Its headings and totals stay, and it keeps at least one row and one column.")
    };
    let grows = change.to.is_none() && !change.delete && at > lo && at <= hi;
    let touched = grows || (change.delete || change.to.is_some()) && inside(at);
    if touched && f.table.linked {
        return Err(say(
            "This table is filled from somewhere else. Change its rows and columns in Excel.",
        ));
    }
    let next = if let Some(to) = change.to.filter(|to| inside(at) && inside(*to)) {
        // The order inside of a table changes, and its place stays.
        if change.row && (at < first || to < first || at > last || to > last) {
            return Err(fixed());
        }
        area
    } else if change.to.is_some() && inside(at) {
        return Err(say("A row or column of a table can only move inside of the table."));
    } else if change
        .to
        .is_some_and(|to| inside(to) && to != if at < lo { hi } else { lo })
    {
        return Err(say(
            "A table can't take in a row or column that is moved there. Add a new one instead.",
        ));
    } else if change.to.is_some() {
        let moved = change.remap_range(lo, hi)?.ok_or_else(unsupported)?;
        if change.row {
            [moved.0, area[1], moved.1, area[3]]
        } else {
            [area[0], moved.0, area[2], moved.1]
        }
    } else {
        if change.delete && inside(at) {
            let one = if change.row { last == first } else { lo == hi };
            if one || change.row && (at < first || at > last) {
                return Err(fixed());
            }
        }
        structure::shift_rect(area, change)?.ok_or_else(fixed)?
    };
    let columns = !change.row && touched;
    if next == area && !columns {
        return Ok(None);
    }
    let doc = tree(&f.src)?;
    let root = doc.root_element();
    if columns && (filtered(root) || root.kid("sortState").is_some()) {
        return Err(filter_first());
    }
    let mut changes = vec![];
    for n in root.descendants().filter(|n| n.is_element()) {
        let Some(old) = n.attribute_node("ref") else { continue };
        let kind = n.tag_name().name();
        let new = if n == root {
            span(next)
        } else if kind == "autoFilter" {
            span([next[0], next[1], next[2] - usize::from(f.table.totals), next[3]])
        } else {
            match structure::shift_area(old.value(), change)? {
                Some(new) => new,
                None => return Err(filter_first()),
            }
        };
        changes.push((old.range(), format!(r#"ref="{new}""#)));
    }
    if columns {
        let list = root.kid("tableColumns").ok_or_else(unsupported)?;
        let items: Vec<El> = list.kids("tableColumn").collect();
        let mut order: Vec<String> = items.iter().map(|i| f.src[i.range()].to_owned()).collect();
        if grows {
            let name = unique(vec![String::new()], &f.table.columns).remove(0);
            let id = ids(&items)? + 1;
            order.insert(
                at - lo,
                format!(r#"<tableColumn id="{id}" name="{}"/>"#, attribute(&name)),
            );
            if f.table.heads {
                words.insert((next[0], at), name);
            }
        } else if change.delete {
            let gone = f.table.columns.get(at - lo).ok_or_else(unsupported)?;
            if used(book, changed, &f.table, &[gone])? {
                return Err(in_use());
            }
            unsliced(book, changed, root, &items[at - lo..=at - lo])?;
            order.remove(at - lo);
        } else if let Some(to) = change.to {
            let one = order.remove(at - lo);
            order.insert(to - lo, one);
        }
        let (count, all) = (order.len(), order.concat());
        changes.push((
            list.range(),
            format!(r#"<tableColumns count="{count}">{all}</tableColumns>"#),
        ));
    }
    patch(&f.src, changes).map(Some)
}
