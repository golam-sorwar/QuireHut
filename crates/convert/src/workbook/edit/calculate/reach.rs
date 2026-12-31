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
        let mut cost = 1usize;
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
        let reads = reads.and_then(|list| list.into_iter().map(&mut spot).collect());
        Self {
            at,
            fills: (own, [at.0, at.1, end.0, end.1]),
            cost,
            reads,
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
