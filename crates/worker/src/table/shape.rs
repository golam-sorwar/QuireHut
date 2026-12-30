//! Build a preview or a fresh copy. The page never receives the entire table.
use super::*;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

type Row = Vec<String>;
#[derive(Clone, Copy, Hash, serde::Serialize)]
struct Origin {
    // Zero is the active file. A wide row can span multiple files or rows.
    file: Option<u8>,
    row: u32,
}
struct Table {
    names: Row,
    rows: Vec<(Origin, Row)>,
    bytes: usize,
}
fn duplicate() -> FfError {
    FfError::invalid("The same file was chosen twice. Include each file only once, including the open file.")
}
fn preview(row: &Row) -> Row {
    row.iter().take(8).map(|s| brief(s)).collect()
}
fn brief(s: &str) -> String {
    let mut text: String = s.chars().take(120).collect();
    if text.len() < s.len() {
        text.push('…');
    }
    text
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
    fn push(&mut self, origin: Origin, row: Row) -> Result<()> {
        if row.len() != self.names.len() {
            return Err(keyed());
        }
        self.bytes += row.iter().map(String::len).sum::<usize>();
        if self.bytes > 48 << 20 || (self.rows.len() + 1) * row.len() > 2_100_000 {
            return Err(limit());
        }
        self.rows.push((origin, row));
        Ok(())
    }
    fn read(store: &Store, head: usize, rows: impl Iterator<Item = usize>, cols: &[usize], file: u8) -> Result<Self> {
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
            let origin = Origin {
                file: Some(file),
                row: store.source_row(r).try_into().map_err(|_| limit())?,
            };
            table.push(origin, row(r)?)?
        }
        Ok(table)
    }
    fn step(mut self, step: &Value, inputs: &[Input], counts: &mut [Option<usize>]) -> Result<Self> {
        let op = step["op"].as_str().ok_or_else(bad)?;
        let key = step["key"].as_str().unwrap_or_default();
        let index = if op == "append" { 0 } else { self.index(key)? };
        match op {
            "group" => {
                let mut names = std::collections::HashMap::<String, String>::new();
                let mut budget = 48usize << 20;
                for (_, row) in &mut self.rows {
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
                for (origin, row) in self.rows {
                    for (j, v) in row.iter().enumerate() {
                        if j != index {
                            out.push(origin, vec![row[index].clone(), self.names[j].clone(), v.clone()])?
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
                for (_, row) in &self.rows {
                    if !fields.contains_key(&row[field]) {
                        if names.len() >= 1024 {
                            return Err(limit());
                        }
                        fields.insert(row[field].clone(), names.len());
                        names.push(row[field].clone());
                    }
                }
                let mut out = Self::new(names)?;
                let mut ids = HashMap::<String, usize>::new();
                let mut visited = HashSet::new();
                for (origin, row) in self.rows {
                    let at = if let Some(&v) = ids.get(&row[index]) {
                        let first = &mut out.rows[v].0;
                        if first.file != origin.file {
                            first.file = None;
                        }
                        if first.file.is_none() || first.row != origin.row {
                            first.row = 0;
                        }
                        v
                    } else {
                        let mut new = vec![String::new(); out.names.len()];
                        new[0] = row[index].clone();
                        let at = out.rows.len();
                        out.push(origin, new)?;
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
                    out.rows[at].1[col].clone_from(&row[val]);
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
                    let input = inputs.get(i).ok_or_else(bad)?;
                    if counts[i + 1].is_some() {
                        return Err(duplicate());
                    }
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
                        (i + 1) as u8,
                    )?;
                    counts[i + 1] = Some(add.rows.len());
                    if op == "append" {
                        if self.names != add.names {
                            return Err(FfError::invalid(
                                "Choose files with the same column names in the same order.",
                            ));
                        }
                        for (origin, row) in add.rows {
                            self.push(origin, row)?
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
                        for (_, mut row) in add.rows {
                            let value = row.remove(foreign);
                            if value.is_empty() || lookup.insert(value, row).is_some() {
                                return Err(keyed());
                            }
                        }
                        for (origin, mut row) in self.rows {
                            if let Some(fields) = lookup.get(&row[index]) {
                                row.extend(fields.iter().cloned())
                            } else {
                                row.resize(out.names.len(), String::new())
                            }
                            out.push(origin, row)?
                        }
                        self = out;
                    }
                }
                Ok(self)
            }
            _ => Err(bad()),
        }
    }
    // Count additional copies, not groups. Compare complete cells before adding any source label.
    fn review(&mut self, p: &Value, saving: bool) -> Result<Value> {
        let key = p["repeatKey"].as_str().unwrap_or_default();
        let remove = p["removeExact"] == true;
        let rows = self.rows.len();
        let mut repeated = vec![false; rows];
        let mut matches = Vec::new();
        let mut exact = 0;
        let mut seen = HashMap::new();
        for (i, (origin, row)) in self.rows.iter().enumerate() {
            let first = *seen.entry(row).or_insert(i);
            if first != i {
                repeated[i] = true;
                exact += 1;
                if matches.len() < 6 {
                    matches.push(json!({"first":self.rows[first].0,"again":origin,"values":preview(row)}));
                }
            }
        }
        drop(seen);
        let mut keys = HashMap::new();
        let mut conflicts = Vec::new();
        let mut disputed = BTreeMap::<usize, Vec<usize>>::new();
        let mut changed = 0;
        let mut blank = 0;
        if !key.is_empty() {
            let col = self.index(key).map_err(|_| {
                FfError::invalid("Choose a result column to check for repeats, or clear the column name.")
            })?;
            for (i, (origin, row)) in self.rows.iter().enumerate() {
                let value = &row[col];
                if value.trim().is_empty() {
                    blank += 1;
                } else if !repeated[i] {
                    let first = *keys.entry(value).or_insert(i);
                    if first != i {
                        changed += 1;
                        disputed.entry(first).or_default();
                        if conflicts.len() < 6 {
                            let (other, before) = &self.rows[first];
                            let j = before.iter().zip(row).position(|(a, b)| a != b).ok_or_else(bad)?;
                            conflicts.push(json!({"first":other,"again":origin,"key":brief(value),
                                "column":brief(&self.names[j]),"before":brief(&before[j]),"after":brief(&row[j])}));
                        }
                    }
                }
            }
            // Include even identical records: the chosen source matters, and a copy of a
            // rejected row must not survive just because exact repeats were allowed.
            if !disputed.is_empty() {
                for (i, (_, row)) in self.rows.iter().enumerate() {
                    if let Some(group) = keys.get(&row[col]).and_then(|first| disputed.get_mut(first)) {
                        group.push(i);
                    }
                }
            }
        }
        let distinct = keys.len();
        drop(keys);
        if !remove {
            repeated.fill(false);
        }
        let mut groups = Vec::new();
        // Page by records, not keys: a single key can span the entire input.
        const PAGE: usize = 24;
        let pages = disputed.values().map(Vec::len).sum::<usize>().div_ceil(PAGE);
        if saving && !disputed.is_empty() {
            if !p["reviewed"].is_string() {
                return Err(FfError::invalid("Preview the steps and choose which rows to keep."));
            }
            if p["resolutions"] != "all" {
                self.resolve(&disputed, &p["resolutions"], &mut repeated)?;
            }
        } else if !disputed.is_empty() {
            let page = p["conflictPage"].as_u64().unwrap_or_default();
            if page >= pages as u64 {
                return Err(bad());
            }
            let mut skip = page as usize * PAGE;
            let mut left = PAGE;
            let col = self.index(key)?;
            for (&first, ids) in &disputed {
                if skip >= ids.len() {
                    skip -= ids.len();
                    continue;
                }
                let before = &self.rows[first].1;
                let fields: Vec<_> = (0..before.len())
                    .filter(|&j| ids.iter().any(|&i| self.rows[i].1[j] != before[j]))
                    .take(8)
                    .collect();
                let columns: Row = fields.iter().map(|&j| brief(&self.names[j])).collect();
                let records: Vec<_> = ids
                    .iter()
                    .skip(skip)
                    .take(left)
                    .map(|&id| {
                        let (origin, row) = &self.rows[id];
                        let values: Row = fields.iter().map(|&j| brief(&row[j])).collect();
                        json!({"id":id,"origin":origin,"values":values})
                    })
                    .collect();
                left -= records.len();
                let count = ids.iter().filter(|&&i| !repeated[i]).count();
                groups.push(
                    json!({"id":first,"key":brief(&before[col]),"columns":columns,"records":records,
                    "count":count,"total":ids.len()}),
                );
                if left == 0 {
                    break;
                }
                skip = 0;
            }
        }
        if repeated.contains(&true) {
            let mut flags = repeated.into_iter();
            self.rows.retain(|_| flags.next() != Some(true));
            self.bytes = self.rows.iter().flat_map(|(_, r)| r).map(String::len).sum();
        }
        Ok(
            json!({"rows":rows,"exact":exact,"changed":changed,"blank":blank,"distinct":distinct,
            "matches":matches,"conflicts":conflicts,"disputed":disputed.len(),"groups":groups,"pages":pages}),
        )
    }
    fn resolve(&mut self, groups: &BTreeMap<usize, Vec<usize>>, choices: &Value, omit: &mut [bool]) -> Result<()> {
        let missing = || FfError::invalid("Choose a row or keep the different rows for each disputed value.");
        let picks = choices
            .as_object()
            .filter(|p| p.len() == groups.len())
            .ok_or_else(missing)?;
        for (&first, ids) in groups {
            let choice = picks.get(&first.to_string()).ok_or_else(missing)?;
            if choice == "all" {
                continue;
            }
            let keep = choice
                .as_u64()
                .and_then(|id| usize::try_from(id).ok())
                .filter(|i| ids.contains(i))
                .ok_or_else(missing)?;
            // Keep the key's position but use the selected record, including its source.
            self.rows.swap(first, keep);
            for &i in ids {
                omit[i] = i != first;
            }
        }
        Ok(())
    }
    fn add_source(&mut self, names: &[String]) -> Result<()> {
        if self.names.len() >= 1024 || (self.names.len() + 1) * self.rows.len() > 2_100_000 {
            return Err(limit());
        }
        let mut heading = String::from("Source file");
        let mut n = 1;
        while self.names.contains(&heading) {
            n += 1;
            heading = format!("Source file {n}");
        }
        self.names.push(heading);
        for (origin, row) in &mut self.rows {
            let text = origin.file.map_or("Multiple files", |i| names[i as usize].as_str());
            self.bytes += text.len();
            if self.bytes > 48 << 20 {
                return Err(limit());
            }
            row.push(text.into());
        }
        Ok(())
    }
    fn save(&self, path: &Path) -> Result<()> {
        let mut writer = BufWriter::new(File::create(path)?);
        for row in std::iter::once(&self.names).chain(self.rows.iter().map(|(_, r)| r)) {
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
        let mut seen = HashSet::new();
        let mut names = Vec::new();
        for input in std::iter::once(source).chain(files) {
            #[cfg(unix)]
            let identity = {
                use std::os::unix::fs::MetadataExt;
                let meta = std::fs::metadata(&input.path)?;
                (meta.dev(), meta.ino())
            };
            #[cfg(not(unix))]
            let identity = input.path.canonicalize()?;
            if !seen.insert(identity) {
                return Err(duplicate());
            }
            names.push(input.name.clone());
        }
        // Separate folders can both contain a file called orders.csv. Never expose paths.
        if names.iter().collect::<HashSet<_>>().len() != names.len() {
            for (i, name) in names.iter_mut().enumerate() {
                *name = format!("{}. {name}", i + 1);
            }
        }
        self.run("table.view", source, p, None)?;
        let a = self.0.as_ref().ok_or_else(bad)?;
        let head = a.heading.checked_sub(1).ok_or_else(keyed)?;
        let mut data = Table::read(
            &a.store,
            a.order[head] as usize,
            a.order[a.heading..].iter().map(|&i| i as usize),
            &a.cols,
            0,
        )?;
        let mut counts = vec![None; names.len()];
        counts[0] = Some(data.rows.len());
        for step in steps {
            data = data.step(step, files, &mut counts)?
        }
        if counts.contains(&None) {
            return Err(bad());
        }
        // Catch edits and view changes between preview and save, including rows outside the sample.
        let mut hash = DefaultHasher::new();
        for key in [
            "steps",
            "sheet",
            "query",
            "version",
            "revision",
            "repeatKey",
            "removeExact",
            "sourceColumn",
        ] {
            p[key].hash(&mut hash);
        }
        names.hash(&mut hash);
        counts.hash(&mut hash);
        data.names.hash(&mut hash);
        data.rows.hash(&mut hash);
        let stamp = format!("{:016x}", hash.finish());
        if (out.is_some() || p.get("conflictPage").is_some())
            && p.get("reviewed").is_some_and(|v| v.as_str() != Some(stamp.as_str()))
        {
            return Err(FfError::invalid(
                "The result changed. Preview the steps again before saving.",
            ));
        }
        let mut reply = json!({"inputs":counts,"version":p["version"],"stamp":stamp});
        if !files.is_empty() {
            reply["labels"] = json!(names);
            reply["review"] = data.review(p, out.is_some())?;
            if p["sourceColumn"] == true {
                data.add_source(&names)?;
            }
        }
        reply["headings"] = json!(preview(&data.names));
        reply["sample"] = json!(data
            .rows
            .iter()
            .take(6)
            .map(|(_, row)| preview(row))
            .collect::<Vec<_>>());
        reply["count"] = json!(data.rows.len());
        let reply = bounded(reply)?;
        if let Some(path) = out {
            data.save(path)?
        }
        Ok(reply)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn csv(dir: &Path, name: &str, text: &str) -> Input {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        Input {
            path,
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_active_file_and_each_extra_are_counted_only_once_even_under_another_handle() {
        let dir = tempfile::tempdir().unwrap();
        let a = csv(dir.path(), "orders.csv", "ID,Total\n001,12.30\n");
        let b = csv(dir.path(), "more.csv", "ID,Total\n002,14.30\n");
        let out = dir.path().join("copy.csv");
        let mut win = Window::default();
        let one = json!({"steps":[{"op":"append","sources":[0]}]});
        let two = json!({"steps":[{"op":"append","sources":[0]},{"op":"append","sources":[1]}]});
        assert_eq!(
            win.shape(&a, std::slice::from_ref(&a), &one, Some(&out)),
            Err(duplicate())
        );
        assert_eq!(win.shape(&a, &[b.clone(), b], &two, Some(&out)), Err(duplicate()));
        #[cfg(unix)]
        {
            let alias = Input {
                path: dir.path().join("alias.csv"),
                name: "alias.csv".into(),
                ..Default::default()
            };
            std::fs::hard_link(&a.path, &alias.path).unwrap();
            assert_eq!(win.shape(&a, &[alias], &one, Some(&out)), Err(duplicate()));
        }
        assert!(!out.exists());
    }

    #[test]
    fn identical_names_in_separate_folders_keep_their_own_rows_without_exposing_paths() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let a = csv(first.path(), "list.csv", "ID,Team\n007,A\n008,B\n009,A\n");
        let b = csv(second.path(), "list.csv", "ID,Team\n009,A\n008,B\n");
        let p = json!({"query":{"filters":[{"col":2,"op":"equals","value":"A"}]},
            "steps":[{"op":"append","sources":[0]}],"sourceColumn":true});
        let v = Window::default().shape(&a, &[b], &p, None).unwrap();
        assert_eq!(v["inputs"], json!([2, 2]));
        assert_eq!(v["labels"], json!(["1. list.csv", "2. list.csv"]));
        assert_eq!(v["review"]["exact"], 1);
        assert_eq!(v["review"]["matches"][0]["first"], json!({"file":0,"row":4}));
        assert_eq!(v["sample"][2], json!(["009", "A", "2. list.csv"]));
    }

    #[test]
    fn campaign_repeats_are_optional_and_changed_consent_survives_the_clean_copy() {
        let dir = tempfile::tempdir().unwrap();
        let april = csv(
            dir.path(),
            "April.csv",
            concat!(
                "ID,Consent\n0001,yes\n0002,yes\n0003,yes\n0004,yes\n0005,yes\n",
                "0006,yes\n0007,yes\n0008,yes\n0009,yes\n0010,yes\n"
            ),
        );
        let text = "ID,Consent\n0007,yes\n0008,yes\n0009,yes\n0010,yes\n0011,no\n0012,no\n0013,no\n0014,no\n";
        let files = [csv(dir.path(), "May.csv", text)];
        let mut win = Window::default();
        let mut p = json!({"steps":[{"op":"append","sources":[0]}],"repeatKey":"ID","sourceColumn":true});
        let all = win.shape(&april, &files, &p, None).unwrap();
        assert_eq!(all["inputs"], json!([10, 8]));
        assert_eq!(all["count"], 18);
        assert_eq!(all["review"]["exact"], 4);
        assert_eq!(all["review"]["distinct"], 14);
        assert_eq!(all["review"]["changed"], 0);
        assert_eq!(
            all["review"]["matches"][0],
            json!({"first":{"file":0,"row":8},"again":{"file":1,"row":2},"values":["0007","yes"]})
        );
        p["removeExact"] = json!(true);
        let clean = win.shape(&april, &files, &p, None).unwrap();
        assert_eq!(clean["count"], 14);
        p["reviewed"] = clean["stamp"].clone();
        let out = dir.path().join("combined.csv");
        win.shape(&april, &files, &p, Some(&out)).unwrap();
        let saved = std::fs::read_to_string(&out).unwrap();
        assert_eq!(saved.lines().count(), 15);
        assert_eq!(saved.matches("\"yes\"").count(), 10);
        assert!(saved.contains("\"0007\",\"yes\",\"April.csv\""));
        assert!(saved.contains("\"0014\",\"no\",\"May.csv\""));

        // A changed row outside the first six must invalidate the reviewed result.
        std::fs::write(&files[0].path, text.replace("0010,yes", "0010,no")).unwrap();
        let next = dir.path().join("next.csv");
        assert!(win.shape(&april, &files, &p, Some(&next)).is_err());
        assert!(!next.exists());
        let changed = win.shape(&april, &files, &p, None).unwrap();
        assert_eq!(changed["count"], 15);
        assert_eq!(changed["review"]["exact"], 3);
        assert_eq!(changed["review"]["changed"], 1);
        assert_eq!(
            changed["review"]["conflicts"][0],
            json!({"first":{"file":0,"row":11},"again":{"file":1,"row":5},"key":"0010","column":"Consent","before":"yes","after":"no"})
        );
        p["reviewed"] = changed["stamp"].clone();
        assert!(win.shape(&april, &files, &p, Some(&next)).is_err());
        assert!(!next.exists());
        p["resolutions"] = json!("all");
        win.shape(&april, &files, &p, Some(&next)).unwrap();
        let saved = std::fs::read_to_string(next).unwrap();
        assert!(saved.contains("\"0010\",\"yes\",\"April.csv\""));
        assert!(saved.contains("\"0010\",\"no\",\"May.csv\""));
    }

    #[test]
    fn a_choice_keeps_only_the_selected_source_record_even_with_repeats_and_other_disputes() {
        let dir = tempfile::tempdir().unwrap();
        let a = csv(
            dir.path(),
            "A.csv",
            "ID,Consent,Team\n0007,Yes,A\n0008,Yes,A\n0007,Yes,A\n",
        );
        let text = "ID,Consent,Team\n0007,No,B\n0008,No,B\n0007,No,C\n0007,No,C\n0009,Yes,D\n";
        let files = [csv(dir.path(), "B.csv", text)];
        let mut win = Window::default();
        let mut p = json!({"steps":[{"op":"append","sources":[0]}],"repeatKey":"ID","sourceColumn":true});
        let out = dir.path().join("clean.csv");
        for remove in [false, true] {
            p["removeExact"] = json!(remove);
            let preview = win.shape(&a, &files, &p, None).unwrap();
            let review = &preview["review"];
            assert_eq!(review["disputed"], 2);
            assert_eq!(review["groups"][0]["key"], "0007");
            assert_eq!(review["groups"][0]["columns"], json!(["Consent", "Team"]));
            assert_eq!(
                review["groups"][0]["records"][4],
                json!({"id":6,"origin":{"file":1,"row":5},"values":["No","C"]})
            );
            p["reviewed"] = preview["stamp"].clone();
            for invalid in [
                json!({"0":6}),
                json!({"0":4,"1":"all"}),
                json!({"0":99,"1":1}),
                json!({"0":6,"1":1,"7":"all"}),
            ] {
                p["resolutions"] = invalid;
                assert!(win.shape(&a, &files, &p, Some(&out)).is_err());
                assert!(!out.exists());
            }
            p["resolutions"] = json!({"0":6,"1":"all"});
            let saved = win.shape(&a, &files, &p, Some(&out)).unwrap();
            assert_eq!(saved["count"], 4);
            assert_eq!(saved["sample"][0], json!(["0007", "No", "C", "B.csv"]));
            let csv = std::fs::read_to_string(&out).unwrap();
            assert_eq!(csv.matches("0007").count(), 1);
            assert_eq!(csv.matches("0008").count(), 2);
            assert!(csv.contains("\"0007\",\"No\",\"C\",\"B.csv\""));
            std::fs::remove_file(&out).unwrap();
        }
        std::fs::write(&files[0].path, text.replace("0009,Yes", "0009,No")).unwrap();
        assert!(win.shape(&a, &files, &p, Some(&out)).is_err());
        assert!(!out.exists());
    }

    #[test]
    fn all_records_are_reachable_when_a_key_spans_pages_and_the_example_list_is_full() {
        let dir = tempfile::tempdir().unwrap();
        let a = csv(dir.path(), "A.csv", "ID,Choice\n007,first\n7,first\n");
        let mut text = String::from("ID,Choice\n");
        for i in 1..=25 {
            text.push_str(&format!("007,option {i}\n"));
        }
        text.push_str("7,last\n");
        let files = [csv(dir.path(), "B.csv", &text)];
        let mut win = Window::default();
        let mut p = json!({"steps":[{"op":"append","sources":[0]}],"repeatKey":"ID"});
        let preview = win.shape(&a, &files, &p, None).unwrap();
        assert_eq!(preview["review"]["pages"], 2);
        p["reviewed"] = preview["stamp"].clone();
        p["conflictPage"] = json!(1);
        let next = win.shape(&a, &files, &p, None).unwrap();
        let groups = &next["review"]["groups"];
        assert_eq!(groups[0]["id"], 0);
        assert_eq!(groups[0]["records"][1]["values"], json!(["option 25"]));
        assert_eq!(groups[1]["key"], "7");
        p["resolutions"] = json!({"0":groups[0]["records"][1]["id"],"1":1});
        let out = dir.path().join("clean.csv");
        let saved = win.shape(&a, &files, &p, Some(&out)).unwrap();
        assert_eq!(saved["sample"], json!([["007", "option 25"], ["7", "first"]]));
        std::fs::write(&files[0].path, text.replace("option 25", "changed")).unwrap();
        assert!(win.shape(&a, &files, &p, None).is_err());
    }

    #[test]
    fn the_full_row_matters_and_blank_keys_do_not_link_unrelated_records() {
        let dir = tempfile::tempdir().unwrap();
        let a = csv(
            dir.path(),
            "list.csv",
            "ID,Source file,A,B,C,D,E,F,Note\n001,old,a,b,c,d,e,f,first\n,old,a,b,c,d,e,f,one\n",
        );
        let b = csv(
            dir.path(),
            "=other.csv",
            concat!(
                "ID,Source file,A,B,C,D,E,F,Note\n001,old,a,b,c,d,e,f,last\n",
                "1,old,a,b,c,d,e,f,first\n,old,a,b,c,d,e,f,two\n"
            ),
        );
        let mut p =
            json!({"steps":[{"op":"append","sources":[0]}],"repeatKey":"ID","sourceColumn":true,"removeExact":true});
        let out = dir.path().join("combined.csv");
        let mut win = Window::default();
        p["reviewed"] = win.shape(&a, std::slice::from_ref(&b), &p, None).unwrap()["stamp"].clone();
        p["resolutions"] = json!("all");
        let v = win.shape(&a, &[b], &p, Some(&out)).unwrap();
        assert_eq!(v["count"], 5);
        assert_eq!(v["review"]["exact"], 0);
        assert_eq!(v["review"]["blank"], 2);
        assert_eq!(v["review"]["distinct"], 2);
        assert_eq!(v["review"]["changed"], 1);
        assert_eq!(v["review"]["conflicts"][0]["column"], "Note");
        let saved = std::fs::read_to_string(out).unwrap();
        assert!(saved.contains("\"Source file 2\""));
        assert!(saved.contains("\"'=other.csv\""));
    }

    #[test]
    fn reshape_steps_reorder_columns_group_names_and_join_selected_inputs() {
        let dir = tempfile::tempdir().unwrap();
        let f = csv(dir.path(), "sales.csv", "Campus,Jan,Feb\nCork,8,7\nCork.,6,5\n");
        let g = csv(dir.path(), "list.csv", "Campus,Zone\nCork,West\n");
        let h = csv(dir.path(), "more.csv", "Campus,Jan,Feb\nDublin,4,3\n");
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
