//! Excel's two serial date systems. Serial 60 exists only in the 1900 system.
use super::{bad, Data, Input, Result};
use time::{Date, Duration, Month, OffsetDateTime};

fn epoch(late: bool) -> Result<Date> {
    Date::from_calendar_date(
        if late { 1904 } else { 1899 },
        if late { Month::January } else { Month::December },
        if late { 1 } else { 31 },
    )
    .map_err(|_| bad())
}
fn serial(date: Date, late: bool) -> Result<i64> {
    let d = (date - epoch(late)?).whole_days();
    if d < 0 {
        return Err(bad());
    }
    Ok(d + i64::from(!late && d >= 60))
}
fn civil(d: i64, late: bool) -> Result<Date> {
    if !(0..=2958465).contains(&d) {
        return Err(bad());
    }
    epoch(late)?
        .checked_add(Duration::days(d - i64::from(!late && d >= 60)))
        .ok_or_else(bad)
}
fn calendar(year: i32, month: i64, day: i64, late: bool) -> Result<i64> {
    if month.abs() > 120_000 || day.abs() > 3_000_000 {
        return Err(bad());
    }
    let year = year + (month - 1).div_euclid(12) as i32;
    let month = ((month - 1).rem_euclid(12) + 1) as u8;
    let start = Date::from_calendar_date(year, Month::try_from(month).map_err(|_| bad())?, 1).map_err(|_| bad())?;
    let value = serial(start, late)? + day - 1;
    civil(value, late)?;
    Ok(value)
}
pub(super) fn iso(raw: &str, late: bool) -> Result<f64> {
    let text = raw.trim();
    let (d, t) = text.split_once('T').unwrap_or((text, ""));
    let parts = d.split('-').collect::<Vec<_>>();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return Err(bad());
    }
    let (y, m, day) = (
        parts[0].parse().map_err(|_| bad())?,
        parts[1].parse::<u8>().map_err(|_| bad())?,
        parts[2].parse().map_err(|_| bad())?,
    );
    let date = Date::from_calendar_date(y, Month::try_from(m).map_err(|_| bad())?, day).map_err(|_| bad())?;
    let mut value = serial(date, late)? as f64;
    if text.contains('T') {
        let components = t.trim_end_matches('Z').split(':').collect::<Vec<_>>();
        if !(2..=3).contains(&components.len()) {
            return Err(bad());
        }
        let mut seconds = 0.;
        for (i, p) in components.iter().enumerate() {
            let v = p.parse::<f64>().map_err(|_| bad())?;
            if !(0.0..if i == 0 { 24. } else { 60. }).contains(&v) || i < 2 && v.fract() != 0. {
                return Err(bad());
            }
            seconds = seconds * 60. + v;
        }
        value += seconds / if components.len() == 2 { 1440. } else { 86400. };
    }
    Ok(value)
}
pub(super) fn show(n: f64, late: bool) -> Result<String> {
    let d = n.floor() as i64;
    let mut label = if !late && d == 60 {
        "1900-02-29".into()
    } else {
        civil(d, late)?.to_string()
    };
    let sec = (n.fract() * 86400.).round() as i64;
    if sec > 0 {
        label.push_str(&format!(
            "T{:02}:{:02}:{:02}",
            (sec / 3600) % 24,
            (sec / 60) % 60,
            sec % 60
        ))
    }
    Ok(label)
}
fn day(a: &Input, late: bool) -> Result<i64> {
    let v = match a.single()? {
        Data::Text(t) => iso(t, late)?,
        v => v.number()?,
    };
    let d = v.floor() as i64;
    civil(d, late)?;
    Ok(d)
}
fn offset_month(date: Date, count: i64, end: bool, late: bool) -> Result<i64> {
    let first = calendar(date.year(), date.month() as i64 + count, 1, late)?;
    let next = calendar(date.year(), date.month() as i64 + count + 1, 1, late)?;
    Ok(if end {
        next - 1
    } else {
        (first + i64::from(date.day()) - 1).min(next - 1)
    })
}
pub(super) fn compute(name: &str, a: &[Input], late: bool) -> Result<Data> {
    let int = |i: usize| a.get(i).ok_or_else(bad)?.integer();
    let date = |i: usize| day(a.get(i).ok_or_else(bad)?, late);
    let num = |n: i64| Ok(Data::Num(n as f64));
    let as_date = |n: i64| Ok(Data::Date(n as f64));
    match name {
        "TODAY" | "NOW" if a.is_empty() => {
            let t = OffsetDateTime::now_utc();
            let d = serial(t.date(), late)?;
            Ok(Data::Date(
                d as f64
                    + if name == "NOW" {
                        f64::from(t.time().hour()) / 24.
                            + f64::from(t.time().minute()) / 1440.
                            + f64::from(t.second()) / 86400.
                    } else {
                        0.
                    },
            ))
        }
        "DATE" if a.len() == 3 => {
            let y = int(0)?;
            if !(0..=9999).contains(&y) {
                return Err(bad());
            }
            as_date(calendar(
                (if y < 1900 { 1900 + y } else { y }) as i32,
                int(1)?,
                int(2)?,
                late,
            )?)
        }
        "TIME" if a.len() == 3 => {
            let (h, m, s) = (int(0)?, int(1)?, int(2)?);
            if [h, m, s].iter().any(|n| !(0..=32767).contains(n)) {
                return Err(bad());
            }
            Ok(Data::Num(((h * 3600 + m * 60 + s) % 86400) as f64 / 86400.))
        }
        "HOUR" | "MINUTE" if a.len() == 1 => {
            let v = a[0].num()?;
            if !(0.0..2958466.).contains(&v) {
                return Err(bad());
            }
            let t = (v.fract() * 86400.).round() as i64;
            num(if name == "HOUR" { t / 3600 % 24 } else { t / 60 % 60 })
        }
        "YEAR" | "MONTH" | "DAY" if a.len() == 1 => {
            let d = date(0)?;
            let dt = civil(d, late)?;
            num(match name {
                "YEAR" => i64::from(dt.year()),
                "MONTH" => dt.month() as i64,
                _ if !late && d == 60 => 29,
                _ if !late && d == 0 => 0,
                _ => i64::from(dt.day()),
            })
        }
        "WEEKDAY" | "WEEKNUM" if (1..=2).contains(&a.len()) => {
            let d = date(0)?;
            let dt = civil(d, late)?;
            let weekday = |day: i64| (day + if late { 4 } else { 5 }).rem_euclid(7);
            let mode = if a.len() == 1 { 1 } else { int(1)? };
            if mode == 21 && name == "WEEKNUM" {
                return num(i64::from(dt.iso_week()));
            }
            let first = match mode {
                1 | 17 => 6,
                2 | 11 => 0,
                3 if name == "WEEKDAY" => return num(weekday(d)),
                12..=16 => mode - 11,
                _ => return Err(bad()),
            };
            if name == "WEEKDAY" {
                return num((weekday(d) - first).rem_euclid(7) + 1);
            }
            let jan = calendar(dt.year(), 1, 1, late)?;
            num(1 + (d - jan + (weekday(jan) - first).rem_euclid(7)) / 7)
        }
        "EDATE" | "EOMONTH" if a.len() == 2 => {
            as_date(offset_month(civil(date(0)?, late)?, int(1)?, name == "EOMONTH", late)?)
        }
        "DAYS" if a.len() == 2 => num(date(0)? - date(1)?),
        "DATEDIF" if a.len() == 3 => {
            let (start, end) = (date(0)?, date(1)?);
            if start > end {
                return Err(bad());
            }
            let (s, e) = (civil(start, late)?, civil(end, late)?);
            let months = i64::from(e.year() - s.year()) * 12 + e.month() as i64
                - s.month() as i64
                - i64::from(e.day() < s.day());
            num(match a[2].text()?.to_ascii_uppercase().as_str() {
                "D" => end - start,
                "M" => months,
                "Y" => months / 12,
                "YM" => months % 12,
                "MD" => end - offset_month(s, months, false, late)?,
                "YD" => end - offset_month(s, months / 12 * 12, false, late)?,
                _ => return Err(bad()),
            })
        }
        "NETWORKDAYS" | "WORKDAY" if (2..=3).contains(&a.len()) => {
            let mut days = std::collections::HashSet::new();
            if let Some(list) = a.get(2) {
                for d in &list.items {
                    if !matches!(d, Data::Empty) {
                        days.insert(d.number()?.floor() as i64);
                    }
                }
            }
            let working = |n: i64| -> Result<bool> {
                Ok(civil(n, late)?.weekday().number_from_monday() < 6 && !days.contains(&n))
            };
            let mut n = date(0)?;
            if name == "WORKDAY" {
                let mut left = int(1)?;
                if left.abs() > 100_000 {
                    return Err(bad());
                }
                while left != 0 {
                    n += left.signum();
                    if working(n)? {
                        left -= left.signum();
                    }
                }
                return as_date(n);
            }
            let end = date(1)?;
            if (n - end).abs() > 200_000 {
                return Err(bad());
            }
            let step = if end < n { -1 } else { 1 };
            let mut count = 0;
            loop {
                if working(n)? {
                    count += step;
                }
                if n == end {
                    break;
                }
                n += step;
            }
            num(count)
        }
        _ => Err(bad()),
    }
}
