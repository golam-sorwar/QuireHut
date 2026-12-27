//! Worker-local, read-only view over the compact store. Every request carries its
//! sheet and view description so that a cold viewer can rebuild the same order.
use ff_convert::workbook::store::Store;
use ff_core::{protocol::Input, DataImportOptions, FfError, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    collections::HashSet,
    fs::File,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

const MAX_REPLY: usize = 1_000_000;
fn bad() -> FfError {
    FfError::invalid("Check the sheet, cells and filter.")
}
fn bounded(v: Value) -> Result<Value> {
    ff_convert::data::reconcile::check_message(&v, MAX_REPLY - 512)
        .map_err(|_| FfError::invalid("Select a smaller part of the sheet."))?;
    Ok(v)
}
#[derive(Default)]
pub(crate) struct Window(Option<Active>);
struct Active {
    source: PathBuf,
    preview: bool,
    sheet: String,
    options: DataImportOptions,
    store: Store,
    query: Option<Query>,
    order: Vec<u32>,
    cols: Vec<usize>,
    heading: usize,
}
#[derive(Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
struct Query {
    filters: Vec<Filter>,
    sort: Vec<Sort>,
}
#[derive(Deserialize, PartialEq)]
struct Filter {
    col: usize,
    op: String,
    #[serde(default)]
    value: String,
}
#[derive(Deserialize, PartialEq)]
struct Sort {
    col: usize,
    #[serde(default)]
    number: bool,
    #[serde(default)]
    desc: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Range {
    first_row: usize,
    last_row: usize,
    first_column: usize,
    last_column: usize,
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|x| x.is_finite())
}
fn lower(s: &str) -> Cow<'_, str> {
    if s.bytes().all(|c| c.is_ascii() && !c.is_ascii_uppercase()) {
        Cow::Borrowed(s)
    } else {
        Cow::Owned(s.to_lowercase())
    }
}
fn contains(text: &str, needle: &str) -> bool {
    if needle.is_ascii() && text.is_ascii() {
        text.as_bytes()
            .windows(needle.len().max(1))
            .any(|p| p.eq_ignore_ascii_case(needle.as_bytes()))
    } else {
        lower(text).contains(needle)
    }
}
impl Window {
    pub(crate) fn run(&mut self, kind: &str, input: &Input, p: &Value, out: Option<&Path>) -> Result<Value> {
        let preview = kind == "table.preview" || p["preview"] == true;
        let sheet = p["sheet"].as_str().unwrap_or_default();
        let options: DataImportOptions = if p["options"].is_null() {
            Default::default()
        } else {
            serde_json::from_value(p["options"].clone()).map_err(|_| bad())?
        };
        if self
            .0
            .as_ref()
            .is_none_or(|a| a.source != input.path || a.sheet != sheet || a.preview != preview || a.options != options)
        {
            self.0 = None;
            let reader = File::open(&input.path)?;
            let store = if preview {
                Store::preview(reader, &input.name, sheet, &options)?
            } else {
                Store::open(reader, &input.name, sheet, &options)?
            };
            let hidden: HashSet<_> = store.hidden_columns().iter().copied().collect();
            let cols = (0..store.columns()).filter(|c| !hidden.contains(&(c + 1))).collect();
            self.0 = Some(Active {
                source: input.path.clone(),
                preview,
                sheet: sheet.to_owned(),
                options,
                store,
                order: vec![],
                cols,
                query: None,
                heading: 0,
            });
        }
        let a = self.0.as_mut().ok_or_else(bad)?;
        let query = if p["query"].is_null() {
            Query::default()
        } else {
            serde_json::from_value(p["query"].clone()).map_err(|_| bad())?
        };
        if a.query.as_ref() != Some(&query) {
            a.update(query)?;
        }
        let mut reply = a.answer(kind, p, out)?;
        reply["version"] = json!(p["version"].as_u64().unwrap_or(0));
        bounded(reply)
    }
}
impl Active {
    fn update(&mut self, q: Query) -> Result<()> {
        if q.filters.len() > 32
            || q.sort.len() > 5
            || q.filters
                .iter()
                .any(|f| f.col == 0 || f.col > self.cols.len() || f.value.len() > 4096)
            || q.sort.iter().any(|s| s.col == 0 || s.col > self.cols.len())
        {
            return Err(bad());
        }
        let s = &self.store;
        let hide: HashSet<_> = s.hidden_rows().iter().copied().collect();
        let mut order: Vec<u32> = (0..s.rows() as u32)
            .filter(|r| hide.is_empty() || !hide.contains(&s.source_row(*r as usize)))
            .collect();
        let head = order.partition_point(|r| *r as usize <= s.heading());
        for f in &q.filters {
            let c = self.cols[f.col - 1];
            let val = f.value.as_str();
            let needle = lower(val);
            let test = number(val);
            let mut repeated = HashSet::new();
            if f.op == "duplicate" {
                let mut seen = HashSet::new();
                for r in &order[head..] {
                    let raw = s.raw(*r as usize, c);
                    if !seen.insert(raw) {
                        repeated.insert(raw);
                    }
                }
            }
            if !matches!(
                f.op.as_str(),
                "equals"
                    | "contains"
                    | "empty"
                    | "filled"
                    | "greater"
                    | "less"
                    | "duplicate"
                    | "before"
                    | "after"
                    | "colour"
            ) {
                return Err(bad());
            }
            order.retain(|&r| {
                let row = r as usize;
                if row <= s.heading() {
                    return true;
                }
                let text = s.raw(row, c);
                match f.op.as_str() {
                    "equals" => text == val,
                    "contains" => val.is_empty() || contains(text, &needle),
                    "empty" => text.is_empty(),
                    "filled" => !text.is_empty(),
                    "greater" => number(text).zip(test).is_some_and(|(x, y)| x > y),
                    "less" => number(text).zip(test).is_some_and(|(x, y)| x < y),
                    "before" => s.value(row, c).as_ref() < val,
                    "after" => s.value(row, c).as_ref() > val,
                    "colour" => s.looks().get(s.details(row, c).look).and_then(|l| l.fill.as_deref()) == Some(val),
                    _ => repeated.contains(text),
                }
            });
        }
        for sort in q.sort.iter().rev() {
            let c = self.cols[sort.col - 1];
            if sort.number {
                let values: Vec<_> = (0..s.rows()).map(|r| number(s.raw(r, c))).collect();
                order[head..].sort_by(|&a, &b| {
                    let (x, y) = (values[a as usize], values[b as usize]);
                    if sort.desc {
                        y.partial_cmp(&x)
                    } else {
                        x.partial_cmp(&y)
                    }
                    .unwrap_or(std::cmp::Ordering::Equal)
                });
            } else {
                order[head..].sort_by(|&a, &b| {
                    let cmp = s.raw(a as usize, c).cmp(s.raw(b as usize, c));
                    if sort.desc {
                        cmp.reverse()
                    } else {
                        cmp
                    }
                });
            }
        }
        self.order = order;
        self.heading = head;
        self.query = Some(q);
        Ok(())
    }
    fn answer(&self, kind: &str, p: &Value, out: Option<&Path>) -> Result<Value> {
        let s = &self.store;
        let rows = self.order.len();
        let heading = self.heading;
        let columns = self.cols.len();
        let row = |i: usize| {
            self.order
                .get(i.wrapping_sub(1))
                .copied()
                .map(|n| n as usize)
                .ok_or_else(bad)
        };
        let col = |i: usize| self.cols.get(i.wrapping_sub(1)).copied().ok_or_else(bad);
        let index = |k: &str| p[k].as_u64().and_then(|v| usize::try_from(v).ok()).ok_or_else(bad);
        match kind {
            "table.open" | "table.preview" => {
                let book = s.summary();
                Ok(
                    json!({"rows":rows,"columns":columns,"heading":heading,"name":s.name(),"book":book,
        "widths":self.cols.iter().map(|&c|s.widths().get(c).copied().unwrap_or_default()).collect::<Vec<_>>(),
        "sourceColumns":self.cols.iter().map(|&c|c+1).collect::<Vec<_>>(),"frozen":s.frozen_columns(),
        "notices":s.sheet().notices,"looks":s.looks().iter().take(256).collect::<Vec<_>>() }),
                )
            }
            "table.view" => Ok(json!({"rows":rows,"heading":heading})),
            "table.window" => {
                let numbers = |key: &str| serde_json::from_value::<Vec<usize>>(p[key].clone()).map_err(|_| bad());
                let rr = numbers("rows")?;
                let cc = numbers("columns")?;
                if rr.len() > 512 || cc.len() > 256 || rr.len() * cc.len() > 16384 {
                    return Err(bad());
                }
                let copy = p["copy"] == true;
                let mut data = Vec::with_capacity(rr.len());
                let mut bytes = 0;
                for i in rr {
                    let r = row(i)?;
                    let mut values = Vec::with_capacity(cc.len());
                    let mut styles = Vec::with_capacity(cc.len());
                    for &j in &cc {
                        let c = col(j)?;
                        let cell = s.details(r, c);
                        let mut text = cell.text;
                        if !copy && text.len() > 4096 {
                            text.truncate(text.floor_char_boundary(4096));
                            text.push('…');
                        }
                        bytes += text.len();
                        if bytes >= MAX_REPLY {
                            return Err(FfError::invalid("Select a smaller part of the sheet."));
                        }
                        values.push(text);
                        styles.push((cell.kind, cell.look));
                    }
                    data.push(json!({"row":i,"source":s.source_row(r),"values":values,"styles":styles}));
                }
                Ok(json!({"data":data}))
            }
            "table.cell" => {
                let r = row(index("row")?)?;
                let c = col(index("column")?)?;
                Ok(json!({"source":s.source_row(r),"cell":s.details(r,c),"comment":s.comment(r,c)}))
            }
            "table.position" if !p["direction"].is_null() => {
                let direction = p["direction"].as_str().ok_or_else(bad)?;
                let (mut r, mut c) = (index("row")?, index("column")?);
                row(r)?;
                col(c)?;
                loop {
                    match direction {
                        "up" if r > 1 => r -= 1,
                        "down" if r < rows => r += 1,
                        "left" if c > 1 => c -= 1,
                        "right" if c < columns => c += 1,
                        "up" | "down" | "left" | "right" => break,
                        _ => return Err(bad()),
                    }
                    if !s.value(row(r)?, col(c)?).is_empty() {
                        break;
                    }
                }
                Ok(json!({"row":r,"column":c}))
            }
            "table.position" => {
                let source = index("source")?;
                let pos = self.order.iter().position(|&i| s.source_row(i as usize) == source);
                Ok(json!({"row":pos.map(|n|n+1)}))
            }
            "table.find" => {
                let key = p["needle"]
                    .as_str()
                    .filter(|v| !v.is_empty() && v.len() <= 1024)
                    .ok_or_else(bad)?;
                let key = lower(key);
                let start = p["after"].as_u64().unwrap_or_default() as usize;
                let (mut first, mut next, mut count) = (None, None, 0);
                for (i, &r) in self.order.iter().enumerate() {
                    for (j, &c) in self.cols.iter().enumerate() {
                        if contains(&s.value(r as usize, c), &key) {
                            count += 1;
                            let pos = (i + 1, j + 1);
                            first.get_or_insert(pos);
                            if i * columns + j >= start {
                                next.get_or_insert(pos);
                            }
                        }
                    }
                }
                let (r, c) = next.or(first).unwrap_or_default();
                Ok(json!({"count":count,"row":r,"column":c}))
            }
            "table.selection" => {
                let a: Range = serde_json::from_value(p["range"].clone()).map_err(|_| bad())?;
                if a.first_row > a.last_row
                    || a.first_column > a.last_column
                    || a.last_row > rows
                    || a.last_column > columns
                {
                    return Err(bad());
                }
                let (mut sum, mut correction, mut count, mut numbers, mut min, mut max) =
                    (0.0, 0.0, 0u64, 0u64, f64::INFINITY, f64::NEG_INFINITY);
                for i in a.first_row..=a.last_row {
                    let r = row(i)?;
                    for j in a.first_column..=a.last_column {
                        let value = s.raw(r, col(j)?);
                        count += u64::from(!value.is_empty());
                        if let Some(x) = number(value) {
                            let y = x - correction;
                            let t = sum + y;
                            correction = (t - sum) - y;
                            sum = t;
                            numbers += 1;
                            min = min.min(x);
                            max = max.max(x);
                        }
                    }
                }
                Ok(
                    json!({"count":count,"sum":(numbers>0).then_some(sum),"average":sum/numbers as f64,"min":min,"max":max}),
                )
            }
            "table.csv" => {
                if self.preview {
                    return Err(bad());
                }
                let mut dest = BufWriter::new(File::create(out.ok_or_else(bad)?)?);
                for &r in &self.order {
                    for (j, &c) in self.cols.iter().enumerate() {
                        if j > 0 {
                            dest.write_all(b",")?;
                        }
                        let text = ff_convert::data::safe_spreadsheet_text(&s.value(r as usize, c));
                        if text.contains([',', '"', '\r', '\n']) {
                            write!(dest, "\"{}\"", text.replace('"', "\"\""))?;
                        } else {
                            dest.write_all(text.as_bytes())?;
                        }
                    }
                    dest.write_all(b"\r\n")?;
                }
                dest.flush()?;
                Ok(json!({"rows":rows}))
            }
            _ => Err(bad()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn windows_filter_and_restore_source_rows_without_serializing_the_table() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("classes.csv"),
            name: "classes.csv".into(),
            password: Default::default(),
        };
        let mut csv = "Id,Campus,Count\n".to_string();
        for i in 1..=1000 {
            csv.push_str(&format!(
                "{i:06},{},{}\n",
                if i % 2 == 0 { "Cork" } else { "Dublin" },
                1001 - i
            ));
        }
        std::fs::write(&file.path, &csv).unwrap();
        let mut session = Window::default();
        let call = |s: &mut Window, a: &str, p: Value| s.run(a, &file, &p, None).unwrap();
        let meta = call(&mut session, "table.open", json!({}));
        assert_eq!(meta["rows"], 1001);
        assert!(!meta.to_string().contains("Dublin"));
        let p = json!({"rows":[1,500,501],"columns":[1,2],"version":2});
        let portion = call(&mut session, "table.window", p);
        assert_eq!(portion["data"][2]["values"][0], "000500");
        assert_eq!(portion["version"], 2);
        assert!(!portion.to_string().contains("000501"));
        let query = json!({"filters":[{"col":2,"op":"equals","value":"Cork"}],"sort":[{"col":3,"number":true}]});
        let p = json!({"query":query,"rows":[1,2,501],"columns":[1,2],"version":3});
        let loaded = call(&mut session, "table.view", p.clone());
        assert_eq!(loaded["rows"], 501);
        let result = call(&mut session, "table.window", p.clone());
        assert_eq!(result["data"][1]["source"], 1001);
        assert_eq!(result["data"][2]["source"], 3);
        let mut restored = Window::default();
        assert_eq!(call(&mut restored, "table.window", p), result);
        assert_eq!(
            call(&mut restored, "table.find", json!({"query":query,"needle":"000998"}))["row"],
            3
        );
        assert_eq!(
            call(
                &mut restored,
                "table.selection",
                json!({"query":query,"range":{"firstRow":2,"lastRow":501,"firstColumn":3,"lastColumn":3}})
            )["sum"],
            250000.0
        );
        assert_eq!(call(&mut session, "table.view", json!({}))["rows"], 1001);
        assert_eq!(std::fs::read_to_string(file.path).unwrap(), csv);
    }
    #[test]
    fn directed_jumps_use_filtered_positions_and_stop_at_sheet_edges() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("notes.csv"),
            name: "notes.csv".into(),
            password: Default::default(),
        };
        std::fs::write(&file.path, "Flag,Note,Id\nyes,,1\nno,Skip,2\nyes,,3\nyes,0,4\nyes,,5\n").unwrap();
        let mut session = Window::default();
        let mut jump = |row: usize, column: usize, direction: &str| {
            session.run(
                "table.position",
                &file,
                &json!({"query":{"filters":[{"col":1,"op":"equals","value":"yes"}],"sort":[]},
                "row":row,"column":column,"direction":direction}),
                None,
            )
        };
        assert_eq!(jump(1, 2, "down").unwrap()["row"], 4);
        assert_eq!(jump(4, 2, "down").unwrap()["row"], 5);
        assert_eq!(jump(4, 2, "up").unwrap()["row"], 1);
        assert_eq!(jump(2, 1, "right").unwrap()["column"], 3);
        assert_eq!(jump(2, 3, "left").unwrap()["column"], 1);
        assert!(jump(0, 2, "up").is_err());
        assert!(jump(1, 2, "sideways").is_err());
    }
    #[test]
    fn copying_takes_complete_values_or_refuses_the_range() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("notes.csv"),
            name: "notes.csv".into(),
            password: Default::default(),
        };
        let text = "林".repeat(2000);
        std::fs::write(&file.path, format!("Note,Id\n{text},1\n{},2\n", "x".repeat(MAX_REPLY))).unwrap();
        let mut session = Window::default();
        let mut p = json!({"rows":[2],"columns":[1]});
        let displayed = session.run("table.window", &file, &p, None).unwrap();
        assert!(displayed["data"][0]["values"][0].as_str().unwrap().ends_with('…'));
        p["copy"] = json!(true);
        let copied = session.run("table.window", &file, &p, None).unwrap();
        assert_eq!(copied["data"][0]["values"][0], text);
        p["rows"] = json!([3]);
        assert!(session.run("table.window", &file, &p, None).is_err());
    }
    #[test]
    fn a_huge_window_or_unbounded_reply_is_declined() {
        assert!(bounded(json!({"text":"x".repeat(1_048_576)})).is_err());
        assert!(bounded(json!({"text":"x".repeat(200)})).is_ok());
    }
}
