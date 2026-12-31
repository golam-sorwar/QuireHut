use super::*;

fn random() -> f64 {
    let b = uuid::Uuid::new_v4().as_u128();
    ((b >> 12) & ((1u128 << 52) - 1)) as f64 / 4503599627370496.0
}
fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}
fn is_known_scalar(name: &str) -> bool {
    matches!(
        name,
        "ABS"
            | "SQRT"
            | "INT"
            | "SIGN"
            | "MOD"
            | "POWER"
            | "ROUND"
            | "ROUNDUP"
            | "ROUNDDOWN"
            | "LN"
            | "LOG"
            | "LOG10"
            | "EXP"
            | "TRUNC"
            | "EVEN"
            | "ODD"
            | "SUM"
            | "AVERAGE"
            | "PRODUCT"
            | "MIN"
            | "MAX"
            | "MEDIAN"
            | "STDEV"
            | "VAR"
            | "VARP"
            | "STDEVP"
            | "SUMSQ"
            | "MODE"
            | "MODE.SNGL"
            | "CEILING"
            | "FLOOR"
            | "PV"
            | "FV"
            | "PMT"
            | "IPMT"
            | "PPMT"
            | "NPER"
    )
}
/// Collect numeric values according to Excel rules: direct scalar args coerce
/// numeric strings and booleans (non-numeric text yields `#VALUE!`), while
/// references and arrays ignore text, booleans, and blanks. Errors propagate.
fn collect_numbers(args: &[Input]) -> std::result::Result<Vec<f64>, Data> {
    let mut values = Vec::new();
    for x in args {
        let is_scalar = x.reference.is_none() && x.items.len() == 1;
        if is_scalar {
            match &x.items[0] {
                Data::Fault(c) => return Err(Data::Fault(c)),
                Data::Num(n) | Data::Date(n) => values.push(*n),
                Data::Bool(b) => values.push(f64::from(*b)),
                Data::Empty => {}
                Data::Text(t) => match data::parse_number(t) {
                    Some(n) => values.push(n),
                    None => return Err(data::refused(t)),
                },
            }
        } else {
            for v in &x.items {
                match v {
                    Data::Fault(c) => return Err(Data::Fault(c)),
                    Data::Num(n) | Data::Date(n) => values.push(*n),
                    _ => {}
                }
            }
        }
    }
    Ok(values)
}
fn scalar_num_strict(arg: &Input) -> std::result::Result<f64, Data> {
    let Ok(v) = arg.single() else {
        return Err(Data::Fault("#VALUE!"));
    };
    match v {
        Data::Fault(c) => Err(Data::Fault(c)),
        Data::Num(n) | Data::Date(n) => Ok(*n),
        Data::Empty => Ok(0.),
        Data::Bool(_) => Err(Data::Fault("#VALUE!")),
        Data::Text(t) => data::parse_number(t).ok_or_else(|| data::refused(t)),
    }
}
/// Whether the remainder counts on how a program rounds the binary numbers. 0.1 goes ten times into 1, or nine times with
/// nearly 0.1 left.
fn vague_remainder(n: f64, by: f64) -> bool {
    if by == 0. || n.fract() == 0. && by.fract() == 0. || n % by == 0. {
        return false;
    }
    let times = n / by;
    let left = n % by;
    let left = if left.is_sign_negative() == by.is_sign_negative() {
        left
    } else {
        left + by
    };
    let other = n - by * times.floor();
    times == times.round() || data::near(times, times.round()) || left != other && !data::near(left, other)
}
fn numeric(name: &str, args: &[Input]) -> Result<Data> {
    if !is_known_scalar(name) {
        return Err(FfError::invalid(format!("Function {name} is not supported.")));
    }
    let aggregate = matches!(
        name,
        "SUM"
            | "MIN"
            | "MAX"
            | "AVERAGE"
            | "PRODUCT"
            | "MEDIAN"
            | "STDEV"
            | "VAR"
            | "VARP"
            | "STDEVP"
            | "SUMSQ"
            | "MODE"
            | "MODE.SNGL"
    );
    if aggregate && args.is_empty() {
        return Err(FfError::invalid(format!("{name}: pass at least one value or range.")));
    }
    match name {
        "LOG10" if args.len() != 1 => return Err(FfError::invalid("LOG10 takes 1 argument.")),
        "TRUNC" if !(1..=2).contains(&args.len()) => return Err(FfError::invalid("TRUNC takes 1 or 2 arguments.")),
        "EVEN" | "ODD" if args.len() != 1 => return Err(FfError::invalid(format!("{name} takes 1 argument."))),
        _ => {}
    }
    if matches!(name, "EVEN" | "ODD") {
        let x = match scalar_num_strict(&args[0]) {
            Ok(v) => v,
            Err(f) => return Ok(f),
        };
        let res = if name == "EVEN" {
            if x == 0. {
                0.
            } else {
                let a = x.abs().ceil();
                (if a % 2. == 0. { a } else { a + 1. }).copysign(x)
            }
        } else if x == 0. {
            1.
        } else {
            let a = x.abs().ceil();
            (if a % 2. != 0. { a } else { a + 1. }).copysign(x)
        };
        return Data::Num(res).check();
    }
    let values = if aggregate {
        match collect_numbers(args) {
            Ok(v) => v,
            Err(fault) => return Ok(fault),
        }
    } else {
        let mut out = Vec::with_capacity(args.len());
        for a in args {
            let Ok(v) = a.single() else {
                return Err(FfError::invalid(format!(
                    "{name}: expected a single value, not a range."
                )));
            };
            match v {
                Data::Fault(c) => return Ok(Data::Fault(c)),
                other => match other.amount() {
                    Ok(n) => out.push(n),
                    Err(fault) => return Ok(fault),
                },
            }
        }
        out
    };
    match name {
        "LOG10" => {
            let x = values[0];
            return if x <= 0. {
                Ok(Data::Fault("#NUM!"))
            } else {
                Data::Num(x.log10()).check()
            };
        }
        "TRUNC" => {
            let x = values[0];
            let digits = values.get(1).copied().unwrap_or(0.).trunc();
            let res = if digits >= 0. {
                // With decimal places this is the same as rounding down, which knows that 4.35 is a little less in binary.
                match function("ROUNDDOWN", 2)?.apply(&[x, digits]) {
                    Ok(n) if digits > 0. => n,
                    _ => x.trunc(),
                }
            } else {
                let scale = 10f64.powi((-digits).min(308.) as i32);
                (x / scale).trunc() * scale
            };
            return Data::Num(if res == 0. { 0. } else { res }).check();
        }
        "SUMSQ" => {
            let sum: f64 = values.iter().map(|x| x * x).sum();
            return if sum.is_finite() && sum.abs() < 1e308 {
                Data::Num(sum).check()
            } else {
                Ok(Data::Fault("#NUM!"))
            };
        }
        "MODE" | "MODE.SNGL" => {
            let mut counts: HashMap<u64, (f64, usize, usize)> = HashMap::new();
            for (idx, &v) in values.iter().enumerate() {
                let key = if v == 0. { 0f64.to_bits() } else { v.to_bits() };
                counts.entry(key).and_modify(|e| e.1 += 1).or_insert((v, 1, idx));
            }
            let best = counts
                .values()
                .filter(|e| e.1 >= 2)
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.2.cmp(&a.2)));
            return Ok(match best {
                Some(&(v, _, _)) => Data::Num(v),
                None => Data::Fault("#N/A"),
            });
        }
        _ => {}
    }
    if values.is_empty() {
        return Ok(match name {
            "SUM" | "MIN" | "MAX" | "PRODUCT" => Data::Num(0.),
            "AVERAGE" | "STDEV" | "VAR" | "VARP" | "STDEVP" => Data::Fault("#DIV/0!"),
            _ => Data::Fault("#NUM!"),
        });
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
            if matches!((op, &values[..]), (Action::Mod, [n, by]) if vague_remainder(*n, *by)) {
                return Err(FfError::invalid(
                    "It takes the remainder of decimals, which other programs calculate in another way.",
                ));
            }
            match op.apply(&values) {
                Ok(n) => n,
                Err(_) if matches!(op, Action::Mod | Action::Divide) && values.get(1) == Some(&0.) => {
                    return Ok(Data::Fault("#DIV/0!"))
                }
                Err(_) if matches!(op, Action::Log) && values[0] > 0. && values.get(1) == Some(&1.) => {
                    return Ok(Data::Fault("#DIV/0!"))
                }
                Err(_) => return Ok(Data::Fault("#NUM!")),
            }
        }
    };
    Data::Num(n).check()
}
pub(super) fn call(name: &str, args: &[Input], late: bool) -> Result<Input> {
    // These take only some of their arguments. A text that is not understood in another one doesn't matter.
    let chooses = matches!(name, "IF" | "IFS" | "IFNA" | "IFERROR" | "SWITCH" | "CHOOSE");
    let asked = if chooses { args.len().min(1) } else { args.len() };
    if args[..asked].iter().any(Input::unclear) {
        return Ok(Input::one(Data::Fault(data::UNCLEAR)));
    }
    let first = || args.first().ok_or_else(bad)?.single();
    let truth = |i: usize| args.get(i).ok_or_else(bad)?.single()?.logical();
    let default = || Input::one(Data::Fault("#N/A"));
    let boolval = |value| Ok(Input::one(Data::Bool(value)));
    let out = match name {
        "TRUE" | "FALSE" if args.is_empty() => return boolval(name == "TRUE"),
        "PI" if args.is_empty() => Data::Num(std::f64::consts::PI),
        "NA" if args.is_empty() => return Ok(default()),
        "IF" if (2..=3).contains(&args.len()) => {
            if matches!(first()?, Data::Fault(_)) {
                return Ok(args[0].clone());
            }
            let cond = match first()?.truth() {
                Ok(cond) => cond,
                Err(fault) => return Ok(Input::one(fault)),
            };
            return if cond {
                Ok(args[1].clone())
            } else {
                Ok(args.get(2).cloned().unwrap_or_else(|| Input::one(Data::Bool(false))))
            };
        }
        "IFS" if args.len() >= 2 && args.len().is_multiple_of(2) => {
            for pair in args.as_chunks::<2>().0 {
                let cond = pair[0].single()?;
                if matches!(cond, Data::Fault(_)) {
                    return Ok(pair[0].clone());
                }
                let yes = match cond.truth() {
                    Ok(yes) => yes,
                    Err(fault) => return Ok(Input::one(fault)),
                };
                if yes {
                    return Ok(pair[1].clone());
                }
            }
            return Ok(default());
        }
        "IFNA" | "IFERROR" if args.len() == 2 => {
            let replace =
                matches!(first()?, Data::Fault("#N/A")) || name == "IFERROR" && matches!(first()?, Data::Fault(_));
            return Ok(args[usize::from(replace)].clone());
        }
        "ISBLANK" | "ISNUMBER" | "ISTEXT" | "ISERROR" | "ISNA" if args.len() == 1 => {
            let v = first()?;
            return boolval(match name {
                "ISBLANK" => matches!(v, Data::Empty),
                "ISNUMBER" => v.numeric().is_some(),
                "ISTEXT" => matches!(v, Data::Text(_)),
                "ISNA" => matches!(v, Data::Fault("#N/A")),
                _ => matches!(v, Data::Fault(_)),
            });
        }
        "ISEVEN" | "ISODD" if args.len() == 1 => {
            let x = match scalar_num_strict(&args[0]) {
                Ok(v) => v,
                Err(f) => return Ok(Input::one(f)),
            };
            let even = x.trunc().rem_euclid(2.) == 0.;
            return boolval(if name == "ISEVEN" { even } else { !even });
        }
        "SWITCH" if args.len() >= 3 => {
            let key = first()?;
            for pair in args[1..].as_chunks::<2>().0 {
                if pair[0].unclear() {
                    return Ok(pair[0].clone());
                }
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
        "COUNT" if !args.is_empty() => {
            let mut n = 0usize;
            for x in args {
                let is_scalar = x.reference.is_none() && x.items.len() == 1;
                if is_scalar {
                    match &x.items[0] {
                        Data::Num(_) | Data::Date(_) | Data::Bool(_) => n += 1,
                        Data::Text(t) if data::parse_number(t).is_some() => n += 1,
                        Data::Text(t) if data::perhaps(t) => return Ok(Input::one(data::refused(t))),
                        _ => {}
                    }
                } else {
                    n += x.items.iter().filter(|v| v.numeric().is_some()).count();
                }
            }
            Data::Num(n as f64)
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
        "AVERAGEA" if !args.is_empty() => {
            let mut sum = 0.;
            let mut count = 0usize;
            for x in args {
                let is_scalar = x.reference.is_none() && x.items.len() == 1;
                if is_scalar {
                    match &x.items[0] {
                        Data::Fault(c) => return Ok(Input::one(Data::Fault(c))),
                        Data::Num(v) | Data::Date(v) => {
                            sum += v;
                            count += 1;
                        }
                        Data::Bool(b) => {
                            sum += f64::from(*b);
                            count += 1;
                        }
                        Data::Empty => count += 1,
                        Data::Text(t) => match data::parse_number(t) {
                            Some(v) => {
                                sum += v;
                                count += 1;
                            }
                            None => return Ok(Input::one(data::refused(t))),
                        },
                    }
                } else {
                    for v in &x.items {
                        match v {
                            Data::Fault(c) => return Ok(Input::one(Data::Fault(c))),
                            Data::Num(n) | Data::Date(n) => {
                                sum += n;
                                count += 1;
                            }
                            Data::Bool(b) => {
                                sum += f64::from(*b);
                                count += 1;
                            }
                            Data::Text(_) => count += 1,
                            Data::Empty => {}
                        }
                    }
                }
            }
            if count == 0 {
                Data::Fault("#DIV/0!")
            } else {
                Data::Num(sum / count as f64)
            }
        }
        "GCD" if !args.is_empty() => {
            let mut acc = 0u64;
            for x in args {
                let is_scalar = x.reference.is_none() && x.items.len() == 1;
                let iter: Vec<&Data> = if is_scalar {
                    vec![&x.items[0]]
                } else {
                    x.items.iter().collect()
                };
                for v in iter {
                    let n = match v {
                        Data::Fault(c) => return Ok(Input::one(Data::Fault(c))),
                        Data::Num(n) | Data::Date(n) => *n,
                        Data::Empty => 0.,
                        Data::Bool(_) | Data::Text(_) if is_scalar => match v {
                            Data::Text(t) => match data::parse_number(t) {
                                Some(n) => n,
                                None => return Ok(Input::one(data::refused(t))),
                            },
                            _ => return Ok(Input::one(Data::Fault("#VALUE!"))),
                        },
                        _ => continue,
                    };
                    if n < 0. || n > 9_007_199_254_740_991. {
                        return Ok(Input::one(Data::Fault("#NUM!")));
                    }
                    acc = gcd_u64(acc, n.trunc() as u64);
                }
            }
            Data::Num(acc as f64)
        }
        _ => {
            let known_other = matches!(
                name,
                "AND"
                    | "OR"
                    | "XOR"
                    | "NOT"
                    | "CONCAT"
                    | "CONCATENATE"
                    | "TEXTJOIN"
                    | "LEFT"
                    | "RIGHT"
                    | "MID"
                    | "LEN"
                    | "FIND"
                    | "SEARCH"
                    | "REPLACE"
                    | "SUBSTITUTE"
                    | "TRIM"
                    | "CLEAN"
                    | "UPPER"
                    | "LOWER"
                    | "PROPER"
                    | "TEXT"
                    | "VALUE"
                    | "EXACT"
                    | "REPT"
                    | "CHAR"
                    | "CODE"
                    | "ADDRESS"
                    | "TODAY"
                    | "NOW"
                    | "DATE"
                    | "TIME"
                    | "YEAR"
                    | "MONTH"
                    | "DAY"
                    | "HOUR"
                    | "MINUTE"
                    | "SECOND"
                    | "WEEKDAY"
                    | "WEEKNUM"
                    | "ISOWEEKNUM"
                    | "EDATE"
                    | "EOMONTH"
                    | "DATEDIF"
                    | "DAYS"
                    | "NETWORKDAYS"
                    | "WORKDAY"
                    | "DATEVALUE"
                    | "YEARFRAC"
                    | "FILTER"
                    | "SORT"
                    | "UNIQUE"
                    | "SEQUENCE"
                    | "TRANSPOSE"
                    | "XLOOKUP"
                    | "XMATCH"
                    | "RAND"
                    | "RANDBETWEEN"
                    | "RANK"
                    | "RANK.EQ"
                    | "IRR"
                    | "RATE"
                    | "NPV"
            ) || is_known_scalar(name);
            if known_other {
                if let Some(v) = args.iter().flat_map(|x| &x.items).find(|v| matches!(v, Data::Fault(_))) {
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
                | "EXACT" | "REPT" | "CHAR" | "CODE" | "ADDRESS" => {
                    text::compute(if name == "CONCATENATE" { "CONCAT" } else { name }, args, late)?
                }
                "TODAY" | "NOW" | "DATE" | "TIME" | "YEAR" | "MONTH" | "DAY" | "HOUR" | "MINUTE" | "SECOND"
                | "WEEKDAY" | "WEEKNUM" | "ISOWEEKNUM" | "EDATE" | "EOMONTH" | "DATEDIF" | "DAYS" | "NETWORKDAYS"
                | "WORKDAY" | "DATEVALUE" | "YEARFRAC" => dates::compute(name, args, late)?,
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
                _ if !is_known_scalar(name)
                    && (known_other
                        || matches!(
                            name,
                            "TRUE"
                                | "FALSE"
                                | "PI"
                                | "NA"
                                | "IF"
                                | "IFS"
                                | "IFNA"
                                | "IFERROR"
                                | "ISBLANK"
                                | "ISNUMBER"
                                | "ISTEXT"
                                | "ISERROR"
                                | "ISNA"
                                | "ISEVEN"
                                | "ISODD"
                                | "SWITCH"
                                | "CHOOSE"
                                | "COUNT"
                                | "COUNTA"
                                | "COUNTBLANK"
                                | "AVERAGEA"
                                | "GCD"
                                | "SUBTOTAL"
                        )) =>
                {
                    return Err(FfError::invalid(format!("Check the number of arguments for {name}.")));
                }
                _ => numeric(name, args)?,
            }
        }
    };
    Ok(Input::one(out.check()?))
}
