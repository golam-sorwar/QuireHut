use super::*;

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
    pub(super) fn logical(&self) -> Result<bool> {
        match self {
            Self::Text(t) if t.eq_ignore_ascii_case("TRUE") => Ok(true),
            Self::Text(t) if t.eq_ignore_ascii_case("FALSE") => Ok(false),
            _ => Ok(self.number()? != 0.),
        }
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
                x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)
            }
            _ => rank(self).cmp(&rank(other)),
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
        Ok(self.single()?.label())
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
