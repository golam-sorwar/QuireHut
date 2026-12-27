use super::*;

fn random() -> f64 {
    let b = uuid::Uuid::new_v4().as_u128();
    ((b >> 12) & ((1u128 << 52) - 1)) as f64 / 4503599627370496.0
}
fn numeric(name: &str, args: &[Input]) -> Result<Data> {
    let aggregate = matches!(
        name,
        "SUM" | "MIN" | "MAX" | "COUNT" | "AVERAGE" | "PRODUCT" | "MEDIAN" | "STDEV" | "VAR" | "VARP" | "STDEVP"
    );
    let values = if aggregate {
        args.iter()
            .flat_map(|x| &x.items)
            .filter_map(Data::numeric)
            .collect::<Vec<_>>()
    } else {
        args.iter().map(Input::num).collect::<Result<Vec<_>>>()?
    };
    if values.is_empty() {
        return if matches!(name, "SUM" | "MIN" | "MAX" | "COUNT" | "PRODUCT") && !args.is_empty() {
            Ok(Data::Num(0.))
        } else {
            Err(bad())
        };
    }
    if let Some(result) = statistics::scalar(name, &values) {
        return result.map(Data::Num);
    }
    let n = match name {
        "MEDIAN" => {
            let mut v = values;
            v.sort_unstable_by(f64::total_cmp);
            v[v.len() / 2] / 2. + v[(v.len() - 1) / 2] / 2.
        }
        "STDEV" | "VAR" | "VARP" | "STDEVP" => {
            let divisor = values.len() - usize::from(!name.ends_with('P'));
            if divisor == 0 {
                return Ok(Data::Fault("#DIV/0!"));
            }
            let avg = values.iter().sum::<f64>() / values.len() as f64;
            let var = values.iter().map(|n| (n - avg).powi(2)).sum::<f64>() / divisor as f64;
            if name.starts_with("STDEV") {
                var.sqrt()
            } else {
                var
            }
        }
        _ => {
            let op = function(name, if aggregate { 1 } else { values.len() })?;
            match op.apply(&values) {
                Ok(n) => n,
                Err(_) => return Ok(Data::Fault("#NUM!")),
            }
        }
    };
    Data::Num(n).check()
}
pub(super) fn call(name: &str, args: &[Input], late: bool) -> Result<Input> {
    let first = || args.first().ok_or_else(bad)?.single();
    let truth = |i: usize| args.get(i).ok_or_else(bad)?.single()?.logical();
    let default = || Input::one(Data::Fault("#N/A"));
    let boolval = |value| Ok(Input::one(Data::Bool(value)));
    let out = match name {
        "TRUE" | "FALSE" if args.is_empty() => return boolval(name == "TRUE"),
        "NA" if args.is_empty() => return Ok(default()),
        "IF" if (2..=3).contains(&args.len()) => {
            if matches!(first()?, Data::Fault(_)) {
                return Ok(args[0].clone());
            }
            return if truth(0)? {
                Ok(args[1].clone())
            } else {
                Ok(args.get(2).cloned().unwrap_or_else(|| Input::one(Data::Bool(false))))
            };
        }
        "IFNA" | "IFERROR" if args.len() == 2 => {
            let replace =
                matches!(first()?, Data::Fault("#N/A")) || name == "IFERROR" && matches!(first()?, Data::Fault(_));
            return Ok(args[usize::from(replace)].clone());
        }
        "ISBLANK" | "ISNUMBER" | "ISTEXT" | "ISERROR" if args.len() == 1 => {
            let v = first()?;
            return boolval(match name {
                "ISBLANK" => matches!(v, Data::Empty),
                "ISNUMBER" => v.numeric().is_some(),
                "ISTEXT" => matches!(v, Data::Text(_)),
                _ => matches!(v, Data::Fault(_)),
            });
        }
        "SWITCH" if args.len() >= 3 => {
            let key = first()?;
            for pair in args[1..].as_chunks::<2>().0 {
                if key.order(pair[0].single()?).is_eq() {
                    return Ok(pair[1].clone());
                }
            }
            return Ok(if args.len().is_multiple_of(2) {
                args[args.len() - 1].clone()
            } else {
                default()
            });
        }
        "CHOOSE" if args.len() >= 2 => {
            let i = args[0].integer()?;
            if i < 1 || i >= args.len() as i64 {
                return Err(bad());
            }
            return Ok(args[i as usize].clone());
        }
        "COUNTA" | "COUNTBLANK" if !args.is_empty() && (name == "COUNTA" || args.len() == 1) => {
            let mut n = 0;
            for x in args {
                if name == "COUNTBLANK" {
                    n += x.blanks;
                }
                for v in &x.items {
                    let blank = matches!(v, Data::Empty);
                    if if name == "COUNTA" {
                        !blank
                    } else {
                        blank || matches!(v,Data::Text(t) if t.is_empty())
                    } {
                        n += 1;
                    }
                }
            }
            Data::Num(n as f64)
        }
        _ => {
            if let Some(v) = args.iter().flat_map(|x| &x.items).find(|v| matches!(v, Data::Fault(_))) {
                // Unknown or externally resolved names must never be smuggled through a fault.
                if name != "COUNT" && function(name, args.len()).is_ok() {
                    return Ok(Input::one(v.clone()));
                }
            }
            match name {
                "AND" | "OR" | "XOR" if !args.is_empty() => {
                    let mut n = 0;
                    let mut yes = 0;
                    for x in args {
                        for v in &x.items {
                            if x.reference.is_some() && matches!(v, Data::Empty | Data::Text(_)) {
                                continue;
                            }
                            yes += usize::from(v.logical()?);
                            n += 1;
                        }
                    }
                    if n == 0 {
                        return Err(bad());
                    }
                    return boolval(match name {
                        "AND" => yes == n,
                        "OR" => yes > 0,
                        _ => yes % 2 == 1,
                    });
                }
                "NOT" if args.len() == 1 => return boolval(!truth(0)?),
                "SUBTOTAL" if args.len() > 1 => {
                    let code = args[0].integer()?;
                    let actual = if code > 100 { code - 100 } else { code };
                    if !(1..=11).contains(&actual) {
                        return Err(bad());
                    }
                    let f = [
                        "AVERAGE", "COUNT", "COUNTA", "MAX", "MIN", "PRODUCT", "STDEV", "STDEVP", "SUM", "VAR", "VARP",
                    ][actual as usize - 1];
                    return call(f, &args[1..], late);
                }
                "CONCAT" | "CONCATENATE" | "TEXTJOIN" | "LEFT" | "RIGHT" | "MID" | "LEN" | "FIND" | "SEARCH"
                | "REPLACE" | "SUBSTITUTE" | "TRIM" | "CLEAN" | "UPPER" | "LOWER" | "PROPER" | "TEXT" | "VALUE"
                | "EXACT" | "REPT" => text::compute(if name == "CONCATENATE" { "CONCAT" } else { name }, args, late)?,
                "TODAY" | "NOW" | "DATE" | "TIME" | "YEAR" | "MONTH" | "DAY" | "HOUR" | "MINUTE" | "WEEKDAY"
                | "WEEKNUM" | "EDATE" | "EOMONTH" | "DATEDIF" | "DAYS" | "NETWORKDAYS" | "WORKDAY" => {
                    dates::compute(name, args, late)?
                }
                "FILTER" | "SORT" | "UNIQUE" | "SEQUENCE" | "TRANSPOSE" | "XLOOKUP" | "XMATCH" => {
                    return arrays::compute(name, args)
                }
                "RAND" if args.is_empty() => Data::Num(random()),
                "RANDBETWEEN" if args.len() == 2 => {
                    let (lo, hi) = (args[0].integer()?, args[1].integer()?);
                    if lo > hi {
                        return Err(bad());
                    }
                    Data::Num(lo as f64 + (random() * (hi - lo + 1) as f64).floor())
                }
                "RANK" | "RANK.EQ" if (2..=3).contains(&args.len()) => {
                    let target = args[0].num()?;
                    let asc = args.get(2).map(Input::num).transpose()?.unwrap_or(0.) != 0.;
                    let mut found = false;
                    let mut rank = 1;
                    for n in args[1].items.iter().filter_map(Data::numeric) {
                        found |= n == target;
                        if if asc { n < target } else { n > target } {
                            rank += 1
                        }
                    }
                    if found {
                        Data::Num(f64::from(rank))
                    } else {
                        Data::Fault("#N/A")
                    }
                }
                "IRR" | "RATE" | "NPV" => money::compute(name, args)?,
                _ => numeric(name, args)?,
            }
        }
    };
    Ok(Input::one(out.check()?))
}
