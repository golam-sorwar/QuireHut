//! The tables of a sheet: cells with a heading row, a name and colours of their own. A heading stands twice in the
//! file, in its cell and in the list of the table, and Excel repairs a file in which the two differ.
use super::{aside::hex, aside::Tone, store::Store};
use crate::builtin::{
    pack::{on, tree, El, Step},
    xlsx::{area, unescaped, Formats},
};
use ff_core::{FfError, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Tables that are read of one sheet.
const MOST: usize = 500;
/// The letters of a heading that Excel keeps.
const LONGEST: usize = 255;
/// The looks that can be chosen: a name before the number, and how many colours follow. The first has no colour.
const LOOKS: [(&str, usize); 4] = [("Light", 0), ("Medium", 0), ("Medium", 7), ("Dark", 0)];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Table {
    pub name: String,
    /// The first and last row and column, counted from one.
    pub area: [usize; 4],
    pub heads: bool,
    pub totals: bool,
    pub columns: Vec<String>,
    pub look: String,
    /// Bands of rows, and a strong first and last column.
    pub marks: [bool; 3],
    /// It is filled from somewhere else, such as a database.
    pub linked: bool,
    /// The number by which other parts of the workbook know it.
    pub id: Option<u32>,
}
impl Table {
    pub fn read(root: El) -> Option<Self> {
        let [a, b, c, d] = root.at("ref").and_then(area)?.map(|n| n + 1);
        let columns = root.kid("tableColumns").into_iter().flat_map(|l| l.kids("tableColumn"));
        let columns: Vec<_> = columns
            .map(|c| unescaped(c.at("name").unwrap_or("").to_owned()))
            .collect();
        let count = |k: &str, usual: i64| root.whole(k).unwrap_or(usual) > 0;
        let style = root.kid("tableStyleInfo");
        let mark = |k: &str| style.and_then(|s| s.at(k)).is_some_and(on);
        let table = Self {
            name: root.at("displayName").or(root.at("name"))?.to_owned(),
            area: [a, b, c, d],
            heads: count("headerRowCount", 1),
            totals: count("totalsRowCount", 0),
            look: style.and_then(|s| s.at("name")).unwrap_or("").to_owned(),
            marks: ["showRowStripes", "showFirstColumn", "showLastColumn"].map(mark),
            linked: root.at("tableType").is_some_and(|t| t != "worksheet"),
            id: root.at("id").and_then(|i| i.trim().parse().ok()),
            columns,
        };
        (table.columns.len() == d - b + 1 && a + usize::from(table.heads) + usize::from(table.totals) <= c + 1)
            .then_some(table)
    }
    /// The first and the last row between the headings and the totals.
    pub fn body(&self) -> [usize; 2] {
        [
            self.area[0] + usize::from(self.heads),
            self.area[2] - usize::from(self.totals),
        ]
    }
    pub fn holds(&self, (row, column): (usize, usize)) -> bool {
        let [a, b, c, d] = self.area;
        (a..=c).contains(&row) && (b..=d).contains(&column)
    }
    pub fn meets(&self, [a, b, c, d]: [usize; 4]) -> bool {
        self.area[0] <= c && a <= self.area[2] && self.area[1] <= d && b <= self.area[3]
    }
    pub fn heading(&self, (row, column): (usize, usize)) -> bool {
        self.heads && row == self.area[0] && self.holds((row, column))
    }
}
/// The name of a ready-made look of Excel.
pub(super) fn known_look(name: &str) -> bool {
    let most = |kind: &str| match kind {
        "Light" => 21,
        "Medium" => 28,
        _ => 11,
    };
    ["Light", "Medium", "Dark"].iter().any(|kind| {
        name.strip_prefix("TableStyle")
            .and_then(|n| n.strip_prefix(kind))
            .and_then(|n| n.parse::<usize>().ok().filter(|v| v.to_string() == n))
            .is_some_and(|n| (1..=most(kind)).contains(&n))
    })
}
/// Headings as a table can have them: none is empty and none is there twice.
pub(super) fn unique(words: Vec<String>, taken: &[String]) -> Vec<String> {
    let mut seen: HashSet<String> = taken.iter().map(|w| w.to_lowercase()).collect();
    // What a person wrote keeps its name. The made ones go around it.
    let wrote: HashSet<String> = words.iter().map(|w| w.trim().to_lowercase()).collect();
    let short = |w: &str, room: usize| {
        let mut left = LONGEST - room;
        let fits = |c: &char| match left.checked_sub(c.len_utf16()) {
            Some(rest) => {
                left = rest;
                true
            }
            None => false,
        };
        w.chars().take_while(fits).collect::<String>()
    };
    let mut last = HashMap::new();
    words
        .into_iter()
        .enumerate()
        .map(|(i, word)| {
            let word: String = word.chars().filter(|c| !c.is_control() || *c == '\n').collect();
            let blank = word.trim().is_empty();
            let own = short(&word, 0);
            if !blank && seen.insert(own.to_lowercase()) {
                return own;
            }
            let base = if blank { "Column".to_owned() } else { short(&word, 8) };
            let n = last.entry(base.to_lowercase()).or_insert(if blank { i } else { 1 });
            loop {
                *n += 1;
                let next = format!("{base}{n}");
                let low = next.to_lowercase();
                if !wrote.contains(&low) && seen.insert(low) {
                    return next;
                }
            }
        })
        .collect()
}
pub(super) fn no_heading() -> FfError {
    FfError::invalid("Each column of a table needs a heading of its own, and it can't be empty or a formula.")
}
/// The headings of a table with new words in some of its cells, or an error when the table could not have them.
pub(super) fn renamed(old: &[String], new: &BTreeMap<usize, String>) -> Result<Vec<String>> {
    let mut out = old.to_vec();
    for (&i, word) in new {
        *out.get_mut(i).ok_or_else(no_heading)? = word.clone();
    }
    let mut seen = HashSet::new();
    let mut fine =
        |w: &String| !w.trim().is_empty() && w.encode_utf16().count() <= LONGEST && seen.insert(w.to_lowercase());
    if out.iter().all(&mut fine) {
        Ok(out)
    } else {
        Err(no_heading())
    }
}

/// The colours of the parts of a table.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
struct Look {
    name: String,
    head: Tone,
    bands: [Tone; 2],
}
#[derive(Default)]
pub(super) struct Tables {
    pub list: Vec<Table>,
    /// The looks of the tables of the sheet, and then those that can be chosen, in the colours of this workbook.
    looks: Vec<Look>,
    offered: usize,
    /// The numbers of the tables that have a slicer of Excel.
    sliced: HashSet<u32>,
}
/// The numbers of the tables that these parts filter. One that can't be read counts for none.
pub(super) fn sliced(parts: impl Iterator<Item = String>) -> HashSet<u32> {
    let mut out = HashSet::new();
    for text in parts {
        let Ok(doc) = tree(&text) else { continue };
        let own = doc.descendants().filter(|n| n.is("tableSlicerCache"));
        out.extend(own.filter_map(|n| n.at("tableId")?.trim().parse::<u32>().ok()));
    }
    out
}
impl Tables {
    pub fn read<'a>(parts: impl Iterator<Item = &'a str>, formats: &Formats, sliced: HashSet<u32>) -> Self {
        let read = |text: &str| Table::read(tree(text).ok()?.root_element());
        let mut list: Vec<Table> = parts.take(MOST).filter_map(read).collect();
        list.sort_by_key(|t| t.area);
        let offered = LOOKS
            .iter()
            .flat_map(|(kind, from)| (1..=7).map(move |n| format!("TableStyle{kind}{}", from + n)));
        let look = |name: String| {
            let c = formats.table(&name)?;
            let tone = |fill, letters, bold| Tone {
                fill: Option::map(fill, hex),
                colour: Option::map(letters, hex),
                bold,
                ..Default::default()
            };
            Some(Look {
                head: tone(c.head, Some(c.letters).filter(|l| *l != [0; 3]), Some(true)),
                bands: c.bands.map(|b| tone(b, c.body, None)),
                name,
            })
        };
        let mut looks: Vec<Look> = offered.filter_map(look).collect();
        let offered = looks.len();
        for table in &list {
            if !table.look.is_empty() && !looks.iter().any(|l| l.name == table.look) {
                looks.extend(look(table.look.clone()));
            }
        }
        Self {
            list,
            looks,
            offered,
            sliced,
        }
    }
    pub fn summary(&self) -> Value {
        let one = |t: &Table| {
            json!({"name":t.name,"area":t.area,"headings":t.heads,"totals":t.totals,"columns":t.columns,
                "look":t.look,"bands":t.marks[0],"first":t.marks[1],"last":t.marks[2],"linked":t.linked,
                "slicers":t.id.is_some_and(|id| self.sliced.contains(&id))})
        };
        json!({"list":self.list.iter().map(one).collect::<Vec<_>>(),"looks":self.looks[..self.offered]})
    }
}
impl Store {
    fn own_tables(&self) -> &[Table] {
        self.excel.as_ref().map_or(&[], |e| &e.tables.list)
    }
    pub fn has_tables(&self) -> bool {
        !self.own_tables().is_empty()
    }
    /// Whether these cells, counted from one, are part of a table.
    pub fn in_table(&self, area: [usize; 4]) -> bool {
        self.own_tables().iter().any(|t| t.meets(area))
    }
    /// The colours that a table gives to a cell. The cell's own look goes over them.
    pub fn table_tone(&self, row: usize, col: usize) -> Option<Tone> {
        let tables = &self.excel.as_ref()?.tables;
        let (r, c) = self.in_file(row, col)?;
        let at = (r + 1, c + 1);
        let table = tables.list.iter().find(|t| t.holds(at))?;
        let look = tables.looks.iter().find(|l| l.name == table.look)?;
        let [first, last] = table.body();
        let mut tone = if at.0 < first {
            look.head.clone()
        } else if at.0 > last {
            Tone {
                bold: Some(true),
                ..Default::default()
            }
        } else {
            // Without bands the light looks have no colour, and the others the quieter of their two.
            let band = if table.marks[0] { (at.0 - first) % 2 } else { 1 };
            look.bands[band].clone()
        };
        if table.marks[1] && at.1 == table.area[1] || table.marks[2] && at.1 == table.area[3] {
            tone.bold = Some(true);
        }
        (tone != Tone::default()).then_some(tone)
    }
    /// What is typed into the heading of a table is a word, whatever it looks like. The words are given with their
    /// places, counted from one. Those that change are returned, and headings that a table can't have are refused.
    pub fn headings_typed(&self, typed: &[((usize, usize), &str, &str)]) -> Result<Vec<usize>> {
        let mut words = vec![];
        for table in self.own_tables() {
            let mut new = BTreeMap::new();
            for (i, (at, kind, value)) in typed.iter().enumerate() {
                if !table.heading(*at) {
                    continue;
                }
                if matches!(*kind, "formula" | "clear" | "error") {
                    return Err(no_heading());
                }
                if self.needs_stream_save() {
                    return Err(FfError::invalid(
                        "The headings of a table in a workbook this large stay as they are. Save a smaller copy first.",
                    ));
                }
                new.insert(at.1 - table.area[1], (*value).to_owned());
                if *kind != "text" {
                    words.push(i);
                }
            }
            if new.is_empty() {
                continue;
            }
            let row = table.area[0] - 1;
            let now = |i: usize| self.details(row, table.area[1] - 1 + i).raw;
            let old: Vec<String> = (0..table.columns.len()).map(now).collect();
            renamed(&old, &new)?;
        }
        Ok(words)
    }
}
