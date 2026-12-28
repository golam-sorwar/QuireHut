//! Run a trusted, explicitly selected project against loopback servers only.
use super::{canonical_input, scratch, worker};
use ff_core::{
    protocol::{Answer, Ask},
    secrets::Secrets,
    ApiCheck, ApiField, ApiProject, ApiRequest, FfError, Result,
};
use ff_jobs::Viewer;
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashMap},
    io::Write,
    path::PathBuf,
    rc::Rc,
};

fn invalid() -> FfError {
    FfError::invalid("Check the API project, selected environment and local server addresses.")
}
fn missing() -> FfError {
    FfError::invalid("Set the missing QUIREHUT_SECRET_ variable or check the project variables.")
}
type Variables = HashMap<String, Variable>;
#[derive(Clone, Default)]
struct Variable {
    text: String,
    secret: bool,
    /// From an answer or a table. Braces in it are text, so that an answer can never name a secret and receive it.
    as_is: bool,
}
impl Variable {
    fn as_is(text: String) -> Self {
        Self {
            text,
            as_is: true,
            ..Self::default()
        }
    }
}

fn secret(name: &str) -> Result<String> {
    let key: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    std::env::var(format!("QUIREHUT_SECRET_{key}"))
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or_else(missing)
}
/// How many variables may follow each other inside their values.
const DEEPEST: usize = 16;

#[derive(Clone, Copy)]
enum Fault {
    Missing,
    Invalid,
}
impl From<Fault> for FfError {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Missing => missing(),
            Fault::Invalid => invalid(),
        }
    }
}
type Filled<T> = std::result::Result<T, Fault>;

/// The next name between double braces, with the text in front of it and behind it. As in the app, what cannot be a name
/// stays text.
fn next_name(text: &str) -> Option<(&str, &str, &str)> {
    let mut from = 0;
    loop {
        let open = from + text[from..].find("{{")?;
        let tail = &text[open + 2..];
        let end = tail.find(['{', '}'])?;
        let name = tail[..end].trim();
        let after = tail[end..].strip_prefix("}}");
        if let Some(after) =
            after.filter(|_| !name.is_empty() && !name.contains(['\r', '\n']) && name.encode_utf16().count() <= 128)
        {
            return Some((&text[..open], name, after));
        }
        // Three braces in a row can still end with the two that a name starts with.
        from = open + 1;
    }
}

/// Fills in variables, and those inside their values. The value of each is worked out once, however often it is used.
struct Reader<'a> {
    variables: &'a Variables,
    /// How many variables follow each other from this one on. A circle never ends, so it is found as a chain that is too long.
    chain: HashMap<&'a str, usize>,
    /// Each value that was read, and whether it holds a secret.
    done: HashMap<&'a str, (Filled<Rc<str>>, bool)>,
    left: usize,
}
impl<'a> Reader<'a> {
    fn new(variables: &'a Variables) -> Self {
        let mut chain: HashMap<_, _> = variables.keys().map(|name| (name.as_str(), 1)).collect();
        let mut longer: Vec<(&str, Vec<&str>)> = variables
            .iter()
            .filter(|(_, variable)| !variable.as_is)
            .map(|(name, variable)| {
                let mut inner = vec![];
                let mut rest = variable.text.as_str();
                while let Some((_, next, after)) = next_name(rest) {
                    inner.push(next);
                    rest = after;
                }
                (name.as_str(), inner)
            })
            .collect();
        for n in 2..=DEEPEST + 1 {
            longer.retain(|(_, inner)| inner.iter().any(|next| chain.get(next).is_some_and(|c| *c >= n - 1)));
            for (name, _) in &longer {
                chain.insert(name, n);
            }
        }
        Self {
            variables,
            chain,
            done: HashMap::new(),
            left: 8 << 20,
        }
    }

    fn fill(&mut self, text: &str) -> Filled<String> {
        self.fill_open(text).0
    }

    /// The filled in text, and whether a secret is a part of it.
    fn fill_open(&mut self, text: &str) -> (Filled<String>, bool) {
        let mut rest = text;
        let mut out = String::new();
        let mut secret = false;
        while let Some((before, name, after)) = next_name(rest) {
            let (value, holds) = self.read(name);
            secret |= holds;
            let value = match value {
                Ok(value) => value,
                Err(fault) => return (Err(fault), secret),
            };
            let Some(left) = self.left.checked_sub(value.len() + 16) else {
                return (Err(Fault::Invalid), secret);
            };
            self.left = left;
            out.push_str(before);
            out.push_str(&value);
            if out.len() > 1 << 20 {
                return (Err(Fault::Invalid), secret);
            }
            rest = after;
        }
        out.push_str(rest);
        (Ok(out), secret)
    }

    fn read(&mut self, name: &str) -> (Filled<Rc<str>>, bool) {
        let Some((name, variable)) = self.variables.get_key_value(name) else {
            return (Err(Fault::Missing), false);
        };
        if let Some(known) = self.done.get(name.as_str()) {
            return known.clone();
        }
        let (value, secret) = if variable.as_is {
            (Ok(variable.text.as_str().into()), false)
        } else if self.chain[name.as_str()] > DEEPEST {
            (Err(Fault::Invalid), false)
        } else {
            let (value, secret) = self.fill_open(&variable.text);
            (value.map(Into::into), secret)
        };
        let result = (value, secret || variable.secret);
        self.done.insert(name, result.clone());
        result
    }

    /// Whether the project shows this text as it is, as the value of a plain variable.
    fn shows(&mut self, text: &str) -> bool {
        let (variables, left) = (self.variables, self.left);
        let shown = variables
            .iter()
            .filter(|(_, v)| !v.secret && !v.text.is_empty())
            .any(|(name, v)| v.text == text || matches!(self.read(name), (Ok(value), false) if &*value == text));
        // Looking is not sending.
        self.left = left;
        shown
    }
    /// Keeps a secret out of what is captured: as it was entered and as it is sent. One that only names other variables says
    /// nothing by itself, and what a plain variable holds as well is no secret.
    fn hide(&mut self, entered: &str, hidden: &mut Hidden) {
        if next_name(entered).is_none() {
            hidden.extend((!entered.is_empty()).then(|| entered.to_owned()));
            return;
        }
        let mut rest = entered;
        let mut words = false;
        while let Some((before, _, after)) = next_name(rest) {
            words |= !before.trim().is_empty();
            rest = after;
        }
        if words || !rest.trim().is_empty() {
            hidden.insert(entered.to_owned());
        }
        if let Ok(value) = self.fill(entered) {
            if !value.trim().is_empty() && !self.shows(&value) && !self.shows(value.trim()) {
                hidden.insert(value);
            }
        }
    }
}

fn basic(name: Option<&str>, password: &str) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine};
    STANDARD.encode(format!("{}:{password}", name.unwrap_or_default()))
}
/// What must not be captured, before the variables in it are filled in.
#[derive(Default)]
struct Entered {
    secrets: BTreeSet<String>,
    /// The name and the password of each basic sign-in, which are sent in letters of their own.
    pairs: BTreeSet<(Option<String>, String)>,
}
impl Entered {
    fn hide(&self, reader: &mut Reader, hidden: &mut Hidden) {
        for text in &self.secrets {
            reader.hide(text, hidden);
        }
        for (name, password) in &self.pairs {
            if let Ok(password) = reader.fill(password) {
                hidden.insert(basic(name.as_deref(), &password));
            }
        }
    }
}
/// Every secret of the project that is set, as it was entered. An answer can hold one before a request uses it.
fn entered(project: &ApiProject, variables: &Variables) -> Entered {
    let own = |field: &ApiField| match field {
        ApiField::Secret { name } => Some(name.clone()),
        ApiField::Plain { .. } => None,
    };
    let fields = project
        .requests
        .iter()
        .flat_map(|r| r.query.iter().chain(&r.headers).chain(r.fields.iter().flatten()));
    let slots = project
        .requests
        .iter()
        .map(|r| &r.sign_in)
        .chain(project.groups.iter().flatten().map(|g| &g.sign_in));
    let slots: Vec<_> = slots.flatten().filter(|s| s.kind != "none").collect();
    let pairs = slots
        .iter()
        .filter(|s| s.kind == "basic")
        .filter_map(|s| Some((s.username.clone(), secret(&s.slot).ok()?)))
        .collect();
    let secrets = fields
        .filter_map(own)
        .chain(slots.iter().map(|s| s.slot.clone()))
        .filter_map(|name| secret(&name).ok())
        .chain(variables.values().filter(|v| v.secret).map(|v| v.text.clone()))
        .collect();
    Entered { secrets, pairs }
}
type Hidden = BTreeSet<String>;

fn prepare(project: &ApiProject, index: usize, vars: &mut Reader, hidden: &mut Hidden) -> Result<ApiRequest> {
    let mut r = project.requests[index].clone();
    r.address = vars.fill(&r.address)?;
    ff_mail::local_client::location(&r.address)?;
    r.body = vars.fill(&r.body)?;
    if let Some(value) = &mut r.variables {
        *value = vars.fill(value)?;
    }
    for field in r
        .query
        .iter_mut()
        .chain(&mut r.headers)
        .chain(r.fields.iter_mut().flatten())
    {
        *field = match field {
            ApiField::Plain { name, value } => ApiField::Plain {
                name: vars.fill(name)?,
                value: vars.fill(value)?,
            },
            ApiField::Secret { name } => {
                // A secret can use variables here as it can in the app.
                let entered = secret(name)?;
                vars.hide(&entered, hidden);
                let value = vars.fill(&entered)?;
                ApiField::Plain {
                    name: name.clone(),
                    value,
                }
            }
        };
    }
    let folder = project
        .folders
        .as_ref()
        .and_then(|f| f.get(index))
        .map_or(&[][..], Vec::as_slice);
    let sign = r.sign_in.as_ref().or_else(|| {
        project
            .groups
            .iter()
            .flatten()
            .filter(|g| g.sign_in.is_some() && folder.starts_with(&g.path))
            .max_by_key(|g| g.path.len())
            .and_then(|g| g.sign_in.as_ref())
    });
    if let Some(s) = sign.filter(|s| s.kind != "none") {
        let entered = secret(&s.slot)?;
        vars.hide(&entered, hidden);
        let slot = vars.fill(&entered)?;
        let (name, value) = match s.kind.as_str() {
            "key" => (s.header.as_deref().unwrap_or("X-API-Key"), slot),
            "bearer" => {
                let value = format!("Bearer {slot}");
                hidden.insert(value.clone());
                ("Authorization", value)
            }
            "basic" => {
                let token = basic(s.username.as_deref(), &slot);
                hidden.insert(token.clone());
                ("Authorization", format!("Basic {token}"))
            }
            _ => {
                return Err(FfError::invalid(
                    "Use a local API key, Basic or Bearer slot for this command.",
                ))
            }
        };
        r.headers
            .retain(|f| !matches!(f,ApiField::Plain{name:key,..} if key.eq_ignore_ascii_case(name)));
        r.headers.push(ApiField::Plain {
            name: name.into(),
            value,
        });
    }
    Ok(r)
}

fn kind(node: &Value) -> &'static str {
    match node {
        Value::String(_) => "string",
        Value::Object(_) => "object",
        Value::Array(_) => "array",
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
    }
}
fn fits(node: &Value, schema: &Value, depth: usize, budget: &mut usize) -> bool {
    if depth > 64 || *budget == 0 {
        return false;
    }
    *budget -= 1;
    let Some(rule) = schema.as_object() else { return false };
    if rule.keys().any(|k| {
        !matches!(
            k.as_str(),
            "$schema" | "title" | "description" | "type" | "properties" | "items" | "required" | "additionalProperties"
        )
    }) {
        return false;
    }
    if let Some(expected) = schema.get("type") {
        let one = |v: &Value| v == kind(node) || (v == "integer" && node.as_f64().is_some_and(|n| n.fract() == 0.0));
        if !one(expected) && !expected.as_array().is_some_and(|a| a.iter().any(one)) {
            return false;
        }
    }
    if let (Some(list), Some(items)) = (node.as_array(), schema.get("items")) {
        return list.iter().all(|v| fits(v, items, depth + 1, budget));
    }
    if let Some(fields) = node.as_object() {
        if let Some(required) = schema.get("required") {
            if !required
                .as_array()
                .is_some_and(|a| a.iter().all(|key| key.as_str().is_some_and(|k| fields.contains_key(k))))
            {
                return false;
            }
        }
        for (name, item) in fields {
            match schema.get("properties").and_then(|p| p.get(name)) {
                Some(r) if !fits(item, r, depth + 1, budget) => return false,
                None if schema.get("additionalProperties") == Some(&Value::Bool(false)) => return false,
                _ => {}
            }
        }
    }
    true
}

struct Report {
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    status: u16,
    elapsed: u128,
}
impl Write for Report {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.body.len() <= 2 << 20 {
            self.body.extend_from_slice(buf)
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Report {
    fn evaluate(&self, checks: &[ApiCheck], vars: &mut Variables, hidden: &Hidden) -> bool {
        if checks.is_empty() {
            return (200..300).contains(&self.status);
        }
        let doc = if self.body.len() <= 2 << 20 {
            serde_json::from_slice::<Value>(&self.body).ok()
        } else {
            None
        };
        let known = Secrets::new(if checks.iter().any(|c| c.kind == "capture") {
            hidden.iter().collect()
        } else {
            vec![]
        });
        checks.iter().all(|c| {
            let mut node = doc.as_ref();
            if !c.field.is_empty() {
                for part in ff_core::field_steps(&c.field) {
                    node = node.and_then(|v| {
                        if v.is_array() {
                            v.get(part.parse::<usize>().ok()?)
                        } else {
                            v.get(&part)
                        }
                    });
                }
            }
            let value = c.value.as_str();
            let number = value.parse().ok();
            match c.kind.as_str() {
                "status" => Some(u128::from(self.status)) == number,
                "time" => number.is_some_and(|n| self.elapsed <= n),
                "header" => self
                    .headers
                    .iter()
                    .any(|(name, v)| name.eq_ignore_ascii_case(c.field.trim()) && v == value),
                "exists" => node.is_some(),
                "count" => node
                    .and_then(Value::as_array)
                    .is_some_and(|a| Some(a.len() as u128) == number),
                "kind" => node.is_some_and(|n| kind(n) == value),
                "schema" => node.is_some_and(|n| {
                    value.len() <= 65536 && serde_json::from_str(value).is_ok_and(|s| fits(n, &s, 0, &mut 250000))
                }),
                _ => node.is_some_and(|n| {
                    let text = n.as_str().map_or_else(|| n.to_string(), str::to_owned);
                    match c.kind.as_str() {
                        "equals" => text == value,
                        "contains" => !value.is_empty() && text.contains(value),
                        "capture"
                            if !n.is_null()
                                && !n.is_object()
                                && !n.is_array()
                                && !text.is_empty()
                                && text.len() <= 4096
                                && !known.held_by(&text)
                                && !value.is_empty()
                                && value.len() <= 128
                                && value.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
                                && !["token", "key", "secret", "password", "auth", "cookie"]
                                    .iter()
                                    .any(|word| {
                                        // The names themselves, because a path can write a letter in another way.
                                        let steps = ff_core::field_steps(&c.field);
                                        let mut names = steps.iter().map(String::as_str).chain([value]);
                                        names.any(|s| s.to_ascii_lowercase().contains(word))
                                    }) =>
                        {
                            vars.insert(value.to_owned(), Variable::as_is(text));
                            true
                        }
                        _ => false,
                    }
                }),
            }
        })
    }
}

#[derive(clap::Args)]
pub(super) struct Options {
    file: PathBuf,
    #[arg(long)]
    environment: Option<String>,
    /// Approve writes to an environment marked as protected.
    #[arg(long)]
    allow_writes: bool,
    /// Run once per row of this CSV, TSV or XLSX file. Use column headings as variable names.
    #[arg(long)]
    data: Option<PathBuf>,
    /// Use a named worksheet in the data file.
    #[arg(long, requires = "data")]
    sheet: Option<String>,
    /// Save a new JUnit XML file containing only row and request numbers, timing and outcomes.
    #[arg(long)]
    junit: Option<PathBuf>,
}

fn table_error() -> FfError {
    FfError::invalid("Choose a CSV, TSV or XLSX file with unique headings, up to 8 MiB and 10,000 requests in total.")
}

fn records(viewer: &Viewer, options: &Options, count: usize, protected: &[&str]) -> Result<Vec<Variables>> {
    let Some(file) = &options.data else {
        return Ok(vec![Variables::new()]);
    };
    let input = canonical_input(file)?;
    let ext = input
        .path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "csv" | "tsv" | "xlsx")
        || (options.sheet.is_some() && ext != "xlsx")
        || input.path.metadata()?.len() > 8 << 20
    {
        return Err(table_error());
    }
    // Ask for row one as plain values. Header detection can rename duplicate
    // columns, which would otherwise mask ambiguous substitutions.
    let Answer::Tool(value)=viewer.ask(None,Ask::RunTool{
        kind:"data.import".into(),inputs:vec![input],out:None,
        params:json!({"options":ff_core::DataImportOptions {has_header:false,sheet:options.sheet.clone(),..Default::default()}}),
    }).map_err(|_|table_error())?.0 else {return Err(table_error());};
    let table: ff_core::DataTable = serde_json::from_value(value).map_err(|_| table_error())?;
    if table.rows.len() < 2 || (table.rows.len() - 1).saturating_mul(count) > 10000 {
        return Err(table_error());
    }
    let mut rows = table.rows.into_iter();
    let heading = rows.next().ok_or_else(table_error)?;
    let names: Vec<_> = heading.cells.iter().map(|n| n.trim()).collect();
    let mut seen = std::collections::HashSet::new();
    if names.is_empty()
        || names.len() > 256
        || names.iter().any(|name| {
            name.is_empty() || name.len() > 128 || name.contains(['{', '}']) || !seen.insert(name.to_ascii_lowercase())
        })
    {
        return Err(table_error());
    }
    if names.iter().any(|name| {
        let key = name.to_ascii_lowercase().replace(['-', '_', ' '], "");
        protected.iter().any(|slot| name.eq_ignore_ascii_case(slot))
            || [
                "token",
                "password",
                "passwd",
                "apikey",
                "authorization",
                "cookie",
                "secret",
                "sessionid",
                "privatekey",
            ]
            .iter()
            .any(|s| key.ends_with(s))
    }) {
        return Err(FfError::invalid(
            "Remove secret columns from the table. Use QUIREHUT_SECRET_ variables instead.",
        ));
    }
    rows.map(|row| {
        if row.cells.len() != names.len()
            || !row.doubtful.is_empty()
            || row.cells.iter().any(|cell| cell.len() > 1 << 20)
        {
            return Err(table_error());
        }
        Ok(names
            .iter()
            .map(|n| (*n).to_owned())
            .zip(row.cells.into_iter().map(Variable::as_is))
            .collect())
    })
    .collect()
}

#[derive(Default)]
struct Suite {
    tests: usize,
    failures: usize,
    errors: usize,
    skipped: usize,
    elapsed: u128,
    cases: String,
}
impl Suite {
    fn record(&mut self, row: usize, request: usize, result: Option<(u16, u128, bool)>) {
        self.tests += 1;
        let mut time = 0;
        let details = match result {
            Some((status, elapsed, passed)) => {
                time = elapsed;
                self.elapsed += time;
                println!(
                    "Row {row} · Request {request} · {status} · {elapsed} ms · {}",
                    if passed { "passed" } else { "failed" }
                );
                if passed {
                    ""
                } else {
                    self.failures += 1;
                    r#"<failure message="Response check failed"/>"#
                }
            }
            None => {
                self.skipped += 1;
                "<skipped/>"
            }
        };
        self.cases.push_str(&format!(
            r#"<testcase classname="Row {row}" name="Request {request}" time="{}.{:03}">{details}</testcase>"#,
            time / 1000,
            time % 1000
        ));
    }
    fn error(&mut self, row: usize, request: usize) {
        self.tests += 1;
        self.errors += 1;
        println!("Row {row} · Request {request} · Could not complete the local request.");
        self.cases.push_str(&format!(r#"<testcase classname="Row {row}" name="Request {request}" time="0"><error message="Local request could not be completed"/></testcase>"#));
    }
    fn xml(&self) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuite name="Local requests" tests="{}" failures="{}" errors="{}" skipped="{}" time="{}.{:03}">{}</testsuite>
"#,
            self.tests,
            self.failures,
            self.errors,
            self.skipped,
            self.elapsed / 1000,
            self.elapsed % 1000,
            self.cases
        )
    }
}

fn send(mut r: ApiRequest) -> Result<Report> {
    let body = ff_broker::ApiBody::for_cli(&r)?;
    if let Some(mime) = &body.content_type {
        if !r
            .headers
            .iter()
            .any(|f| matches!(f,ApiField::Plain{name,..} if name.eq_ignore_ascii_case("content-type")))
        {
            r.headers.push(ApiField::Plain {
                name: "Content-Type".into(),
                value: mime.clone(),
            })
        }
    }
    let length = body.length;
    let (mut report, status, elapsed) = ff_mail::local_client::send_stream(
        &r,
        body,
        length,
        || false,
        |headers| {
            Ok(Report {
                headers,
                body: vec![],
                status: 0,
                elapsed: 0,
            })
        },
    )?;
    report.status = status;
    report.elapsed = elapsed.as_millis();
    Ok(report)
}

pub(super) fn run(options: Options) -> Result<bool> {
    let file = &options.file;
    let env = options.environment.as_deref();
    if let Some(output) = &options.junit {
        let mut inputs = vec![file.clone()];
        inputs.extend(options.data.iter().cloned());
        super::refuse_output_alias(output, &inputs)?;
        if output.symlink_metadata().is_ok() {
            return Err(FfError::DestinationExists);
        }
    }
    let dir = scratch()?;
    let viewer = Viewer::new(worker()?, dir.0.clone());
    let Answer::Tool(data) = viewer
        .ask(
            None,
            Ask::RunTool {
                kind: "api.project.open".into(),
                inputs: vec![canonical_input(file)?],
                params: json!({}),
                out: None,
            },
        )?
        .0
    else {
        return Err(FfError::WorkerCrashed);
    };
    let project: ApiProject = serde_json::from_value(data).map_err(|_| invalid())?;
    let selected = project
        .environments
        .iter()
        .find(|e| env.is_none_or(|name| name == e.name))
        .ok_or_else(invalid)?;
    if selected.protected == Some(true)
        && !options.allow_writes
        && project
            .requests
            .iter()
            .any(|r| matches!(r.method.as_str(), "POST" | "PUT" | "PATCH" | "DELETE"))
    {
        return Err(FfError::invalid(
            "Review this protected environment. Add --allow-writes to approve changes.",
        ));
    }
    let mut vars = Variables::new();
    for f in &selected.variables {
        let (name, text, secret) = match f {
            ApiField::Plain { name, value } => (name, value.clone(), false),
            ApiField::Secret { name } => (name, secret(name)?, true),
        };
        vars.insert(
            name.trim().to_owned(),
            Variable {
                text,
                secret,
                as_is: false,
            },
        );
    }
    let protected: Vec<_> = selected
        .variables
        .iter()
        .filter_map(|field| match field {
            ApiField::Secret { name } => Some(name.trim()),
            ApiField::Plain { .. } => None,
        })
        .collect();
    let rows = records(&viewer, &options, project.requests.len(), &protected)?;
    let secrets = entered(&project, &vars);
    // What an answer may not be kept from: every secret as it was entered and as it is sent, for all requests and rows.
    let mut hidden = Hidden::default();
    let mut suite = Suite::default();
    for (row, values) in rows.into_iter().enumerate() {
        let mut context = vars.clone();
        context.extend(values);
        let mut failed = false;
        for i in 0..project.requests.len() {
            let (n, m) = (row + 1, i + 1);
            if failed {
                suite.record(n, m, None);
                continue;
            }
            let request = {
                let mut reader = Reader::new(&context);
                secrets.hide(&mut reader, &mut hidden);
                prepare(&project, i, &mut reader, &mut hidden)?
            };
            let checks = project
                .checks
                .as_ref()
                .and_then(|v| v.get(i))
                .map_or(&[][..], Vec::as_slice);
            if checks
                .iter()
                .any(|c| c.kind == "capture" && protected.iter().any(|slot| slot.eq_ignore_ascii_case(&c.value)))
            {
                return Err(invalid());
            }
            match send(request) {
                Ok(report) => {
                    let passed = report.evaluate(checks, &mut context, &hidden);
                    suite.record(n, m, Some((report.status, report.elapsed, passed)));
                    failed = !passed;
                }
                Err(_) => {
                    suite.error(n, m);
                    failed = true;
                }
            }
        }
    }
    if let Some(dest) = &options.junit {
        let output = dir.0.join("results.xml");
        let body = suite.xml();
        std::fs::write(&output, body.as_bytes())?;
        if std::fs::read(&output)? != body.as_bytes() {
            return Err(FfError::damaged("The local test report could not be checked."));
        }
        super::stage_publish(&output, dest, ff_core::recipe::Conflict::Skip)?;
    }
    Ok(suite.failures == 0 && suite.errors == 0)
}
