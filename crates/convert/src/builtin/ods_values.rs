//! The value behind the words of an OpenDocument cell, and its number format in the letters that Excel uses.
use super::{
    pack::{El, Step},
    sheet::{Kept, Stored},
    xlsx::iso,
};
use std::collections::HashMap;

/// Excel takes no longer format.
const LONGEST: usize = 255;
const PLACES: usize = 20;
/// The place of a currency sign that only the cell names.
const SIGN: char = '\u{1}';

/// One format of the file. The conditions lead to another one.
#[derive(Default)]
pub struct Code {
    own: Option<String>,
    maps: Vec<(String, String)>,
}
pub fn code(style: El, maps: &[(String, String)]) -> Code {
    Code {
        own: letters(style),
        maps: maps.to_vec(),
    }
}
/// The format of one name, with the parts for numbers above, below and at zero.
fn joined(name: &str, codes: &HashMap<String, Code>) -> Option<String> {
    let format = codes.get(name)?;
    let own = format.own.as_deref();
    let of = |ask: &str| {
        let found = format.maps.iter().find(|m| m.0.replace([' ', '(', ')'], "") == ask)?;
        codes.get(&found.1)?.own.as_deref()
    };
    let text = match format.maps.len() {
        // A format of nothing hides the number.
        0 if own == Some("") => ";;;".to_owned(),
        0 => own?.to_owned(),
        1 => format!("{};{}", of("value>=0")?, own?),
        2 => format!("{};{};{}", of("value>0")?, of("value<0")?, own?),
        // The format itself is then for text.
        3 => format!("{};{};{}", of("value>0")?, of("value<0")?, of("value=0")?),
        _ => return None,
    };
    (text.len() <= LONGEST).then_some(text)
}
/// What a cell stores, or nothing for text and for what a workbook can't hold as a value.
pub fn kept(cell: El, format: Option<&str>, codes: &HashMap<String, Code>, words: &str, error: bool) -> Option<Kept> {
    if error {
        let known = matches!(
            words.trim(),
            "#N/A" | "#REF!" | "#NUM!" | "#DIV/0!" | "#NAME?" | "#NULL!" | "#VALUE!"
        );
        return known.then(|| Kept {
            value: Stored::Error(words.trim().to_owned()),
            code: String::new(),
            usual: false,
        });
    }
    let kind = cell.at("value-type")?;
    let number = || {
        let n = cell.at("value")?.trim().parse::<f64>().ok()?;
        (n.is_finite() && n.abs() < 1e308).then_some(n)
    };
    let currency = cell
        .at("currency")
        .filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase()));
    let sign = currency.map_or(String::new(), |c| format!("[${c}]"));
    let (value, usual) = match kind {
        "float" => (Stored::Number(number()?), String::new()),
        "percentage" => (Stored::Number(number()?), "0.00%".into()),
        "currency" => {
            let space = if sign.is_empty() { "" } else { " " };
            (Stored::Number(number()?), format!("{sign}{space}#,##0.00"))
        }
        "date" => {
            let day = iso(cell.at("date-value")?, false).filter(|d| d.is_finite() && *d >= 1.)?;
            let time = if day.fract() == 0. { "" } else { " hh:mm:ss" };
            (Stored::Date(day), format!("yyyy-mm-dd{time}"))
        }
        "time" => (Stored::Number(duration(cell.at("time-value")?)?), "[h]:mm:ss".into()),
        "boolean" => {
            let on = match cell.at("boolean-value")? {
                "true" => true,
                "false" => false,
                _ => return None,
            };
            return Some(Kept {
                value: Stored::Boolean(on),
                code: String::new(),
                usual: false,
            });
        }
        _ => return None,
    };
    let own = format.and_then(|name| joined(name, codes));
    let lost = own.is_none() && format.is_some_and(|name| codes.contains_key(name));
    // The sign that a person saw is then only in the words of the cell.
    let nameless = sign.is_empty() && own.as_ref().is_some_and(|code| code.contains(SIGN));
    let code = own.map_or(usual, |code| code.replace(SIGN, &sign));
    let code = if code == "General" { String::new() } else { code };
    let usual = lost || nameless;
    Some(Kept { value, code, usual })
}
/// A time such as `PT08H30M00S` as a part of a day. It can have days, as in `P2DT3H`, and be below zero.
fn duration(text: &str) -> Option<f64> {
    let text = text.trim();
    let (sign, text) = text.strip_prefix('-').map_or((1., text), |rest| (-1., rest));
    let text = text.strip_prefix('P')?;
    let (days, times) = text.split_once('T').unwrap_or((text, ""));
    // A letter that says times has some after it.
    if text.is_empty() || text.ends_with('T') {
        return None;
    }
    let mut seconds = 0.;
    for (mut rest, units) in [
        (days, &[('D', 86_400.)][..]),
        (times, &[('H', 3600.), ('M', 60.), ('S', 1.)]),
    ] {
        for (unit, size) in units {
            let Some((n, after)) = rest.split_once(*unit) else {
                continue;
            };
            if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',')) {
                return None;
            }
            seconds += n.replace(',', ".").parse::<f64>().ok()? * size;
            rest = after;
        }
        if !rest.is_empty() {
            return None;
        }
    }
    (seconds < 1e12).then_some(if seconds == 0. { 0. } else { sign * seconds / 86_400. })
}
/// Words that stand in a format as they are.
fn plain(text: &str, percent: bool) -> String {
    let safe = |c: char| matches!(c, ' ' | '-' | ':' | '(' | ')') || c == '%' && percent;
    let mut out = String::new();
    let mut quoted = false;
    for c in text.chars().filter(|c| *c != '"' && !c.is_control()) {
        if quoted == safe(c) {
            out.push('"');
            quoted = !quoted;
        }
        out.push(c);
    }
    if quoted {
        out.push('"');
    }
    out
}
fn digits(e: El) -> Option<String> {
    // Words between the digits, as in a telephone number.
    if e.kids("embedded-text").next().is_some() {
        return None;
    }
    let count = |name: &str| e.whole(name).map(|n| n.clamp(0, PLACES as i64) as usize);
    let (whole, grouped) = (
        count("min-integer-digits").unwrap_or(1),
        e.at("grouping") == Some("true"),
    );
    let least = count("min-decimal-places");
    let scientific = e.is("scientific-number");
    let Some(places) = count("decimal-places").or(least).or(scientific.then_some(2)) else {
        if whole <= 1 && !grouped {
            return Some("General".into());
        }
        return Some(integer(whole, grouped));
    };
    let sure = least.unwrap_or(places).min(places);
    let mut out = integer(whole, grouped);
    let blank = count("max-blank-integer-digits").unwrap_or(0).min(whole);
    if !grouped && blank > 0 {
        out = "?".repeat(blank) + &"0".repeat(whole - blank);
    }
    if places > 0 {
        out.push('.');
        out.push_str(&"0".repeat(sure));
        out.push_str(&"#".repeat(places - sure));
    }
    // Thousands or millions, as in 12 for 12,345.
    let mut factor = e.number("display-factor").unwrap_or(1.);
    while factor >= 1000. && out.len() < 64 {
        out.push(',');
        factor /= 1000.;
    }
    Some(out)
}
fn integer(whole: usize, grouped: bool) -> String {
    let least = if grouped { 4 } else { 1 };
    let digits = "#".repeat(least - whole.min(least)) + &"0".repeat(whole);
    if !grouped {
        return digits;
    }
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
fn letters(style: El) -> Option<String> {
    let percent = style.is("percentage-style");
    // The largest part of a time that can go on after its usual end.
    let mut endless = style.at("truncate-on-overflow") == Some("false");
    let mut open = |part: String| match std::mem::take(&mut endless) {
        true => format!("[{part}]"),
        false => part,
    };
    let mut out = String::new();
    for e in style.children().filter(roxmltree::Node::is_element) {
        let long = e.at("style") == Some("long");
        let pick = |short: &str, wide: &str| if long { wide } else { short }.to_owned();
        let part = match e.tag_name().name() {
            "number" => match digits(e)? {
                // As many digits as there are is no form that Excel has for a share.
                usual if percent && usual == "General" => "0.00".into(),
                digits => digits,
            },
            "scientific-number" => {
                let power = e.whole("min-exponent-digits").unwrap_or(2).clamp(1, 5) as usize;
                format!("{}E+{}", digits(e)?, "0".repeat(power))
            }
            "text" => plain(&e.words(), percent),
            "currency-symbol" if e.words().is_empty() => SIGN.into(),
            "currency-symbol" => plain(&e.words(), false),
            "day" => pick("d", "dd"),
            "month" if e.at("textual") == Some("true") => pick("mmm", "mmmm"),
            "month" => pick("m", "mm"),
            "year" => pick("yy", "yyyy"),
            "day-of-week" => pick("ddd", "dddd"),
            "hours" => open(pick("h", "hh")),
            "minutes" => open(pick("m", "mm")),
            "seconds" => {
                let places = e.whole("decimal-places").unwrap_or(0).clamp(0, 3) as usize;
                let point = if places > 0 { "." } else { "" };
                open(pick("s", "ss")) + point + &"0".repeat(places)
            }
            "am-pm" => "AM/PM".into(),
            "text-properties" | "map" => continue,
            // Quarters, weeks, eras and fractions are written in another way there.
            _ => return None,
        };
        out.push_str(&part);
        if out.len() > LONGEST {
            return None;
        }
    }
    let empty = style.kids("text").next().is_some();
    (empty || !out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin::pack::tree;

    fn read(xml: &str) -> Option<String> {
        letters(tree(xml).unwrap().root_element())
    }

    #[test]
    fn formats_become_the_letters_of_excel() {
        let money = r#"<currency-style><number decimal-places="2" min-integer-digits="1" grouping="true"/><text> </text><currency-symbol>€</currency-symbol></currency-style>"#;
        assert_eq!(read(money).as_deref(), Some("#,##0.00 \"€\""));
        let share =
            r#"<percentage-style><number decimal-places="1" min-integer-digits="1"/><text>%</text></percentage-style>"#;
        assert_eq!(read(share).as_deref(), Some("0.0%"));
        let day =
            r#"<date-style><day style="long"/><text>/</text><month style="long"/><text>/</text><year/></date-style>"#;
        assert_eq!(read(day).as_deref(), Some("dd\"/\"mm\"/\"yy"));
        let time = r#"<time-style truncate-on-overflow="false"><hours/><text>:</text><minutes style="long"/><text>:</text><seconds style="long" decimal-places="2"/></time-style>"#;
        assert_eq!(read(time).as_deref(), Some("[h]:mm:ss.00"));
        let code = r#"<number-style><number min-integer-digits="5"/></number-style>"#;
        assert_eq!(read(code).as_deref(), Some("00000"));
        assert_eq!(read(r#"<date-style><quarter/></date-style>"#), None);
        assert_eq!(plain("a\"b%", false), "\"ab%\"");
        let any = r#"<percentage-style><number min-integer-digits="1"/><text>%</text></percentage-style>"#;
        assert_eq!(read(any).as_deref(), Some("0.00%"));
        let minutes = r#"<time-style truncate-on-overflow="false"><minutes style="long"/><text>:</text><seconds style="long"/></time-style>"#;
        assert_eq!(read(minutes).as_deref(), Some("[mm]:ss"));
        let power =
            r#"<number-style><scientific-number min-integer-digits="1" min-exponent-digits="2"/></number-style>"#;
        assert_eq!(read(power).as_deref(), Some("0.00E+00"));
        let least = r#"<number-style><number min-decimal-places="2" min-integer-digits="1"/></number-style>"#;
        assert_eq!(read(least).as_deref(), Some("0.00"));
        let phone = r#"<number-style><number min-integer-digits="7"><embedded-text position="4">-</embedded-text></number></number-style>"#;
        assert_eq!(read(phone), None);
    }

    #[test]
    fn a_hidden_number_stays_hidden_and_the_cell_names_its_currency() {
        let style = |xml: &str, maps: &[(&str, &str)]| Code {
            own: read(xml),
            maps: maps.iter().map(|m| (m.0.to_owned(), m.1.to_owned())).collect(),
        };
        let money = "<currency-style><currency-symbol/><number decimal-places=\"2\" min-integer-digits=\"1\"/></currency-style>";
        let nothing = "<number-style><text/></number-style>";
        let parts = [("value()>0", "none"), ("value()<0", "none"), ("value()=0", "none")];
        let codes = HashMap::from([
            ("none".to_owned(), style(nothing, &[])),
            (
                "all".to_owned(),
                style("<text-style><text-content/></text-style>", &parts),
            ),
            ("money".to_owned(), style(money, &[])),
            ("quarter".to_owned(), style("<date-style><quarter/></date-style>", &[])),
        ]);
        let cell = tree(r#"<table-cell value-type="currency" value="42" currency="USD"/>"#).unwrap();
        let code = |name: &str| {
            let kept = kept(cell.root_element(), Some(name), &codes, "", false).unwrap();
            (kept.code, kept.usual)
        };
        assert_eq!(code("none"), (";;;".into(), false));
        assert_eq!(code("all"), (";;".into(), false));
        assert_eq!(code("money"), ("[$USD]0.00".into(), false));
        assert_eq!(code("quarter"), ("[$USD] #,##0.00".into(), true));
        // Nobody says which sign it is, so the look of this cell is lost.
        let cell = tree(r#"<table-cell value-type="currency" value="42"/>"#).unwrap();
        let bare = kept(cell.root_element(), Some("money"), &codes, "\u{20ac} 42.00", false).unwrap();
        assert_eq!((bare.code.as_str(), bare.usual), ("0.00", true));
    }

    #[test]
    fn numbers_below_zero_keep_the_format_that_the_condition_names() {
        let codes = HashMap::from([
            (
                "N2".to_owned(),
                Code {
                    own: Some("-0.00".into()),
                    maps: vec![("value()>=0".into(), "N2P0".into())],
                },
            ),
            (
                "N2P0".to_owned(),
                Code {
                    own: Some("0.00".into()),
                    maps: vec![],
                },
            ),
            (
                "odd".to_owned(),
                Code {
                    own: Some("0".into()),
                    maps: vec![("value()>=100".into(), "N2P0".into())],
                },
            ),
        ]);
        assert_eq!(joined("N2", &codes).as_deref(), Some("0.00;-0.00"));
        assert_eq!(joined("odd", &codes), None);
        assert_eq!(joined("none", &codes), None);
    }

    #[test]
    fn times_are_parts_of_a_day_and_damaged_ones_are_none() {
        assert_eq!(duration("PT06H00M00S"), Some(0.25));
        assert_eq!(duration("PT36H"), Some(1.5));
        assert_eq!(duration("-PT06H00M00S"), Some(-0.25));
        assert_eq!(duration("P2DT3H"), Some(2.125));
        assert_eq!(duration("P1D"), Some(1.));
        for wrong in [
            "",
            "-",
            "P",
            "PT",
            "P1DT",
            "PTxH",
            "PT1H2",
            "P1M",
            "P1H",
            "PT1D",
            "PT99999999999999H",
        ] {
            assert_eq!(duration(wrong), None, "{wrong}");
        }
    }
}
