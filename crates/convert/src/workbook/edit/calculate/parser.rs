use super::*;

fn binary(lhs: Input, op: &str, rhs: Input) -> Result<Input> {
    let len = lhs.items.len().max(rhs.items.len());
    if (lhs.items.len() > 1 && rhs.items.len() > 1) && (lhs.width != rhs.width || lhs.height() != rhs.height()) {
        return Err(bad());
    }
    let mut items = Vec::with_capacity(len);
    let mut cost = 0usize;
    for i in 0..len {
        let a = &lhs.items[i % lhs.items.len()];
        let b = &rhs.items[i % rhs.items.len()];
        let v = if matches!(a, Data::Fault(_)) {
            a.clone()
        } else if matches!(b, Data::Fault(_)) {
            b.clone()
        } else {
            match op {
                "=" | "<>" | "<" | ">" | "<=" | ">=" => {
                    let texts = matches!((a, b), (Data::Text(_), Data::Text(_)));
                    let cmp = match (a, b) {
                        _ if texts && !matches!(op, "=" | "<>") => a.sorted(b)?,
                        (Data::Empty, Data::Text(t)) => String::new().cmp(t),
                        (Data::Text(t), Data::Empty) => t.cmp(&String::new()),
                        (Data::Empty, v) if v.numeric().is_some() => Data::Num(0.).order(v),
                        (v, Data::Empty) if v.numeric().is_some() => v.order(&Data::Num(0.)),
                        (Data::Empty, Data::Bool(x)) => false.cmp(x),
                        (Data::Bool(x), Data::Empty) => x.cmp(&false),
                        _ => a.order(b),
                    };
                    Data::Bool(match op {
                        "=" => cmp.is_eq(),
                        "<>" => !cmp.is_eq(),
                        "<" => cmp.is_lt(),
                        ">" => cmp.is_gt(),
                        "<=" => cmp.is_le(),
                        _ => cmp.is_ge(),
                    })
                }
                "&" => {
                    let t = a.words() + &b.words();
                    cost += t.len();
                    if cost > SIZE {
                        return Err(large());
                    }
                    text::clean(t)?
                }
                _ => {
                    let action = match op {
                        "+" => Action::Add,
                        "-" => Action::Subtract,
                        "*" => Action::Multiply,
                        "/" => Action::Divide,
                        "^" => Action::Power,
                        _ => return Err(bad()),
                    };
                    match (a.amount(), b.amount()) {
                        (Ok(x), Ok(y)) => match action.apply(&[x, y]) {
                            Ok(n) => Data::Num(n),
                            Err(_) if op == "/" && y == 0. => Data::Fault("#DIV/0!"),
                            Err(_) => Data::Fault("#NUM!"),
                        },
                        (Err(fault), _) | (_, Err(fault)) => fault,
                    }
                }
            }
        };
        items.push(v.check()?);
    }
    Input::grid(items, lhs.width.max(rhs.width))
}

impl Parser<'_, '_, '_> {
    pub(super) fn typed(&mut self, min: u8, depth: usize) -> Result<Input> {
        if depth >= 24 {
            return Err(large());
        }
        let mut value = self.primary(depth)?;
        loop {
            self.trim();
            if self.accept('%') {
                value = self.combine(value, "/", Input::one(Data::Num(100.)))?;
                continue;
            }
            let Some((op, level)) = [
                ("<>", 1),
                ("<=", 1),
                (">=", 1),
                ("=", 1),
                ("<", 1),
                (">", 1),
                ("&", 2),
                ("+", 3),
                ("-", 3),
                ("*", 4),
                ("/", 4),
                ("^", 5),
            ]
            .into_iter()
            .find(|(op, _)| self.src.starts_with(op)) else {
                break;
            };
            if level < min {
                break;
            }
            self.src = &self.src[op.len()..];
            let right = self.typed(level + 1, depth + 1)?;
            let last = depth == 0 && matches!(op, "+" | "-") && self.src.trim().is_empty();
            let large = last.then(|| {
                let of = |v: &Input| v.items.first().and_then(Data::numeric).map_or(0., f64::abs);
                of(&value).max(of(&right))
            });
            value = self.combine(value, op, right)?;
            // Excel gives zero when the last step of a formula leaves only the error of binary numbers.
            if let (Some(large), [Data::Num(n)]) = (large, value.items.as_mut_slice()) {
                if n.abs() <= large * 4. * f64::EPSILON {
                    *n = 0.;
                }
            }
        }
        Ok(value)
    }
    fn primary(&mut self, depth: usize) -> Result<Input> {
        self.trim();
        if self.accept('(') {
            let v = self.typed(0, depth + 1)?;
            if !self.accept(')') {
                return Err(bad());
            }
            return Ok(v);
        }
        if self.accept('-') {
            let value = self.typed(6, depth + 1)?;
            return self.combine(Input::one(Data::Num(0.)), "-", value);
        }
        if self.accept('+') {
            let value = self.typed(6, depth + 1)?;
            return self.combine(Input::one(Data::Num(0.)), "+", value);
        }
        if self.accept('"') {
            let mut s = String::new();
            loop {
                let (t, rest) = self.src.split_once('"').ok_or_else(bad)?;
                s.push_str(t);
                self.src = rest;
                if let Some(after) = self.src.strip_prefix('"') {
                    s.push('"');
                    self.src = after
                } else {
                    break;
                }
            }
            return Ok(Input::one(Data::Text(s)));
        }
        if self.src.starts_with('#') {
            for msg in [
                "#N/A", "#VALUE!", "#REF!", "#NUM!", "#DIV/0!", "#NULL!", "#NAME?", "#CALC!",
            ] {
                if let Some(rest) = self.src.strip_prefix(msg) {
                    self.src = rest;
                    return Ok(Input::one(Data::Fault(msg)));
                }
            }
            return Err(bad());
        }
        if self
            .src
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_digit() || *b == b'.')
        {
            // Whole-row references like 2:2 or 2:5 start with digits followed immediately by ':'.
            let digit_end = self.src.bytes().take_while(u8::is_ascii_digit).count();
            if digit_end > 0 && self.src[digit_end..].trim_ascii_start().starts_with(':') {
                return self.range();
            }
            let mut k = self
                .src
                .bytes()
                .take_while(|b| b.is_ascii_digit() || *b == b'.')
                .count();
            if matches!(self.src.as_bytes().get(k), Some(b'E' | b'e')) {
                k += 1;
                if matches!(self.src.as_bytes().get(k), Some(b'+' | b'-')) {
                    k += 1
                }
                k += self.src[k..].bytes().take_while(u8::is_ascii_digit).count();
            }
            let (literal, tail) = self.src.split_at(k);
            self.src = tail;
            return Ok(Input::one(Data::Num(number(literal)?)));
        }
        let start = self.src;
        let token = self.word().to_ascii_uppercase();
        if self.accept('(') {
            let name = token.strip_prefix("_XLFN.").unwrap_or(&token);
            return self.call(name.strip_prefix("_XLWS.").unwrap_or(name), depth + 1);
        }
        if matches!(token.as_str(), "TRUE" | "FALSE") && !self.src.starts_with('!') {
            return Ok(Input::one(Data::Bool(token == "TRUE")));
        }
        if !self.src.starts_with('!') {
            if let Some(range) = self.page.names.get(&token).cloned() {
                return self.indirect(&range);
            }
        }
        self.src = start;
        self.range()
    }
    fn indirect(&mut self, address: &str) -> Result<Input> {
        if address.len() > 256 || address.contains(['[', ']', '/', '\\', '|', '(', ')']) {
            return Err(bad());
        }
        // A name can also stand for a number, such as a rate.
        if address.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-')) {
            return Ok(Input::one(Data::Num(number(address)?)));
        }
        let mut parser = Parser {
            src: address,
            page: self.page,
        };
        let result = parser.range()?;
        if !parser.src.trim().is_empty() {
            return Err(bad());
        }
        Ok(result)
    }
    fn range(&mut self) -> Result<Input> {
        let start = self.src;
        let (sheet, col) = if self.accept('\'') {
            let (sheet, tail) = self.src.split_once("'!").ok_or_else(bad)?;
            if sheet.is_empty() || sheet.len() > 128 || sheet.contains(['[', ']', '/', ':', '\\', '\'']) {
                return Err(bad());
            }
            self.src = tail;
            (sheet, self.word())
        } else {
            let word = self.word();
            if self.accept('!') {
                if word.is_empty() || word.contains('$') {
                    return Err(bad());
                }
                (word, self.word())
            } else {
                ("", word)
            }
        };
        let clean = col.strip_prefix('$').unwrap_or(col);
        if self.accept(':') && !clean.is_empty() {
            if clean.bytes().all(|b| b.is_ascii_alphabetic()) {
                let end = self.word();
                let index = |c: &str| -> Result<usize> {
                    let s = c.strip_prefix('$').unwrap_or(c);
                    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphabetic()) {
                        return Err(bad());
                    }
                    cell_at(&format!("{s}1")).map(|(_, i)| i + 1).ok_or_else(bad)
                };
                let left = index(col)?;
                let right = index(end)?;
                if right < left {
                    return Err(bad());
                }
                let height = if self.page.local(sheet) {
                    self.page.last_row()
                } else {
                    self.page
                        .other
                        .get(&sheet.to_ascii_lowercase())
                        .ok_or_else(bad)?
                        .last_row
                }
                .clamp(1, 1_048_576);
                let mut result = self.page.region(sheet, (1, left), height, right - left + 1, true)?;
                result.blanks = (1_048_576 - height) * result.width;
                return Ok(result);
            }
            if clean.bytes().all(|b| b.is_ascii_digit()) {
                let end = self.word();
                let row_index = |r: &str| -> Result<usize> {
                    let s = r.strip_prefix('$').unwrap_or(r);
                    if s.is_empty() || s.starts_with('0') || !s.bytes().all(|b| b.is_ascii_digit()) {
                        return Err(bad());
                    }
                    let n = s.parse::<usize>().map_err(|_| bad())?;
                    if !(1..=1_048_576).contains(&n) {
                        return Err(bad());
                    }
                    Ok(n)
                };
                let top = row_index(col)?;
                let bottom = row_index(end)?;
                if bottom < top {
                    return Err(bad());
                }
                let width = self.page.last_col(sheet)?.clamp(1, 16_384);
                let height = bottom - top + 1;
                if height.saturating_mul(width) > 100_000 {
                    return Err(large());
                }
                let mut result = self.page.region(sheet, (top, 1), height, width, true)?;
                result.blanks = (16_384 - width) * height;
                return Ok(result);
            }
        }
        self.src = start;
        let (sheet, at) = self.reference()?;
        let (mut h, mut w) = (1, 1);
        if self.accept(':') {
            let (other, end) = self.reference()?;
            if !other.is_empty() || end.0 < at.0 || end.1 < at.1 {
                return Err(bad());
            }
            h = end.0 - at.0 + 1;
            w = end.1 - at.1 + 1;
        }
        self.page.region(sheet, at, h, w, false)
    }
    /// An operator between two values. With a range an ordinary formula takes only the cell on its own row, which is not
    /// done here.
    fn combine(&mut self, a: Input, op: &str, b: Input) -> Result<Input> {
        if a.items.len() > 1 || b.items.len() > 1 {
            match self.page.ranges {
                Ranges::Whole => {}
                Ranges::Typed => self.page.ranged = true,
                Ranges::No => {
                    return Err(FfError::invalid(
                        "It calculates with whole ranges outside an array formula.",
                    ))
                }
            }
        }
        if a.blanks > 0 || b.blanks > 0 {
            // The empty cells below the data have to give nothing too, as they are not looked at one by one.
            let below = |v: &Input| match v.blanks {
                0 if v.items.len() == 1 => Some(v.clone()),
                0 => None,
                _ => Some(Input::one(Data::Empty)),
            };
            let rest = binary(below(&a).ok_or_else(bad)?, op, below(&b).ok_or_else(bad)?)?;
            if !matches!(rest.items[..], [Data::Num(0.) | Data::Bool(false)]) {
                return Err(large());
            }
        }
        binary(a, op, b)
    }
    /// These functions work with whole ranges also in an ordinary formula.
    fn call(&mut self, name: &str, depth: usize) -> Result<Input> {
        let before = self.page.ranges;
        if matches!(name, "SUMPRODUCT" | "LOOKUP" | "FILTER" | "SORT" | "UNIQUE") {
            self.page.ranges = Ranges::Whole;
        }
        let result = self.called(name, depth);
        self.page.ranges = before;
        result
    }
    fn called(&mut self, name: &str, depth: usize) -> Result<Input> {
        if depth >= 24 {
            return Err(large());
        }
        if matches!(name, "ROW" | "COLUMN") && self.accept(')') {
            let at = self.page.at;
            return Ok(Input::one(Data::Num(if name == "ROW" { at.0 } else { at.1 } as f64)));
        }
        if matches!(
            name,
            "SUMIF"
                | "SUMIFS"
                | "COUNTIF"
                | "COUNTIFS"
                | "AVERAGEIF"
                | "AVERAGEIFS"
                | "MINIFS"
                | "MAXIFS"
                | "INDEX"
                | "MATCH"
                | "VLOOKUP"
                | "HLOOKUP"
                | "LOOKUP"
                | "LARGE"
                | "SMALL"
                | "PERCENTILE"
                | "QUARTILE"
                | "SUMPRODUCT"
                | "CORREL"
                | "ROWS"
                | "COLUMNS"
                | "ROW"
                | "COLUMN"
        ) {
            return self.special(name, depth);
        }
        let mut args = Vec::new();
        if !self.accept(')') {
            loop {
                if args.len() >= 255 {
                    return Err(large());
                }
                self.trim();
                args.push(if self.src.starts_with([',', ')']) {
                    Input::one(Data::Empty)
                } else {
                    self.typed(0, depth)?
                });
                if self.accept(')') {
                    break;
                }
                if !self.accept(',') {
                    return Err(bad());
                }
            }
        }
        if name == "INDIRECT" && (1..=2).contains(&args.len()) {
            if args.len() == 2 && !args[1].single()?.logical()? {
                return Err(bad());
            }
            let target = args[0].text()?;
            return self.indirect(&target);
        }
        if name == "OFFSET" && (3..=5).contains(&args.len()) {
            let base = &args[0];
            let (sheet, at) = base.reference.as_ref().ok_or_else(bad)?;
            let row = at.0.checked_add_signed(args[1].integer()? as isize).ok_or_else(bad)?;
            let col = at.1.checked_add_signed(args[2].integer()? as isize).ok_or_else(bad)?;
            let height = args.get(3).map_or(Ok(base.height() as i64), Input::integer)?;
            let width = args.get(4).map_or(Ok(base.width as i64), Input::integer)?;
            if height < 1 || width < 1 {
                return Err(bad());
            }
            return self
                .page
                .region(sheet, (row, col), height as usize, width as usize, false);
        }
        if name == "SUBTOTAL" && args.len() >= 2 {
            let code = args[0].integer()?;
            for range in &mut args[1..] {
                let (sheet, at) = range.reference.as_ref().ok_or_else(bad)?;
                for (i, v) in range.items.iter_mut().enumerate() {
                    if self
                        .page
                        .exclude(sheet, (at.0 + i / range.width, at.1 + i % range.width), code > 100)?
                    {
                        *v = Data::Empty;
                    }
                }
            }
        }
        functions::call(name, &args, self.page.late)
    }
}
