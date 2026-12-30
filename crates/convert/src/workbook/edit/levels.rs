//! Groups of rows and columns in the file of a sheet. The levels are worked out by `outline`, as they are for the screen.
use super::{super::outline::Levels, *};
use crate::builtin::pack::on;

/// What a line of the file says about its group.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Said {
    level: usize,
    hidden: bool,
    mark: bool,
}
impl Said {
    fn of(node: El, size: &str) -> Result<Self> {
        let level = match node.at("outlineLevel") {
            Some(n) => n.trim().parse().map_err(|_| unsupported())?,
            None => 0,
        };
        Ok(Self {
            level,
            hidden: node.at("hidden").is_some_and(on) || node.number(size) == Some(0.),
            mark: node.at("collapsed").is_some_and(on),
        })
    }
    fn attributes(self, before: Self, size: &'static str) -> Vec<(&'static str, Option<String>)> {
        let yes = |v: bool| v.then(|| "1".to_owned());
        let mut out = vec![
            ("outlineLevel", (self.level > 0).then(|| self.level.to_string())),
            ("collapsed", yes(self.mark)),
        ];
        if self.hidden != before.hidden {
            out.push(("hidden", yes(self.hidden)));
            // A line without a size would stay away.
            if !self.hidden && !size.is_empty() {
                out.push((size, None));
            }
        }
        out
    }
}
/// The first and last number of a `col`, in the order of the file.
fn reach(col: El, previous: usize) -> Result<(usize, usize)> {
    let get = |key: &str| {
        let n = col.at(key).and_then(|s| s.parse::<usize>().ok());
        n.ok_or_else(unsupported)
    };
    let (min, max) = (get("min")?, get("max")?);
    if min <= previous || max < min || max > 16_384 {
        return Err(unsupported());
    }
    Ok((min, max))
}
struct Lines {
    levels: Levels,
    hidden: Vec<usize>,
}
impl Lines {
    fn read(root: El, rows: bool) -> Result<Self> {
        let (mut levels, mut hidden) = (Levels::default(), vec![]);
        levels.whole = true;
        let side = if rows { "summaryBelow" } else { "summaryRight" };
        levels.before = root
            .path("sheetPr/outlinePr")
            .and_then(|p| p.at(side))
            .is_some_and(|v| !on(v));
        let mut see = |first: usize, last: usize, said: Said| {
            levels.read(first, last, said.level, said.mark);
            if said.hidden {
                hidden.extend(first..=last);
            }
        };
        let mut n = 0;
        if rows {
            for row in root.kid("sheetData").into_iter().flat_map(|d| d.kids("row")) {
                n = row_number(row, n)?;
                see(n, n, Said::of(row, "ht")?);
            }
        } else {
            for col in root.kid("cols").into_iter().flat_map(|d| d.kids("col")) {
                let (min, max) = reach(col, n)?;
                n = max;
                see(min, max, Said::of(col, "width")?);
            }
        }
        Ok(Self { levels, hidden })
    }
    fn said(&self, line: usize) -> Said {
        Said {
            level: self.levels.at(line),
            hidden: self.hidden.binary_search(&line).is_ok(),
            mark: self.levels.marks_line(line),
        }
    }
}
/// What to do with the lines from one to another.
pub(super) enum Do {
    Group,
    Ungroup,
    Fold(bool),
}
pub(super) fn change(src: &str, root: El, rows: bool, first: usize, last: usize, what: &Do) -> Result<String> {
    let most = if rows { 1_048_576 } else { 16_384 };
    if first == 0 || last < first || last > most {
        return Err(invalid());
    }
    let mut now = Lines::read(root, rows)?;
    // The line beside the group says that it is folded.
    let mut area = (first.saturating_sub(1).max(1), (last + 1).min(most));
    match what {
        Do::Fold(closed) => now.levels.fold(first, last, *closed, &mut now.hidden),
        Do::Group | Do::Ungroup => {
            if last - first >= 50_000 {
                return Err(FfError::invalid("Group up to 50,000 rows at a time."));
            }
            // Rows that are folded away would have no button to bring them back.
            let folded: Vec<_> = now
                .levels
                .groups(&now.hidden)
                .into_iter()
                .filter(|g| g.folded && g.first <= last && g.last >= first)
                .collect();
            for g in folded {
                now.levels.fold(g.first, g.last, false, &mut now.hidden);
                area = (area.0.min(g.first.max(2) - 1), area.1.max((g.last + 1).min(most)));
            }
            now.levels.shift(first, last, matches!(what, Do::Ungroup))?;
        }
    }
    let mut changes = if rows {
        in_rows(src, root, area, &now)?
    } else {
        in_columns(src, root, area, &now)?
    };
    let key = if rows { "outlineLevelRow" } else { "outlineLevelCol" };
    let deepest = now.levels.deepest();
    let attrs = [(key, (deepest > 0).then(|| deepest.to_string()))];
    if let Some(format) = root.kid("sheetFormatPr") {
        changes.push((format.range(), append_to(src, format, "", &attrs)?));
    } else if deepest > 0 {
        let next = root.children().find(|c| c.is("cols") || c.is("sheetData"));
        let at = next.ok_or_else(unsupported)?.range().start;
        let new = format!(r#"<sheetFormatPr defaultRowHeight="15" {key}="{deepest}"/>"#);
        // It stands before new columns.
        changes.insert(0, (at..at, new));
    }
    patch(src, changes)
}
type Changes = Vec<(std::ops::Range<usize>, String)>;
fn in_rows(src: &str, root: El, (from, to): (usize, usize), now: &Lines) -> Result<Changes> {
    let data = root.kid("sheetData").ok_or_else(unsupported)?;
    let new = |lines: std::ops::Range<usize>| {
        let mut out = String::new();
        for n in lines.start.max(from)..lines.end.min(to + 1) {
            let said = now.said(n);
            if said != Said::default() {
                let attrs = said.attributes(Said::default(), "");
                let attrs: String = attrs
                    .iter()
                    .filter_map(|(k, v)| Some(format!(r#" {k}="{}""#, v.as_ref()?)))
                    .collect();
                out.push_str(&format!(r#"<row r="{n}"{attrs}/>"#));
            }
        }
        out
    };
    let mut changes = vec![];
    let mut previous = 0;
    for row in data.kids("row") {
        let n = row_number(row, previous)?;
        let fresh = new(previous + 1..n);
        let start = row.range().start;
        if !fresh.is_empty() {
            changes.push((start..start, fresh));
        }
        if (from..=to).contains(&n) {
            let (old, said) = (Said::of(row, "ht")?, now.said(n));
            if old != said {
                changes.push((row.range(), append_to(src, row, "", &said.attributes(old, "ht"))?));
            }
        }
        previous = n;
    }
    let fresh = new(previous + 1..to + 1);
    if !fresh.is_empty() {
        if changes.is_empty() && data.kids("row").next().is_none() {
            changes.push((data.range(), append_to(src, data, &fresh, &[])?));
        } else {
            let end = data.kids("row").last().ok_or_else(unsupported)?.range().end;
            changes.push((end..end, fresh));
        }
    }
    Ok(changes)
}
fn in_columns(src: &str, root: El, (from, to): (usize, usize), now: &Lines) -> Result<Changes> {
    // Excel wants to know how wide a column is that is listed at all.
    let usual = root
        .kid("sheetFormatPr")
        .and_then(|f| f.number("defaultColWidth"))
        .filter(|w| *w > 0. && *w <= 255.)
        .unwrap_or(9.140625);
    let mut out = String::new();
    // Neighbours that say the same stay one item.
    let mut put = |old: Option<El>, before: Said, first: usize, last: usize| -> Result<()> {
        let mut a = first;
        while a <= last {
            let inside = (from..=to).contains(&a);
            let said = if inside { now.said(a) } else { before };
            let mut b = a;
            while b < last && (from..=to).contains(&(b + 1)) == inside && (!inside || now.said(b + 1) == said) {
                b += 1;
            }
            let mut attrs = vec![("min", Some(a.to_string())), ("max", Some(b.to_string()))];
            if said != before {
                attrs.extend(said.attributes(before, "width"));
            }
            match old {
                Some(col) => {
                    if before.hidden && !said.hidden {
                        attrs.retain(|a| a.0 != "width");
                        if col.number("width").is_none_or(|w| w <= 0.) {
                            attrs.push(("width", Some(usual.to_string())));
                        }
                    }
                    out.push_str(&append_to(src, col, "", &attrs)?);
                }
                None if said != before => {
                    attrs.push(("width", Some(usual.to_string())));
                    let attrs = attrs.iter().filter_map(|(k, v)| Some((k, v.as_ref()?)));
                    let attrs: String = attrs.map(|(k, v)| format!(r#" {k}="{v}""#)).collect();
                    out.push_str(&format!("<col{attrs}/>"));
                }
                None => {}
            }
            a = b + 1;
        }
        Ok(())
    };
    let cols = root.kid("cols");
    if root.kids("cols").count() > 1 {
        return Err(unsupported());
    }
    let mut previous = 0;
    for col in cols.into_iter().flat_map(|c| c.children()).filter(|c| c.is_element()) {
        if !col.is("col") {
            return Err(unsupported());
        }
        let (min, max) = reach(col, previous)?;
        put(None, Said::default(), previous + 1, min - 1)?;
        put(Some(col), Said::of(col, "width")?, min, max)?;
        previous = max;
    }
    put(None, Said::default(), previous + 1, to.max(previous))?;
    Ok(match cols {
        Some(cols) => vec![(cols.range(), format!("{}{out}</cols>", opening(src, cols, &[])?))],
        None if out.is_empty() => vec![],
        None => {
            let at = root.kid("sheetData").ok_or_else(unsupported)?.range().start;
            vec![(at..at, format!("<cols>{out}</cols>"))]
        }
    })
}
/// The level that a new line between two others gets.
pub(super) fn between(above: Option<El>, below: Option<El>) -> usize {
    let level = |e: Option<El>| e.and_then(|e| e.at("outlineLevel")?.trim().parse::<usize>().ok());
    level(above)
        .unwrap_or(0)
        .min(level(below).unwrap_or(0))
        .min(super::super::outline::DEEPEST)
}

#[cfg(test)]
mod tests {
    use super::{super::advanced_tests::steps, *};
    #[test]
    fn the_last_groups_of_a_very_long_sheet_keep_their_levels() {
        const SHEET: &str = "xl/worksheets/sheet1.xml";
        // Every second row is a group of its own, which is more than the screen reads.
        let ends = 40_010;
        let mut rows: String = (1..=ends)
            .map(|n| match n % 2 {
                0 => format!(r#"<row r="{n}" outlineLevel="1"/>"#),
                _ => format!(r#"<row r="{n}"/>"#),
            })
            .collect();
        for (n, level) in [(1, 0), (2, 2), (3, 3), (4, 3), (5, 1), (6, 0)] {
            let mark = if n == 5 { r#" collapsed="1""# } else { "" };
            rows.push_str(&format!(r#"<row r="{}" outlineLevel="{level}"{mark}/>"#, ends + n));
        }
        let parts = super::super::advanced_tests::parts_of(&from_text(b"A\n1\n", "csv", &Default::default()).unwrap());
        let parts = parts.into_iter().map(|(name, text)| {
            let text = match name.as_str() {
                SHEET => {
                    let (start, end) = (text.find("<sheetData>").unwrap(), text.find("</sheetData>").unwrap());
                    format!("{}<sheetData>{rows}{}", &text[..start], &text[end..])
                }
                _ => text,
            };
            (name, text.into_bytes())
        });
        let source = crate::ooxml::package(&parts.collect::<Vec<_>>()).unwrap();
        let after = |step: Value| {
            let file = steps(&source, "Data", json!([step])).unwrap();
            let src = read_text(&mut Book::open(&file).unwrap(), SHEET).unwrap();
            let doc = tree(&src).unwrap();
            let root = doc.root_element();
            let rows = root.kid("sheetData").unwrap().kids("row");
            let said: Vec<_> = rows
                .filter(|r| r.whole("r").unwrap() > ends)
                .map(|r| (r.whole("outlineLevel").unwrap_or(0), r.at("collapsed").is_some_and(on)))
                .collect();
            let deepest = root.path("sheetFormatPr").and_then(|f| f.whole("outlineLevelRow"));
            (said, deepest)
        };
        let (first, last) = (ends + 1, ends + 6);
        let own = json!({"op":"group","rows":true,"first":first,"last":last});
        let (said, deepest) = after(own.clone());
        let deeper = [(1, false), (3, false), (4, false), (4, false), (2, true), (1, false)];
        assert_eq!((said.as_slice(), deepest), (deeper.as_slice(), Some(4)));
        let mut back = own;
        back["off"] = json!(true);
        let (said, deepest) = after(back);
        let less = [(0, false), (1, false), (2, false), (2, false), (0, true), (0, false)];
        assert_eq!((said.as_slice(), deepest), (less.as_slice(), Some(2)));
        // Folding some of the rows changes no level.
        let (said, _) = after(json!({"op":"fold","rows":true,"first":first + 2,"last":first + 3,"closed":true}));
        assert_eq!(said.iter().map(|s| s.0).collect::<Vec<_>>(), [0, 2, 3, 3, 1, 0]);
    }
}
