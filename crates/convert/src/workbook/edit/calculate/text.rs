use super::{bad, Data, Input, Result};
use crate::builtin::numbers;
pub(super) fn clean(s: String) -> Result<Data> {
    if s.len() > 131068 || s.chars().count() > 32767 {
        return Err(bad());
    }
    Ok(Data::Text(s))
}
fn position(n: i64) -> Result<usize> {
    usize::try_from(n).map_err(|_| bad())
}
pub(super) fn compute(name: &str, a: &[Input], late: bool) -> Result<Data> {
    let text = |i: usize| a.get(i).ok_or_else(bad)?.text();
    let int = |i: usize| position(a.get(i).ok_or_else(bad)?.integer()?);
    if name == "CONCAT" || name == "TEXTJOIN" {
        let (sep, ignore, values) = if name == "TEXTJOIN" && a.len() >= 3 {
            (text(0)?, a[1].single()?.logical()?, &a[2..])
        } else if name == "CONCAT" && !a.is_empty() {
            (String::new(), false, a)
        } else {
            return Err(bad());
        };
        let mut out = String::new();
        let mut count = 0;
        for v in values.iter().flat_map(|x| &x.items) {
            let t = v.label();
            if t.is_empty() && ignore {
                continue;
            }
            if count != 0 {
                out.push_str(&sep)
            }
            out.push_str(&t);
            if out.len() > 131068 {
                return Err(bad());
            }
            count += 1;
        }
        return clean(out);
    }
    let first = text(0)?;
    let len = first.chars().count();
    let slice = |at: usize, count: usize| first.chars().skip(at).take(count).collect::<String>();
    clean(match name {
        "LEFT" | "RIGHT" if (1..=2).contains(&a.len()) => {
            let n = if a.len() == 1 { 1 } else { int(1)? };
            slice(if name == "RIGHT" { len.saturating_sub(n) } else { 0 }, n)
        }
        "MID" if a.len() == 3 => slice(int(1)?.checked_sub(1).ok_or_else(bad)?, int(2)?),
        "REPLACE" if a.len() == 4 => {
            let start = int(1)?.checked_sub(1).ok_or_else(bad)?;
            slice(0, start) + &text(3)? + &slice(start.saturating_add(int(2)?), len)
        }
        "LEN" if a.len() == 1 => return Ok(Data::Num(len as f64)),
        "FIND" | "SEARCH" if (2..=3).contains(&a.len()) => {
            let start = if a.len() == 3 {
                int(2)?.checked_sub(1).ok_or_else(bad)?
            } else {
                0
            };
            let haystack = text(1)?;
            if start > haystack.chars().count() {
                return Ok(Data::Fault("#VALUE!"));
            }
            let src: String = haystack.chars().skip(start).collect();
            let at = if name == "SEARCH" {
                let mut pattern = String::from("(?is)");
                let mut chars = first.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '*' => pattern.push_str(".*?"),
                        '?' => pattern.push('.'),
                        '~' => pattern.push_str(&regex::escape(&chars.next().unwrap_or('~').to_string())),
                        _ => pattern.push_str(&regex::escape(&c.to_string())),
                    }
                }
                regex::RegexBuilder::new(&pattern)
                    .size_limit(1 << 20)
                    .build()
                    .map_err(|_| bad())?
                    .find(&src)
                    .map(|p| p.start())
            } else {
                src.find(&first)
            };
            return Ok(at.map_or(Data::Fault("#VALUE!"), |n| {
                Data::Num((start + src[..n].chars().count() + 1) as f64)
            }));
        }
        "SUBSTITUTE" if (3..=4).contains(&a.len()) => {
            let old = text(1)?;
            let new = text(2)?;
            let nth = if a.len() == 4 {
                Some(int(3)?.checked_sub(1).ok_or_else(bad)?)
            } else {
                None
            };
            if old.is_empty() {
                return clean(first);
            }
            let mut out = String::new();
            let mut from = 0;
            for (i, (at, _)) in first.match_indices(&old).enumerate() {
                if nth.is_none_or(|n| i == n) {
                    out.push_str(&first[from..at]);
                    out.push_str(&new);
                    from = at + old.len();
                    if out.len() > 131068 {
                        return Err(bad());
                    }
                }
            }
            out + &first[from..]
        }
        "TRIM" if a.len() == 1 => first.split(' ').filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" "),
        "CLEAN" if a.len() == 1 => first.chars().filter(|c| *c >= '\u{20}').collect(),
        "UPPER" if a.len() == 1 => first.to_uppercase(),
        "LOWER" if a.len() == 1 => first.to_lowercase(),
        "PROPER" if a.len() == 1 => {
            let mut out = String::new();
            let mut cap = true;
            for c in first.chars() {
                if cap {
                    out.extend(c.to_uppercase())
                } else {
                    out.extend(c.to_lowercase())
                }
                cap = !c.is_alphabetic();
            }
            out
        }
        "TEXT" if a.len() == 2 => {
            let format = text(1)?;
            if format.len() > 128 {
                return Err(bad());
            }
            numbers::show(a[0].num()?, &format, late).text
        }
        "VALUE" if a.len() == 1 => {
            let s = first.trim();
            let percent = s.ends_with('%');
            let input = s.strip_suffix('%').unwrap_or(s);
            let mut ungrouped = String::new();
            let raw = if input.contains(',') {
                let (whole, frac) = input.split_once('.').unwrap_or((input, ""));
                if !whole.split(',').enumerate().all(|(i, g)| {
                    if i == 0 {
                        (1..=3).contains(&g.trim_start_matches(['-', '+']).len())
                    } else {
                        g.len() == 3 && g.bytes().all(|c| c.is_ascii_digit())
                    }
                }) {
                    return Ok(Data::Fault("#VALUE!"));
                }
                ungrouped.push_str(&whole.replace(',', ""));
                if !frac.is_empty() {
                    ungrouped.push('.');
                    ungrouped.push_str(frac)
                }
                &ungrouped
            } else {
                input
            };
            return Ok(match raw.parse::<f64>() {
                Ok(n) if n.is_finite() && n.abs() < 1e308 => Data::Num(n / if percent { 100. } else { 1. }),
                _ => Data::Fault("#VALUE!"),
            });
        }
        "EXACT" if a.len() == 2 => return Ok(Data::Bool(first == text(1)?)),
        "REPT" if a.len() == 2 => {
            let count = int(1)?;
            if count.saturating_mul(len) > 32767 {
                return Err(bad());
            }
            first.repeat(count)
        }
        _ => return Err(bad()),
    })
}
