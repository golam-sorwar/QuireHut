//! Stream one worksheet and the shared string table. Only small metadata parts use a tree.
use super::aside::{print_names, Aside, Kept};
use super::store::{
    limit, Row, Span, Store, BOOLEAN, DATE, ERROR, MAX_CELL, MAX_COLUMNS, MAX_SPANS, MISSING, NUMBER, PREVIEW, TEXT,
};
use super::{look, missing, views, Book};
use crate::{
    builtin::{
        ink::Ink,
        numbers,
        pack::{on, tree, El, Pack, Step},
        sheet::{Cell, Value},
        xlsx,
    },
    office, ooxml,
};
use ff_core::{FfError, Result};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    io::{Read, Seek},
};
use zip::ZipArchive;

const EXCEL_ROWS: usize = 1_048_576;
const PART: u64 = 16 << 20;
const UNPACKED: u64 = 2 << 30;

fn damaged() -> FfError {
    FfError::damaged("The workbook is damaged or incomplete. Try another copy.")
}
fn number(s: &str) -> Result<usize> {
    s.parse().map_err(|_| damaged())
}
fn as_text(b: &[u8]) -> Result<&str> {
    std::str::from_utf8(b).map_err(|_| damaged())
}

pub(super) struct Style {
    pub code: String,
    pub text: usize,
    pub numeric: usize,
    pub date: bool,
}
struct Run<T> {
    first: usize,
    last: usize,
    item: T,
}
fn find<T>(runs: &[Run<T>], row: usize) -> Option<&Run<T>> {
    runs.get(runs.partition_point(|r| r.last < row))
        .filter(|r| r.first <= row)
}
/// How high rows are in pixels, where the file says it.
pub(super) struct Heights {
    usual: f64,
    runs: Vec<Run<f64>>,
    /// How high hidden rows are when they are shown again.
    folded: Vec<Run<f64>>,
}
impl Default for Heights {
    fn default() -> Self {
        Self {
            usual: 20.,
            runs: vec![],
            folded: vec![],
        }
    }
}
impl Heights {
    /// Rows come in their order. Equal ones beside each other are kept once.
    fn add(&mut self, row: usize, height: f64) {
        Self::extend(&mut self.runs, row, height)
    }
    fn extend(runs: &mut Vec<Run<f64>>, row: usize, height: f64) {
        match runs.last_mut().filter(|r| r.last + 1 == row && r.item == height) {
            Some(run) => run.last = row,
            None => runs.push(Run {
                first: row,
                last: row,
                item: height,
            }),
        }
    }
    /// The usual height, and that of one row when it is not hidden, counted from 0.
    pub fn usual(&self) -> f64 {
        self.usual
    }
    /// How many rows until the last one with a height of its own.
    pub fn end(&self) -> usize {
        self.runs.last().map_or(0, |r| r.last + 1)
    }
    pub fn of(&self, row: usize) -> f64 {
        let own = find(&self.runs, row).filter(|r| r.item > 0.);
        own.or_else(|| find(&self.folded, row)).map_or(self.usual, |r| r.item)
    }
    /// The rows from one to before another together, counted from 0.
    fn between(&self, from: usize, to: usize) -> f64 {
        let own = &self.runs[self.runs.partition_point(|r| r.last < from)..];
        let own = own.iter().take_while(|r| r.first < to);
        let more = own.map(|r| (r.item - self.usual) * ((r.last + 1).min(to) - r.first.max(from)) as f64);
        self.usual * to.saturating_sub(from) as f64 + more.sum::<f64>()
    }
}
#[derive(Default)]
pub(super) struct Layout {
    pub late: bool,
    pub names: HashMap<String, String>,
    pub path: String,
    pub workbook_path: String,
    pub style_path: Option<String>,
    /// Where the additions to formats are, such as tick boxes.
    pub bag_path: Option<String>,
    pub stream_save: bool,
    /// The sheet has parts besides its cells, rules and page that would have to follow a row.
    pub more: bool,
    pub zeros: bool,
    /// Why no changed copy of this workbook can be saved.
    pub closed: Option<&'static str>,
    pub comments: HashMap<(usize, usize), String>,
    pub links: Vec<([usize; 4], String)>,
    pub charts: Vec<serde_json::Value>,
    /// The highest number in the drawing of the sheet, also of what is not shown. A new chart gets the next one.
    pub drawn: u64,
    pub pictures: Vec<serde_json::Value>,
    /// Pictures that are too many to be listed.
    pub unlisted: usize,
    pub heights: Heights,
    /// The width of a column that says nothing about it.
    pub usual_width: f64,
    /// How wide hidden columns are when they are shown again, by their place in the file.
    pub folded: HashMap<usize, f64>,
    /// The widths of the file, also past the last column that is used.
    pub widths: Vec<f64>,
    pub aside: super::aside::Aside,
    pub tables: super::tables::Tables,
    /// The web address behind each link's name in the file.
    web: HashMap<String, String>,
    formats: Vec<Style>,
    styles: Vec<Vec<Run<usize>>>,
    formulas: Vec<Vec<Run<String>>>,
    // Single-row patches do not see anchors on other rows. Keep only the
    // rectangles, never expand a reference to every cell it covers.
    formula_ranges: Vec<[usize; 4]>,
    /// Cells whose formula is also that of others, which only point to it.
    masters: HashSet<(usize, usize)>,
    /// Cells with an array formula that gives a single result.
    pub(super) arrays: HashSet<(usize, usize)>,
    /// Formulas without a result in the file, from the top.
    missing: Vec<(usize, usize)>,
    /// Those that were calculated when the file was read, and why some of the others stay empty.
    pub solved: BTreeSet<(usize, usize)>,
    pub left: BTreeMap<(usize, usize), String>,
    /// How many formulas have no result.
    pub empty: usize,
    kept: Kept,
    incomplete_ranges: bool,
}
impl Layout {
    /// What the person is told about formulas that had no result in the file.
    pub(super) fn results(&self) -> Vec<String> {
        let mut words = Vec::new();
        match self.solved.len() {
            0 => {}
            1 => words.push("One result was calculated here, because the file has none.".to_owned()),
            n => words.push(format!("{n} results were calculated here, because the file has none.")),
        }
        if self.empty > 0 {
            let named: Vec<_> = self
                .left
                .iter()
                .take(if self.empty > 3 { 2 } else { 3 })
                .map(|((r, c), why)| format!("{}{}: {why}", ooxml::column(*c), r + 1))
                .collect();
            let more = match self.empty.saturating_sub(named.len()) {
                0 => String::new(),
                1 => " One more is empty too.".into(),
                n => format!(" {n} more are empty too."),
            };
            let first = match self.empty {
                1 => "One formula stays".to_owned(),
                n => format!("{n} formulas stay"),
            };
            words.push(format!("{first} empty. {}{more}", named.join(" ")));
        }
        words
    }
    /// Enumerate compressed formula runs without walking empty cells or unrelated columns.
    pub(super) fn formula_positions(&self, limit: usize) -> Vec<(usize, usize)> {
        self.formulas
            .iter()
            .enumerate()
            .flat_map(|(column, runs)| {
                runs.iter()
                    .flat_map(move |run| (run.first..=run.last).map(move |row| (row, column)))
            })
            .take(limit)
            .collect()
    }

    pub(super) fn formulas(&self) -> impl Iterator<Item = &str> {
        self.formulas.iter().flatten().map(|run| run.item.as_str())
    }

    pub(super) fn check_writes(&self, coordinates: impl IntoIterator<Item = (usize, usize)>) -> Result<()> {
        if self.formula_ranges.is_empty() && !self.incomplete_ranges {
            return Ok(());
        }
        let targets = coordinates.into_iter().collect::<std::collections::BTreeSet<_>>();
        if targets.is_empty() {
            return Ok(());
        }
        let protected =
            || FfError::invalid("An array formula or data table controls these values. Choose another cell.");
        if self.incomplete_ranges {
            return Err(protected());
        }
        let mut budget = 2_000_000usize;
        for &[top, left, bottom, right] in &self.formula_ranges {
            for &(_, col) in targets.range((top, left)..=(bottom, right)) {
                budget = budget.checked_sub(1).ok_or_else(limit)?;
                if (left..=right).contains(&col) {
                    return Err(protected());
                }
            }
        }
        Ok(())
    }

    /// Whether the formula of a cell can be replaced without taking one away from another cell.
    pub(super) fn stands_alone(&self, row: usize, col: usize) -> bool {
        !self.masters.contains(&(row, col)) && self.check_writes([(row + 1, col + 1)]).is_ok()
    }

    /// The cells that one formula fills together with its own, or nothing when they are too many or not all known.
    pub(super) fn filled(&self, most: usize) -> Option<Vec<(usize, usize)>> {
        let mut out = Vec::new();
        for &[top, left, bottom, right] in &self.formula_ranges {
            let size = (bottom + 1 - top).saturating_mul(right + 1 - left);
            if out.len().saturating_add(size) > most {
                return None;
            }
            out.extend((top..=bottom).flat_map(|r| (left..=right).map(move |c| (r - 1, c - 1))));
        }
        (!self.incomplete_ranges).then_some(out)
    }
    pub fn has_formulas(&self) -> bool {
        !self.formulas.is_empty()
    }
    pub fn style(&self, row: usize, col: usize) -> &Style {
        &self.formats[self.style_at(row, col)]
    }
    pub fn style_at(&self, row: usize, col: usize) -> usize {
        let runs = self.styles.get(col);
        runs.and_then(|runs| find(runs, row)).map_or(0, |r| r.item)
    }
    pub fn formula(&self, row: usize, col: usize) -> Option<String> {
        let run = find(self.formulas.get(col)?, row)?;
        if row == run.first {
            return Some(run.item.clone());
        }
        Some(shift(&run.item, row - run.first))
    }
    fn save_style(&mut self, row: usize, col: usize, style: usize) -> Result<()> {
        if style >= self.formats.len() {
            return Err(damaged());
        }
        if style == 0 {
            return Ok(());
        }
        if self.styles.len() <= col {
            self.styles.resize_with(col + 1, Vec::new)
        }
        let runs = &mut self.styles[col];
        if let Some(last) = runs.last_mut().filter(|r| r.last + 1 == row && r.item == style) {
            last.last = row;
        } else {
            runs.push(Run {
                first: row,
                last: row,
                item: style,
            });
        }
        Ok(())
    }
    fn save_formula(&mut self, row: usize, col: usize, text: &str) {
        if self.formulas.len() <= col {
            self.formulas.resize_with(col + 1, Vec::new)
        }
        let runs = &mut self.formulas[col];
        // Coalesce only when the exact original spelling can be recovered.
        if let Some(last) = runs
            .last_mut()
            .filter(|r| r.last + 1 == row && shift(&r.item, row - r.first) == text)
        {
            last.last = row;
        } else {
            runs.push(Run {
                first: row,
                last: row,
                item: text.into(),
            })
        }
    }
}

/// Adjust plain row references in a filled column. Quoted labels and absolute rows are literal.
fn shift(text: &str, offset: usize) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut quoted = None;
    let (mut start, mut i) = (0, 0);
    while i < b.len() {
        if let Some(q) = quoted {
            if b[i] == q {
                quoted = None
            }
        } else if matches!(b[i], b'"' | b'\'' | b'[') {
            quoted = Some(if b[i] == b'[' { b']' } else { b[i] });
        } else if b[i].is_ascii_digit() && i > 0 && b[i - 1].is_ascii_alphabetic() {
            let from = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1
            }
            // A name such as Rate2 and a sheet such as Q1! end in digits as well.
            let word = b[..from]
                .iter()
                .rposition(|c| !c.is_ascii_alphabetic())
                .map_or(0, |n| n + 1);
            let joined = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'\\') || !c.is_ascii();
            let alone = word == 0 || !joined(b[word - 1]);
            let ends = b.get(i).is_none_or(|&c| !joined(c) && !matches!(c, b'(' | b'!'));
            if alone && ends && crate::builtin::xlsx::cell_at(&text[word..i]).is_some() {
                if let Ok(n) = text[from..i].parse::<usize>() {
                    out.push_str(&text[start..from]);
                    out.push_str(&n.saturating_add(offset).to_string());
                    start = i;
                }
            }
            continue;
        }
        i += 1;
    }
    out.push_str(&text[start..]);
    out
}

/// What the names stand for in the whole workbook, or on one sheet. A name that the sheet has for itself goes before
/// the one of the workbook.
pub(super) fn names_on(workbook: El, sheet: Option<&str>) -> HashMap<String, String> {
    let all = || {
        let lists = workbook.kids("definedNames");
        lists.flat_map(|list| list.kids("definedName")).take(10_000)
    };
    let mut names = HashMap::new();
    for n in all().filter(|n| n.at("localSheetId").is_none()) {
        if let Some((label, words)) = usable_name(n) {
            names.insert(label, words);
        }
    }
    let Some(sheet) = sheet else { return names };
    let mut sheets = workbook.kids("sheets").flat_map(|list| list.kids("sheet"));
    let place = sheets.position(|n| n.at("name") == Some(sheet));
    for n in all() {
        let Some(own) = n.at("localSheetId") else { continue };
        // Without its place among the sheets, nobody knows whose name it is.
        if place.is_some() && own.parse().ok() != place {
            continue;
        }
        if let Some(label) = n.at("name") {
            names.remove(&label.to_ascii_uppercase());
        }
        if let Some((label, words)) = usable_name(n).filter(|_| place.is_some()) {
            names.insert(label, words);
        }
    }
    names
}
fn usable_name(n: El) -> Option<(String, String)> {
    let label = n.at("name").filter(|l| l.len() <= 256)?;
    let fits = !n.at("hidden").is_some_and(on) && n.text().is_some_and(|s| s.len() <= 256);
    fits.then(|| (label.to_ascii_uppercase(), n.words()))
        .filter(|(_, words)| !goes_along(words))
}
/// Whether a name stands for a place without `$`. That place goes along with the cell that uses it, so it is no fixed one.
fn goes_along(words: &str) -> bool {
    let place = words.rsplit('!').next().unwrap_or(words);
    let loose = |p: &str| {
        let mut before = ' ';
        p.chars().any(|c| {
            let starts = c.is_ascii_alphabetic() && !before.is_ascii_alphabetic()
                || c.is_ascii_digit() && !before.is_ascii_digit();
            let found = starts && before != '$';
            before = c;
            found
        })
    };
    (words.contains('!') || xlsx::area(place).is_some()) && place.split(':').any(loose)
}
fn relations(part: &str) -> String {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    format!("{dir}{}_rels/{file}.rels", if dir.is_empty() { "" } else { "/" })
}
fn small<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Result<Vec<u8>> {
    let part = zip.by_name(name).map_err(|_| damaged())?;
    if part.size() > PART {
        return Err(limit());
    }
    let mut bytes = Vec::new();
    part.take(PART + 1).read_to_end(&mut bytes).map_err(|_| damaged())?;
    if bytes.len() as u64 > PART {
        return Err(limit());
    }
    Ok(bytes)
}

pub(super) fn read(mut input: impl Read + Seek, name: &str, kind: &str, sheet: &str, preview: bool) -> Result<Store> {
    // Use the same writer when moving between tabs of a large workbook.
    let large_input = input.seek(std::io::SeekFrom::End(0))? > (32 << 20);
    input.rewind()?;
    let mut large_parts = HashSet::new();
    let mut zip = ZipArchive::new(input).map_err(|_| damaged())?;
    if zip.len() > 50000 {
        return Err(limit());
    }
    let mut names = HashSet::new();
    let mut total = 0u64;
    let mut evidence = super::WorkbookParts::default();
    for i in 0..zip.len() {
        let file = zip.by_index(i).map_err(|_| damaged())?;
        let path = file.name().map_err(|_| damaged())?;
        if path.len() > 4096
            || path.starts_with('/')
            || path.contains('\\')
            || path.split('/').any(|p| p == "..")
            || !names.insert(path.to_string())
        {
            return Err(damaged());
        }
        if file.size() > (32 << 20) {
            large_parts.insert(path.to_string());
        }
        total = total.saturating_add(file.size());
        if total > UNPACKED {
            return Err(limit());
        }
        evidence.inspect(&path);
    }
    let mut parts = vec![];
    let main = if names.contains("_rels/.rels") {
        parts.push(("_rels/.rels".into(), small(&mut zip, "_rels/.rels")?));
        let package = ooxml::package(&parts)?;
        Pack::open(&package)?
            .rels("")
            .into_values()
            .find(|r| r.kind == "officeDocument" && !r.outside)
            .map(|r| r.target)
    } else {
        None
    }
    .unwrap_or_else(|| "xl/workbook.xml".into());
    for part in [main.clone(), relations(&main)] {
        parts.push((part.clone(), small(&mut zip, &part)?));
    }
    let index = ooxml::package(&parts)?;
    let book = Book::from_index(Pack::open(&index)?, evidence)?;
    let (info, path) = if sheet.is_empty() {
        book.sheets
            .iter()
            .find(|(s, _)| !s.hidden)
            .or_else(|| book.sheets.first())
    } else {
        book.sheets.iter().find(|(s, _)| s.name == sheet)
    }
    .ok_or_else(missing)?;
    let mut s = Store::empty(name, kind);
    s.sheet.name = info.name.clone();
    s.sheet.date_convention = if book.late { "1904" } else { "1900" }.into();
    s.summary.sheets = book.sheets.iter().map(|(info, _)| info.clone()).collect();
    s.summary.notices = book.notices;
    let mut layout = Layout {
        path: path.clone(),
        workbook_path: main.clone(),
        style_path: book
            .rels
            .values()
            .find(|r| r.kind == "styles" && !r.outside)
            .map(|r| r.target.clone()),
        bag_path: book
            .rels
            .values()
            .find(|r| r.kind == "FeaturePropertyBag" && !r.outside)
            .map(|r| r.target.clone()),
        late: book.late,
        zeros: true,
        closed: names
            .iter()
            .any(|n| n.to_ascii_lowercase().contains("signature"))
            .then_some(
            "This workbook is signed, and a change would break the signature. Save the visible rows as CSV instead.",
        ),
        usual_width: 64.,
        ..Default::default()
    };
    if let Some((_, bytes)) = parts.iter().find(|(name, _)| name == &main) {
        let workbook = tree(std::str::from_utf8(bytes).map_err(|_| damaged())?)?;
        if super::edit::structure_closed(workbook.root_element()) {
            layout.closed = Some(
                "The structure of this workbook is protected. Take the protection off in Excel, or save the visible rows as CSV.",
            );
        }
        let calc = workbook.root_element().kid("calcPr");
        layout.aside.manual = calc.and_then(|c| c.at("calcMode")) == Some("manual");
        layout.names = names_on(workbook.root_element(), Some(&s.sheet.name));
        if let Some(names) = workbook.root_element().kid("definedNames") {
            let here = book.sheets.iter().position(|(info, _)| info.name == s.sheet.name);
            if let Some(here) = here {
                layout.aside.names = print_names(workbook.root_element(), here);
            }
            for item in names.kids("definedName").take(10000) {
                let Some(label) = item.at("name") else { continue };
                if label.len() <= 256
                    && !label.starts_with("_xlnm.")
                    && item.at("localSheetId").is_none()
                    && !item.at("hidden").is_some_and(on)
                    && item.text().is_some_and(|s| s.len() <= 256)
                {
                    layout.aside.names.push((label.to_owned(), item.words()));
                }
            }
        }
    }
    let rels = relations(path);
    let mut metadata = Vec::new();
    if names.contains(&rels) {
        metadata.push((rels.clone(), small(&mut zip, &rels)?))
    }
    for kind in ["styles", "theme"] {
        if let Some(rel) = book.rels.values().find(|r| r.kind == kind && !r.outside) {
            metadata.push((rel.target.clone(), small(&mut zip, &rel.target)?))
        }
    }
    // Without this part the cells show their values, so a damaged one is no reason to refuse the file.
    if let Some((path, bytes)) = layout
        .bag_path
        .as_ref()
        .and_then(|p| Some((p, small(&mut zip, p).ok()?)))
    {
        metadata.push((path.clone(), bytes));
    }
    let package = ooxml::package(&metadata)?;
    let mut pack = Pack::open(&package)?;
    if let Some(rel) = pack
        .rels(path)
        .into_values()
        .find(|r| r.kind == "comments" && !r.outside)
    {
        let bytes = small(&mut zip, &rel.target)?;
        let doc = tree(as_text(&bytes)?)?;
        for c in doc.descendants().filter(|e| e.is("comment")) {
            if let Some(pos) = c.at("ref").and_then(xlsx::cell_at) {
                layout.comments.insert(pos, c.words());
            }
        }
    }
    for (id, rel) in pack.rels(path) {
        if rel.kind == "hyperlink" && rel.outside && rel.target.len() <= 2048 {
            layout.web.insert(id, rel.target);
        }
    }
    let views = pack
        .rels(path)
        .into_values()
        .filter(|r| r.kind == "namedSheetView" && !r.outside);
    for (i, rel) in views.enumerate() {
        let text = small(&mut zip, &rel.target)
            .ok()
            .and_then(|b| String::from_utf8(b).ok());
        let (list, more) = views::read(text.as_deref().filter(|_| i == 0).unwrap_or(""));
        layout.aside.views.list.extend(list);
        layout.aside.views.more += more;
    }
    // A drawing that can't be read stays in the file and is only not shown.
    let drawing = pack
        .rels(path)
        .into_values()
        .find(|r| r.kind == "drawing" && !r.outside)
        .and_then(|r| {
            let src = small(&mut zip, &r.target).ok()?;
            let rels = relations(&r.target);
            let list = small(&mut zip, &rels).ok()?;
            let package = ooxml::package(&[(rels, list)]).ok()?;
            let rels = Pack::open(&package).ok()?.rels(&r.target);
            Some((String::from_utf8(src).ok()?, rels))
        });
    // The same with a table. Its cells are shown as they are.
    let tables: Vec<String> = pack
        .rels(path)
        .into_values()
        .filter(|r| r.kind == "table" && !r.outside)
        .take(if preview { 0 } else { 500 })
        .filter_map(|r| String::from_utf8(small(&mut zip, &r.target).ok()?).ok())
        .collect();
    let caches: HashSet<&String> = book
        .rels
        .values()
        .filter(|r| r.kind == "slicerCache" && !r.outside && !tables.is_empty())
        .map(|r| &r.target)
        .collect();
    let sliced = super::tables::sliced(
        caches
            .into_iter()
            .take(500)
            .filter_map(|p| String::from_utf8(small(&mut zip, p).ok()?).ok()),
    );
    let mut ink = Ink::new();
    let formats = xlsx::formats(&mut pack, &book.rels, &mut ink)?;
    let mut looks = HashMap::new();
    for (format, code) in formats.cell_formats() {
        if layout.formats.len() >= 70000 {
            return Err(limit());
        }
        let mut cell = Cell {
            format: format.clone(),
            ..Default::default()
        };
        let text = look(&cell, &mut looks, &mut s.sheet.looks)?;
        cell.value = Value::Number(1., false);
        let numeric = look(&cell, &mut looks, &mut s.sheet.looks)?;
        layout.formats.push(Style {
            code: code.into(),
            text,
            numeric,
            date: code != "General" && numbers::show(1., code, book.late).date,
        });
    }
    if layout.formats.is_empty() {
        return Err(damaged());
    }
    let mut strings = Vec::new();
    if let Some(rel) = book.rels.values().find(|r| r.kind == "sharedStrings" && !r.outside) {
        let file = zip.by_name(&rel.target).map_err(|_| damaged())?;
        let mut text = String::new();
        scan(file, |tag, open, _, body| {
            if !open && tag == "t" {
                append(&mut text, body)?
            }
            if !open && tag == "si" {
                if strings.len() >= MAX_SPANS {
                    return Err(limit());
                }
                strings.push(save_text(&mut s, &text, TEXT)?);
                text.clear();
            }
            Ok(true)
        })?;
    }
    {
        let mut file = zip.by_name(path).map_err(|_| damaged())?;
        layout.stream_save = large_input || book.sheets.iter().any(|(_, path)| large_parts.contains(path));
        if preview || file.size() < 4 << 20 {
            worksheet(file, &mut s, &mut layout, &strings, preview)?;
        } else {
            // Overlap decompression and parsing without holding the inflated sheet. Back pressure
            // limits the queue to two blocks. An invalid token drops the receiver and stops the read.
            std::thread::scope(|scope| -> Result<()> {
                let (send, receive) = std::sync::mpsc::sync_channel(2);
                let parse = std::thread::Builder::new().spawn_scoped(scope, || {
                    worksheet(Blocks(receive), &mut s, &mut layout, &strings, false)
                })?;
                loop {
                    let mut block = Vec::with_capacity(BLOCK);
                    let n = file
                        .by_ref()
                        .take(BLOCK as u64)
                        .read_to_end(&mut block)
                        .map_err(|_| damaged())?;
                    if n == 0 || send.send(block).is_err() {
                        break;
                    }
                }
                drop(send);
                parse.join().map_err(|_| damaged())?
            })?;
        }
    }
    if let Some((src, rels)) = drawing.filter(|_| !preview) {
        let mut budget = 16usize << 20;
        let chart = |name: &str| {
            let text = String::from_utf8(small(&mut zip, name).ok()?).ok()?;
            budget = budget.checked_sub(text.len())?;
            Some(text)
        };
        let width = |c: usize| s.sheet.widths.get(c).copied().filter(|w| *w > 0.).unwrap_or(64.);
        let high = |from, to| layout.heights.between(from, to);
        (layout.charts, layout.drawn) = super::edit::charts_of(&src, &rels, &s.sheet.name, chart, width, high);
        (layout.pictures, layout.unlisted) = super::edit::pictures_of(&src, &rels);
        if !layout.pictures.is_empty() && (s.rows.is_empty() || s.columns == 0) {
            // A sheet with nothing but pictures still needs a cell to be shown.
            let rows = s.rows.len().max(1);
            fill_rows(&mut s, rows);
            s.columns = s.columns.max(1);
            s.sheet.widths = layout.widths.iter().take(s.columns).copied().collect();
        }
    }
    if !preview {
        layout.tables = super::tables::Tables::read(tables.iter().map(String::as_str), &formats, sliced);
        let styles = layout.style_path.as_deref().and_then(|p| pack.text(p));
        let names = std::mem::take(&mut layout.aside.names);
        let (views, manual) = (std::mem::take(&mut layout.aside.views), layout.aside.manual);
        layout.aside = Aside::read(std::mem::take(&mut layout.kept), &formats, styles.as_deref(), names);
        (layout.aside.views, layout.aside.manual) = (views, manual);
    }
    s.excel = Some(layout);
    if !preview {
        settle(&mut s, zip.into_inner(), !large_input && large_parts.is_empty())?;
    }
    Ok(s)
}

const BLOCK: usize = 256 << 10;
/// Formulas without a result that are calculated in a file too large to be read as a whole.
const MISSING_MOST: usize = 100_000;
struct Blocks(std::sync::mpsc::Receiver<Vec<u8>>);
impl Read for Blocks {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let Ok(block) = self.0.recv() else { return Ok(0) };
        let mut part = block.as_slice();
        let n = part.read(buf)?;
        if !part.is_empty() {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(n)
    }
}

fn append(text: &mut String, body: &str) -> Result<()> {
    if text.len() + body.len() > MAX_CELL {
        return Err(limit());
    }
    if body.contains('&') {
        // Reuse the strict entity and code-point checks, without a tree for the sheet.
        let fragment = format!("<v>{body}</v>");
        text.push_str(&tree(&fragment)?.root_element().words());
    } else {
        text.push_str(body)
    }
    Ok(())
}
fn save_text(store: &mut Store, s: &str, kind: u8) -> Result<Span> {
    let span = Span::new(store.bytes.len(), s.len(), kind)?;
    if kind == TEXT && s.contains("_x") {
        let value = xlsx::unescaped(s.to_owned());
        let span = Span::new(store.bytes.len(), value.len(), kind)?;
        store.bytes.push_str(&value);
        return Ok(span);
    }
    store.bytes.push_str(s);
    Ok(span)
}

/// Keep only the tail of a split token. The matching stack reuses its short names at each depth.
fn scan(mut stream: impl Read, mut visit: impl FnMut(&str, bool, &str, &str) -> Result<bool>) -> Result<()> {
    let mut buffer = Vec::<u8>::new();
    let mut chunk = vec![0u8; BLOCK];
    let mut stack = Vec::<String>::new();
    let mut depth = 0;
    let mut seen = false;
    let mut remaining = UNPACKED;
    loop {
        let n = stream.read(&mut chunk).map_err(|_| damaged())?;
        if n == 0 {
            break;
        }
        remaining = remaining.checked_sub(n as u64).ok_or_else(limit)?;
        buffer.extend_from_slice(&chunk[..n]);
        let mut start = 0;
        while start < buffer.len() {
            let Some(i) = buffer[start..].iter().position(|v| *v == b'<') else {
                break;
            };
            let open = start + i;
            let name_at = open + 1;
            if buffer[name_at..].starts_with(b"!--") {
                let Some(end) = buffer[name_at + 3..].windows(3).position(|w| w == b"-->") else {
                    break;
                };
                start = name_at + 3 + end + 3;
                continue;
            }
            let mut end = name_at;
            let mut quote = 0;
            while end < buffer.len() {
                let c = buffer[end];
                if quote != 0 {
                    if c == quote {
                        quote = 0
                    }
                } else if c == b'>' {
                    break;
                } else if c == b'\'' || c == b'"' {
                    quote = c
                } else if c == b'<' {
                    return Err(damaged());
                }
                end += 1;
            }
            if end == buffer.len() {
                break;
            }
            let tag = as_text(&buffer[name_at..end])?;
            let body = as_text(&buffer[start..open])?;
            start = end + 1;
            if tag.starts_with('?') && tag.ends_with('?') {
                continue;
            }
            if tag.starts_with('!') || tag.is_empty() || tag.len() > MAX_CELL {
                return Err(damaged());
            }
            if let Some(close) = tag.strip_prefix('/') {
                if depth == 0 || stack[depth - 1] != close.trim_end() {
                    return Err(damaged());
                }
                depth -= 1;
                let local = close.trim_end().rsplit(':').next().unwrap_or_default();
                if !visit(local, false, "", body)? {
                    return Ok(());
                }
                continue;
            }
            if depth == 0 && seen {
                return Err(damaged());
            }
            seen = true;
            let one = tag.ends_with('/');
            let tag = tag.strip_suffix('/').unwrap_or(tag);
            let name = &tag[..tag
                .as_bytes()
                .iter()
                .position(|c| c.is_ascii_whitespace())
                .unwrap_or(tag.len())];
            if name.is_empty() || name.len() > 1024 || depth >= 200 {
                return Err(damaged());
            }
            // The common cell has a single saved value and no nested styling or formula.
            // Handle a complete token in place. Split, empty and rich values use the same
            // streaming visitor a tag at a time.
            if name == "c" && !one && buffer[start..].starts_with(b"<v>") {
                let value = &buffer[start + 3..];
                if let Some(len) = value.iter().take(256).position(|v| *v == b'<') {
                    if len > 0 && value[len..].starts_with(b"</v></c>") {
                        if !visit(name, true, tag, as_text(&value[..len])?)? || !visit(name, false, "", "")? {
                            return Ok(());
                        }
                        start += 3 + len + 8;
                        continue;
                    }
                }
            }
            let local = name.rsplit(':').next().unwrap_or_default();
            if !visit(local, true, tag, "")? {
                return Ok(());
            }
            if one {
                if !visit(local, false, "", "")? {
                    return Ok(());
                }
            } else {
                if depth == stack.len() {
                    stack.push(String::new())
                }
                stack[depth].clear();
                stack[depth].push_str(name);
                depth += 1;
            }
        }
        buffer.drain(..start);
        if buffer.len() > MAX_CELL {
            return Err(limit());
        }
    }
    if !seen || depth != 0 || !buffer.iter().all(u8::is_ascii_whitespace) {
        return Err(damaged());
    }
    Ok(())
}

#[derive(Default)]
struct Current {
    value: String,
    formula: String,
    has_value: bool,
    has_formula: bool,
    shared_index: Option<usize>,
    shared_text: bool,
    kind: u8,
}

// A cell has up to three attributes of interest. Scan the tag once even for long addresses.
fn fields(tag: &str) -> Result<(Option<&str>, Option<&str>, usize)> {
    let (mut reference, mut kind, mut style) = (None, None, 0);
    let bytes = tag.as_bytes();
    let mut pos = bytes.iter().position(u8::is_ascii_whitespace).unwrap_or(bytes.len());
    while pos < bytes.len() {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos == bytes.len() {
            break;
        }
        let start = pos;
        while pos < bytes.len() && bytes[pos] != b'=' && !bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let key = &bytes[start..pos];
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if bytes.get(pos) != Some(&b'=') {
            return Err(damaged());
        }
        pos += 1;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let quote = *bytes
            .get(pos)
            .filter(|c| matches!(c, b'\'' | b'"'))
            .ok_or_else(damaged)?;
        pos += 1;
        let start = pos;
        while pos < bytes.len() && bytes[pos] != quote {
            pos += 1;
        }
        if pos == bytes.len() {
            return Err(damaged());
        }
        let value = &tag[start..pos];
        pos += 1;
        match key {
            b"r" => reference = Some(value),
            b"t" => kind = Some(value),
            b"s" => style = number(value)?,
            _ => {}
        }
    }
    Ok((reference, kind, style))
}

/// How deep a row or a column is grouped. What is no number is no group.
fn level(said: Option<&str>) -> usize {
    said.and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}
fn worksheet(input: impl Read, s: &mut Store, layout: &mut Layout, strings: &[Span], preview: bool) -> Result<()> {
    let mut kept = Kept::default();
    let mut sheet = false;
    let mut data = false;
    let mut in_row = false;
    let mut in_cell = false;
    let mut row = 0;
    let mut col = 0;
    let mut labelled = 0;
    let mut all_text = true;
    let mut heading = None;
    let mut first = None;
    // -1 marks "no width stored in file" so the UI auto-fits it without conflating with an explicit 84px width.
    let mut widths = vec![-1.; MAX_COLUMNS];
    let mut width_work = 0usize;
    let mut merged_rows = 0;
    let mut no_result = 0;
    let mut cell = Current::default();
    let mut shared = HashMap::<usize, (usize, usize, String)>::new();
    scan(input, |tag, open, attrs, body| {
        let at = |key| office::attribute(attrs, key);
        let integer = |key| at(key).map(number).transpose();
        if !data {
            kept.see(tag, open, attrs, body);
            layout.more |= open && !kept.known(tag);
        } else if tag == "f" && open {
            // A formula that is shared by many cells says where they are.
            layout.more |= at("t").is_some_and(|t| t != "normal");
        }
        match (tag, open) {
            ("worksheet", true) => sheet = true,
            ("sheetView", true) => layout.zeros = at("showZeros").is_none_or(on),
            ("sheetFormatPr", true) => {
                let points = at("defaultRowHeight").and_then(|v| v.parse::<f64>().ok());
                if let Some(points) = points.filter(|h| (0. ..=409.5).contains(h)) {
                    layout.heights.usual = points * 96. / 72.;
                }
                let digits = at("defaultColWidth").and_then(|v| v.parse::<f64>().ok());
                if let Some(digits) = digits.filter(|w| (1. ..=255.).contains(w)) {
                    layout.usual_width = (digits * 7.).round();
                }
            }
            ("outlinePr", true) => {
                let before = |key| at(key).is_some_and(|v| !on(v));
                s.levels[0].before = before("summaryBelow");
                s.levels[1].before = before("summaryRight");
            }
            ("pane", true) if matches!(at("state"), Some("frozen" | "frozenSplit")) => {
                s.sheet.frozen_rows = integer("ySplit")?.unwrap_or_default().min(EXCEL_ROWS);
                s.sheet.frozen_columns = integer("xSplit")?.unwrap_or_default().min(MAX_COLUMNS);
            }
            ("col", true) => {
                let from = integer("min")?.ok_or_else(damaged)?;
                let to = integer("max")?.ok_or_else(damaged)?;
                if from == 0 || to < from || to > MAX_COLUMNS {
                    return Err(damaged());
                }
                width_work += to + 1 - from;
                if width_work > 5_000_000 {
                    return Err(limit());
                }
                let mut width = at("width")
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|w| w.is_finite())
                    .map_or(-1., |w| (w.clamp(0., 255.) * 7.).round());
                if at("hidden").is_some_and(on) {
                    if width > 0. {
                        layout.folded.extend((from - 1..to).map(|c| (c, width)));
                    }
                    width = 0.;
                }
                widths[from - 1..to].fill(width);
                let level = level(at("outlineLevel"));
                s.levels[1].read(from, to, level, at("collapsed").is_some_and(on));
            }
            ("mergeCell", true) => {
                let range = at("ref").and_then(xlsx::area).ok_or_else(damaged)?;
                if s.sheet.merged.len() >= 100_000 {
                    return Err(limit());
                }
                s.sheet.merged.push(range.map(|n| n + 1));
                merged_rows = merged_rows.max(range[2] + 1);
                s.columns = s.columns.max(range[3] + 1);
            }
            ("hyperlink", true) => {
                if layout.links.len() < 100_000 {
                    let name = |s: &str| office::unescape(s);
                    let place = at("location").map(|l| format!("#{}", name(l)));
                    let web = at("r:id").and_then(|id| layout.web.get(id)).cloned();
                    let to = match (web, place) {
                        (Some(web), Some(place)) => web + &place,
                        (Some(to), None) | (None, Some(to)) => to,
                        (None, None) => return Ok(true),
                    };
                    if let Some(area) = at("ref").and_then(xlsx::area) {
                        layout.links.push((area, to));
                    }
                }
            }
            ("autoFilter", true) => {
                layout.aside.views.filter = at("ref").and_then(xlsx::area).map(|a| (a.map(|n| n + 1), false));
            }
            ("filterColumn" | "sortState", true) => {
                if let Some(own) = &mut layout.aside.views.filter {
                    own.1 = true;
                }
            }
            ("tablePart", true) => layout.aside.views.tables = true,
            ("sheetData", flag) => data = flag,
            ("row", true) if data => {
                if in_row {
                    return Err(damaged());
                }
                let next = integer("r")?.unwrap_or(row + 1);
                if next <= row || next > EXCEL_ROWS {
                    return Err(damaged());
                }
                if preview && next > PREVIEW {
                    return Ok(false);
                }
                row = next;
                col = 0;
                labelled = 0;
                all_text = true;
                in_row = true;
                let high = at("ht").and_then(|v| v.parse::<f64>().ok());
                if at("hidden").is_some_and(on) || high == Some(0.) {
                    s.sheet.hidden_rows.push(row);
                    layout.heights.add(row - 1, 0.);
                    if let Some(points) = high.filter(|h| *h > 0. && *h <= 409.5) {
                        Heights::extend(&mut layout.heights.folded, row - 1, points * 96. / 72.);
                    }
                } else if let Some(points) = high.filter(|h| (0. ..=409.5).contains(h)) {
                    layout.heights.add(row - 1, points * 96. / 72.);
                }
                let level = level(at("outlineLevel"));
                s.levels[0].read(row, row, level, at("collapsed").is_some_and(on));
                fill_rows(s, row);
            }
            ("row", false) if data => {
                if !in_row || in_cell {
                    return Err(damaged());
                }
                in_row = false;
                if col > 0 {
                    first.get_or_insert(row - 1);
                }
                if labelled > 1 && all_text && row <= 20 {
                    heading.get_or_insert(row - 1);
                }
                s.columns = s.columns.max(col);
            }
            ("c", true) if data => {
                if !in_row || in_cell {
                    return Err(damaged());
                }
                in_cell = true;
                let (reference, kind, style) = fields(attrs)?;
                let next = match reference {
                    None => col + 1,
                    Some(r) => xlsx::cell_at(r)
                        .filter(|(i, _)| i + 1 == row)
                        .map(|(_, j)| j + 1)
                        .ok_or_else(damaged)?,
                };
                if next <= col || next > MAX_COLUMNS {
                    return Err(damaged());
                }
                col = next;
                cell.kind = match kind {
                    Some("s" | "inlineStr" | "str") => TEXT,
                    Some("b") => BOOLEAN,
                    Some("e") => ERROR,
                    Some("d") => DATE,
                    _ => NUMBER,
                };
                cell.shared_text = kind == Some("s");
                cell.has_value = false;
                cell.has_formula = false;
                cell.shared_index = None;
                cell.value.clear();
                cell.formula.clear();
                if style != 0 {
                    layout.save_style(row - 1, col - 1, style)?;
                }
                if !body.is_empty() {
                    cell.has_value = true;
                    append(&mut cell.value, body)?;
                }
            }
            ("f", true) if in_cell => {
                cell.has_formula = true;
                match at("t") {
                    Some("shared") => cell.shared_index = integer("si")?,
                    Some("array" | "dataTable") => match at("ref").and_then(xlsx::area) {
                        Some([a, b, c, d]) if a == c && b == d && a + 1 == row && b + 1 == col => {
                            if layout.arrays.len() < 100_000 && at("t") == Some("array") {
                                layout.arrays.insert((a, b));
                            }
                        }
                        Some(area) if layout.formula_ranges.len() < 100_000 => {
                            layout.formula_ranges.push(area.map(|n| n + 1));
                        }
                        _ => layout.incomplete_ranges = true,
                    },
                    Some(t) if t.contains('&') => layout.incomplete_ranges = true,
                    _ => {}
                }
            }
            ("f", false) if in_cell => append(&mut cell.formula, body)?,
            ("v" | "t", false) if in_cell => {
                cell.has_value = true;
                append(&mut cell.value, body)?;
            }
            ("c", false) if data => {
                if !in_cell {
                    return Err(damaged());
                }
                in_cell = false;
                if cell.has_formula {
                    if let Some(id) = cell.shared_index {
                        if !cell.formula.is_empty() {
                            if shared.len() > 100_000 {
                                return Err(limit());
                            }
                            shared.insert(id, (row, col, cell.formula.clone()));
                            layout.masters.insert((row - 1, col - 1));
                        } else if let Some((r, c, base)) = shared.get(&id) {
                            if *c == col && *r < row {
                                cell.formula = shift(base, row - *r);
                            } else if let Some(text) = super::edit::shared::carried(
                                base,
                                row as isize - *r as isize,
                                col as isize - *c as isize,
                            ) {
                                cell.formula = text;
                            }
                        }
                    }
                    layout.save_formula(row - 1, col - 1, &cell.formula);
                    if !cell.has_value || cell.kind != TEXT && cell.value.trim().is_empty() {
                        no_result += 1;
                        if layout.missing.len() < MISSING_MOST {
                            layout.missing.push((row - 1, col - 1));
                        }
                        cell.kind = MISSING;
                        cell.shared_text = false;
                    }
                }
                if !cell.value.is_empty() {
                    labelled += 1;
                    all_text &= cell.kind == TEXT;
                }
                let span = if cell.shared_text {
                    *strings.get(number(cell.value.trim())?).ok_or_else(damaged)?
                } else {
                    save_text(s, &cell.value, cell.kind)?
                };
                let start = s.rows[row - 1].start as usize;
                if s.spans.len() + s.sparse.len() >= MAX_SPANS {
                    return Err(limit());
                }
                if start + col - 1 > s.spans.len() + 32 {
                    if s.sparse.len() >= 5_000_000 {
                        return Err(limit());
                    }
                    s.sparse.insert(((row - 1) as u32, (col - 1) as u16), span);
                } else {
                    s.spans.resize(start + col - 1, Span::default());
                    s.spans.push(span);
                }
            }
            _ => {}
        }
        Ok(true)
    })?;
    if !sheet {
        return Err(damaged());
    }
    if !preview {
        fill_rows(s, merged_rows);
        layout.kept = kept;
    }
    s.heading = heading.or(first).unwrap_or_default();
    s.sheet.hidden_columns = widths
        .iter()
        .enumerate()
        .filter_map(|(i, w)| (*w == 0.).then_some(i + 1))
        .collect();
    layout.widths.clone_from(&widths);
    widths.truncate(s.columns);
    s.sheet.widths = widths;
    layout.empty = no_result;
    if preview && no_result > 0 {
        s.summary.notices.push(format!(
            "{no_result} formula results are missing. Check the original file."
        ));
    }
    Ok(())
}
/// Calculates the formulas that the file has no results for, and says how many stay empty and which.
fn settle(s: &mut Store, input: impl Read + Seek, whole: bool) -> Result<()> {
    let Some((missing, empty)) = s.excel.as_mut().map(|l| (std::mem::take(&mut l.missing), l.empty)) else {
        return Ok(());
    };
    if empty == 0 {
        return Ok(());
    }
    let bytes = if whole { read_all(input).ok() } else { None };
    let solved = super::edit::missing_results(bytes.as_deref(), s, &missing);
    drop(bytes);
    let mut done = BTreeSet::new();
    for (&(row, col), value) in &solved.cells {
        let kind = match value.kind() {
            "text" => TEXT,
            "boolean" => BOOLEAN,
            "error" => ERROR,
            _ => NUMBER,
        };
        if row <= s.rows.len() && col <= s.columns {
            s.put(row - 1, col - 1, &value.cached(), kind)?;
            done.insert((row - 1, col - 1));
        }
    }
    let empty = empty.saturating_sub(done.len());
    let left: BTreeMap<_, _> = solved
        .left
        .into_iter()
        .map(|((r, c), why)| ((r - 1, c - 1), why))
        .collect();
    if let Some(layout) = &mut s.excel {
        (layout.solved, layout.left, layout.empty) = (done, left, empty);
        s.summary.notices.extend(layout.results());
    }
    Ok(())
}
fn read_all(mut input: impl Read + Seek) -> Result<Vec<u8>> {
    input.rewind()?;
    let mut bytes = Vec::new();
    input.take((32 << 20) + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 32 << 20 {
        return Err(limit());
    }
    Ok(bytes)
}
fn fill_rows(store: &mut Store, count: usize) {
    while store.rows.len() < count {
        store.rows.push(Row {
            start: store.spans.len() as u32,
            source: store.rows.len() as u32 + 1,
        })
    }
}
