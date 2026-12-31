//! Which formulas a change can reach. The others keep the result of the file, exactly as it stands there.
use super::*;
use crate::workbook::store::areas;

/// References up to this many cells are found by their cells. A larger one is compared with every change.
const SMALL: usize = 16;
/// After so many comparisons every formula counts as reached.
const STEPS: usize = 40_000_000;
/// What these give doesn't only depend on the cells that they name.
const OPEN: [&str; 8] = [
    "INDIRECT(",
    "OFFSET(",
    "TODAY(",
    "NOW(",
    "RAND(",
    "RANDBETWEEN(",
    "CELL(",
    "INFO(",
];
/// The cells that these add up go as far as the ones with the criterion, however few of them are named.
const LIKE: [&str; 2] = ["SUMIF(", "AVERAGEIF("];
/// What formulas with parts of a sum are written with. They also change when a row is hidden or shown.
const PARTS: [&str; 2] = ["SUBTOTAL(", "AGGREGATE("];
pub(in crate::workbook) fn has_parts(text: &str) -> bool {
    let text = text.to_ascii_uppercase();
    PARTS.iter().any(|name| text.contains(name))
}
/// Reading so many bytes of a formula takes as long as reading a cell. A formula of ordinary length costs nothing, so a
/// large workbook keeps all its results.
const LETTERS: usize = 4;
const ORDINARY: usize = 256;
pub(super) fn effort(text: &str) -> usize {
    text.len().saturating_sub(ORDINARY) / LETTERS
}
/// The parts between the commas of a call, from the place behind its bracket.
fn parts(text: &str) -> Vec<&str> {
    let (mut out, mut from, mut depth, mut quote) = (vec![], 0, 0, None);
    for (i, b) in text.bytes().enumerate() {
        match (quote, b) {
            (Some(q), _) => quote = Some(q).filter(|q| *q != b),
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'(' | b'{' | b'[') => depth += 1,
            (None, b')' | b'}' | b']') if depth > 0 => depth -= 1,
            (None, b')') => {
                out.push(&text[from..i]);
                break;
            }
            (None, b',') if depth == 0 => {
                out.push(&text[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out
}
type Area = (Option<String>, [usize; 4]);
/// The cells that `SUMIF` and `AVERAGEIF` add up beyond the ones that they name.
fn stretched(text: &str, upper: &str, named: &dyn Fn(&str) -> Option<Vec<Area>>) -> Vec<Area> {
    let mut out = vec![];
    for name in LIKE {
        for (at, _) in upper.match_indices(name) {
            let parts = parts(&text[at + name.len()..]);
            let [first, _, sums] = parts.as_slice() else { continue };
            let (Some(first), Some(sums)) = (named(first), named(sums)) else {
                continue;
            };
            let most = |from: usize| first.iter().map(|(_, a)| a[from + 2].saturating_sub(a[from])).max();
            let (tall, wide) = (most(0).unwrap_or(0), most(1).unwrap_or(0));
            out.extend(sums.into_iter().filter_map(|(sheet, [a, b, c, d])| {
                let all = [a, b, c.max(a + tall), d.max(b + wide)];
                (all != [a, b, c, d]).then_some((sheet, all))
            }));
        }
    }
    out
}

/// The first and the last cell of an area, on the sheet with this number.
pub(super) type Spot = (usize, [usize; 4]);
pub(super) struct Formula {
    pub at: Coord,
    /// The cells that it fills.
    pub fills: Spot,
    /// How many cells it reads.
    pub cost: usize,
    /// Nothing when nobody can tell which cells it uses.
    reads: Option<Vec<Spot>>,
}
impl Formula {
    /// `sheets` has the place, the last row and the last column of each sheet.
    pub fn new(
        (at, end, text): (Coord, Coord, &str),
        own: usize,
        names: &HashMap<String, String>,
        sheets: &HashMap<String, (usize, usize, usize)>,
    ) -> Self {
        let named = |name: &str| names.get(&name.to_ascii_uppercase()).map(String::as_str);
        let upper = text.to_ascii_uppercase();
        let mut cost = 1 + effort(text);
        let mut spot = |(sheet, area): (Option<String>, [usize; 4])| {
            let known = |name: String| sheets.get(&name.to_ascii_lowercase()).copied();
            let (tab, rows, columns) = match sheet {
                Some(name) => known(name)?,
                None => sheets.values().find(|s| s.0 == own).copied()?,
            };
            let [a, b, c, d] = area.map(|n| n + 1);
            let height = (c.min(rows.max(a)) + 1).saturating_sub(a);
            let width = (d.min(columns.max(b)) + 1).saturating_sub(b);
            cost = cost.saturating_add(height.saturating_mul(width));
            Some((tab, [a, b, c, d]))
        };
        let reads = areas(text, &named).filter(|_| !OPEN.iter().any(|name| upper.contains(name)));
        let reads = reads.map(|mut list| {
            list.extend(stretched(text, &upper, &|part| areas(part, &named)));
            list
        });
        let reads = reads.and_then(|list| list.into_iter().map(&mut spot).collect());
        Self {
            at,
            fills: (own, [at.0, at.1, end.0, end.1]),
            cost,
            reads,
        }
    }
    /// Marks a formula whose parts of a sum can be others now. `rows` says which rows of a sheet were hidden or shown.
    pub fn reopen(&mut self, text: &str, rows: &HashMap<usize, BTreeSet<usize>>) {
        let touched = |&(tab, [a, _, c, _]): &Spot| rows.get(&tab).is_some_and(|r| r.range(a..=c).next().is_some());
        if self.reads.as_ref().is_some_and(|r| r.iter().any(touched)) && has_parts(text) {
            self.reads = None;
        }
    }
}
/// Tells for each formula whether a change of these cells can give it another result.
pub(super) fn reached(formulas: &[Formula], mut changed: Vec<Spot>) -> Vec<bool> {
    let mut out = vec![false; formulas.len()];
    let mut small = HashMap::<(usize, Coord), Vec<usize>>::new();
    let mut large = HashMap::<usize, Vec<([usize; 4], usize)>>::new();
    for (i, formula) in formulas.iter().enumerate() {
        let Some(reads) = &formula.reads else {
            out[i] = true;
            changed.push(formula.fills);
            continue;
        };
        for &(tab, area) in reads {
            let [a, b, c, d] = area;
            if (c + 1 - a).saturating_mul(d + 1 - b) <= SMALL {
                for at in (a..=c).flat_map(|r| (b..=d).map(move |c| (r, c))) {
                    small.entry((tab, at)).or_default().push(i);
                }
            } else {
                large.entry(tab).or_default().push((area, i));
            }
        }
    }
    let mut steps = STEPS;
    while !changed.is_empty() {
        let mut hit = vec![];
        let mut cells = HashMap::<usize, BTreeMap<usize, Vec<usize>>>::new();
        for (tab, [a, b, c, d]) in changed.drain(..) {
            for at in (a..=c).flat_map(|r| (b..=d).map(move |c| (r, c))) {
                hit.extend(small.remove(&(tab, at)).into_iter().flatten());
                cells.entry(tab).or_default().entry(at.1).or_default().push(at.0);
            }
        }
        for (tab, mut columns) in cells {
            columns.values_mut().for_each(|rows| rows.sort_unstable());
            let Some(list) = large.get_mut(&tab) else { continue };
            list.retain(|&([a, b, c, d], i)| {
                let inside = |rows: &Vec<usize>| rows.get(rows.partition_point(|r| *r < a)).is_some_and(|r| *r <= c);
                let touched = columns.range(b..=d).any(|(_, rows)| {
                    steps = steps.saturating_sub(1);
                    inside(rows)
                });
                steps = steps.saturating_sub(1);
                if touched {
                    hit.push(i);
                }
                !touched && !out[i]
            });
            if steps == 0 {
                return vec![true; formulas.len()];
            }
        }
        for i in hit {
            if !std::mem::replace(&mut out[i], true) {
                changed.push(formulas[i].fills);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_long_formula_costs_more_than_a_short_one() {
        let sheets = HashMap::from([("data".to_owned(), (0, 1, 1))]);
        let cost = |text: &str| Formula::new(((1, 1), (1, 1), text), 0, &HashMap::new(), &sheets).cost;
        let long = format!("A1{}", "+1".repeat(500));
        assert_eq!(cost("A1"), 2);
        assert!(cost(&long) > 60);
        let mut values = Values::default();
        values.formulas.insert((1, 2), long);
        let (none, other, names) = (BTreeMap::new(), HashMap::new(), HashMap::new());
        let mut page = Page::new(&values, &none, &other, "Data", &names, false);
        let before = page.remaining;
        assert_eq!(page.typed_cell("", (1, 2)).unwrap(), Data::Num(500.));
        assert!(before - page.remaining > 60);
        page.remaining = 10;
        page.computed.clear();
        assert!(page.typed_cell("", (1, 2)).is_err());
    }
}
