//! Bounded arithmetic for user-entered calculated columns.
use super::store::{Store, MAX_COLUMNS, MAX_ROWS};
use ff_core::{FfError, Result};

const MAX_STEPS: usize = 128;
const MAX_DEPTH: usize = 24;
const MAX_BYTES: usize = 1024;

/// A calculated column supplied by the user. Source cells provide numeric values only.
/// The program is compiled once, with bounded stack use and no recursive evaluation.
#[derive(Clone, Debug)]
pub struct Formula {
    program: Vec<Step>,
    // Validated Excel tokens split at each current-row placeholder.
    parts: Vec<String>,
    columns: Vec<usize>,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Cell(usize),
    Constant(f64),
    Apply(Action, usize),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Action {
    Negate,
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Abs,
    Sqrt,
    Int,
    Sign,
    Mod,
    Round,
    RoundUp,
    RoundDown,
    Ln,
    Log,
    Exp,
    Sum,
    Average,
    Product,
    Count,
    Min,
    Max,
}

pub(super) fn function(name: &str, count: usize) -> Result<Action> {
    use Action::*;
    let (action, least, most) = match name {
        "ABS" => (Abs, 1, 1),
        "INT" => (Int, 1, 1),
        "SQRT" => (Sqrt, 1, 1),
        "SIGN" => (Sign, 1, 1),
        "MOD" => (Mod, 2, 2),
        "POWER" => (Power, 2, 2),
        "ROUND" => (Round, 2, 2),
        "ROUNDUP" => (RoundUp, 2, 2),
        "ROUNDDOWN" => (RoundDown, 2, 2),
        "LN" => (Ln, 1, 1),
        "LOG" => (Log, 1, 2),
        "EXP" => (Exp, 1, 1),
        "SUM" => (Sum, 1, MAX_STEPS),
        "PRODUCT" => (Product, 1, MAX_STEPS),
        "AVERAGE" => (Average, 1, MAX_STEPS),
        "COUNT" => (Count, 1, MAX_STEPS),
        "MIN" => (Min, 1, MAX_STEPS),
        "MAX" => (Max, 1, MAX_STEPS),
        _ => return Err(FfError::invalid("This function isn’t available in calculated columns.")),
    };
    if !(least..=most).contains(&count) {
        return Err(FfError::invalid(format!("Check the number of arguments for {name}.")));
    }
    Ok(action)
}

pub(super) fn fits_excel(n: f64) -> bool {
    n == 0. || (n.is_normal() && n.abs() < 1e308)
}

/// Use the same decimal rules for calculated inputs and Excel output. Do not silently
/// round identifiers, remove leading zeros, or guess a locale for currency and commas.
pub fn number(text: &str) -> Result<f64> {
    let bad = || FfError::invalid("Use a decimal number with up to 15 significant digits.");
    if text.len() > 128 {
        return Err(bad());
    }
    let plain = text.trim_ascii();
    let value = plain.parse::<f64>().map_err(|_| bad())?;
    if !fits_excel(value) {
        return Err(bad());
    }
    let unsigned = plain.strip_prefix(['+', '-']).unwrap_or(plain);
    let decimal = unsigned.split(['e', 'E']).next().unwrap_or_default();
    if decimal.starts_with('0') && decimal.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
        return Err(bad());
    }
    let digits = decimal
        .bytes()
        .filter(|&b| b != b'.')
        .skip_while(|&b| b == b'0')
        .count();
    if digits > 15 || (value == 0. && digits > 0) {
        return Err(bad());
    }
    Ok(value)
}

fn rounded(action: Action, n: f64, digits: f64) -> f64 {
    if n == 0. {
        return 0.;
    }
    // Excel leaves out the decimals of this number too. No number has more places than this.
    let digits = digits.trunc().clamp(-308., 308.);
    let scale = 10f64.powi((digits as i32).abs());
    let mut shifted = if digits >= 0. { n * scale } else { n / scale };
    // At this magnitude the original number has no fractional digit to remove.
    if shifted.abs() >= 1e15 {
        return n;
    }
    // Compensate for a binary product landing just below a decimal tie (1.005 * 100).
    let exact = match action {
        Action::Round => (shifted * 2.).round() / 2.,
        _ => shifted.round(),
    };
    if (exact - shifted).abs() <= shifted.abs() * 2. * f64::EPSILON {
        shifted = exact;
    }
    let whole = match action {
        Action::RoundUp => shifted.abs().ceil().copysign(shifted),
        Action::RoundDown => shifted.trunc(),
        _ => shifted.round(),
    };
    if digits >= 0. {
        whole / scale
    } else {
        whole * scale
    }
}

impl Action {
    pub(super) fn apply(self, args: &[f64]) -> std::result::Result<f64, &'static str> {
        use Action::*;
        let a = args[0];
        let b = args.get(1).copied().unwrap_or(10.);
        let result = match self {
            Negate => -a,
            Add => a + b,
            Subtract => a - b,
            Multiply => a * b,
            Divide | Mod if b == 0. => return Err("Cannot divide by zero."),
            Divide => a / b,
            Mod => {
                let r = a % b;
                if r != 0. && r.is_sign_negative() != b.is_sign_negative() {
                    r + b
                } else {
                    r
                }
            }
            Power if a == 0. && b == 0. => return Err("Zero to the power of zero is undefined."),
            Power => a.powf(b),
            Round | RoundUp | RoundDown => rounded(self, a, b),
            Int => a.floor(),
            Abs => a.abs(),
            Sqrt if a < 0. => return Err("The square root needs a nonnegative number."),
            Sqrt => a.sqrt(),
            Sign if a == 0. => 0.,
            Sign => a.signum(),
            Exp => a.exp(),
            Log | Ln if a <= 0. => return Err("A logarithm needs a positive number."),
            Log if b <= 0. || b == 1. => return Err("Use a positive logarithm base other than 1."),
            Log if b == 10. => a.log10(),
            Log if b == 2. => a.log2(),
            Log => a.log(b),
            Ln => a.ln(),
            Sum => args.iter().sum(),
            Average => args.iter().sum::<f64>() / args.len() as f64,
            Count => args.len() as f64,
            Min => args.iter().copied().fold(a, f64::min),
            Max => args.iter().copied().fold(a, f64::max),
            Product => args.iter().product(),
        };
        if !fits_excel(result) {
            return Err("The result is outside the supported numeric range.");
        }
        Ok(result)
    }
}

impl Formula {
    pub fn compile(text: &str, first_data_row: usize, columns: usize) -> Result<Self> {
        compile(text, first_data_row, columns)
    }

    /// Unique source columns, in the order they occur, starting at zero.
    pub fn references(&self) -> impl Iterator<Item = usize> + '_ {
        self.columns.iter().copied()
    }

    /// Evaluate an existing source row by its zero-based index. Never parse a formula
    /// from a file, or use localized, rounded, or otherwise formatted display values.
    pub fn value(&self, store: &Store, row: usize) -> Result<f64> {
        if row <= store.heading() || row >= store.rows() {
            return Err(FfError::invalid("Choose a data row in the table."));
        }
        let mut stack = [0f64; MAX_STEPS];
        let mut top = 0;
        for step in &self.program {
            let value = match *step {
                Step::Cell(col) => store
                    .exact(row, col)
                    .map_or_else(|| number(store.raw(row, col)), Ok)
                    .map_err(|_| {
                        let address = format!("{}{}", crate::ooxml::column(col), store.source_row(row));
                        FfError::invalid(format!(
                            "{address} needs a decimal number with up to 15 significant digits."
                        ))
                    })?,
                Step::Constant(n) => n,
                Step::Apply(action, count) => {
                    let end = top;
                    top -= count;
                    action
                        .apply(&stack[top..end])
                        .map_err(|why| FfError::invalid(format!("Check row {}. {why}", store.source_row(row))))?
                }
            };
            stack[top] = value;
            top += 1;
        }
        Ok(stack[0])
    }

    /// One-based destination row after any filtering or sorting. OOXML omits '='.
    pub fn excel(&self, row: usize) -> String {
        self.parts.join(&row.to_string())
    }
}

/// first_data_row is the one-based row used when writing the expression.
/// All cell references must point to it, so sorting never changes their meaning.
pub fn compile(text: &str, first_data_row: usize, columns: usize) -> Result<Formula> {
    if !(1..=MAX_COLUMNS).contains(&columns) || !(1..=MAX_ROWS).contains(&first_data_row) {
        return Err(FfError::invalid("Choose a data row and the source columns."));
    }
    if text.len() > MAX_BYTES {
        return Err(complex());
    }
    let normalized = text.trim().replace('−', "-").to_ascii_uppercase();
    let mut parser = Parser {
        input: normalized.strip_prefix('=').unwrap_or(&normalized),
        first_data_row,
        columns,
        current: String::new(),
        formula: Formula {
            program: vec![],
            parts: vec![],
            columns: vec![],
        },
    };
    parser.expression(0, 0)?;
    if parser.next().is_some() {
        return Err(syntax());
    }
    parser.formula.parts.push(parser.current);
    Ok(parser.formula)
}

struct Parser<'a> {
    input: &'a str,
    first_data_row: usize,
    columns: usize,
    current: String,
    formula: Formula,
}

fn complex() -> FfError {
    FfError::invalid("This formula is too long or deeply nested. Try a shorter calculation.")
}
fn syntax() -> FfError {
    FfError::invalid("Check the formula. Use numbers, cell addresses in this row, arithmetic and parentheses.")
}

impl<'a> Parser<'a> {
    fn push(&mut self, step: Step) -> Result<()> {
        if self.formula.program.len() >= MAX_STEPS {
            return Err(complex());
        }
        self.formula.program.push(step);
        Ok(())
    }
    fn next(&mut self) -> Option<u8> {
        self.input = self.input.trim_ascii_start();
        self.input.as_bytes().first().copied()
    }
    fn take(&mut self, length: usize) -> &'a str {
        let (token, rest) = self.input.split_at(length);
        self.current.push_str(token);
        self.input = rest;
        token
    }
    fn accept(&mut self, byte: u8) -> bool {
        if self.next() != Some(byte) {
            return false;
        }
        self.take(1);
        true
    }
    fn expression(&mut self, level: u8, depth: usize) -> Result<()> {
        if depth >= MAX_DEPTH {
            return Err(complex());
        }
        // Remember the start of this operand, even if a cell reference splits
        // it across multiple row placeholders.
        let first = self.formula.parts.len();
        let start = self.current.len();
        match self.next().ok_or_else(syntax)? {
            b'+' | b'-' => {
                let negative = self.take(1) == "-";
                self.expression(4, depth + 1)?;
                if negative {
                    self.push(Step::Apply(Action::Negate, 1))?;
                }
            }
            b'(' => {
                self.take(1);
                self.expression(0, depth + 1)?;
                if !self.accept(b')') {
                    return Err(syntax());
                }
            }
            b'0'..=b'9' | b'.' => self.literal()?,
            b'A'..=b'Z' | b'$' => self.term(depth)?,
            _ => return Err(syntax()),
        }
        // Excel exponentiation, like its other binary operators, associates to the left.
        while let Some(op) = self.next() {
            let (action, precedence) = match op {
                b'+' => (Action::Add, 1),
                b'-' => (Action::Subtract, 1),
                b'*' => (Action::Multiply, 2),
                b'/' => (Action::Divide, 2),
                b'^' => (Action::Power, 3),
                _ => break,
            };
            if precedence < level {
                break;
            }
            if op == b'^' {
                // Express precedence explicitly when another spreadsheet opens the file.
                // For example, -A2^2^3 becomes POWER(POWER(-A2,2),3).
                self.formula
                    .parts
                    .get_mut(first)
                    .unwrap_or(&mut self.current)
                    .insert_str(start, "POWER(");
                self.input = &self.input[1..];
                self.current.push(',');
                self.expression(precedence + 1, depth + 1)?;
                self.current.push(')');
            } else {
                self.take(1);
                self.expression(precedence + 1, depth + 1)?;
            }
            self.push(Step::Apply(action, 2))?;
        }
        Ok(())
    }
    fn literal(&mut self) -> Result<()> {
        let raw = self.input.as_bytes();
        let mut length = raw.iter().take_while(|&&b| b.is_ascii_digit() || b == b'.').count();
        if raw.get(length) == Some(&b'E') {
            length += 1;
            if matches!(raw.get(length), Some(b'+' | b'-')) {
                length += 1;
            }
            length += raw[length..].iter().take_while(|b| b.is_ascii_digit()).count();
        }
        let value = number(self.take(length))?;
        self.push(Step::Constant(value))
    }
    fn term(&mut self, depth: usize) -> Result<()> {
        let fixed = self.accept(b'$');
        let letters = self.input.bytes().take_while(u8::is_ascii_uppercase).count();
        if letters == 0 {
            return Err(syntax());
        }
        let name = self.take(letters);
        if !fixed && self.input.trim_ascii_start().starts_with('(') {
            self.accept(b'(');
            let mut count = 0;
            loop {
                self.expression(0, depth + 1)?;
                count += 1;
                if self.accept(b')') {
                    break;
                }
                if !self.accept(b',') {
                    return Err(syntax());
                }
            }
            return self.push(Step::Apply(function(name, count)?, count));
        }
        if letters > 3 {
            return Err(syntax());
        }
        let column = name
            .bytes()
            .fold(0usize, |index, b| index * 26 + usize::from(b - b'A' + 1));
        if column > self.columns {
            return Err(FfError::invalid(format!("Column {name} is outside the source table.")));
        }
        let length = self.input.bytes().take_while(u8::is_ascii_digit).count();
        let (row, rest) = self.input.split_at(length);
        if row.starts_with('0') || row.parse::<usize>().ok() != Some(self.first_data_row) {
            return Err(FfError::invalid(format!(
                "Use row {} throughout the formula. Fixed rows aren’t available.",
                self.first_data_row
            )));
        }
        self.input = rest;
        self.formula.parts.push(std::mem::take(&mut self.current));
        if !self.formula.columns.contains(&(column - 1)) {
            self.formula.columns.push(column - 1);
        }
        self.push(Step::Cell(column - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample() -> Store {
        let bytes = b"id,b,c,d,e,quantity,price\n1,0,9,7,5,3,7.435\n2,1,7,10,2,2,3.55\n3,2,6,9,3,4,=12+7\n4,3,3,4,1,,5";
        Store::open(Cursor::new(bytes), "items.csv", "", &Default::default()).unwrap()
    }

    #[test]
    fn one_program_serves_the_entire_column_and_rebases_filtered_rows() {
        let store = sample();
        let formula = Formula::compile(" = round( $f2 * G2, 2 ) ", 2, store.columns()).unwrap();
        assert_eq!(formula.references().collect::<Vec<_>>(), [5, 6]);
        assert_eq!(formula.value(&store, 1).unwrap(), 22.31);
        assert_eq!(formula.value(&store, 2).unwrap(), 7.1);
        assert_eq!(formula.excel(2), "ROUND($F2*G2,2)");
        assert_eq!(formula.excel(1_000_001), "ROUND($F1000001*G1000001,2)");
        assert_eq!(compile("AA15+$XFD15", 15, 16384).unwrap().excel(3), "AA3+$XFD3");
    }

    #[test]
    fn powers_keep_explicit_grouping_when_reopened() {
        let store = sample();
        for (text, expected, excel) in [
            ("-F2^2", 9., "POWER(-F12,2)"),
            ("-(F2^2)", -9., "-(POWER(F12,2))"),
            ("2^-F2", 0.125, "POWER(2,-F12)"),
            ("-F2^2^3", 729., "POWER(POWER(-F12,2),3)"),
            ("$F2^2+F2^(-1)", 9. + 1. / 3., "POWER($F12,2)+POWER(F12,(-1))"),
            ("2*F2^(A2+1)", 18., "2*POWER(F12,(A12+1))"),
            ("ABS(F2^-2)*C2", 1., "ABS(POWER(F12,-2))*C12"),
            ("2^(F2^2)", 512., "POWER(2,(POWER(F12,2)))"),
            ("INT(LOG(1000))", 3., "INT(LOG(1000))"),
        ] {
            let code = compile(text, 2, 7).unwrap();
            assert_eq!(code.excel(12), excel);
            let restored = compile(excel, 12, 7).unwrap();
            assert!((code.value(&store, 1).unwrap() - expected).abs() < 1e-12, "{text}");
            assert_eq!(code.value(&store, 1).unwrap(), restored.value(&store, 1).unwrap());
            assert_eq!(
                code.references().collect::<Vec<_>>(),
                restored.references().collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn accepts_only_the_current_row_in_existing_columns() {
        for expression in [
            "A1",
            "A0",
            "G3",
            "A$2",
            "$A$2",
            "H2",
            "A2:B3",
            "XFE2",
            "A00002",
            "A2 B2",
            "A 2",
            "A2.4",
            "2x",
            "A-2",
            "=+",
            "()",
            "*B2",
            "=1+2)",
            "==3",
            "$1",
            "D2!D2",
            "[Book]A2",
            "=WEBSERVICE(A2)",
            "HYPERLINK(A2)",
            "SUM(A2,,C2)",
            "AVERAGE()",
            "ABS(1,2)",
            "ROUND(A2)",
            "EXP(1,2)",
            "7;8",
            "A2#",
            "A2\0",
            "foo|bar",
            "3e",
            "1.2.3",
            "",
            "🧮",
            "NaN",
            "-inf",
            "1e9999",
            "1e-500",
            "4%2",
            "10000000000000001",
        ] {
            assert!(compile(expression, 2, 7).is_err(), "{expression}");
        }
        assert!(compile("A1", 0, 7).is_err());
        assert!(compile("1", 1, 0).is_err());
        for expression in [
            "-".repeat(1_000) + "1",
            "(".repeat(120) + "1" + &")".repeat(120),
            "1+".repeat(200) + "1",
            " ".repeat(1 << 15) + "1",
        ] {
            assert!(compile(&expression, 2, 7).is_err());
        }
    }

    #[test]
    fn diagnostic_names_the_source_cell_and_does_not_repeat_its_content() {
        let store = sample();
        let formula = compile("ROUND(F2*G2,2)", 2, 7).unwrap();
        let err = formula.value(&store, 3).unwrap_err().to_string();
        assert!(err.contains("G4") && !err.contains("12+7"));
        assert!(formula.value(&store, 4).unwrap_err().to_string().contains("F5"));
        assert!(formula.value(&store, 0).is_err());
        assert!(formula.value(&store, usize::MAX).is_err());
        for expression in ["3/B2", "SQRT(-1)", "MOD(3,0)", "EXP(1000)", "1e300*1e40", "LN(0)"] {
            let err = compile(expression, 2, 7)
                .unwrap()
                .value(&store, 1)
                .unwrap_err()
                .to_string();
            assert!(err.contains("row 2"), "{expression}: {err}");
        }
        let decimals = compile("ROUND(10.26,1.9)", 2, 7).unwrap();
        assert_eq!(decimals.value(&store, 1).unwrap(), 10.3);
    }

    #[test]
    fn numeric_source_rules_are_shared_with_excel_export() {
        for input in [
            "",
            " ",
            "+",
            "001",
            "001.1",
            "1 000",
            "1,23",
            "10%",
            "NaN",
            "INF",
            "-1e999",
            "1e-3000",
            "7.0.0",
            "0x0",
            "=3",
            "$300",
            "1234567890123456",
            "-0001",
        ] {
            assert!(number(input).is_err(), "{input}");
        }
        for (input, x) in [
            ("-0.05", -0.05),
            (" .5 ", 0.5),
            ("+2.1e3", 2100.),
            ("0", 0.),
            ("999999999999999", 999999999999999.),
        ] {
            assert_eq!(number(input).unwrap(), x);
        }
    }

    #[test]
    fn precedence_rounding_and_common_math() {
        let store = sample();
        for (expression, x) in [
            ("1+2*3", 7.),
            ("-(A2+2)*(D2-1)", -18.),
            ("A2−2", -1.),
            ("ROUND(-1.005,2)", -1.01),
            ("ROUND(145,-1)", 150.),
            ("ROUNDUP(-1.01,1)", -1.1),
            ("ROUNDDOWN(-1.99,1)", -1.9),
            ("INT(-1.2)", -2.),
            ("SQRT(C2)+ABS(-4)", 7.),
            ("MOD(-9,4)", 3.),
            ("MOD(9,-4)", -3.),
            ("SIGN(-B2)", 0.),
            ("POWER(3,2)", 9.),
            ("2^3^2", 64.),
            ("2^(-2)", 0.25),
            ("AVERAGE(A2,C2)", 5.),
            ("SUM(A2,C2,3)", 13.),
            ("PRODUCT(A2,C2,F2)", 27.),
            ("MIN(A2,MAX(C2,F2))", 1.),
            ("COUNT(A2,B2)", 2.),
            ("LN(EXP(1))", 1.),
            ("LOG(100)", 2.),
            ("LOG(8,2)", 3.),
            ("1e2+0.5", 100.5),
        ] {
            let formula = compile(expression, 2, 7).unwrap();
            assert!((formula.value(&store, 1).unwrap() - x).abs() < 1e-12, "{expression}");
            assert_eq!(compile(&formula.excel(7), 7, 7).unwrap().excel(2), formula.excel(2));
        }
    }
}
