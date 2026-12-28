//! Build a preview or a fresh copy. The page never receives the entire table.
use super::*;
type Row = Vec<String>;
struct Table {
    names: Row,
    rows: Vec<Row>,
    bytes: usize,
}
fn limit() -> FfError {
    FfError::invalid(
        "Filter the input or choose fewer files. A clean copy can hold 2,100,000 cells and 48 MiB of text.",
    )
}
fn keyed() -> FfError {
    FfError::invalid("Use matching, unique column names and one row per key in the lookup table.")
}
impl Table {
    fn new(names: Row) -> Result<Self> {
        if names.is_empty()
            || names.len() > 1024
            || names.iter().any(|s| s.trim().is_empty() || s.len() > 512)
            || names.iter().collect::<HashSet<_>>().len() != names.len()
        {
            return Err(keyed());
        }
        Ok(Self {
            names,
            rows: Vec::new(),
            bytes: 0,
        })
    }
    fn index(&self, name: &str) -> Result<usize> {
        self.names.iter().position(|v| v == name).ok_or_else(keyed)
    }
    fn push(&mut self, row: Row) -> Result<()> {
        if row.len() != self.names.len() {
            return Err(keyed());
        }
        self.bytes += row.iter().map(String::len).sum::<usize>();
        if self.bytes > 48 << 20 || (self.rows.len() + 1) * row.len() > 2_100_000 {
            return Err(limit());
        }
        self.rows.push(row);
        Ok(())
    }
    fn read(store: &Store, head: usize, rows: impl Iterator<Item = usize>, cols: &[usize]) -> Result<Self> {
        if cols.len() > 1024 || head >= store.rows() {
            return Err(limit());
        }
        let row = |r| -> Result<Row> {
            let mut bytes = 0;
            cols.iter()
                .map(|&c| {
                    let v = store.value(r, c);
                    bytes += v.len();
                    if bytes > 2 << 20 {
                        return Err(limit());
                    }
                    Ok(v.into_owned())
                })
                .collect()
        };
        let mut table = Self::new(row(head)?)?;
        for r in rows {
            table.push(row(r)?)?
        }
        Ok(table)
    }
    fn step(mut self, step: &Value, inputs: &[Input], seen: &mut HashSet<usize>) -> Result<Self> {
        let op = step["op"].as_str().ok_or_else(bad)?;
        let key = step["key"].as_str().unwrap_or_default();
        let index = if op == "append" { 0 } else { self.index(key)? };
        match op {
            "group" => {
                let mut names = std::collections::HashMap::<String, String>::new();
                let mut budget = 48usize << 20;
                for row in &mut self.rows {
                    let text = &mut row[index];
                    let folded = text
                        .chars()
                        .filter(|c| c.is_alphanumeric())
                        .flat_map(char::to_lowercase)
                        .collect::<String>();
                    if !folded.is_empty() {
                        let canonical = names.entry(folded).or_insert_with(|| text.clone());
                        budget = budget.checked_sub(canonical.len()).ok_or_else(limit)?;
                        if *text != *canonical {
                            self.bytes = self.bytes - text.len() + canonical.len();
                            if self.bytes > 48 << 20 {
                                return Err(limit());
                            }
                            text.clone_from(canonical)
                        }
                    }
                }
                Ok(self)
            }
            "long" => {
                if self.names.len() < 2 {
                    return Err(keyed());
                }
                let mut out = Self::new(vec![key.into(), "Field".into(), "Value".into()])?;
                for row in self.rows {
                    for (j, v) in row.iter().enumerate() {
                        if j != index {
                            out.push(vec![row[index].clone(), self.names[j].clone(), v.clone()])?
                        }
                    }
                }
                Ok(out)
            }
            "wide" => {
                let field = self.index("Field")?;
                let val = self.index("Value")?;
                if index == field || index == val || self.names.len() != 3 {
                    return Err(keyed());
                }
                let mut fields = std::collections::HashMap::new();
                let mut names = vec![key.to_owned()];
                for row in &self.rows {
                    if !fields.contains_key(&row[field]) {
                        if names.len() >= 1024 {
                            return Err(limit());
                        }
                        fields.insert(row[field].clone(), names.len());
                        names.push(row[field].clone());
                    }
                }
                let mut out = Self::new(names)?;
                let mut ids = std::collections::HashMap::new();
                let mut visited = HashSet::new();
                for row in self.rows {
                    let at = if let Some(&v) = ids.get(&row[index]) {
                        v
                    } else {
                        let mut new = vec![String::new(); out.names.len()];
                        new[0] = row[index].clone();
                        let at = out.rows.len();
                        out.push(new)?;
                        ids.insert(row[index].clone(), at);
                        at
                    };
                    let col = fields[&row[field]];
                    if !visited.insert((at, col)) {
                        return Err(FfError::invalid(
                            "Two values would occupy the same cell. Use a unique key and field.",
                        ));
                    }
                    out.bytes += row[val].len();
                    if out.bytes > 48 << 20 {
                        return Err(limit());
                    }
                    out.rows[at][col].clone_from(&row[val]);
                }
                Ok(out)
            }
            "append" | "join" => {
                let sources = step["sources"].as_array().ok_or_else(bad)?;
                if sources.is_empty() || sources.len() > 64 || op == "join" && sources.len() != 1 {
                    return Err(bad());
                }
                for source in sources {
                    let i = source.as_u64().and_then(|i| usize::try_from(i).ok()).ok_or_else(bad)?;
                    if !seen.insert(i) {
                        return Err(bad());
                    }
                    let input = inputs.get(i).ok_or_else(bad)?;
                    let file = File::open(&input.path)?;
                    if file.metadata()?.len() > 64 << 20 {
                        return Err(limit());
                    }
                    let extra = Store::open(file, &input.name, "", &Default::default())?;
                    let hidden: HashSet<_> = extra.hidden_rows().iter().copied().collect();
                    let hidden_cols: HashSet<_> = extra.hidden_columns().iter().copied().collect();
                    let cols = (0..extra.columns())
                        .filter(|c| !hidden_cols.contains(&(c + 1)))
                        .collect::<Vec<_>>();
                    let add = Self::read(
                        &extra,
                        extra.heading(),
                        (extra.heading() + 1..extra.rows()).filter(|r| !hidden.contains(&extra.source_row(*r))),
                        &cols,
                    )?;
                    if op == "append" {
                        if self.names != add.names {
                            return Err(FfError::invalid(
                                "Choose files with the same column names in the same order.",
                            ));
                        }
                        for row in add.rows {
                            self.push(row)?
                        }
                    } else {
                        let foreign = add.index(key)?;
                        let mut names = self.names;
                        names.extend(
                            add.names
                                .into_iter()
                                .enumerate()
                                .filter(|(i, _)| *i != foreign)
                                .map(|(_, n)| n),
                        );
                        let mut out = Self::new(names)?;
                        let mut lookup = std::collections::HashMap::new();
                        for mut row in add.rows {
                            let value = row.remove(foreign);
                            if value.is_empty() || lookup.insert(value, row).is_some() {
                                return Err(keyed());
                            }
                        }
                        for mut row in self.rows {
                            if let Some(fields) = lookup.get(&row[index]) {
                                row.extend(fields.iter().cloned())
                            } else {
                                row.resize(out.names.len(), String::new())
                            }
                            out.push(row)?
                        }
                        self = out;
                    }
                }
                Ok(self)
            }
            _ => Err(bad()),
        }
    }
    fn save(&self, path: &Path) -> Result<()> {
        let mut writer = BufWriter::new(File::create(path)?);
        for row in std::iter::once(&self.names).chain(&self.rows) {
            for (c, v) in row.iter().enumerate() {
                if c > 0 {
                    writer.write_all(b",")?
                }
                let s = ff_convert::data::safe_spreadsheet_text(v);
                write!(writer, "\"{}\"", s.replace('"', "\"\""))?;
            }
            writer.write_all(b"\r\n")?;
        }
        Ok(writer.flush()?)
    }
}
impl Window {
    pub(crate) fn shape(&mut self, source: &Input, files: &[Input], p: &Value, out: Option<&Path>) -> Result<Value> {
        let steps = p["steps"].as_array().ok_or_else(bad)?;
        if steps.is_empty() || steps.len() > 24 || files.len() > 64 || p["preview"] == true {
            return Err(bad());
        }
        self.run("table.view", source, p, None)?;
        let a = self.0.as_ref().ok_or_else(bad)?;
        let head = a.heading.checked_sub(1).ok_or_else(keyed)?;
        let mut data = Table::read(
            &a.store,
            a.order[head] as usize,
            a.order[a.heading..].iter().map(|&i| i as usize),
            &a.cols,
        )?;
        let mut seen = HashSet::new();
        for step in steps {
            data = data.step(step, files, &mut seen)?
        }
        if seen.len() != files.len() {
            return Err(bad());
        }
        if let Some(path) = out {
            data.save(path)?
        }
        let preview = |row: &Row| {
            row.iter()
                .take(8)
                .map(|v| v.chars().take(120).collect::<String>())
                .collect::<Row>()
        };
        bounded(
            json!({"headings":preview(&data.names),"sample":data.rows.iter().take(6).map(preview).collect::<Vec<_>>(),
     "count":data.rows.len(),"version":p["version"]}),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reshape_steps_reorder_columns_group_names_and_join_selected_inputs() {
        let dir = tempfile::tempdir().unwrap();
        let make = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            Input {
                path,
                name: name.into(),
                ..Default::default()
            }
        };
        let f = make("sales.csv", "Campus,Jan,Feb\nCork,8,7\nCork.,6,5\n");
        let g = make("list.csv", "Campus,Zone\nCork,West\n");
        let h = make("more.csv", "Campus,Jan,Feb\nDublin,4,3\n");
        let mut win = Window::default();
        let mut p = json!({"steps":[{"op":"group","key":"Campus"},{"op":"join","key":"Campus","sources":[0]}]});
        let out = dir.path().join("joined.csv");
        win.shape(&f, &[g], &p, Some(&out)).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap().matches("West").count(), 2);
        p = json!({"steps":[{"op":"append","sources":[0]},{"op":"long","key":"Campus"},{"op":"wide","key":"Campus"}]});
        let v = win.shape(&f, &[h], &p, None).unwrap();
        assert_eq!(v["count"], 3);
        assert_eq!(v["sample"][2], json!(["Dublin", "4", "3"]));
        let v = win
            .shape(&f, &[], &json!({"steps":[{"op":"long","key":"Campus"}]}), None)
            .unwrap();
        assert_eq!(v["count"], 4);
        assert!(win.shape(&f, &[], &p, None).is_err());
    }
}
