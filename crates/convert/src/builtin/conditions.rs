//! Decides which cells a conditional rule changes, from the values that are stored. The page of a PDF and the sheet on
//! the screen use the same answer.
use super::ink::Rgb;
use super::pack::{on, El, Step};
use super::xlsx::{cell_at, mix};
use std::{cmp::Ordering, collections::HashMap};

type At = (usize, usize);
/// Rows or columns that take turns: whether columns are meant, how many make a round, and which of them counts.
fn turns(formula: &str) -> Option<(bool, usize, usize)> {
    let f: String = formula.chars().filter(|c| !c.is_whitespace()).collect();
    let f = f.to_ascii_uppercase();
    let own = |s: &str| match s {
        "ROW()" => Some(false),
        "COLUMN()" => Some(true),
        _ => None,
    };
    let even = |s: &str| own(s.strip_suffix(')')?);
    if let Some(s) = f.strip_prefix("ISEVEN(") {
        return Some((even(s)?, 2, 0));
    }
    if let Some(s) = f.strip_prefix("ISODD(") {
        return Some((even(s)?, 2, 1));
    }
    let (what, rest) = f.strip_prefix("MOD(")?.split_once(',')?;
    let (round, which) = rest.split_once(")=")?;
    let (round, which) = (round.parse().ok()?, which.parse().ok()?);
    (round > 0).then_some((own(what)?, round, which))
}
pub(crate) enum Effect {
    /// A colour of a scale.
    Fill(Rgb),
    /// How much of the cell is filled, and whether the number is hidden.
    Bar { share: f64, colour: Rgb, bare: bool },
    /// The look the rule names.
    Look,
}
pub(crate) struct Judged {
    pub effects: Vec<(At, Effect)>,
    pub style: Option<usize>,
    pub stop: bool,
}
/// `Err` says what could not be judged.
pub(crate) fn judge(
    r: El,
    at: &[At],
    number: impl Fn(&At) -> Option<f64>,
    words: impl Fn(&At) -> String,
    colour: impl Fn(El) -> Option<Rgb>,
) -> Result<Judged, &'static str> {
    let mut answer = Judged {
        effects: vec![],
        style: r.whole("dxfId").and_then(|i| usize::try_from(i).ok()),
        stop: r.at("stopIfTrue").is_some_and(on),
    };
    let kind = r.at("type").unwrap_or("");
    let mut values = vec![];
    if matches!(kind, "colorScale" | "dataBar" | "top10" | "aboveAverage") {
        values.extend(at.iter().filter_map(&number));
        values.sort_by(f64::total_cmp);
    }
    let limit = |c: El| -> Option<f64> {
        let (lo, hi) = (*values.first()?, *values.last()?);
        let v = c.number("val");
        Some(match c.at("type") {
            Some("min" | "autoMin") => lo,
            Some("max" | "autoMax") => hi,
            Some("percent") => lo + (hi - lo) * v? / 100.0,
            Some("percentile") => {
                let i = v?.clamp(0.0, 100.0) / 100.0 * (values.len() - 1) as f64;
                let k = i.floor() as usize;
                let next = values[(k + 1).min(values.len() - 1)];
                values[k] + (next - values[k]) * i.fract()
            }
            _ => v?,
        })
    };
    match kind {
        "colorScale" => {
            let Some(c) = r.kid("colorScale") else {
                return Ok(answer);
            };
            let limits: Vec<f64> = c.kids("cfvo").filter_map(limit).collect();
            let colours: Vec<Rgb> = c.kids("color").filter_map(colour).collect();
            if limits.len() < 2 || limits.len() != colours.len() {
                return Ok(answer);
            }
            answer.effects.extend(at.iter().filter_map(|p| {
                let v = number(p)?;
                let k = limits.iter().rposition(|l| v >= *l).unwrap_or(0).min(limits.len() - 2);
                let d = limits[k + 1] - limits[k];
                let share = if d > 0.0 {
                    ((v - limits[k]) / d).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                Some((*p, Effect::Fill(mix(colours[k], colours[k + 1], share))))
            }));
            return Ok(answer);
        }
        "dataBar" => {
            let Some(b) = r.kid("dataBar") else {
                return Ok(answer);
            };
            let limits: Vec<f64> = b.kids("cfvo").filter_map(limit).collect();
            let colour = b.kid("color").and_then(colour).unwrap_or([99, 142, 198]);
            let [lo, hi] = limits[..] else { return Ok(answer) };
            let lo = if lo > 0.0 { 0.0 } else { lo };
            let bare = b.at("showValue").is_some_and(|v| !on(v));
            answer.effects.extend(at.iter().filter_map(|p| {
                let v = number(p)?;
                let share = if hi > lo { (v - lo) / (hi - lo) } else { 0.0 };
                Some((*p, Effect::Bar { share, colour, bare }))
            }));
            return Ok(answer);
        }
        "iconSet" => return Err("icons in cells"),
        _ => {}
    }
    let formulas: Vec<String> = r.kids("formula").map(|f| f.words()).collect();
    // Only plain values; anything else would have to be calculated.
    let plain: Vec<Option<(Option<f64>, String)>> = formulas
        .iter()
        .map(|f| {
            let f = f.trim();
            if let Ok(v) = f.parse::<f64>() {
                return Some((Some(v), String::new()));
            }
            if let Some(p) = cell_at(f).filter(|_| f.matches('$').count() == 2) {
                return Some((number(&p), words(&p)));
            }
            let q = f.strip_prefix('"')?.strip_suffix('"')?;
            Some((None, q.replace("\"\"", "\"")))
        })
        .collect();
    let rank = r.whole("rank").unwrap_or(10).max(0) as usize;
    let bottom = r.at("bottom").is_some_and(on);
    let n = if r.at("percent").is_some_and(on) {
        values.len() * rank / 100
    } else {
        rank
    }
    .max(1);
    let edge = if bottom {
        values.get(n - 1).or(values.last())
    } else {
        values.get(values.len().saturating_sub(n))
    };
    let edge = edge.copied();
    let mean = values.iter().sum::<f64>() / values.len().max(1) as f64;
    let above = r.at("aboveAverage").is_none_or(on);
    let same = r.at("equalAverage").is_some_and(on);
    let mut seen: HashMap<String, usize> = HashMap::new();
    if matches!(kind, "duplicateValues" | "uniqueValues") {
        for p in at {
            let w = words(p).to_lowercase();
            if !w.is_empty() {
                *seen.entry(w).or_default() += 1;
            }
        }
    }
    let find = r.at("text").unwrap_or("").to_lowercase();
    let judged = match kind {
        "cellIs" => !plain.is_empty() && plain.iter().all(Option::is_some),
        "containsText" | "notContainsText" | "beginsWith" | "endsWith" | "containsBlanks" | "notContainsBlanks"
        | "containsErrors" | "notContainsErrors" | "duplicateValues" | "uniqueValues" | "top10" | "aboveAverage" => {
            true
        }
        _ => false,
    };
    if kind == "expression" {
        if let Some((columns, round, which)) = formulas.first().and_then(|f| turns(f)) {
            let own = |p: &At| if columns { p.1 } else { p.0 } + 1;
            let look = at.iter().filter(|p| own(p) % round == which);
            answer.effects.extend(look.map(|p| (*p, Effect::Look)));
            return Ok(answer);
        }
    }
    if !judged {
        return Err("conditional colours that depend on a formula");
    }
    let compare = |p: &At, i: usize| -> Option<Ordering> {
        let (n, t) = plain.get(i)?.as_ref()?;
        match (number(p), n) {
            (Some(a), Some(b)) => a.partial_cmp(b),
            // Text counts as larger than any number.
            (None, Some(_)) => (!words(p).is_empty()).then_some(Ordering::Greater),
            (Some(_), None) => Some(Ordering::Less),
            _ => Some(words(p).to_lowercase().cmp(&t.to_lowercase())),
        }
    };
    let holds = |p: &At| -> bool {
        let w = || words(p).to_lowercase();
        match kind {
            "cellIs" => {
                let (a, b) = (compare(p, 0), compare(p, 1));
                let between = || a.is_some_and(Ordering::is_ge) && b.is_some_and(Ordering::is_le);
                match r.at("operator").unwrap_or("equal") {
                    "lessThan" => a.is_some_and(Ordering::is_lt),
                    "lessThanOrEqual" => a.is_some_and(Ordering::is_le),
                    "greaterThan" => a.is_some_and(Ordering::is_gt),
                    "greaterThanOrEqual" => a.is_some_and(Ordering::is_ge),
                    "notEqual" => a.is_some_and(Ordering::is_ne),
                    "between" => between(),
                    "notBetween" => a.is_some() && !between(),
                    _ => a.is_some_and(Ordering::is_eq),
                }
            }
            "containsText" => w().contains(&find),
            "notContainsText" => !w().contains(&find),
            "beginsWith" => w().starts_with(&find),
            "endsWith" => w().ends_with(&find),
            "containsBlanks" => w().trim().is_empty(),
            "notContainsBlanks" => !w().trim().is_empty(),
            "containsErrors" => w().starts_with('#'),
            "notContainsErrors" => !w().starts_with('#'),
            "duplicateValues" => seen.get(&w()).is_some_and(|n| *n > 1),
            "uniqueValues" => seen.get(&w()) == Some(&1),
            "top10" => number(p)
                .zip(edge)
                .is_some_and(|(v, e)| if bottom { v <= e } else { v >= e }),
            _ => number(p).is_some_and(|v| same && v == mean || if above { v > mean } else { v < mean }),
        }
    };
    answer
        .effects
        .extend(at.iter().filter(|p| holds(p)).map(|p| (*p, Effect::Look)));
    Ok(answer)
}
