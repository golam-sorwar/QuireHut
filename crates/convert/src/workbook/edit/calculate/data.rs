use super::*;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Data {
    Num(f64),
    Date(f64),
    Bool(bool),
    Text(String),
    Empty,
    Fault(&'static str),
}

impl Data {
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Num(_) => "number",
            Self::Date(_) => "date",
            Self::Bool(_) => "boolean",
            Self::Text(_) => "text",
            Self::Empty => "clear",
            Self::Fault(_) => "error",
        }
    }
    pub(crate) fn label(&self) -> String {
        match self {
            Self::Num(n) | Self::Date(n) => {
                if *n == 0. {
                    "0".into()
                } else {
                    n.to_string()
                }
            }
            Self::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
            Self::Text(t) => t.clone(),
            Self::Empty => String::new(),
            Self::Fault(t) => (*t).into(),
        }
    }
    /// The value where a formula joins it to a text. Excel shows 15 digits there, and long numbers with a power of ten.
    pub(super) fn words(&self) -> String {
        match self {
            Self::Num(n) | Self::Date(n) => shown(*n),
            _ => self.label(),
        }
    }
    pub(crate) fn canonical(&self, late: bool) -> Result<String> {
        if let Self::Date(n) = self {
            return dates::show(*n, late);
        }
        Ok(self.label())
    }
    pub(crate) fn json(&self, at: Coord, late: bool) -> Result<Value> {
        let v = if let Self::Num(n) = self {
            json!(n)
        } else {
            json!(self.canonical(late)?)
        };
        Ok(json!({"row":at.0,"column":at.1,"kind":self.kind(),"value":v}))
    }
    pub(crate) fn xlsx_type(&self) -> Option<String> {
        match self {
            Self::Text(_) => Some("str".into()),
            Self::Bool(_) => Some("b".into()),
            Self::Fault(_) => Some("e".into()),
            _ => None,
        }
    }
    pub(crate) fn cache(&self) -> Result<String> {
        Ok(match self {
            Self::Text(t) => {
                let mut buf = Vec::new();
                save::escape(&mut buf, t)?;
                String::from_utf8(buf).map_err(|_| bad())?
            }
            Self::Bool(b) => u8::from(*b).to_string(),
            _ => self.label(),
        })
    }
    /// The value as a sheet stores it, without the signs of XML.
    pub(crate) fn cached(&self) -> String {
        match self {
            Self::Bool(on) => u8::from(*on).to_string(),
            _ => self.label(),
        }
    }
    pub(super) fn same(&self, other: &Self) -> bool {
        match (self.numeric(), other.numeric()) {
            (Some(x), Some(y)) => (x - y).abs() <= 1e-12 * y.abs().max(1.),
            _ => self == other,
        }
    }
    pub(super) fn numeric(&self) -> Option<f64> {
        if let Self::Num(n) | Self::Date(n) = self {
            Some(*n)
        } else {
            None
        }
    }
    pub(super) fn number(&self) -> Result<f64> {
        match self {
            Self::Bool(b) => Ok(f64::from(*b)),
            Self::Empty => Ok(0.),
            Self::Text(t) => parse_number(t).ok_or_else(bad),
            _ => self.numeric().ok_or_else(bad),
        }
    }
    /// The same with what the formula gives when this is no number.
    pub(super) fn amount(&self) -> std::result::Result<f64, Self> {
        match self {
            Self::Text(t) => parse_number(t).ok_or_else(|| refused(t)),
            Self::Fault(_) => Err(self.clone()),
            _ => self.number().map_err(|_| Self::Fault("#VALUE!")),
        }
    }
    pub(super) fn unclear(&self) -> bool {
        matches!(self, Self::Fault(UNCLEAR))
    }
    pub(super) fn logical(&self) -> Result<bool> {
        match self {
            Self::Text(t) if t.eq_ignore_ascii_case("TRUE") => Ok(true),
            Self::Text(t) if t.eq_ignore_ascii_case("FALSE") => Ok(false),
            _ => Ok(self.number()? != 0.),
        }
    }
    /// The same for the condition of a formula, with what it gives when this is none.
    pub(super) fn truth(&self) -> std::result::Result<bool, Self> {
        self.logical().or_else(|_| self.amount().map(|n| n != 0.))
    }
    pub(super) fn order(&self, other: &Self) -> std::cmp::Ordering {
        fn rank(d: &Data) -> u8 {
            match d {
                Data::Num(_) | Data::Date(_) => 0,
                Data::Text(_) => 1,
                Data::Bool(_) => 2,
                Data::Fault(_) => 3,
                Data::Empty => 4,
            }
        }
        match (self, other) {
            (Self::Bool(x), Self::Bool(y)) => x.cmp(y),
            (Self::Text(x), Self::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
            (Self::Date(x) | Self::Num(x), Self::Date(y) | Self::Num(y)) => {
                if x == y || near(*x, *y) {
                    std::cmp::Ordering::Equal
                } else {
                    x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)
                }
            }
            _ => rank(self).cmp(&rank(other)),
        }
    }
    /// The same where one of them comes first. Excel sorts texts by the rules of a language, so this is only told for
    /// texts whose first difference has the same order in all of them.
    pub(super) fn sorted(&self, other: &Self) -> Result<std::cmp::Ordering> {
        let (Self::Text(x), Self::Text(y)) = (self, other) else {
            return Ok(self.order(other));
        };
        let order = self.order(other);
        if order.is_eq() {
            return Ok(order);
        }
        let differs = x.bytes().zip(y.bytes()).position(|(a, b)| !a.eq_ignore_ascii_case(&b));
        let at = differs.unwrap_or(x.len().min(y.len()));
        let plain = |text: &str| {
            let next = text.as_bytes().get(at);
            text.is_ascii() && next.is_none_or(|b| b.is_ascii_alphanumeric() || *b == b' ')
        };
        if plain(x) && plain(y) {
            Ok(order)
        } else {
            Err(FfError::invalid(
                "It puts texts in an order that depends on the language.",
            ))
        }
    }
    pub(super) fn check(self) -> Result<Self> {
        if self
            .numeric()
            .is_some_and(|n| !n.is_finite() || n.abs() >= 1e308 || (n != 0. && !n.is_normal()))
        {
            return Err(bad());
        }
        if let Self::Text(t) = &self {
            if t.len() > 131068 || t.chars().count() > 32767 {
                return Err(large());
            }
        }
        Ok(self)
    }
    pub(crate) fn raw(kind: &str, raw: &str, late: bool) -> Result<Self> {
        match kind {
            "text" => Self::Text(raw.to_owned()),
            "clear" => Self::Empty,
            "number" => Self::Num(number(raw)?),
            "date" => Self::Date(dates::iso(raw, late)?),
            "boolean" => Self::Bool(match raw.trim().to_ascii_uppercase().as_str() {
                "1" | "TRUE" => true,
                "0" | "FALSE" => false,
                _ => return Err(bad()),
            }),
            "error" => match raw.trim() {
                "#N/A" | "#REF!" | "#NUM!" | "#DIV/0!" | "#NAME?" | "#NULL!" | "#VALUE!" | "#CALC!" => {
                    Self::fault(raw.trim())
                }
                _ => return Err(bad()),
            },
            _ => return Err(bad()),
        }
        .check()
    }
    pub(super) fn fault(error: &str) -> Self {
        Self::Fault(match error {
            "#N/A" => "#N/A",
            "#REF!" => "#REF!",
            "#NUM!" => "#NUM!",
            "#DIV/0!" => "#DIV/0!",
            "#NAME?" => "#NAME?",
            "#NULL!" => "#NULL!",
            "#CALC!" => "#CALC!",
            _ => "#VALUE!",
        })
    }
}

/// Stands for a text that Excel may read as a date, a time or an amount, by the country of the computer. A formula that
/// counts on it has no certain result. This goes along like an error, and is never shown or saved.
pub(super) const UNCLEAR: &str = "?";

/// What a formula gets for a text that is no number here.
pub(super) fn refused(text: &str) -> Data {
    Data::Fault(if perhaps(text) { UNCLEAR } else { "#VALUE!" })
}
/// Whether another program can take a text for a number, a date or a time.
pub(super) fn perhaps(text: &str) -> bool {
    static SHAPES: LazyLock<Option<regex::Regex>> = LazyLock::new(|| {
        let month = "jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec";
        let whole = "uary|ruary|ch|il|e|y|ust|t|tember|ober|ember";
        let money = r"\p{Sc}|kr\.?|chf|z\u{142}|k\u{10d}|[a-z]{0,2}\$|eur|usd|gbp";
        let amount = r"[(+\u{2212}-]?\s*(?:\d[\d.,'\u{a0}\u{202f} ]*|[.,]\d+)(?:e[+-]?\d+)?\s*[%)-]*";
        let day = r"\d{1,4}(?:\s*[-/.]\s*\d{1,2}){1,2}(?:\s*[-/.]\s*\d{4})?\.?";
        let named = format!(
            r"(?:[a-z]+,?\s+)?(?:\d{{1,4}}[\s.,-]*)?(?:{month})(?:{whole})?[\s.,-]*\d{{1,4}}(?:[\s,-]+\d{{1,4}})?"
        );
        let time = r"\d{1,4}(?::\d{1,2}){1,2}(?:[.,]\d+)?(?:\s*[ap]\.?m?\.?)?|\d{1,2}\s*[ap]m?";
        let shapes = format!(
            r"(?i)^(?:[-+(]?\s*(?:{money})\s*{amount}|{amount}\s*(?:{money})?[)-]?|(?:{day}|{named})(?:[t\s]+(?:{time})z?)?|{time}|\d+\s+\d+/\d+)$"
        );
        regex::Regex::new(&shapes).ok()
    });
    let text = text.trim();
    text.len() <= 64
        && text.contains(|c: char| c.is_ascii_digit())
        && SHAPES.as_ref().is_none_or(|shapes| shapes.is_match(text))
}
/// Whether two numbers are the same in the 15 digits that Excel compares, although they are not equal.
pub(super) fn near(x: f64, y: f64) -> bool {
    x != y && (x - y).abs() <= 1e-14 * x.abs().max(y.abs()) && format!("{x:.14e}") == format!("{y:.14e}")
}
/// A number in 15 digits. One that would take more than 20 signs gets a power of ten.
fn shown(n: f64) -> String {
    let text = format!("{n:.14e}");
    let Some((digits, power)) = text.split_once('e') else {
        return text;
    };
    let power: i32 = power.parse().unwrap_or(0);
    let sign = if digits.starts_with('-') { "-" } else { "" };
    let digits: String = digits.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_end_matches('0');
    if digits.is_empty() {
        return "0".into();
    }
    let zeros = usize::try_from(-power - 1).unwrap_or(0);
    if power >= 20 || power < 0 && 2 + zeros + digits.len() > 20 {
        let (first, rest) = digits.split_at(1);
        let point = if rest.is_empty() { "" } else { "." };
        let below = if power < 0 { '-' } else { '+' };
        return format!("{sign}{first}{point}{rest}E{below}{:02}", power.abs());
    }
    if power < 0 {
        return format!("{sign}0.{}{digits}", "0".repeat(zeros));
    }
    let whole = power as usize + 1;
    if digits.len() <= whole {
        return format!("{sign}{digits}{}", "0".repeat(whole - digits.len()));
    }
    format!("{sign}{}.{}", &digits[..whole], &digits[whole..])
}

/// Parse an Excel numeric string (optional sign, digits, optional decimal/exponent,
/// valid thousands commas, optional trailing `%`). Rejects non-finite and NaN/inf text.
pub(super) fn parse_number(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 128 {
        return None;
    }
    let (body, percent) = match s.strip_suffix('%') {
        Some(rest) => (rest.trim_end(), true),
        None => (s, false),
    };
    if body.is_empty() {
        return None;
    }
    let mut cleaned = String::new();
    let target = if body.contains(',') {
        let (sign, rest) = body.strip_prefix(['-', '+']).map_or(("", body), |r| (&body[..1], r));
        let (whole, frac) = rest.split_once('.').unwrap_or((rest, ""));
        if !whole.split(',').enumerate().all(|(i, g)| {
            if i == 0 {
                (1..=3).contains(&g.len()) && g.bytes().all(|b| b.is_ascii_digit())
            } else {
                g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit())
            }
        }) {
            return None;
        }
        cleaned.push_str(sign);
        for g in whole.split(',') {
            cleaned.push_str(g);
        }
        if rest.contains('.') {
            cleaned.push('.');
            cleaned.push_str(frac);
        }
        cleaned.as_str()
    } else {
        body
    };
    let b = target.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let mut digits = 0usize;
    while b.get(i).is_some_and(u8::is_ascii_digit) {
        digits += 1;
        i += 1;
    }
    if b.get(i) == Some(&b'.') {
        i += 1;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            digits += 1;
            i += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let mut exp_digits = 0usize;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            exp_digits += 1;
            i += 1;
        }
        if exp_digits == 0 {
            return None;
        }
    }
    if i != b.len() {
        return None;
    }
    let n = target.parse::<f64>().ok()?;
    let n = if percent { n / 100. } else { n };
    if n.is_finite() && n.abs() < 1e308 && (n == 0. || n.is_normal()) {
        Some(if n == 0. { 0. } else { n })
    } else {
        None
    }
}
#[derive(Clone, Debug)]
pub(super) struct Input {
    pub(super) items: Vec<Data>,
    pub(super) width: usize,
    pub(super) reference: Option<(String, Coord)>,
    pub(super) blanks: usize,
}
impl Input {
    pub(super) fn one(v: Data) -> Self {
        Self {
            items: vec![v],
            width: 1,
            reference: None,
            blanks: 0,
        }
    }
    pub(super) fn grid(items: Vec<Data>, width: usize) -> Result<Self> {
        if width == 0 || items.is_empty() || !items.len().is_multiple_of(width) || items.len() > 1_048_576 {
            return Err(bad());
        }
        Ok(Self {
            items,
            width,
            reference: None,
            blanks: 0,
        })
    }
    pub(super) fn height(&self) -> usize {
        self.items.len() / self.width
    }
    pub(super) fn single(&self) -> Result<&Data> {
        if self.items.len() != 1 || self.blanks != 0 {
            return Err(bad());
        }
        self.items.first().ok_or_else(bad)
    }
    pub(super) fn text(&self) -> Result<String> {
        Ok(self.single()?.words())
    }
    pub(super) fn unclear(&self) -> bool {
        self.items.iter().any(Data::unclear)
    }
    pub(super) fn num(&self) -> Result<f64> {
        self.single()?.number()
    }
    pub(super) fn integer(&self) -> Result<i64> {
        let n = self.num()?;
        if n.fract() != 0. || n.abs() > 2_147_483_647. {
            return Err(bad());
        }
        Ok(n as i64)
    }
}
