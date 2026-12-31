//! Read a single data file or pasted command in the worker. Return only a checked
//! project and fixed descriptions of what was left out, never raw input or script text.
mod checks;
mod curl;
mod fields;
pub(crate) mod samples;
#[cfg(test)]
mod tests;

use ff_convert::devtools::structured::{convert_structured, detect_duplicate_json_keys, StructuredFormat};
use ff_core::{
    protocol::Input, ApiCheck, ApiEnvironment, ApiField, ApiProject, ApiRequest, FfError, Result, SampleDefinition,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::Path,
};

const LIMIT: usize = 2 << 20;
const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "HEAD", "OPTIONS", "DELETE"];

fn invalid() -> FfError {
    FfError::invalid("Choose a supported collection or a single cURL request. Check for duplicate keys, unsafe addresses and unsupported options.")
}
fn text(x: &Value) -> &str {
    x.as_str().unwrap_or_default()
}
fn array(x: &Value) -> &[Value] {
    x.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// JSON or YAML with distinct names and a bounded size and depth.
fn document(source: &str) -> Result<Value> {
    let yaml;
    let json = if source.starts_with('{') {
        if !detect_duplicate_json_keys(source).map_err(|_| invalid())?.is_empty() {
            return Err(invalid());
        }
        source
    } else {
        yaml = convert_structured(source, StructuredFormat::Yaml, StructuredFormat::Json).map_err(|_| invalid())?;
        if yaml.warnings.iter().any(|w| w.code == "duplicate-key") || yaml.output.len() > 4 << 20 {
            return Err(invalid());
        }
        &yaml.output
    };
    serde_json::from_str(json).map_err(|_| invalid())
}

#[derive(Default)]
struct Import {
    name: String,
    variables: Vec<ApiField>,
    requests: Vec<ApiRequest>,
    folders: Vec<Vec<String>>,
    skipped: usize,
    locations: Vec<String>,
    omitted: usize,
    warnings: BTreeSet<&'static str>,
    bytes: usize,
}

impl Import {
    fn warn(&mut self, warning: &'static str) {
        self.warnings.insert(warning);
    }

    fn add(&mut self, raw: &Value, folder: &[String], title: &str, events: &Value) -> Result<()> {
        if self.requests.len() >= 2000 || folder.len() > 32 || !folder.iter().all(|s| fields::clean(s)) {
            return Err(invalid());
        }
        let method = raw
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("GET")
            .to_ascii_uppercase();
        if !METHODS.contains(&method.as_str()) {
            self.warn("Unsupported request methods were left out. Add a supported request manually.");
            return Ok(());
        }
        let name = if title.is_empty() || !fields::clean(title) {
            format!("Request {}", self.requests.len() + 1)
        } else {
            title.to_owned()
        };
        let mut r = ApiRequest {
            name,
            method,
            query: vec![],
            headers: vec![],
            body: String::new(),
            address: String::new(),
            format: "text".into(),
            fields: None,
            variables: None,
            timeout: None,
            checks: None,
            description: None,
            sign_in: None,
        };
        let url = if raw.is_string() { raw } else { &raw["url"] };
        let address = fields::request_url(url)?;
        self.address(&address, &mut r)?;
        if r.query.is_empty() {
            r.query = self.fields(
                url.get("query")
                    .or_else(|| raw.get("parameters"))
                    .unwrap_or(&raw["queryString"]),
            )?;
        }
        r.headers = self.fields(raw.get("header").unwrap_or(&raw["headers"]))?;
        r.headers.retain(|field| {
            let name = match field {
                ApiField::Plain { name, .. } | ApiField::Secret { name } => name,
            };
            !name.starts_with(':')
                && !matches!(
                    name.to_ascii_lowercase().as_str(),
                    "host" | "connection" | "content-length" | "transfer-encoding"
                )
        });
        if raw
            .get("auth")
            .or_else(|| raw.get("authentication"))
            .is_some_and(|auth| auth["type"] != "noauth" && !auth.is_null())
        {
            if !r
                .headers
                .iter()
                .any(|field| matches!(field,ApiField::Secret{name} if name.eq_ignore_ascii_case("Authorization")))
            {
                r.headers.push(ApiField::Secret {
                    name: "Authorization".into(),
                });
                self.omitted += 1;
            }
            self.warn("Sign-in settings need review. Fill the empty secret header or choose a sign-in method.");
        }
        self.body(raw, &mut r)?;
        let checks = checks::convert(
            events,
            Some(self.requests.len() + 1),
            &mut self.skipped,
            &mut self.locations,
        );
        r.checks = (!checks.is_empty()).then_some(checks);
        self.bytes += serde_json::to_vec(&(&r, folder)).map_err(|_| invalid())?.len();
        if self.bytes > 4 << 20 {
            return Err(invalid());
        }
        self.requests.push(r);
        self.folders.push(folder.to_vec());
        Ok(())
    }

    fn postman(&mut self, node: &Value, folder: &mut Vec<String>) -> Result<()> {
        if folder.len() > 32 {
            return Err(invalid());
        }
        if node.get("auth").is_some() {
            self.warn("Set up collection or folder sign-in again before sending.");
        }
        if node.get("event").is_some() {
            checks::convert(&node["event"], None, &mut self.skipped, &mut self.locations);
        }
        for item in array(&node["item"]) {
            let name = text(&item["name"]);
            if item["item"].is_array() {
                folder.push(name.into());
                self.postman(item, folder)?;
                folder.pop();
            } else {
                self.add(&item["request"], folder, name, &item["event"])?;
            }
        }
        Ok(())
    }

    fn insomnia(&mut self, resources: &[Value]) -> Result<()> {
        let parents: BTreeMap<_, _> = resources.iter().map(|r| (text(&r["_id"]), r)).collect();
        for r in resources.iter().filter(|r| r["_type"] == "request") {
            let mut path = vec![];
            let mut parent = text(&r["parentId"]);
            while let Some(group) = parents.get(parent) {
                if group["_type"] != "request_group" {
                    break;
                }
                let name = text(&group["name"]);
                if path.len() >= 32 || !fields::clean(name) {
                    return Err(invalid());
                }
                path.push(name.to_owned());
                parent = text(&group["parentId"]);
            }
            path.reverse();
            self.add(r, &path, text(&r["name"]), &Value::Null)?;
        }
        Ok(())
    }

    fn openapi(&mut self, root: &Value) -> Result<()> {
        if root.get("components").is_some() || root.get("security").is_some() {
            self.warn("Review security and shared schemas. Only requests and inline examples were imported.");
        }
        for (path, operations) in root["paths"].as_object().ok_or_else(invalid)? {
            if path.len() > 8192 || !path.starts_with('/') {
                return Err(invalid());
            }
            for (method, op) in operations.as_object().ok_or_else(invalid)? {
                if !METHODS.contains(&method.to_ascii_uppercase().as_str()) {
                    continue;
                }
                let server = [op, operations, root]
                    .iter()
                    .find_map(|value| value["servers"][0]["url"].as_str())
                    .unwrap_or_default();
                if server.len() > 2048 {
                    return Err(invalid());
                }
                let base = if server.is_empty() || server.starts_with('/') {
                    self.warn("No absolute server was supplied. Set the server variable before sending.");
                    format!("{{{{server}}}}{}", server.trim_end_matches('/'))
                } else {
                    server.trim_end_matches('/').replace('{', "{{").replace('}', "}}")
                };
                let path = path.replace('{', "{{").replace('}', "}}");
                let title = text(
                    op.get("summary")
                        .or_else(|| op.get("operationId"))
                        .unwrap_or(&Value::Null),
                );
                let tag = text(&op["tags"][0]);
                let folder: Vec<_> = (!tag.is_empty()).then(|| tag.to_owned()).into_iter().collect();
                let mut fields = vec![];
                let mut headers = vec![];
                for parameter in array(&operations["parameters"]).iter().chain(array(&op["parameters"])) {
                    let name = text(&parameter["name"]);
                    let value = parameter
                        .get("example")
                        .or_else(|| parameter["schema"].get("default"))
                        .cloned()
                        .unwrap_or_else(|| json!(format!("{{{{{name}}}}}")));
                    let field = json!({"name":name,"value":value});
                    match text(&parameter["in"]) {
                        "header" => headers.push(field),
                        "query" => fields.push(field),
                        "path" => {}
                        _ => self.warn("Some parameters were left out. Check each request before sending."),
                    }
                }
                let mut raw =
                    json!({"method":method,"url":format!("{base}{path}"),"parameters":fields,"headers":headers});
                if let Some(content) = op["requestBody"]["content"].as_object() {
                    if let Some((media, body)) = content.iter().next() {
                        if let Some(example) = body.get("example").or_else(|| body["schema"].get("example")) {
                            let body = if media.contains("json") {
                                example.to_string()
                            } else {
                                text(example).to_owned()
                            };
                            raw["body"] = json!({"raw":body,"mimeType":media});
                        } else {
                            self.warn("Some request bodies have no example. Enter them before sending.")
                        }
                    }
                }
                self.add(&raw, &folder, title, &Value::Null)?;
            }
        }
        Ok(())
    }

    fn read(&mut self, source: &str) -> Result<()> {
        let source = source.trim_start_matches('\u{feff}').trim();
        if curl::named(source) {
            let request = curl::request(source)?;
            if request["insecure"] == true {
                self.warn("The option -k was left out. Certificates are still checked.");
            }
            return self.add(&request, &[], "", &Value::Null);
        }
        let root = document(source)?;
        let title = text(root["info"].get("title").unwrap_or(&root["info"]["name"]));
        if !title.is_empty() && fields::clean(title) {
            self.name = title.into()
        }
        if root["item"].is_array() {
            self.variables = self.fields(&root["variable"])?;
            self.postman(&root, &mut vec![])?;
        } else if text(&root["openapi"]).starts_with("3.") {
            if root.to_string().contains("\"$ref\"") {
                self.warn("References were not followed. Check the fields against the API description.")
            }
            self.openapi(&root)?;
        } else if root["resources"].is_array() {
            self.insomnia(array(&root["resources"]))?;
        } else if root["log"]["entries"].is_array() {
            self.warn("HAR answers and browser cookies were left out. Review sign-in before sending.");
            for entry in array(&root["log"]["entries"]) {
                self.add(&entry["request"], &[], "", &Value::Null)?;
            }
        } else {
            return Err(invalid());
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Value> {
        if self.requests.is_empty() {
            return Err(invalid());
        }
        if self.skipped > 0 {
            self.warn("Unsupported scripts and checks were skipped. Add any missing checks manually.")
        }
        let project = ApiProject {
            name: if self.name.is_empty() {
                "Imported requests".into()
            } else {
                self.name
            },
            format: Some(3),
            folders: Some(self.folders),
            checks: None,
            conversations: None,
            groups: None,
            environments: vec![ApiEnvironment {
                name: "Imported".into(),
                variables: self.variables,
                protected: None,
            }],
            requests: self.requests,
            routes: vec![],
            samples: SampleDefinition {
                seed: 1,
                tables: vec![],
            },
        };
        // A token that is still there keeps the project from being saved, not from being looked at.
        project.check_opening()?;
        if serde_json::to_vec(&project).map_err(|_| invalid())?.len() > 4 << 20 {
            return Err(invalid());
        }
        Ok(
            json!({"project":project,"skippedScripts":self.skipped,"omitted":self.omitted,"warnings":self.warnings,"skipped":self.locations}),
        )
    }
}

pub(crate) fn import(inputs: &[Input], params: &Value) -> Result<Value> {
    let mut buffer = vec![];
    let source = match (inputs, params.get("text").and_then(Value::as_str)) {
        ([], Some(s)) => s,
        ([file], None) => {
            std::fs::File::open(&file.path)?
                .take((LIMIT + 1) as u64)
                .read_to_end(&mut buffer)?;
            std::str::from_utf8(&buffer).map_err(|_| invalid())?
        }
        _ => return Err(invalid()),
    };
    if source.len() > LIMIT {
        return Err(FfError::invalid("Choose a request collection up to 2 MiB."));
    }
    let mut imported = Import::default();
    imported.read(source)?;
    imported.finish()
}

pub(crate) fn guide(params: &Value, out: &Path) -> Result<Value> {
    let source = params["text"]
        .as_str()
        .filter(|s| s.len() <= LIMIT)
        .ok_or_else(invalid)?;
    let (bytes, warnings) = ff_convert::markup::to_pdf(source, true, 595.28, 841.89, 48.0)?;
    std::fs::write(out, &bytes)?;
    let saved = std::fs::read(out)?;
    if saved != bytes || ff_pdf::Doc::open(&saved, None)?.page_ids().is_empty() {
        return Err(FfError::damaged(
            "The API guide could not be verified. Choose another destination.",
        ));
    }
    Ok(json!({"bytes":saved.len(),"warnings":warnings.len()}))
}
