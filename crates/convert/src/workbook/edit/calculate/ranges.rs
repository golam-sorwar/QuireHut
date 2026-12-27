//! Numeric functions over bounded rectangles. Reject ambiguous input instead of
//! guessing how Excel would coerce missing cells or text.
use super::*;

struct Rect<'s> {
    sheet: &'s str,
    start: Coord,
    height: usize,
    width: usize,
}
impl Rect<'_> {
    fn len(&self) -> usize {
        self.height * self.width
    }
    fn value(&self, page: &mut Page, i: usize) -> Result<Option<f64>> {
        if i >= self.len() {
            return Err(bad());
        }
        page.cell(
            self.sheet,
            (self.start.0 + i / self.width, self.start.1 + i % self.width),
        )
    }
    fn numbers(&self, page: &mut Page) -> Result<Vec<f64>> {
        (0..self.len()).map(|i| self.value(page, i)?.ok_or_else(bad)).collect()
    }
    fn same(&self, other: &Self) -> Result<()> {
        if (self.height, self.width) != (other.height, other.width) {
            return Err(bad());
        }
        Ok(())
    }
}
fn compare(left: f64, op: &str, right: f64) -> bool {
    match op {
        "<=" => left <= right,
        ">=" => left >= right,
        "<>" => left != right,
        ">" => left > right,
        "<" => left < right,
        _ => left == right,
    }
}
fn operator(s: &str) -> &'static str {
    ["<=", ">=", "<>", "<", ">", "="]
        .into_iter()
        .find(|p| s.starts_with(p))
        .unwrap_or("")
}
fn position(n: f64, count: usize) -> Result<usize> {
    if n.fract() != 0. || n < 1. || n > count as f64 {
        return Err(bad());
    }
    Ok(n as usize - 1)
}
impl<'s> Parser<'s, '_, '_> {
    fn require(&mut self, c: char) -> Result<()> {
        if self.accept(c) {
            Ok(())
        } else {
            Err(bad())
        }
    }
    fn rectangle(&mut self) -> Result<Rect<'s>> {
        let (sheet, start) = self.reference()?;
        let (mut width, mut height) = (1, 1);
        if self.accept(':') {
            let (last, (r, c)) = self.reference()?;
            if !last.is_empty() || r < start.0 || c < start.1 {
                return Err(bad());
            }
            width = c - start.1 + 1;
            height = r - start.0 + 1;
        }
        if height.saturating_mul(width) > 100000
            || (!sheet.is_empty()
                && !sheet.eq_ignore_ascii_case(self.page.name)
                && !self.page.other.contains_key(&sheet.to_ascii_lowercase()))
        {
            return Err(bad());
        }
        Ok(Rect {
            sheet,
            start,
            height,
            width,
        })
    }
    fn predicate(&mut self, depth: usize) -> Result<bool> {
        let left = self.expr(0, depth)?;
        self.trim();
        let op = operator(self.src);
        if op.is_empty() {
            return Ok(left != 0.);
        }
        self.src = &self.src[op.len()..];
        Ok(compare(left, op, self.expr(0, depth)?))
    }
    fn criterion(&mut self, depth: usize) -> Result<(&'static str, f64)> {
        if self.accept('"') {
            let (s, rest) = self.src.split_once('"').ok_or_else(bad)?;
            self.src = rest;
            let op = operator(s);
            Ok((op, number(&s[op.len()..])?))
        } else {
            Ok(("=", self.expr(0, depth)?))
        }
    }
    fn conditional(&mut self, name: &str, depth: usize) -> Result<f64> {
        let many = name.ends_with("IFS");
        let count = name.starts_with("COUNT");
        let base = self.rectangle()?;
        let mut matched = vec![true; base.len()];
        let mut first = true;
        loop {
            let cells = if first && (!many || count) {
                &base
            } else {
                self.require(',')?;
                &self.rectangle()?
            };
            base.same(cells)?;
            self.require(',')?;
            let (op, target) = self.criterion(depth)?;
            for (i, m) in matched.iter_mut().enumerate() {
                *m &= compare(cells.value(self.page, i)?.ok_or_else(bad)?, op, target);
            }
            first = false;
            self.trim();
            if !many || !self.src.starts_with(',') {
                break;
            }
        }
        let source = if !many && !count && self.accept(',') {
            self.rectangle()?
        } else {
            self.require(')')?;
            return self.reduce(name, &base, &matched);
        };
        base.same(&source)?;
        self.require(')')?;
        self.reduce(name, &source, &matched)
    }
    fn reduce(&mut self, name: &str, source: &Rect<'_>, matched: &[bool]) -> Result<f64> {
        let count = matched.iter().filter(|x| **x).count();
        if name.starts_with("COUNT") {
            return Ok(count as f64);
        }
        let mut v = vec![];
        for (i, yes) in matched.iter().enumerate() {
            if *yes {
                v.push(source.value(self.page, i)?.ok_or_else(bad)?)
            }
        }
        match name {
            "AVERAGEIF" | "AVERAGEIFS" if count == 0 => Err(bad()),
            "AVERAGEIF" | "AVERAGEIFS" => Ok(v.iter().sum::<f64>() / count as f64),
            "MINIFS" => Ok(v.into_iter().reduce(f64::min).unwrap_or(0.)),
            "MAXIFS" => Ok(v.into_iter().reduce(f64::max).unwrap_or(0.)),
            _ => Ok(v.iter().sum()),
        }
    }
    pub(super) fn special(&mut self, name: &str, depth: usize) -> Result<f64> {
        let result = match name {
            "IF" => {
                let test = self.predicate(depth)?;
                self.require(',')?;
                let yes = self.expr(0, depth)?;
                self.require(',')?;
                let no = self.expr(0, depth)?;
                if test {
                    yes
                } else {
                    no
                }
            }
            "SUMIF" | "SUMIFS" | "COUNTIF" | "COUNTIFS" | "AVERAGEIF" | "AVERAGEIFS" | "MINIFS" | "MAXIFS" => {
                return self.conditional(name, depth)
            }
            "MATCH" | "VLOOKUP" | "HLOOKUP" => {
                let target = self.expr(0, depth)?;
                self.require(',')?;
                let range = self.rectangle()?;
                self.require(',')?;
                let horizontal = name == "HLOOKUP" || (name == "MATCH" && range.height == 1);
                let idx = if name == "MATCH" {
                    if range.height > 1 && range.width > 1 {
                        return Err(bad());
                    }
                    0
                } else {
                    let n = position(
                        self.expr(0, depth)?,
                        if horizontal { range.height } else { range.width },
                    )?;
                    self.require(',')?;
                    n
                };
                if self.expr(0, depth)? != 0. {
                    return Err(bad());
                }
                let mut value = None;
                for i in 0..if horizontal { range.width } else { range.height } {
                    let offset = if horizontal { i } else { i * range.width };
                    if range.value(self.page, offset)?.ok_or_else(bad)? == target {
                        value = Some(if name == "MATCH" {
                            (i + 1) as f64
                        } else {
                            range
                                .value(self.page, offset + if horizontal { idx * range.width } else { idx })?
                                .ok_or_else(bad)?
                        });
                        break;
                    }
                }
                value.ok_or_else(bad)?
            }
            _ => {
                let range = self.rectangle()?;
                match name {
                    "ROWS" => range.height as f64,
                    "COLUMNS" => range.width as f64,
                    "ROW" | "COLUMN" if range.len() == 1 => {
                        if name == "ROW" {
                            range.start.0 as f64
                        } else {
                            range.start.1 as f64
                        }
                    }
                    "INDEX" => {
                        self.require(',')?;
                        let row = position(self.expr(0, depth)?, range.height)?;
                        let col = if self.accept(',') {
                            position(self.expr(0, depth)?, range.width)?
                        } else if range.width == 1 {
                            0
                        } else {
                            return Err(bad());
                        };
                        range.value(self.page, row * range.width + col)?.ok_or_else(bad)?
                    }
                    "SUMPRODUCT" | "CORREL" => {
                        self.require(',')?;
                        let other = self.rectangle()?;
                        range.same(&other)?;
                        let a = range.numbers(self.page)?;
                        let b = other.numbers(self.page)?;
                        if name == "SUMPRODUCT" {
                            a.iter().zip(b).map(|(x, y)| x * y).sum()
                        } else {
                            let x = a.iter().sum::<f64>() / a.len() as f64;
                            let y = b.iter().sum::<f64>() / b.len() as f64;
                            let (mut xy, mut xx, mut yy) = (0., 0., 0.);
                            for (i, j) in a.iter().zip(b) {
                                xy += (i - x) * (j - y);
                                xx += (i - x).powi(2);
                                yy += (j - y).powi(2)
                            }
                            xy / (xx.sqrt() * yy.sqrt())
                        }
                    }
                    "LARGE" | "SMALL" | "PERCENTILE" | "QUARTILE" => {
                        self.require(',')?;
                        let p = self.expr(0, depth)?;
                        let values = range.numbers(self.page)?;
                        statistics::sample(name, &values, p)?
                    }
                    _ => return Err(bad()),
                }
            }
        };
        self.require(')')?;
        Ok(result)
    }
}
