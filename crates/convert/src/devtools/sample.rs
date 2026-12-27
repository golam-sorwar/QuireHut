//! Local sample records. Validate the entire definition before producing the first row.
use super::codegen::{to_sql_inserts, SqlDialect};
use crate::data;
use ff_core::{
    DataCellType, DataImportOptions, DataRow, DataSourceKind, DataTable, FfError, Result, SampleDefinition,
    SampleField,
    SampleKind::{self, *},
    SampleTable,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

pub const SHAPE_BYTES: usize = 2 << 20;
const MAX_ROWS: usize = 100_000;
const MAX_CELLS: usize = 5_000_000;
const MAX_RAW: usize = 128 << 20;
const FIRST: &[&str] = &[
    "Aster", "Briar", "Clover", "Dune", "Ember", "Fern", "Grove", "Hazel", "Iris", "Jade", "Kite", "Lark",
];
const LAST: &[&str] = &[
    "Amberwood",
    "Bluefen",
    "Cloudstone",
    "Dapplehill",
    "Eastpond",
    "Frostbay",
    "Glenstar",
    "Hearthwick",
    "Inkdale",
    "Jadevale",
    "Kindlebrook",
    "Leafmoor",
];
const UNIX_EPOCH: i64 = 2_440_588;
const LAST_DAY: i64 = 2_932_896;

fn checked_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 128 && !name.chars().any(char::is_control)
}

fn typed(name: String, kind: SampleKind) -> SampleField {
    SampleField {
        name,
        kind,
        min: None,
        max: None,
        empty: 0,
        unique: false,
        reference: None,
        choices: Vec::new(),
    }
}

/// Keep top-level names and types, never literals, example rows, observed bounds or choices.
pub fn shape(text: &str, format: &str) -> Result<SampleDefinition> {
    read_shape(text, format, true)
}

/// Treat every row as data. A text-only first row can look exactly like headings.
pub fn unheaded_csv_shape(text: &str) -> Result<SampleDefinition> {
    read_shape(text, "csv", false)
}

fn read_shape(text: &str, format: &str, headings: bool) -> Result<SampleDefinition> {
    if text.len() > SHAPE_BYTES {
        return Err(FfError::invalid("Choose a sample up to 2 MB."));
    }
    let text = text.trim_start_matches('\u{feff}');
    let fields = match format {
        "json" => {
            let value = data::sources::json_records(text)
                .map_err(|_| FfError::invalid("Choose valid JSON with distinct field names."))?;
            let items = match &value {
                Value::Array(values) => values.as_slice(),
                _ => std::slice::from_ref(&value),
            };
            let mut types = BTreeMap::new();
            for item in items {
                for (name, v) in item
                    .as_object()
                    .ok_or_else(|| FfError::invalid("Use one JSON object or a list of objects."))?
                {
                    let entry = types.entry(name).or_insert(None);
                    let kind = match v {
                        Value::Bool(_) => Boolean,
                        Value::Number(n) if n.is_i64() || n.is_u64() => Integer,
                        Value::Number(_) => Decimal,
                        Value::Null => continue,
                        _ => Text,
                    };
                    *entry = Some(match (&*entry, kind) {
                        (None, k) => k,
                        (Some(old), k) if old == &k => k,
                        (Some(Integer), Decimal) | (Some(Decimal), Integer) => Decimal,
                        _ => Text,
                    });
                }
            }
            types
                .into_iter()
                .map(|(name, kind)| typed(name.clone(), kind.unwrap_or(Text)))
                .collect::<Vec<_>>()
        }
        "csv" => {
            // Bound ragged samples before the shared importer pads columns to the widest row.
            if text
                .replace("\r\n", "\n")
                .split_terminator(['\n', '\r'])
                .take(2501)
                .count()
                > 2500
            {
                return Err(FfError::invalid("Choose a CSV sample with up to 2,500 lines."));
            }
            let options = DataImportOptions {
                has_header: headings,
                header_row: headings.then_some(0),
                ..Default::default()
            };
            let table = data::import_bytes(text.as_bytes(), "sample.csv", &options)
                .map_err(|_| FfError::invalid("Choose a CSV sample with column headings."))?;
            if !table.warnings.is_empty() || table.rows.is_empty() {
                return Err(FfError::invalid("Use distinct CSV headings and complete rows."));
            }
            // Catch common cases where the first record was mistaken for a header.
            // Never quote the row in a warning or send its values back to the page.
            if headings
                && table.headers.iter().any(|name| {
                    name.contains('@')
                        || name.contains("://")
                        || (name.chars().any(|c| c.is_ascii_digit()) && !name.chars().any(char::is_alphabetic))
                })
            {
                return Err(FfError::invalid(
                    "The first row looks like data. Try again without using CSV headings.",
                ));
            }
            table
                .columns
                .into_iter()
                .map(|column| {
                    typed(
                        column.name,
                        match column.inferred {
                            DataCellType::Number => Integer,
                            DataCellType::Decimal => Decimal,
                            DataCellType::Date => Date,
                            DataCellType::Boolean => Boolean,
                            _ if column.has_leading_zeros => Code,
                            _ => Text,
                        },
                    )
                })
                .collect()
        }
        _ => return Err(FfError::invalid("Choose a JSON or CSV sample.")),
    };
    if fields.is_empty() || fields.len() > 256 || fields.iter().any(|f| !checked_name(&f.name)) {
        return Err(FfError::invalid("Choose a sample with 1 to 256 named fields."));
    }
    Ok(SampleDefinition {
        seed: 1,
        tables: vec![SampleTable {
            name: "records".into(),
            rows: 10,
            fields,
        }],
    })
}

struct Column {
    low: i64,
    high: i64,
    link: Option<(usize, usize)>,
    after: Option<usize>,
    weights: Vec<u64>,
    seed: u64,
}

fn bounds(field: &SampleField, count: usize) -> Result<(i64, i64)> {
    let (from, to, scale) = match field.kind {
        Sequence => (1, (count.max(1)) as i64, 1),
        Integer => (0, 999, 1),
        Code => (0, 999999, 1),
        Decimal | Price => (0, 99999, 100),
        Date => (18262, 21914, 1),
        After => (1, 30, 1),
        _ if field.min.is_some() || field.max.is_some() => {
            return Err(FfError::invalid("Set bounds only for numbers, codes and dates."))
        }
        _ => return Ok((0, 0)),
    };
    let exact = |n: f64| -> Result<i64> {
        let scaled = n * scale as f64;
        if !scaled.is_finite() || scaled.abs() > 1e14 || (scaled.round() - scaled).abs() > 1e-6 {
            return Err(FfError::invalid(
                "Use whole bounds, or at most two decimal places for a decimal or price.",
            ));
        }
        Ok(scaled.round() as i64)
    };
    let low = field.min.map(exact).transpose()?.unwrap_or(from);
    let high = field.max.map(exact).transpose()?.unwrap_or_else(|| match field.kind {
        Sequence => low + to - 1,
        Code => to,
        _ => to.max(low),
    });
    let bad = match field.kind {
        Code => low < 0 || high > 999999,
        Date => low < -719162 || high > LAST_DAY,
        After => low < 1,
        Price => low < 0,
        _ => false,
    };
    if low > high || bad {
        return Err(FfError::invalid("Check the smallest and largest values. Codes need six digits at most and dates after another need a positive gap."));
    }
    Ok((low, high))
}

fn column(def: &SampleDefinition, t: usize, i: usize, previous: &[Column]) -> Result<Column> {
    let table = &def.tables[t];
    let field = &table.fields[i];
    if field.empty > 100 {
        return Err(FfError::invalid("Choose an empty share from 0 to 100 percent."));
    }
    let seed = mix((def.seed as u64) << 32 | (t as u64) << 16 | i as u64);
    let needed = (table.rows * (100 - field.empty as usize) + (seed % 100) as usize) / 100;
    let (low, high) = bounds(field, needed)?;
    let mut col = Column {
        low,
        high,
        link: None,
        after: None,
        weights: vec![],
        seed,
    };
    let reference = field.reference.as_deref().unwrap_or_default();
    let capacity = match field.kind {
        Sequence | Integer | Decimal | Price | Code | Date => (high - low + 1) as u64,
        FirstName => FIRST.len() as u64,
        LastName => LAST.len() as u64,
        Boolean => 2,
        Choice => {
            let mut seen = HashSet::new();
            let mut weight = 0;
            for c in &field.choices {
                if c.weight == 0
                    || c.value.is_empty()
                    || c.value.len() > 4096
                    || c.value.contains('\0')
                    || !seen.insert(&c.value)
                {
                    return Err(FfError::invalid("Use distinct, nonempty choices with positive shares."));
                }
                weight += c.weight as u64;
                col.weights.push(weight);
            }
            if weight == 0 {
                return Err(FfError::invalid("Add at least one choice."));
            }
            col.weights.len() as u64
        }
        Link => {
            let (name, key) = reference.split_once('.').unwrap_or((reference, "id"));
            let target = def
                .tables
                .iter()
                .position(|v| v.name == name)
                .filter(|x| *x != t)
                .ok_or_else(|| FfError::invalid("Choose a different table to link to."))?;
            let fields = &def.tables[target].fields;
            let index = fields
                .iter()
                .position(|f| f.name == key && f.empty == 0 && (f.unique || matches!(f.kind, Sequence | Uuid)))
                .ok_or_else(|| FfError::invalid("Link to a unique field without empty values."))?;
            col.link = Some((target, index));
            def.tables[target].rows as u64
        }
        After => {
            let date = table.fields[..i]
                .iter()
                .position(|f| f.name == reference && f.kind == Date && f.empty == 0 && (!field.unique || f.unique))
                .ok_or_else(|| {
                    FfError::invalid(
                        "Choose an earlier, populated date field. For unique dates, make that field unique too.",
                    )
                })?;
            if previous[date].high + high > LAST_DAY {
                return Err(FfError::invalid("Use dates no later than year 9999."));
            }
            col.after = Some(date);
            u64::MAX
        }
        _ => u64::MAX,
    };
    if (field.unique || field.kind == Sequence) && needed as u64 > capacity {
        return Err(FfError::invalid(
            "There are too few different values. Widen the range or choose fewer rows.",
        ));
    }
    Ok(col)
}

fn plan(def: &SampleDefinition) -> Result<(Vec<Vec<Column>>, Vec<usize>)> {
    if def.tables.is_empty() || def.tables.len() > 64 {
        return Err(FfError::invalid("Use 1 to 64 sample tables."));
    }
    let mut names = HashSet::new();
    let (mut rows, mut cells) = (0, 0);
    for table in &def.tables {
        if !checked_name(&table.name) || table.name.contains('.') || !names.insert(&table.name) {
            return Err(FfError::invalid("Name each table differently and leave out periods."));
        }
        let mut fields = HashSet::new();
        if table.fields.is_empty()
            || table.fields.len() > 256
            || table
                .fields
                .iter()
                .any(|f| !checked_name(&f.name) || !fields.insert(&f.name))
        {
            return Err(FfError::invalid("Give each table 1 to 256 distinct field names."));
        }
        if table.rows == 0 || table.rows > MAX_ROWS - rows || table.rows * table.fields.len() > MAX_CELLS - cells {
            return Err(FfError::invalid(
                "Use at least one row per table and up to 100,000 rows and 5 million cells in total.",
            ));
        }
        rows += table.rows;
        cells += table.rows * table.fields.len();
    }
    let mut plans = vec![];
    for (t, table) in def.tables.iter().enumerate() {
        let mut columns = vec![];
        for i in 0..table.fields.len() {
            columns.push(column(def, t, i, &columns)?);
        }
        plans.push(columns);
    }
    // A linked table may appear later in the definition. Generate its keys first.
    let mut order = vec![];
    let mut done = vec![false; plans.len()];
    while order.len() < plans.len() {
        let next = plans
            .iter()
            .enumerate()
            .position(|(t, cols)| !done[t] && cols.iter().all(|c| c.link.is_none_or(|(target, _)| done[target])))
            .ok_or_else(|| FfError::invalid("Remove the circular link between tables."))?;
        done[next] = true;
        order.push(next);
    }
    Ok((plans, order))
}

// SplitMix64 for repeatable test values, independent of platform and system time.
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

type Rows = Vec<Vec<Value>>;

fn cell(field: &SampleField, col: &Column, row: usize, tables: &[Rows], day: &mut [i64], index: usize) -> Value {
    // Stratify the empty share and count only populated rows for uniqueness.
    let share = 100 - field.empty as usize;
    let offset = (col.seed % 100) as usize;
    let preceding = (row * share + offset) / 100;
    if ((row + 1) * share + offset) / 100 == preceding {
        return Value::Null;
    }
    let n = preceding as u64;
    let random = mix(col.seed.wrapping_add(n));
    let draw = |size: u64| {
        if field.unique {
            (col.seed % size + n) % size
        } else {
            random % size
        }
    };
    let number = || col.low + draw((col.high - col.low + 1) as u64) as i64;
    let id = || draw(1_000_000) + 1;
    match field.kind {
        Sequence => Value::from(col.low + n as i64),
        Uuid => {
            let mut bytes = [0; 16];
            bytes[..8].copy_from_slice(&random.to_be_bytes());
            bytes[8..].copy_from_slice(&mix(random).to_be_bytes());
            bytes[6] = bytes[6] & 0x0f | 0x40;
            bytes[8] = bytes[8] & 0x3f | 0x80;
            // Keep the ordinal intact even where the version and variant mask random bits.
            bytes[13..].copy_from_slice(&n.to_be_bytes()[5..]);
            Value::from(uuid::Uuid::from_bytes(bytes).to_string())
        }
        Code => Value::from(format!("{:06}", number())),
        FirstName => Value::from(FIRST[draw(FIRST.len() as u64) as usize]),
        LastName => Value::from(LAST[draw(LAST.len() as u64) as usize]),
        Company => Value::from(format!("Example Workshop {}", id())),
        Email => Value::from(format!("sample{}@example.test", id())),
        Phone => Value::from(format!("+1 000 {:03} {:04}", id() / 10000, id() % 10000)),
        Address => Value::from(format!("{} Sample Street, Example Town", id())),
        Text => Value::from(format!("Sample text {}", id())),
        Integer => Value::from(number()),
        Decimal | Price => Value::from(number() as f64 / 100.0),
        Date | After => {
            let days = if let Some(source) = col.after {
                day[source] + if field.unique { col.low } else { number() }
            } else {
                number()
            };
            day[index] = days;
            // The plan bounds direct dates and the largest possible offset to years 1–9999.
            let date = time::Date::from_julian_day((UNIX_EPOCH + days) as i32).expect("date checked in plan");
            Value::from(date.to_string())
        }
        Boolean => Value::from(draw(2) == 1),
        Choice => {
            let idx = if field.unique {
                draw(field.choices.len() as u64) as usize
            } else {
                // The plan checks that at least one choice has a positive share.
                let ticket = random % col.weights.last().unwrap();
                col.weights.partition_point(|&w| w <= ticket)
            };
            Value::from(field.choices[idx].value.clone())
        }
        Link => {
            // Each Link has a resolved target earlier in the generation order.
            let (t, i) = col.link.unwrap();
            let rows = &tables[t];
            rows[draw(rows.len() as u64) as usize][i].clone()
        }
    }
}

fn table_data(table: &SampleTable, records: Rows) -> DataTable {
    let headers = table.fields.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
    let rows = records
        .into_iter()
        .enumerate()
        .map(|(i, row)| DataRow {
            source_row: i + 2,
            cells: row
                .into_iter()
                .map(|v| match v {
                    Value::Null => String::new(),
                    Value::String(s) => s,
                    _ => v.to_string(),
                })
                .collect(),
            formulas: vec![],
            doubtful: vec![],
        })
        .collect::<Vec<_>>();
    let columns = data::transform::infer_columns(&headers, &rows, "ymd");
    DataTable {
        source_name: "sample".into(),
        source_kind: DataSourceKind::Json,
        sheet_name: Some(table.name.clone()),
        available_sheets: vec![],
        delimiter: None,
        encoding: "UTF-8".into(),
        date_convention: "ymd".into(),
        headers,
        columns,
        rows,
        warnings: vec![],
    }
}

fn json_rows(out: &mut Vec<u8>, table: &SampleTable, rows: Rows, lines: bool) -> Result<()> {
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 && !lines {
            out.push(b',')
        }
        let object = table
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .zip(row)
            .collect::<BTreeMap<_, _>>();
        serde_json::to_writer(&mut *out, &object).map_err(|_| FfError::invalid("Could not write sample rows."))?;
        if lines {
            out.push(b'\n')
        }
        if out.len() > MAX_RAW {
            return Err(too_large());
        }
    }
    Ok(())
}

fn too_large() -> FfError {
    FfError::invalid("The sample is too large. Use fewer rows or shorter fields.")
}

/// JSON and SQL include all tables. Single-table formats require a selection for linked data.
pub fn generate(
    def: &SampleDefinition,
    format: &str,
    table: Option<&str>,
    mut cancelled: impl FnMut() -> bool,
) -> Result<Vec<u8>> {
    let (columns, order) = plan(def)?;
    let selected = match format {
        "json" | "sql" => 0,
        "jsonl" | "csv" | "xlsx" => match table {
            None if def.tables.len() == 1 => 0,
            _ => def
                .tables
                .iter()
                .position(|t| Some(t.name.as_str()) == table)
                .ok_or_else(|| FfError::invalid("Choose a table to export."))?,
        },
        _ => return Err(FfError::invalid("Choose JSON, JSON Lines, CSV, Excel or SQL text.")),
    };
    let mut records: Vec<Rows> = vec![vec![]; def.tables.len()];
    let mut budget = MAX_RAW;
    // The shared Excel writer builds uncompressed sheet XML in memory. Reserve
    // space for the cell markup as well as escaped text before handing it over.
    let mut xml_budget = MAX_RAW;
    for &t in &order {
        let table = &def.tables[t];
        let mut day = vec![0; table.fields.len()];
        for row in 0..table.rows {
            if cancelled() {
                return Err(FfError::Cancelled);
            }
            let mut cells = Vec::with_capacity(table.fields.len());
            for (i, f) in table.fields.iter().enumerate() {
                let v = cell(f, &columns[t][i], row, &records, &mut day, i);
                budget = budget
                    .checked_sub(f.name.len() + v.as_str().map_or(8, str::len) + 4)
                    .ok_or_else(too_large)?;
                if format == "xlsx" && t == selected {
                    let text_bytes = v
                        .as_str()
                        .map_or(24, |s| s.len() + 5 * s.matches(['&', '<', '>', '"', '\'']).count());
                    xml_budget = xml_budget.checked_sub(100 + text_bytes).ok_or_else(|| {
                        FfError::invalid("This Excel sheet is too large. Export CSV or choose fewer rows.")
                    })?;
                }
                if format == "sql" {
                    // SQL quotes and line breaks may expand to multiple characters.
                    let extra = v
                        .as_str()
                        .map_or(0, |s| s.matches('\'').count() + 16 * s.matches(['\r', '\n']).count());
                    budget = budget.checked_sub(extra).ok_or_else(too_large)?;
                }
                cells.push(v);
            }
            records[t].push(cells);
        }
    }
    let mut out = vec![];
    match format {
        "json" => {
            out.extend_from_slice(br#"{"tables":["#);
            for (i, (table, rows)) in def.tables.iter().zip(records).enumerate() {
                if i > 0 {
                    out.push(b',')
                }
                out.extend_from_slice(br#"{"name":"#);
                serde_json::to_writer(&mut out, &table.name)
                    .map_err(|_| FfError::invalid("Could not write the table name."))?;
                out.extend_from_slice(br#","rows":["#);
                json_rows(&mut out, table, rows, false)?;
                out.extend_from_slice(b"]}");
            }
            out.extend_from_slice(b"]}");
        }
        "jsonl" => json_rows(&mut out, &def.tables[selected], records.swap_remove(selected), true)?,
        "sql" => {
            for t in order {
                let table = &def.tables[t];
                let data = table_data(table, std::mem::take(&mut records[t]));
                out.extend_from_slice(to_sql_inserts(&data, &table.name, SqlDialect::Sqlite).as_bytes());
                if out.len() > MAX_RAW {
                    return Err(too_large());
                }
            }
        }
        _ => {
            let data = table_data(&def.tables[selected], records.swap_remove(selected));
            out = if format == "csv" {
                data::export_table_csv(&data).into_bytes()
            } else {
                data::export_table_xlsx(&data)?
            };
        }
    }
    if out.len() > MAX_RAW {
        return Err(too_large());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_core::SampleChoice;
    use serde_json::json;

    fn field(name: &str, kind: SampleKind) -> SampleField {
        SampleField {
            name: name.into(),
            kind,
            min: None,
            max: None,
            empty: 0,
            unique: false,
            reference: None,
            choices: vec![],
        }
    }
    fn linked() -> SampleDefinition {
        SampleDefinition {
            seed: 79,
            tables: vec![
                SampleTable {
                    name: "customers".into(),
                    rows: 50,
                    fields: vec![field("id", Sequence), field("name", FirstName)],
                },
                SampleTable {
                    name: "orders".into(),
                    rows: 80,
                    fields: vec![
                        SampleField {
                            reference: Some("customers.id".into()),
                            ..field("customer", Link)
                        },
                        field("cost", Price),
                    ],
                },
            ],
        }
    }
    fn output(def: &SampleDefinition, format: &str) -> Vec<u8> {
        generate(def, format, Some("orders"), || false).unwrap()
    }
    fn records(def: &SampleDefinition) -> Value {
        serde_json::from_slice(&output(def, "json")).unwrap()
    }

    #[test]
    fn repeatable_files_and_valid_links_even_in_reverse_order() {
        let mut def = linked();
        for format in ["json", "jsonl", "csv", "xlsx", "sql"] {
            assert_eq!(output(&def, format), output(&def, format));
        }
        let lines = String::from_utf8(output(&def, "jsonl")).unwrap();
        assert_eq!(lines.lines().count(), 80);
        assert!(lines
            .lines()
            .all(|l| serde_json::from_str::<Value>(l).unwrap()["cost"].is_number()));
        let csv = String::from_utf8(output(&def, "csv")).unwrap();
        assert_eq!(csv.lines().next(), Some("customer,cost"));
        assert_eq!(csv.lines().count(), 81);
        assert!(output(&def, "xlsx").starts_with(b"PK"));
        let sql = String::from_utf8(output(&def, "sql")).unwrap();
        assert_eq!(sql.lines().count(), 130);
        assert!(sql.contains("INSERT INTO \"orders\""));
        let first = output(&def, "json");
        def.seed += 1;
        assert_ne!(first, output(&def, "json"));
        def.tables.reverse();
        let data = records(&def);
        let customers = data["tables"][1]["rows"].as_array().unwrap();
        let orders = data["tables"][0]["rows"].as_array().unwrap();
        assert_eq!((customers.len(), orders.len()), (50, 80));
        assert!(orders
            .iter()
            .all(|row| customers.iter().any(|c| c["id"] == row["customer"])));
    }

    #[test]
    fn settings_apply_to_typed_values() {
        let mut def = linked();
        def.tables[1].rows = 100;
        def.tables[1].fields.extend([
            field("uid", Uuid),
            field("surname", LastName),
            field("company", Company),
            field("email", Email),
            field("phone", Phone),
            field("street", Address),
            field("title", Text),
            field("flag", Boolean),
            SampleField {
                unique: true,
                max: Some(99.),
                ..field("code", Code)
            },
            SampleField {
                min: Some(-2.),
                max: Some(3.),
                ..field("whole", Integer)
            },
            SampleField {
                min: Some(2.3),
                max: Some(2.31),
                ..field("part", Decimal)
            },
            SampleField {
                min: Some(0.),
                max: Some(0.),
                ..field("ordered", Date)
            },
            SampleField {
                reference: Some("ordered".into()),
                min: Some(2.),
                max: Some(2.),
                ..field("due", After)
            },
            SampleField {
                empty: 30,
                choices: vec![
                    SampleChoice {
                        value: "A".into(),
                        weight: 9,
                    },
                    SampleChoice {
                        value: "B".into(),
                        weight: 1,
                    },
                ],
                ..field("class", Choice)
            },
        ]);
        let data = records(&def);
        let rows = data["tables"][1]["rows"].as_array().unwrap();
        let mut codes = std::collections::HashSet::new();
        for row in rows {
            assert!(codes.insert(row["code"].as_str().unwrap()));
            assert_eq!(row["code"].as_str().unwrap().len(), 6);
            assert!(uuid::Uuid::parse_str(row["uid"].as_str().unwrap()).is_ok());
            assert!(row["email"].as_str().unwrap().ends_with("@example.test"));
            assert!(row["flag"].is_boolean());
            assert!((-2..=3).contains(&row["whole"].as_i64().unwrap()));
            assert!((2.3..=2.31).contains(&row["part"].as_f64().unwrap()));
            assert_eq!(row["ordered"], "1970-01-01");
            assert_eq!(row["due"], "1970-01-03");
        }
        assert_eq!(rows.iter().filter(|row| row["class"].is_null()).count(), 30);
        assert!(rows.iter().filter(|row| row["class"] == "A").count() > 48);
        assert!(rows.iter().any(|row| row["class"] == "B"));
    }

    #[test]
    fn impossible_requests_fail_before_generating_any_rows() {
        for bad in [
            SampleField {
                unique: true,
                ..field("x", Boolean)
            },
            SampleField {
                min: Some(2.),
                max: Some(1.),
                ..field("x", Price)
            },
            SampleField {
                unique: true,
                max: Some(10.),
                ..field("x", Code)
            },
            SampleField {
                empty: 101,
                ..field("x", Address)
            },
            SampleField {
                reference: Some("customers.name".into()),
                ..field("x", Link)
            },
            SampleField {
                reference: Some("orders".into()),
                ..field("x", Link)
            },
            SampleField {
                reference: Some("cost".into()),
                ..field("x", After)
            },
            field("x", Choice),
            field("cost", Price),
        ] {
            let mut def = linked();
            def.tables[1].fields.push(bad);
            assert!(generate(&def, "json", None, || panic!("generation began")).is_err());
        }
    }

    #[test]
    fn can_cancel_large_runs() {
        let mut def = linked();
        def.tables.truncate(1);
        def.tables[0].rows = 100_000;
        let mut checks = 0;
        assert!(matches!(
            generate(&def, "json", None, || {
                checks += 1;
                checks > 70
            }),
            Err(FfError::Cancelled)
        ));
        assert_eq!(checks, 71);
        def.tables[0].rows = 100_001;
        assert!(generate(&def, "json", None, || panic!()).is_err());
    }

    #[test]
    fn shape_discards_values_including_quoted_csv_and_nested_json() {
        for (format, text) in [
            ("csv", "name,count,paid\n\"SECRET,WORD\",740192,true\n"),
            (
                "json",
                r#"[{"name":"SECRET","count":740192,"paid":true,"tags":{"SECRET":1}}]"#,
            ),
        ] {
            let def = shape(text, format).unwrap();
            let names = serde_json::to_value(&def).unwrap();
            assert!(!names.to_string().contains("SECRET"));
            assert!(!names.to_string().contains("740192"));
            let fields = &def.tables[0].fields;
            assert!(fields.iter().any(|f| f.name == "count" && f.kind == Integer));
            assert!(fields.iter().any(|f| f.name == "paid" && f.kind == Boolean));
        }
        assert!(shape(r#"{"x":1,"x":"SECRET"}"#, "json").is_err());
        assert!(shape("first,first\na,b", "csv").is_err());
        assert!(shape(&json!([1, 2, 3]).to_string(), "json").is_err());
    }

    #[test]
    fn shape_does_not_turn_obvious_records_into_headings() {
        for csv in [
            "000127,SampleOnly42\n000139,SampleOnly50\n",
            "alex@example.test,West\ntaylor@example.test,East\n",
            "2024-12-01,West\n2024-12-02,East\n",
        ] {
            assert!(shape(csv, "csv").is_err());
        }
    }

    #[test]
    fn text_exports_protect_spreadsheet_and_sql_literals() {
        let mut def = linked();
        def.tables[1].fields.push(SampleField {
            choices: vec![SampleChoice {
                value: String::from("=example's"),
                weight: 1,
            }],
            ..field("label", Choice)
        });
        let csv = String::from_utf8(output(&def, "csv")).unwrap();
        assert!(csv.contains("'=example's"));
        let xlsx = output(&def, "xlsx");
        let workbook = data::import_bytes(&xlsx, "export.xlsx", &Default::default()).unwrap();
        assert_eq!(workbook.rows.len(), 80);
        assert_eq!(workbook.rows[0].cells[2], "'=example's");
        assert!(workbook.rows.iter().all(|r| r.formulas.iter().all(Option::is_none)));
        let sql = String::from_utf8(output(&def, "sql")).unwrap();
        assert!(sql.contains("'=example''s'"));
    }

    #[test]
    fn cycles_and_resource_limits_fail_before_generation() {
        let mut def = linked();
        def.tables[1].fields.push(field("id", Sequence));
        def.tables[0].fields.push(SampleField {
            reference: Some("orders".into()),
            ..field("order", Link)
        });
        assert!(generate(&def, "json", None, || panic!()).is_err());
        def.tables.truncate(1);
        def.tables[0].fields.pop();
        def.tables[0].rows = 100_000;
        for i in 0..49 {
            def.tables[0].fields.push(field(&format!("tag{i}"), Text));
        }
        assert!(generate(&def, "json", None, || panic!()).is_err());
        assert!(shape(&"a".repeat(SHAPE_BYTES + 1), "csv").is_err());
        assert!(shape(&"a,b\n".repeat(2502), "csv").is_err());
    }

    #[test]
    fn a_partial_empty_share_cannot_duplicate_unique_values() {
        let mut def = linked();
        def.tables[1].rows = 3;
        def.tables[1].fields.push(SampleField {
            empty: 1,
            unique: true,
            ..field("ok", Boolean)
        });
        for seed in 0..100 {
            def.seed = seed;
            if let Ok(bytes) = generate(&def, "json", None, || false) {
                let v: Value = serde_json::from_slice(&bytes).unwrap();
                let mut seen = HashSet::new();
                for row in v["tables"][1]["rows"].as_array().unwrap() {
                    assert!(row["ok"].is_null() || seen.insert(&row["ok"]));
                }
            }
        }
    }
}
