//! Exact fixed-point reconciliation engine and manual resolution workflow for Data Studio.
use super::dates::{parse_date, parse_date_days, parse_date_to_iso, unresolved_date};
use ff_core::{
    ColumnMapping, CurrencyTotal, DataRow, DataTable, FfError, FieldDiff, MatchStatus, ReconcileEntry,
    ReconcileOptions, ReconcileReport, ReconcileSummary, Result, RowLocation, Warning,
};
use std::collections::{BTreeMap, HashMap};
use std::fmt;

const DECIMAL_SCALE: i128 = 1_000_000;
const DECIMAL_PLACES: usize = 6;

/// Exact fixed-point decimal scaled by `10^6` (up to 6 fractional digits, no float drift).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Decimal(pub i128);

impl Decimal {
    pub const ZERO: Self = Self(0);

    /// Parses a strict decimal string (optional sign, digits, optional `.` and up to 6 fractional digits).
    pub fn parse(input: &str) -> Option<Self> {
        let s = input.trim();
        if s.is_empty() {
            return None;
        }
        let (neg, rest) = if let Some(r) = s.strip_prefix('-') {
            (true, r)
        } else if let Some(r) = s.strip_prefix('+') {
            (false, r)
        } else {
            (false, s)
        };
        if rest.is_empty() {
            return None;
        }
        let (whole_str, frac_str) = match rest.split_once('.') {
            Some((w, f)) => (w, f),
            None => (rest, ""),
        };
        if whole_str.is_empty() && frac_str.is_empty() {
            return None;
        }
        if !whole_str.bytes().all(|b| b.is_ascii_digit()) || !frac_str.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }

        let mut whole: i128 = 0;
        for b in whole_str.bytes() {
            whole = whole.checked_mul(10)?.checked_add(i128::from(b - b'0'))?;
        }
        let mut frac: i128 = 0;
        for (i, b) in frac_str.bytes().enumerate() {
            let d = b - b'0';
            if i < DECIMAL_PLACES {
                frac = frac * 10 + i128::from(d);
            } else if d != 0 {
                // Reject non-zero digits beyond 10^-6 rather than silently truncating precision.
                return None;
            }
        }
        let missing = DECIMAL_PLACES.saturating_sub(frac_str.len());
        for _ in 0..missing {
            frac *= 10;
        }

        let scaled = whole.checked_mul(DECIMAL_SCALE)?.checked_add(frac)?;
        let signed = if neg { scaled.checked_neg()? } else { scaled };
        Some(Self(signed))
    }

    pub fn checked_add(self, rhs: Self) -> Option<Self> {
        self.0.checked_add(rhs.0).map(Self)
    }

    pub fn checked_sub(self, rhs: Self) -> Option<Self> {
        self.0.checked_sub(rhs.0).map(Self)
    }

    pub fn abs_diff(self, rhs: Self) -> Option<Self> {
        let hi = self.0.max(rhs.0);
        let lo = self.0.min(rhs.0);
        hi.checked_sub(lo).map(Self)
    }

    /// Formats with at least `min_frac` decimal places (up to 6, trimming trailing zeros beyond `min_frac`).
    pub fn format_fixed(self, min_frac: usize) -> String {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        let scale = DECIMAL_SCALE as u128;
        let whole = abs / scale;
        let frac = abs % scale;
        let frac_full = format!("{frac:06}");
        let min_len = min_frac.min(DECIMAL_PLACES);
        let mut end = DECIMAL_PLACES;
        while end > min_len && frac_full.as_bytes()[end - 1] == b'0' {
            end -= 1;
        }
        if end == 0 {
            format!("{sign}{whole}")
        } else {
            format!("{sign}{whole}.{}", &frac_full[..end])
        }
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format_fixed(2))
    }
}

/// An amount as a person wrote it: `2,300.00`, `$250`, `250 EUR` or `(40.00)`.
struct Amount {
    value: Decimal,
    /// The ISO code, or a sign that several currencies use.
    currency: Option<&'static str>,
    /// Something besides a plain number had to be understood.
    interpreted: bool,
}

/// Signs, each with its code where it means only one currency.
pub(super) const CURRENCY_SIGNS: [(char, &str); 9] = [
    ('$', "$"),
    ('€', "EUR"),
    ('£', "£"),
    ('¥', "¥"),
    ('₹', "INR"),
    ('৳', "BDT"),
    ('₩', "KRW"),
    ('₽', "RUB"),
    ('₺', "TRY"),
];

/// ISO 4217. Only capitals count, so that a word such as `all` is not taken for money.
const ISO_CODES: &str = "AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BGN BHD BIF BMD BND BOB BRL BSD BTN BWP \
    BYN BZD CAD CDF CHF CLP CNY COP CRC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR FJD FKP GBP GEL GHS GIP GMD GNF \
    GTQ GYD HKD HNL HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES KGS KHR KMF KPW KRW KWD KYD KZT LAK LBP LKR LRD \
    LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK MXN MYR MZN NAD NGN NIO NOK NPR NZD OMR PAB PEN PGK PHP PKR \
    PLN PYG QAR RON RSD RUB RWF SAR SBD SCR SDG SEK SGD SHP SLE SOS SRD SSP STN SVC SYP SZL THB TJS TMT TND TOP TRY \
    TTD TWD TZS UAH UGX USD UYU UZS VED VES VND VUV WST XAF XCD XCG XOF XPF YER ZAR ZMW ZWG";

pub(super) fn iso_code(text: &str) -> Option<&'static str> {
    if text.len() != 3 || !text.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    ISO_CODES.split_whitespace().find(|&code| code == text)
}

/// Takes a code or a sign off either end.
fn split_currency(text: &str) -> Option<(&'static str, &str)> {
    let plain_edge = |b: u8| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'+' | b'-' | b'(' | b')');
    if text.as_bytes().first().is_some_and(|&b| plain_edge(b)) && text.as_bytes().last().is_some_and(|&b| plain_edge(b))
    {
        return None;
    }
    let leading = text.get(..3).and_then(iso_code).map(|code| (code, &text[3..]));
    let trailing = || {
        let at = text.len().checked_sub(3)?;
        Some((iso_code(text.get(at..)?)?, &text[..at]))
    };
    let sign = || {
        CURRENCY_SIGNS.into_iter().find_map(|(sign, name)| {
            let rest = text.strip_prefix(sign).or_else(|| text.strip_suffix(sign))?;
            Some((name, rest))
        })
    };
    leading.or_else(trailing).or_else(sign)
}

/// The currency named by the cell of a currency column.
fn named_currency(cell: &str) -> Option<&'static str> {
    let cell = cell.trim();
    let sign = || {
        CURRENCY_SIGNS
            .into_iter()
            .find(|(sign, _)| cell.chars().eq([*sign]))
            .map(|(_, name)| name)
    };
    iso_code(&cell.to_ascii_uppercase()).or_else(sign)
}

/// The dot is the decimal mark. A comma is read between thousands only where it cannot be a
/// decimal mark: with a dot after it, or more than once. `2,300` and `12,50` are not guessed.
fn read_amount(input: &str) -> Option<Amount> {
    let mut rest = input.trim();
    let (mut currency, mut sign, mut bracketed) = (None, None, false);
    loop {
        if let Some(after) = rest.strip_prefix(['-', '+']) {
            if sign.is_some() {
                return None;
            }
            sign = rest.chars().next();
            rest = after;
        } else if let Some((found, after)) = split_currency(rest).filter(|_| currency.is_none()) {
            currency = Some(found);
            rest = after;
        } else if let Some(inside) = rest
            .strip_prefix('(')
            .and_then(|r| r.strip_suffix(')'))
            .filter(|_| !bracketed)
        {
            bracketed = true;
            rest = inside;
        } else {
            break;
        }
        rest = rest.trim();
    }
    if bracketed && sign.is_some() {
        return None;
    }
    let grouped = rest.contains(',');
    let cleaned;
    let plain = if grouped {
        let (whole, fraction) = rest.split_once('.').map_or((rest, None), |(w, f)| (w, Some(f)));
        let mut groups = whole.split(',');
        let first = groups.next()?;
        let others: Vec<&str> = groups.collect();
        let sound = (1..=3).contains(&first.len()) && !first.starts_with('0') && others.iter().all(|g| g.len() == 3);
        if !sound || fraction.map_or(others.len() < 2, |f| f.contains(',')) {
            return None;
        }
        cleaned = rest.replace(',', "");
        cleaned.as_str()
    } else {
        rest
    };
    let value = Decimal::parse(plain)?;
    let value = if sign == Some('-') || bracketed {
        Decimal(value.0.checked_neg()?)
    } else {
        value
    };
    Some(Amount {
        value,
        currency,
        interpreted: grouped || currency.is_some() || bracketed,
    })
}

fn amount(text: &str) -> Option<Decimal> {
    read_amount(text).map(|a| a.value)
}

/// Says how amounts were read, and which were not read at all.
fn amount_notes(left: &DataTable, right: &DataTable, columns: (usize, usize)) -> Vec<Warning> {
    let (mut unread, mut places, mut example) = (0usize, Vec::new(), None);
    let mut notes = Vec::new();
    for (side, table, column) in [("left", left, columns.0), ("right", right, columns.1)] {
        let (mut dotted, mut three_places) = (false, true);
        for row in &table.rows {
            let written = row.cells.get(column).map_or("", |c| c.trim());
            if written.is_empty() {
                continue;
            }
            if let Some((_, places)) = written.split_once('.') {
                dotted = true;
                three_places &= !written.contains(',') && places.bytes().take_while(u8::is_ascii_digit).count() == 3;
            }
            match read_amount(written) {
                Some(read) if read.interpreted && example.is_none() => example = Some(written),
                Some(_) => {}
                None => {
                    unread += 1;
                    if places.len() < 5 {
                        places.push(format!("{side} row {}", row.source_row));
                    }
                }
            }
        }
        if dotted && three_places {
            notes.push(Warning::new("possible_thousands_separator",format!("All dotted amounts in the {side} table have three decimal places. Check the totals. A dot was read as a decimal mark, not a thousands separator.")));
        }
    }
    if let Some(example) = example {
        notes.push(Warning::new(
            "assumed_number_format",
            format!(
                "Amounts such as {example} were read with a dot for decimals, commas between thousands \
                 and brackets as minus."
            ),
        ));
    }
    if unread > 0 {
        let what = if unread == 1 { "amount is" } else { "amounts are" };
        notes.push(Warning::new(
            "unreadable_amounts",
            format!(
                "{unread} {what} not in the totals ({}). A dot is read as the decimal mark, and a number \
                 such as 2,300 or 12,50 could mean two things, so it is not guessed.",
                places.join(", ")
            ),
        ));
    }
    notes
}

/// Warns when amounts mix currencies, mix labeled and unlabeled rows, or use signs that could
/// mean more than one currency.
fn currency_notes(
    left: &DataTable,
    right: &DataTable,
    columns: (usize, usize),
    options: &ReconcileOptions,
) -> Vec<Warning> {
    let mut written: std::collections::BTreeSet<&'static str> = std::collections::BTreeSet::new();
    let mut unlabeled = 0usize;
    for (table, column) in [(left, columns.0), (right, columns.1)] {
        for row in &table.rows {
            let text = row.cells.get(column).map_or("", |c| c.trim());
            if text.is_empty() {
                continue;
            }
            if let Some(read) = read_amount(text) {
                match read.currency {
                    Some(c) => {
                        written.insert(c);
                    }
                    None => unlabeled += 1,
                }
            }
        }
    }
    if written.is_empty() {
        return Vec::new();
    }
    let mut notes = Vec::new();
    let ambiguous_signs: Vec<&str> = written.iter().copied().filter(|c| iso_code(c).is_none()).collect();
    let default_code = options.default_currency.as_deref().and_then(named_currency);
    let has_currency_col = options.mappings.iter().any(|m| m.is_currency);
    if written.len() > 1 {
        let list: Vec<&str> = written.iter().copied().collect();
        notes.push(Warning::new(
            "mixed_currencies",
            format!(
                "Amounts use more than one currency ({}). Totals are kept separate by currency.",
                list.join(", ")
            ),
        ));
    }
    if !ambiguous_signs.is_empty() && (written.len() > 1 || default_code.is_some()) {
        notes.push(Warning::new(
            "ambiguous_currency",
            format!(
                "Currency sign {} does not say which currency it means, so it is kept separate instead of being assumed to match a currency code.",
                ambiguous_signs.join(", ")
            ),
        ));
    }
    if unlabeled > 0
        && default_code.is_none()
        && !has_currency_col
        && (written.len() > 1 || !options.require_matching_currency)
    {
        let what = if unlabeled == 1 { "amount has" } else { "amounts have" };
        notes.push(Warning::new(
            "unlabeled_currencies",
            format!(
                "{unlabeled} {what} no currency written beside the number. Turn on require matching currency or map a currency column to prevent matching against labeled amounts."
            ),
        ));
    }
    notes
}

/// Says which date cells could not be read under their table's chosen convention.
fn date_notes(left: &DataTable, right: &DataTable, columns: &[(&ColumnMapping, usize, usize)]) -> Vec<Warning> {
    let mut unread = 0usize;
    let mut places = Vec::new();
    for (side, table, is_left) in [("left", left, true), ("right", right, false)] {
        for &(mapping, left_col, right_col) in columns {
            if !mapping.is_date {
                continue;
            }
            let column = if is_left { left_col } else { right_col };
            for row in &table.rows {
                let written = row.cells.get(column).map_or("", |c| c.trim());
                if written.is_empty() || parse_date(written, &table.date_convention).is_some() {
                    continue;
                }
                unread += 1;
                if places.len() < 5 {
                    places.push(format!("{side} row {}: {}", row.source_row, short_date_text(written)));
                }
            }
        }
    }
    if unread == 0 {
        return Vec::new();
    }
    let what = if unread == 1 {
        "date value is"
    } else {
        "date values are"
    };
    vec![Warning::new(
        "unreadable_dates",
        format!(
            "{unread} {what} ambiguous or not valid under the chosen date convention ({}). Choose day-first or month-first for each table. Unread dates need review. Text labels are compared as written.",
            places.join(", ")
        ),
    )]
}

fn short_date_text(text: &str) -> String {
    if text.chars().count() <= 24 {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(21).collect();
    cut.push_str("...");
    cut
}

/// Reconciles two imported tables according to explicit column mappings and normalization rules.
pub fn reconcile(left: &DataTable, right: &DataTable, options: &ReconcileOptions) -> Result<ReconcileReport> {
    compare_tables(left, right, options, None)
}

fn large_report() -> FfError {
    FfError::invalid("this comparison is too large. Remove unneeded columns or split both tables by the same key")
}

/// Check the actual encoded size without allocating a second copy of the message.
pub fn check_message<T: serde::Serialize + ?Sized>(report: &T, limit: usize) -> Result<()> {
    struct Budget(usize);
    impl std::io::Write for Budget {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.checked_sub(bytes.len()).ok_or(std::io::ErrorKind::InvalidData)?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Budget(limit), report).map_err(|_| large_report())
}

/// Bound either a single reply or a complete report held for paging in the worker.
pub fn compare_for_worker(
    left: &DataTable,
    right: &DataTable,
    options: &ReconcileOptions,
    limit: usize,
) -> Result<ReconcileReport> {
    let report = compare_tables(left, right, options, Some(limit))?;
    check_message(&report, limit)?;
    Ok(report)
}

// Count only bytes that must appear in the reply. Do this before allocating even the invalid
// entries: a long heading is repeated in every row, including rows with a blank key.
fn entry_limit(left: &DataTable, right: &DataTable, mut remaining: usize) -> Result<usize> {
    for table in [left, right] {
        // A location takes at least 53 bytes. A map with n fields needs n commas minus one,
        // two braces, and quotes and a colon for each field. row_to_map keeps the first of a name.
        let columns = header_index_map(&table.headers);
        let mut per_row = 54 + table.sheet_name.as_ref().map_or(0, String::len);
        for name in columns.keys() {
            per_row = per_row.saturating_add(name.len() + 6);
        }
        remaining = remaining
            .checked_sub(per_row.saturating_mul(table.rows.len()))
            .ok_or_else(large_report)?;
        for row in &table.rows {
            for &column in columns.values() {
                if let Some(value) = row.cells.get(column) {
                    remaining = remaining.checked_sub(value.len()).ok_or_else(large_report)?;
                }
            }
        }
    }
    // Field names, status, ID and reason take over 200 bytes even without the row data.
    Ok(remaining / 200)
}

fn compare_tables(
    left: &DataTable,
    right: &DataTable,
    options: &ReconcileOptions,
    limit: Option<usize>,
) -> Result<ReconcileReport> {
    if options.mappings.is_empty() {
        return Err(FfError::invalid("at least one column mapping is required"));
    }
    if !options.mappings.iter().any(|m| m.is_key) {
        return Err(FfError::invalid("at least one key column mapping is required"));
    }

    let mapped_cols = mapped_columns(left, right, options)?;
    let amount_tolerance = tolerance(options)?;
    let max_entries = match limit {
        Some(bytes) => entry_limit(left, right, bytes)?,
        None => usize::MAX,
    };

    let key_mappings: Vec<(&ColumnMapping, usize, usize)> =
        mapped_cols.iter().copied().filter(|(m, _, _)| m.is_key).collect();
    let value_mappings: Vec<(&ColumnMapping, usize, usize)> =
        mapped_cols.iter().copied().filter(|(m, _, _)| !m.is_key).collect();
    let amount_col = mapped_cols.iter().copied().find(|(m, _, _)| m.is_amount);
    let currency_col = mapped_cols.iter().copied().find(|(m, _, _)| m.is_currency);

    let mut entries: Vec<ReconcileEntry> = Vec::new();
    let mut groups: HashMap<Vec<String>, usize> = HashMap::new();
    let mut group_rows: Vec<(Vec<usize>, Vec<usize>)> = Vec::new();
    let mut warnings: Vec<Warning> = Vec::new();
    for (side, table, left_side) in [("left", left, true), ("right", right, false)] {
        let mut used = vec![false; table.headers.len()];
        for &(_, li, ri) in &mapped_cols {
            used[if left_side { li } else { ri }] = true;
        }
        let omitted: Vec<_> = table
            .headers
            .iter()
            .zip(used)
            .filter_map(|(name, used)| (!used).then_some(name.as_str()))
            .collect();
        if !omitted.is_empty() {
            warnings.push(Warning::new(
                "uncompared_columns",
                format!("Not compared in the {side} table: {}.", omitted.join(", ")),
            ));
        }
    }
    let invalid = |row: &DataRow, table: &DataTable, left_side: bool| -> Option<String> {
        for &(m, li, ri) in &mapped_cols {
            let idx = if left_side { li } else { ri };
            let text = row.cells.get(idx).map_or("", String::as_str);
            if m.is_key && m.is_date && unresolved_date(text, &table.date_convention) {
                return Some("Date key needs review. Choose the date order or correct the date.".into());
            }
            if row.doubtful.contains(&idx) && table.source_kind == ff_core::DataSourceKind::Xlsx {
                let reason = if row.formulas.get(idx).is_some_and(Option::is_some) && text.is_empty() {
                    "Formula has no stored result"
                } else if text.trim_start_matches(['-', '+']).len() > 15
                    && text.trim_start_matches(['-', '+']).bytes().all(|b| b.is_ascii_digit())
                {
                    "Excel keeps 15 significant digits. Check this number against the original"
                } else {
                    "Spreadsheet cell needs review"
                };
                return Some(format!("{}: {reason}", table.headers[idx]));
            }
        }
        None
    };

    // Classify left rows: blank keys become Invalid immediately and are never paired.
    for (row_index, row) in left.rows.iter().enumerate() {
        let (norm_keys, missing) = extract_keys(row, &key_mappings, true, options, &left.date_convention);
        if let Some(reason) = invalid(row, left, true).or_else(|| missing.then(|| "Missing key value".into())) {
            if group_rows.len() + entries.len() >= max_entries {
                return Err(large_report());
            }
            let vals = row_to_map(&left.headers, row);
            let currency = extract_row_currency(&vals, currency_col.map(|(m, _, _)| m.left.as_str()), options);
            let left_amount = amount_col
                .and_then(|(_, li, _)| row.cells.get(li))
                .and_then(|s| amount(s))
                .map(|d| d.format_fixed(2));
            entries.push(ReconcileEntry {
                id: String::new(),
                status: MatchStatus::Invalid,
                key_values: raw_key_values(row, &key_mappings, true),
                left_rows: vec![row_location("left", row_index, row, &left.sheet_name)],
                right_rows: Vec::new(),
                left_values: vec![vals],
                right_values: Vec::new(),
                diffs: Vec::new(),
                reason,
                currency,
                left_amount,
                right_amount: None,
                decision: None,
            });
            continue;
        }
        let id = find_or_insert_group(&mut groups, &mut group_rows, norm_keys, max_entries - entries.len())?;
        group_rows[id].0.push(row_index);
    }

    // Classify right rows: blank keys become Invalid immediately and are never paired.
    for (row_index, row) in right.rows.iter().enumerate() {
        let (norm_keys, missing) = extract_keys(row, &key_mappings, false, options, &right.date_convention);
        if let Some(reason) = invalid(row, right, false).or_else(|| missing.then(|| "Missing key value".into())) {
            if group_rows.len() + entries.len() >= max_entries {
                return Err(large_report());
            }
            let vals = row_to_map(&right.headers, row);
            let currency = extract_row_currency(&vals, currency_col.map(|(m, _, _)| m.right.as_str()), options);
            let right_amount = amount_col
                .and_then(|(_, _, ri)| row.cells.get(ri))
                .and_then(|s| amount(s))
                .map(|d| d.format_fixed(2));
            entries.push(ReconcileEntry {
                id: String::new(),
                status: MatchStatus::Invalid,
                key_values: raw_key_values(row, &key_mappings, false),
                left_rows: Vec::new(),
                right_rows: vec![row_location("right", row_index, row, &right.sheet_name)],
                left_values: Vec::new(),
                right_values: vec![vals],
                diffs: Vec::new(),
                reason,
                currency,
                left_amount: None,
                right_amount,
                decision: None,
            });
            continue;
        }
        let id = find_or_insert_group(&mut groups, &mut group_rows, norm_keys, max_entries - entries.len())?;
        group_rows[id].1.push(row_index);
    }
    drop(groups);

    // Reconcile grouped non-blank keys: duplicate keys are ALWAYS grouped into Ambiguous before value comparison.
    let mut keyed_entries: Vec<ReconcileEntry> = Vec::with_capacity(group_rows.len() + entries.len());
    for (l_indices, r_indices) in group_rows {
        if l_indices.len() > 1 || r_indices.len() > 1 {
            let mut l_locs = Vec::with_capacity(l_indices.len());
            let mut l_vals = Vec::with_capacity(l_indices.len());
            for &li in &l_indices {
                let row = &left.rows[li];
                l_locs.push(row_location("left", li, row, &left.sheet_name));
                l_vals.push(row_to_map(&left.headers, row));
            }

            let mut r_locs = Vec::with_capacity(r_indices.len());
            let mut r_vals = Vec::with_capacity(r_indices.len());
            for &ri in &r_indices {
                let row = &right.rows[ri];
                r_locs.push(row_location("right", ri, row, &right.sheet_name));
                r_vals.push(row_to_map(&right.headers, row));
            }

            let l_curr_col = currency_col.map(|(m, _, _)| m.left.as_str());
            let r_curr_col = currency_col.map(|(m, _, _)| m.right.as_str());
            let (left_amount, right_amount, group_cur, side_mixed) = if let Some((amt_map, _, _)) = amount_col {
                let (l_amt, l_cur) = summarize_side_amounts(&l_vals, &amt_map.left, l_curr_col, options);
                let (r_amt, r_cur) = summarize_side_amounts(&r_vals, &amt_map.right, r_curr_col, options);
                let combined = l_cur.combine(r_cur, options.require_matching_currency);
                let side_mixed = l_cur == GroupCurrency::Mixed || r_cur == GroupCurrency::Mixed;
                (l_amt, r_amt, combined, side_mixed)
            } else {
                let cur = consistent_row_currency(&l_vals, l_curr_col, &r_vals, r_curr_col, options);
                (None, None, cur, false)
            };
            let currency = if group_cur == GroupCurrency::Empty {
                consistent_row_currency(&l_vals, l_curr_col, &r_vals, r_curr_col, options)
                    .single()
                    .map(str::to_owned)
            } else {
                group_cur.single().map(str::to_owned)
            };
            let reason = if side_mixed {
                format!(
                    "Duplicate key ({} left, {} right); mixed currencies, no single group sum",
                    l_indices.len(),
                    r_indices.len()
                )
            } else if group_cur == GroupCurrency::Mixed {
                format!(
                    "Duplicate key ({} left, {} right); mixed currencies",
                    l_indices.len(),
                    r_indices.len()
                )
            } else {
                format!("Duplicate key ({} left, {} right)", l_indices.len(), r_indices.len())
            };
            let display_keys = l_indices
                .first()
                .map(|&li| raw_key_values(&left.rows[li], &key_mappings, true))
                .or_else(|| {
                    r_indices
                        .first()
                        .map(|&ri| raw_key_values(&right.rows[ri], &key_mappings, false))
                })
                .unwrap_or_default();

            keyed_entries.push(ReconcileEntry {
                id: String::new(),
                status: MatchStatus::Ambiguous,
                key_values: display_keys,
                left_rows: l_locs,
                right_rows: r_locs,
                left_values: l_vals,
                right_values: r_vals,
                diffs: Vec::new(),
                reason,
                currency,
                left_amount,
                right_amount,
                decision: None,
            });
            continue;
        }

        match (l_indices.first().copied(), r_indices.first().copied()) {
            (Some(li), None) => {
                let row = &left.rows[li];
                let vals = row_to_map(&left.headers, row);
                let currency = extract_row_currency(&vals, currency_col.map(|(m, _, _)| m.left.as_str()), options);
                let left_amount = amount_col
                    .and_then(|(_, col_idx, _)| row.cells.get(col_idx))
                    .and_then(|s| amount(s))
                    .map(|d| d.format_fixed(2));
                keyed_entries.push(ReconcileEntry {
                    id: String::new(),
                    status: MatchStatus::LeftOnly,
                    key_values: raw_key_values(row, &key_mappings, true),
                    left_rows: vec![row_location("left", li, row, &left.sheet_name)],
                    right_rows: Vec::new(),
                    left_values: vec![vals],
                    right_values: Vec::new(),
                    diffs: Vec::new(),
                    reason: "Present only on left".into(),
                    currency,
                    left_amount,
                    right_amount: None,
                    decision: None,
                });
            }
            (None, Some(ri)) => {
                let row = &right.rows[ri];
                let vals = row_to_map(&right.headers, row);
                let currency = extract_row_currency(&vals, currency_col.map(|(m, _, _)| m.right.as_str()), options);
                let right_amount = amount_col
                    .and_then(|(_, _, col_idx)| row.cells.get(col_idx))
                    .and_then(|s| amount(s))
                    .map(|d| d.format_fixed(2));
                keyed_entries.push(ReconcileEntry {
                    id: String::new(),
                    status: MatchStatus::RightOnly,
                    key_values: raw_key_values(row, &key_mappings, false),
                    left_rows: Vec::new(),
                    right_rows: vec![row_location("right", ri, row, &right.sheet_name)],
                    left_values: Vec::new(),
                    right_values: vec![vals],
                    diffs: Vec::new(),
                    reason: "Present only on right".into(),
                    currency,
                    left_amount: None,
                    right_amount,
                    decision: None,
                });
            }
            (Some(li), Some(ri)) => {
                let l_row = &left.rows[li];
                let r_row = &right.rows[ri];
                let l_vals = row_to_map(&left.headers, l_row);
                let r_vals = row_to_map(&right.headers, r_row);
                let ctx = CompareCtx {
                    value_mappings: &value_mappings,
                    currency_col,
                    left_date_conv: &left.date_convention,
                    right_date_conv: &right.date_convention,
                    options,
                    amount_tolerance,
                };
                let diffs = compare_pair_rows(l_row, r_row, &ctx);
                let (status, reason) = if diffs.is_empty() {
                    (MatchStatus::Matched, "Matched".into())
                } else {
                    (MatchStatus::Changed, format!("{} field(s) differ", diffs.len()))
                };
                let currency = extract_row_currency(&l_vals, currency_col.map(|(m, _, _)| m.left.as_str()), options)
                    .or_else(|| extract_row_currency(&r_vals, currency_col.map(|(m, _, _)| m.right.as_str()), options));
                let left_amount = amount_col
                    .and_then(|(_, col_idx, _)| l_row.cells.get(col_idx))
                    .and_then(|s| amount(s))
                    .map(|d| d.format_fixed(2));
                let right_amount = amount_col
                    .and_then(|(_, _, col_idx)| r_row.cells.get(col_idx))
                    .and_then(|s| amount(s))
                    .map(|d| d.format_fixed(2));

                keyed_entries.push(ReconcileEntry {
                    id: String::new(),
                    status,
                    key_values: raw_key_values(l_row, &key_mappings, true),
                    left_rows: vec![row_location("left", li, l_row, &left.sheet_name)],
                    right_rows: vec![row_location("right", ri, r_row, &right.sheet_name)],
                    left_values: vec![l_vals],
                    right_values: vec![r_vals],
                    diffs,
                    reason,
                    currency,
                    left_amount,
                    right_amount,
                    decision: None,
                });
            }
            (None, None) => {}
        }
    }

    // Place valid keyed entries first in deterministic source order, followed by invalid blank-key rows.
    keyed_entries.append(&mut entries);
    for (idx, entry) in keyed_entries.iter_mut().enumerate() {
        entry.id = format!("entry-{:06}", idx + 1);
    }

    if keyed_entries.iter().any(|e| e.status == MatchStatus::Ambiguous) {
        warnings.push(Warning::new(
            "ambiguous_keys",
            "Duplicate keys were grouped as ambiguous and require manual review.",
        ));
    }
    if keyed_entries
        .iter()
        .any(|e| e.status == MatchStatus::Invalid && e.reason == "Missing key value")
    {
        warnings.push(Warning::new(
            "missing_keys",
            "Rows with blank key values were marked invalid and not paired.",
        ));
    }

    if let Some(e) = keyed_entries
        .iter()
        .find(|e| e.status == MatchStatus::Invalid && e.reason != "Missing key value")
    {
        warnings.push(Warning::new(
            "unverified_cells",
            format!("Some rows could not be paired. {}", e.reason),
        ));
    }
    if mapped_cols.iter().any(|(m, _, _)| m.is_date) {
        warnings.extend(date_notes(left, right, &mapped_cols));
    }
    if let Some((_, li, ri)) = amount_col {
        warnings.extend(amount_notes(left, right, (li, ri)));
        warnings.extend(currency_notes(left, right, (li, ri), options));
    }

    let summary = compute_summary(left.rows.len(), right.rows.len(), &keyed_entries, options)?;
    let version = if options.version == 0 { 1 } else { options.version };

    Ok(ReconcileReport {
        version,
        left_source: left.source_name.clone(),
        right_source: right.source_name.clone(),
        options: options.clone(),
        summary,
        entries: keyed_entries,
        warnings,
    })
}

fn find_or_insert_group(
    groups: &mut HashMap<Vec<String>, usize>,
    rows: &mut Vec<(Vec<usize>, Vec<usize>)>,
    norm_keys: Vec<String>,
    max_groups: usize,
) -> Result<usize> {
    let id = rows.len();
    let group = *groups.entry(norm_keys).or_insert(id);
    if group == id {
        if id >= max_groups {
            return Err(large_report());
        }
        rows.push((Vec::new(), Vec::new()));
    }
    Ok(group)
}

type Mapped<'a> = (&'a ColumnMapping, usize, usize);

fn mapped_columns<'a>(left: &DataTable, right: &DataTable, options: &'a ReconcileOptions) -> Result<Vec<Mapped<'a>>> {
    let left_idx = header_index_map(&left.headers);
    let right_idx = header_index_map(&right.headers);
    let missing =
        |side: &str, name: &str| FfError::invalid(format!("{side} table is missing required column \"{name}\""));
    options
        .mappings
        .iter()
        .map(|m| {
            let &li = left_idx.get(m.left.as_str()).ok_or_else(|| missing("left", &m.left))?;
            let &ri = right_idx
                .get(m.right.as_str())
                .ok_or_else(|| missing("right", &m.right))?;
            Ok((m, li, ri))
        })
        .collect()
}

fn tolerance(options: &ReconcileOptions) -> Result<Option<Decimal>> {
    match options.amount_tolerance.as_deref() {
        Some(raw) if !raw.trim().is_empty() => Decimal::parse(raw)
            .filter(|d| d.0 >= 0)
            .map(Some)
            .ok_or_else(|| FfError::invalid(format!("invalid amount tolerance \"{raw}\""))),
        _ => Ok(None),
    }
}

/// Two rows of one repeated key that belong together, by their places in the entry.
pub struct RowPair {
    pub left: usize,
    pub right: usize,
    pub diffs: Vec<FieldDiff>,
}

/// Rows compared one against another for all repeated keys together, before the rest are
/// paired in the order they come.
const PAIRING_LIMIT: usize = 2_000_000;

fn rows_at<'a>(table: &'a DataTable, locations: &[RowLocation]) -> Result<Vec<&'a DataRow>> {
    locations
        .iter()
        .map(|l| {
            table
                .rows
                .get(l.row_index)
                .ok_or_else(|| FfError::invalid("a compared row is missing"))
        })
        .collect()
}

/// For every ambiguous entry, by its place in the report: which rows would be paired if a person
/// accepts the group. Equal rows go together first; the others follow in order, with what differs.
pub fn pair_repeated_keys(
    left: &DataTable,
    right: &DataTable,
    report: &ReconcileReport,
) -> Result<Vec<(usize, Vec<RowPair>)>> {
    let options = &report.options;
    let columns = mapped_columns(left, right, options)?;
    let values: Vec<Mapped<'_>> = columns.iter().copied().filter(|(m, _, _)| !m.is_key).collect();
    let ctx = CompareCtx {
        value_mappings: &values,
        currency_col: columns.iter().copied().find(|(m, _, _)| m.is_currency),
        left_date_conv: &left.date_convention,
        right_date_conv: &right.date_convention,
        options,
        amount_tolerance: tolerance(options)?,
    };
    let cell = |row: &DataRow, column: usize| row.cells.get(column).cloned().unwrap_or_default();
    let mut budget = PAIRING_LIMIT;
    let mut groups = Vec::new();
    for (at, entry) in report.entries.iter().enumerate() {
        if entry.status != MatchStatus::Ambiguous {
            continue;
        }
        let ours = rows_at(left, &entry.left_rows)?;
        let theirs = rows_at(right, &entry.right_rows)?;
        let mut partner: Vec<Option<(usize, Vec<FieldDiff>)>> = ours.iter().map(|_| None).collect();
        let mut free = vec![true; theirs.len()];

        // Rows written the same way are found without comparing each with each.
        let mut same: HashMap<Vec<String>, std::collections::VecDeque<usize>> = HashMap::new();
        for (j, row) in theirs.iter().enumerate() {
            let written = values.iter().map(|&(_, _, ri)| cell(row, ri)).collect();
            same.entry(written).or_default().push_back(j);
        }
        for (i, row) in ours.iter().enumerate() {
            let written: Vec<String> = values.iter().map(|&(_, li, _)| cell(row, li)).collect();
            if let Some(queue) = same.get_mut(&written) {
                if let Some(&j) = queue.front() {
                    let diffs = compare_pair_rows(row, theirs[j], &ctx);
                    if diffs.is_empty() {
                        queue.pop_front();
                        free[j] = false;
                        partner[i] = Some((j, diffs));
                    }
                }
            }
        }
        // Then rows that the rules call equal although they are written differently.
        for (i, row) in ours.iter().enumerate() {
            if partner[i].is_some() {
                continue;
            }
            if budget == 0 {
                break;
            }
            for (j, other) in theirs.iter().enumerate() {
                if budget == 0 {
                    break;
                }
                if !free[j] {
                    continue;
                }
                budget -= 1;
                if compare_pair_rows(row, other, &ctx).is_empty() {
                    free[j] = false;
                    partner[i] = Some((j, Vec::new()));
                    break;
                }
            }
        }
        let mut rest = (0..theirs.len()).filter(|&j| free[j]);
        let pairs = partner
            .into_iter()
            .enumerate()
            .filter_map(|(i, found)| {
                let (j, diffs) = match found {
                    Some(found) => found,
                    None => {
                        let j = rest.next()?;
                        (j, compare_pair_rows(ours[i], theirs[j], &ctx))
                    }
                };
                Some(RowPair {
                    left: i,
                    right: j,
                    diffs,
                })
            })
            .collect();
        groups.push((at, pairs));
    }
    Ok(groups)
}

/// Works the amounts and totals out again from the rows, for a report that a person has reviewed.
pub fn settle(report: &mut ReconcileReport) -> Result<()> {
    let amount_mapping = report.options.mappings.iter().find(|m| m.is_amount).cloned();
    let currency_mapping = report.options.mappings.iter().find(|m| m.is_currency).cloned();
    if let Some(mapping) = amount_mapping {
        let l_curr = currency_mapping.as_ref().map(|m| m.left.as_str());
        let r_curr = currency_mapping.as_ref().map(|m| m.right.as_str());
        let options = &report.options;
        for entry in &mut report.entries {
            let (left_amt, left_cur) = summarize_side_amounts(&entry.left_values, &mapping.left, l_curr, options);
            let (right_amt, right_cur) = summarize_side_amounts(&entry.right_values, &mapping.right, r_curr, options);
            // A pair taken out of a repeated key comes without a currency when its group had several.
            let unsettled = entry.status == MatchStatus::Ambiguous || entry.currency.is_none();
            let currency = unsettled.then(|| {
                let combined = left_cur.combine(right_cur, options.require_matching_currency);
                if combined == GroupCurrency::Empty {
                    consistent_row_currency(&entry.left_values, l_curr, &entry.right_values, r_curr, options)
                        .single()
                        .map(str::to_owned)
                } else {
                    combined.single().map(str::to_owned)
                }
            });
            entry.left_amount = left_amt;
            entry.right_amount = right_amt;
            if let Some(curr) = currency {
                entry.currency = curr;
            }
        }
    }
    report.summary = compute_summary(
        report.summary.left_total_rows,
        report.summary.right_total_rows,
        &report.entries,
        &report.options,
    )?;
    Ok(())
}

/// Currency agreement across rows in a side or duplicate-key group, so conflicting currencies
/// are never summed together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GroupCurrency<'a> {
    Empty,
    Unlabeled,
    Single(&'a str),
    SingleWithUnlabeled(&'a str),
    Mixed,
}

impl<'a> GroupCurrency<'a> {
    fn push(self, eff: Option<&'a str>, require_matching: bool) -> Self {
        match (self, eff) {
            (Self::Mixed, _) => Self::Mixed,
            (Self::Empty, None) => Self::Unlabeled,
            (Self::Empty, Some(c)) => Self::Single(c),
            (Self::Unlabeled, None) => Self::Unlabeled,
            (Self::Unlabeled, Some(c)) => {
                if require_matching {
                    Self::Mixed
                } else {
                    Self::SingleWithUnlabeled(c)
                }
            }
            (Self::Single(a), Some(b)) if a == b => Self::Single(a),
            (Self::Single(_), Some(_)) => Self::Mixed,
            (Self::Single(a), None) => {
                if require_matching {
                    Self::Mixed
                } else {
                    Self::SingleWithUnlabeled(a)
                }
            }
            (Self::SingleWithUnlabeled(a), None) => Self::SingleWithUnlabeled(a),
            (Self::SingleWithUnlabeled(a), Some(b)) if a == b => Self::SingleWithUnlabeled(a),
            (Self::SingleWithUnlabeled(_), Some(_)) => Self::Mixed,
        }
    }

    fn combine(self, other: Self, require_matching: bool) -> Self {
        match (self, other) {
            (Self::Empty, x) | (x, Self::Empty) => x,
            (Self::Mixed, _) | (_, Self::Mixed) => Self::Mixed,
            (Self::Unlabeled, Self::Unlabeled) => Self::Unlabeled,
            (Self::Single(a), Self::Single(b)) if a == b => Self::Single(a),
            (Self::Single(a), Self::Unlabeled) | (Self::Unlabeled, Self::Single(a)) => {
                if require_matching {
                    Self::Mixed
                } else {
                    Self::SingleWithUnlabeled(a)
                }
            }
            (Self::SingleWithUnlabeled(a), Self::Unlabeled) | (Self::Unlabeled, Self::SingleWithUnlabeled(a)) => {
                Self::SingleWithUnlabeled(a)
            }
            (Self::SingleWithUnlabeled(a), Self::Single(b))
            | (Self::Single(b), Self::SingleWithUnlabeled(a))
            | (Self::SingleWithUnlabeled(a), Self::SingleWithUnlabeled(b))
                if a == b =>
            {
                Self::SingleWithUnlabeled(a)
            }
            _ => Self::Mixed,
        }
    }

    fn single(self) -> Option<&'a str> {
        match self {
            Self::Single(c) => Some(c),
            _ => None,
        }
    }
}

fn summarize_side_amounts<'a>(
    rows: &'a [BTreeMap<String, String>],
    amount_col: &str,
    currency_col: Option<&str>,
    options: &'a ReconcileOptions,
) -> (Option<String>, GroupCurrency<'a>) {
    let mut sum = Decimal::ZERO;
    let mut any = false;
    let mut overflow = false;
    let mut group_cur = GroupCurrency::Empty;
    for row in rows {
        if let Some(read) = row.get(amount_col).and_then(|s| read_amount(s)) {
            let eff = read.currency.or_else(|| row_currency(row, currency_col, options));
            group_cur = group_cur.push(eff, options.require_matching_currency);
            if group_cur != GroupCurrency::Mixed && !overflow {
                if let Some(next) = sum.checked_add(read.value) {
                    sum = next;
                    any = true;
                } else {
                    overflow = true;
                }
            }
        }
    }
    let total = if any && !overflow && group_cur != GroupCurrency::Mixed {
        Some(sum.format_fixed(2))
    } else {
        None
    };
    (total, group_cur)
}

fn consistent_row_currency<'a>(
    left_vals: &'a [BTreeMap<String, String>],
    left_col: Option<&str>,
    right_vals: &'a [BTreeMap<String, String>],
    right_col: Option<&str>,
    options: &'a ReconcileOptions,
) -> GroupCurrency<'a> {
    let mut cur = GroupCurrency::Empty;
    for row in left_vals {
        if let Some(c) = row_currency(row, left_col, options) {
            cur = cur.push(Some(c), options.require_matching_currency);
        }
    }
    for row in right_vals {
        if let Some(c) = row_currency(row, right_col, options) {
            cur = cur.push(Some(c), options.require_matching_currency);
        }
    }
    cur
}

fn currency_name<'a>(currency: Option<&'static str>, named: Option<&'a str>, separate: bool) -> &'a str {
    match currency {
        // A code is what the row itself says, so it comes before the column or the default.
        Some(code) if iso_code(code).is_some() && separate => code,
        // A sign that means more than one currency (such as $) must not be folded into a named
        // currency code like EUR.
        Some(sign) if iso_code(sign).is_none() => {
            if separate {
                sign
            } else {
                "UNSPECIFIED"
            }
        }
        _ => named.unwrap_or("UNSPECIFIED"),
    }
}

#[derive(Default)]
struct CurrencyAcc {
    left_total: Decimal,
    right_total: Decimal,
    matched_total: Decimal,
    changed_left_total: Decimal,
    changed_right_total: Decimal,
}

fn compute_summary(
    left_total_rows: usize,
    right_total_rows: usize,
    entries: &[ReconcileEntry],
    options: &ReconcileOptions,
) -> Result<ReconcileSummary> {
    let mut summary = ReconcileSummary {
        left_total_rows,
        right_total_rows,
        ..Default::default()
    };

    let amount_mapping = options.mappings.iter().find(|m| m.is_amount);
    let currency_mapping = options.mappings.iter().find(|m| m.is_currency);
    let mut by_currency: BTreeMap<String, CurrencyAcc> = BTreeMap::new();

    // Which currencies are written beside the amounts, and whether every amount has one.
    let mut written = std::collections::HashSet::new();
    let mut all_written = true;
    if let Some(m) = amount_mapping {
        let left = entries
            .iter()
            .flat_map(|e| &e.left_values)
            .filter_map(|v| v.get(&m.left));
        let right = entries
            .iter()
            .flat_map(|e| &e.right_values)
            .filter_map(|v| v.get(&m.right));
        for amount in left.chain(right).filter_map(|s| read_amount(s)) {
            match amount.currency {
                Some(currency) => {
                    written.insert(currency);
                }
                None => all_written = false,
            }
        }
    }
    let several = written.len() > 1;

    for entry in entries {
        summary.left_accounted_rows += entry.left_rows.len();
        summary.right_accounted_rows += entry.right_rows.len();

        match entry.status {
            MatchStatus::Matched => summary.matched += 1,
            MatchStatus::Changed => summary.changed += 1,
            MatchStatus::LeftOnly => summary.left_only += 1,
            MatchStatus::RightOnly => summary.right_only += 1,
            MatchStatus::Ambiguous => {
                summary.ambiguous_groups += 1;
                summary.ambiguous_left_rows += entry.left_rows.len();
                summary.ambiguous_right_rows += entry.right_rows.len();
            }
            MatchStatus::Invalid => {
                summary.invalid_left_rows += entry.left_rows.len();
                summary.invalid_right_rows += entry.right_rows.len();
            }
        }

        if let Some(amt_map) = amount_mapping {
            let mut add = |currency: &str, left: bool, d: Decimal| -> Result<()> {
                let acc = if let Some(acc) = by_currency.get_mut(currency) {
                    acc
                } else {
                    by_currency.entry(currency.to_owned()).or_default()
                };
                if left {
                    acc.left_total = acc
                        .left_total
                        .checked_add(d)
                        .ok_or_else(|| FfError::invalid("amount total overflowed safe precision"))?;
                    if entry.status == MatchStatus::Matched {
                        acc.matched_total = acc
                            .matched_total
                            .checked_add(d)
                            .ok_or_else(|| FfError::invalid("amount total overflowed safe precision"))?;
                    } else if entry.status == MatchStatus::Changed {
                        acc.changed_left_total = acc
                            .changed_left_total
                            .checked_add(d)
                            .ok_or_else(|| FfError::invalid("amount total overflowed safe precision"))?;
                    }
                } else {
                    acc.right_total = acc
                        .right_total
                        .checked_add(d)
                        .ok_or_else(|| FfError::invalid("amount total overflowed safe precision"))?;
                    if entry.status == MatchStatus::Matched && entry.left_values.is_empty() {
                        acc.matched_total = acc
                            .matched_total
                            .checked_add(d)
                            .ok_or_else(|| FfError::invalid("amount total overflowed safe precision"))?;
                    } else if entry.status == MatchStatus::Changed {
                        acc.changed_right_total = acc
                            .changed_right_total
                            .checked_add(d)
                            .ok_or_else(|| FfError::invalid("amount total overflowed safe precision"))?;
                    }
                }
                Ok(())
            };
            for vals in &entry.left_values {
                if let Some(read) = vals.get(&amt_map.left).and_then(|s| read_amount(s)) {
                    let named = row_currency(vals, currency_mapping.map(|m| m.left.as_str()), options);
                    let separate = several || all_written || named.is_some() || options.require_matching_currency;
                    let curr = currency_name(read.currency, named, separate);
                    add(curr, true, read.value)?;
                }
            }
            for vals in &entry.right_values {
                if let Some(read) = vals.get(&amt_map.right).and_then(|s| read_amount(s)) {
                    let named = row_currency(vals, currency_mapping.map(|m| m.right.as_str()), options);
                    let separate = several || all_written || named.is_some() || options.require_matching_currency;
                    let curr = currency_name(read.currency, named, separate);
                    add(curr, false, read.value)?;
                }
            }
        }
    }

    summary.currency_totals = by_currency
        .into_iter()
        .map(|(currency, acc)| {
            let diff = acc
                .right_total
                .checked_sub(acc.left_total)
                .ok_or_else(|| FfError::invalid("amount difference overflowed safe precision"))?;
            Ok(CurrencyTotal {
                currency,
                left_total: acc.left_total.format_fixed(2),
                right_total: acc.right_total.format_fixed(2),
                difference: diff.format_fixed(2),
                matched_total: acc.matched_total.format_fixed(2),
                changed_left_total: acc.changed_left_total.format_fixed(2),
                changed_right_total: acc.changed_right_total.format_fixed(2),
            })
        })
        .collect::<Result<Vec<_>>>()?;

    Ok(summary)
}

// ---- Field comparison and normalization helpers ----

fn header_index_map(headers: &[String]) -> HashMap<&str, usize> {
    let mut map = HashMap::with_capacity(headers.len());
    for (idx, name) in headers.iter().enumerate() {
        map.entry(name.as_str()).or_insert(idx);
    }
    map
}

fn row_location(side: &str, row_index: usize, row: &DataRow, sheet: &Option<String>) -> RowLocation {
    RowLocation {
        side: side.to_owned(),
        row_index,
        source_row: row.source_row,
        sheet: sheet.clone(),
    }
}

fn row_to_map(headers: &[String], row: &DataRow) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for (i, h) in headers.iter().enumerate() {
        let val = row.cells.get(i).cloned().unwrap_or_default();
        // Match header_index_map: if an un-normalized table repeats a header, keep the first column.
        map.entry(h.clone()).or_insert(val);
    }
    map
}

fn normalize_currency_label(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Canonicalize recognized ISO codes and signs so summary buckets match pair comparisons.
    Some(named_currency(trimmed).unwrap_or(trimmed))
}

fn row_currency<'a>(
    vals: &'a BTreeMap<String, String>,
    currency_col: Option<&str>,
    options: &'a ReconcileOptions,
) -> Option<&'a str> {
    if let Some(col) = currency_col {
        if let Some(label) = vals.get(col).map(String::as_str).and_then(normalize_currency_label) {
            return Some(label);
        }
    }
    options.default_currency.as_deref().and_then(normalize_currency_label)
}

fn extract_row_currency(
    vals: &BTreeMap<String, String>,
    currency_col: Option<&str>,
    options: &ReconcileOptions,
) -> Option<String> {
    row_currency(vals, currency_col, options).map(str::to_owned)
}

fn raw_key_values(row: &DataRow, key_mappings: &[(&ColumnMapping, usize, usize)], is_left: bool) -> Vec<String> {
    key_mappings
        .iter()
        .map(|(_, li, ri)| {
            let idx = if is_left { *li } else { *ri };
            row.cells.get(idx).cloned().unwrap_or_default()
        })
        .collect()
}

fn extract_keys(
    row: &DataRow,
    key_mappings: &[(&ColumnMapping, usize, usize)],
    is_left: bool,
    options: &ReconcileOptions,
    date_convention: &str,
) -> (Vec<String>, bool) {
    let mut norm_keys = Vec::with_capacity(key_mappings.len());
    let mut missing = false;
    for &(m, li, ri) in key_mappings {
        let idx = if is_left { li } else { ri };
        let raw = row.cells.get(idx).map(String::as_str).unwrap_or("");
        let norm = if m.is_date {
            // A date key is the calendar day it names, so the same text under two conventions
            // cannot join two different days and two spellings of one day do join.
            parse_date_to_iso(raw, date_convention).unwrap_or_else(|| normalize_text(raw, options))
        } else if m.is_phone && options.normalize_phone {
            normalize_phone(raw, options.default_country_code.as_deref())
        } else {
            normalize_text(raw, options)
        };
        if norm.is_empty() {
            missing = true;
        }
        norm_keys.push(norm);
    }
    (norm_keys, missing)
}

struct CompareCtx<'a> {
    value_mappings: &'a [(&'a ColumnMapping, usize, usize)],
    currency_col: Option<(&'a ColumnMapping, usize, usize)>,
    left_date_conv: &'a str,
    right_date_conv: &'a str,
    options: &'a ReconcileOptions,
    amount_tolerance: Option<Decimal>,
}

fn compare_pair_rows(left_row: &DataRow, right_row: &DataRow, ctx: &CompareCtx<'_>) -> Vec<FieldDiff> {
    let options = ctx.options;
    let amount_tolerance = ctx.amount_tolerance;
    let mut diffs = Vec::new();
    let currency_matches = match ctx.currency_col {
        Some((_, li, ri)) => text_eq(
            left_row.cells.get(li).map(String::as_str).unwrap_or(""),
            right_row.cells.get(ri).map(String::as_str).unwrap_or(""),
            options,
        ),
        None => true,
    };

    for &(m, li, ri) in ctx.value_mappings {
        let l_raw = left_row.cells.get(li).map(String::as_str).unwrap_or("");
        let r_raw = right_row.cells.get(ri).map(String::as_str).unwrap_or("");

        if m.is_amount {
            let l_str = if options.trim { l_raw.trim() } else { l_raw };
            let r_str = if options.trim { r_raw.trim() } else { r_raw };
            if l_str.is_empty() && r_str.is_empty() {
                continue;
            }
            let read = |s: &str| read_amount(s).filter(|_| options.trim || s == s.trim());
            let column = ctx.currency_col.map(|(_, li, ri)| {
                let cell = |row: &DataRow, i: usize| row.cells.get(i).and_then(|c| named_currency(c));
                (cell(left_row, li), cell(right_row, ri))
            });
            let default_currency = options.default_currency.as_deref().and_then(named_currency);
            let left_fallback = column.and_then(|c| c.0).or(default_currency);
            let right_fallback = column.and_then(|c| c.1).or(default_currency);
            match (read(l_str), read(r_str)) {
                (Some(l), Some(r)) => {
                    let (ld, rd) = (l.value, r.value);
                    // USD 250 and EUR 250 are different sums of money. A currency column or the
                    // default currency speaks for a side that has no currency beside its amount.
                    let left_eff = l.currency.or(left_fallback);
                    let right_eff = r.currency.or(right_fallback);
                    let pair = (l.currency.or(r.currency.and(left_fallback)))
                        .zip(r.currency.or(l.currency.and(right_fallback)));
                    let differing = pair.filter(|(a, b)| a != b);
                    let one_sided_currency =
                        options.require_matching_currency && (left_eff.is_some() != right_eff.is_some());
                    if ld == rd && differing.is_none() && !one_sided_currency {
                        continue;
                    }
                    let within_tol = differing.is_none()
                        && !one_sided_currency
                        && (!options.require_matching_currency || currency_matches)
                        && amount_tolerance
                            .zip(ld.abs_diff(rd))
                            .is_some_and(|(tol, diff)| diff <= tol);
                    if within_tol {
                        continue;
                    }
                    let delta = rd
                        .checked_sub(ld)
                        .filter(|_| differing.is_none() && !one_sided_currency);
                    let delta = delta.map(|d| d.format_fixed(2));
                    let reason = if let Some((a, b)) = differing {
                        match (iso_code(a), iso_code(b)) {
                            (None, Some(code)) => {
                                format!("{a} does not say which currency, so it is not taken as {code}")
                            }
                            (Some(code), None) => {
                                format!("{b} does not say which currency, so it is not taken as {code}")
                            }
                            _ => "Currencies differ".into(),
                        }
                    } else if one_sided_currency {
                        match (left_eff, right_eff) {
                            (Some(c), None) => format!("Left says {c}, right does not say which currency"),
                            (None, Some(c)) => format!("Right says {c}, left does not say which currency"),
                            _ => "Currencies differ".into(),
                        }
                    } else if options.require_matching_currency && !currency_matches {
                        "Amount differs across mismatched currencies".into()
                    } else if amount_tolerance.is_some() {
                        "Amount exceeds tolerance".into()
                    } else {
                        "Amount differs".into()
                    };
                    diffs.push(FieldDiff {
                        left_column: m.left.clone(),
                        right_column: m.right.clone(),
                        left_value: l_raw.to_owned(),
                        right_value: r_raw.to_owned(),
                        reason,
                        delta,
                    });
                }
                _ => {
                    if !text_eq(l_raw, r_raw, options) {
                        diffs.push(FieldDiff {
                            left_column: m.left.clone(),
                            right_column: m.right.clone(),
                            left_value: l_raw.to_owned(),
                            right_value: r_raw.to_owned(),
                            reason: "Amount differs".into(),
                            delta: None,
                        });
                    }
                }
            }
            continue;
        }

        if m.is_date {
            let l_str = if options.trim { l_raw.trim() } else { l_raw };
            let r_str = if options.trim { r_raw.trim() } else { r_raw };
            match (
                parse_date_days(l_str, ctx.left_date_conv),
                parse_date_days(r_str, ctx.right_date_conv),
            ) {
                (Some(ld), Some(rd)) => {
                    let diff_days = rd - ld;
                    let abs_days = diff_days.unsigned_abs();
                    if abs_days == 0 {
                        continue;
                    }
                    if options.date_window_days.is_some_and(|w| abs_days <= u64::from(w)) {
                        continue;
                    }
                    diffs.push(FieldDiff {
                        left_column: m.left.clone(),
                        right_column: m.right.clone(),
                        left_value: l_raw.to_owned(),
                        right_value: r_raw.to_owned(),
                        reason: if options.date_window_days.is_some() {
                            "Date outside window".into()
                        } else {
                            "Date differs".into()
                        },
                        delta: Some(format!("{diff_days}d")),
                    });
                }
                (None, None) => {
                    let unresolved =
                        unresolved_date(l_raw, ctx.left_date_conv) || unresolved_date(r_raw, ctx.right_date_conv);
                    if unresolved || !text_eq(l_raw, r_raw, options) {
                        diffs.push(FieldDiff {
                            left_column: m.left.clone(),
                            right_column: m.right.clone(),
                            left_value: l_raw.to_owned(),
                            right_value: r_raw.to_owned(),
                            reason: if unresolved {
                                "Date order or value needs review".into()
                            } else {
                                "Date differs".into()
                            },
                            delta: None,
                        });
                    }
                }
                _ => {
                    diffs.push(FieldDiff {
                        left_column: m.left.clone(),
                        right_column: m.right.clone(),
                        left_value: l_raw.to_owned(),
                        right_value: r_raw.to_owned(),
                        reason: "Date differs".into(),
                        delta: None,
                    });
                }
            }
            continue;
        }

        if m.is_phone {
            let differs = if options.normalize_phone {
                normalize_phone(l_raw, options.default_country_code.as_deref())
                    != normalize_phone(r_raw, options.default_country_code.as_deref())
            } else {
                !text_eq(l_raw, r_raw, options)
            };
            if differs {
                diffs.push(FieldDiff {
                    left_column: m.left.clone(),
                    right_column: m.right.clone(),
                    left_value: l_raw.to_owned(),
                    right_value: r_raw.to_owned(),
                    reason: "Phone differs".into(),
                    delta: None,
                });
            }
            continue;
        }

        if !text_eq(l_raw, r_raw, options) {
            diffs.push(FieldDiff {
                left_column: m.left.clone(),
                right_column: m.right.clone(),
                left_value: l_raw.to_owned(),
                right_value: r_raw.to_owned(),
                reason: if m.is_currency {
                    "Currency differs".into()
                } else {
                    "Value differs".into()
                },
                delta: None,
            });
        }
    }

    diffs
}

fn text_eq(a: &str, b: &str, options: &ReconcileOptions) -> bool {
    let a = if options.trim { a.trim() } else { a };
    let b = if options.trim { b.trim() } else { b };
    if a == b {
        return true;
    }
    options.ignore_case && a.to_lowercase() == b.to_lowercase()
}

fn normalize_text(s: &str, options: &ReconcileOptions) -> String {
    let base = if options.trim { s.trim() } else { s };
    if options.ignore_case {
        base.to_lowercase()
    } else {
        base.to_owned()
    }
}

fn normalize_phone(raw: &str, default_cc: Option<&str>) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let has_plus = trimmed.starts_with('+');
    let digits: String = trimmed.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return String::new();
    }
    if has_plus {
        return format!("+{digits}");
    }
    if let Some(rest) = digits.strip_prefix("00") {
        if !rest.is_empty() {
            return format!("+{rest}");
        }
    }
    if let Some(cc) = default_cc {
        let cc_digits: String = cc.chars().filter(char::is_ascii_digit).collect();
        if !cc_digits.is_empty() {
            let local = digits.strip_prefix('0').unwrap_or(&digits);
            return format!("+{cc_digits}{local}");
        }
    }
    digits
}

#[cfg(test)]
mod tests;
