//! Linked sample tables from the schemas of an API description. Names, types, limits and choices are read.
//! Examples, defaults and descriptions are never copied, because they can hold real data.
use super::{array, document, fields::clean, invalid, text, Result, Value, LIMIT};
use ff_convert::devtools::{masking::key_sensitive, sample};
use ff_core::{protocol::Input, FfError, SampleChoice, SampleDefinition, SampleField, SampleKind, SampleTable};
use serde_json::{json, Map};
use std::{collections::BTreeMap, io::Read};

const TABLES: usize = 64;
const FIELDS: usize = 200;
/// Looks at one node. A small file can refer to the same schema again and again.
const STEPS: usize = 100_000;

struct Reader<'a> {
    schemas: &'a Map<String, Value>,
    left: usize,
    /// Set when a schema goes deeper than is read.
    deep: bool,
}

type Properties<'a> = BTreeMap<&'a str, &'a Value>;

impl<'a> Reader<'a> {
    fn step(&mut self) -> Result<()> {
        self.left = self.left.checked_sub(1).ok_or_else(invalid)?;
        Ok(())
    }

    /// The schema that a reference inside the same file leads to. Nothing outside the file is opened.
    fn target(&self, node: &'a Value) -> Option<(&'a str, &'a Value)> {
        let name = node["$ref"].as_str()?.strip_prefix("#/components/schemas/")?;
        self.schemas.get_key_value(name).map(|(k, v)| (k.as_str(), v))
    }

    /// The schema a field stands for: a reference, also one that is wrapped to make it optional.
    fn reference(&self, node: &'a Value) -> Option<&'a str> {
        if let Some((name, _)) = self.target(node) {
            return Some(name);
        }
        let list = ["allOf", "oneOf", "anyOf"]
            .iter()
            .find_map(|key| node[*key].as_array())?;
        let mut rest = list.iter().filter(|part| part["type"] != "null");
        let only = rest.next()?;
        if rest.next().is_some() {
            return None;
        }
        self.target(only).map(|(name, _)| name)
    }

    fn properties(&mut self, node: &'a Value, depth: usize, out: &mut Properties<'a>) -> Result<()> {
        self.step()?;
        if depth > 16 {
            self.deep = true;
            return Ok(());
        }
        if let Some((_, schema)) = self.target(node) {
            return self.properties(schema, depth + 1, out);
        }
        for part in array(&node["allOf"]) {
            self.properties(part, depth + 1, out)?;
        }
        for (name, schema) in node["properties"].as_object().into_iter().flatten() {
            self.step()?;
            out.insert(name, schema);
        }
        Ok(())
    }

    /// A reference to a simple type, such as a list of allowed words, is read like the type itself.
    fn simple(&mut self, mut node: &'a Value) -> Result<&'a Value> {
        for _ in 0..16 {
            self.step()?;
            match self.target(node) {
                Some((_, next)) => node = next,
                None => break,
            }
        }
        Ok(node)
    }
}

fn types(node: &Value) -> impl Iterator<Item = &str> {
    std::iter::once(&node["type"])
        .chain(array(&node["type"]))
        .filter_map(Value::as_str)
}

fn plain(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The state of an order or the code of a product is ordinary, unless the rest of the name says otherwise.
fn private(name: &str) -> bool {
    let word = plain(name);
    let rest = ["state", "states", "code", "codes"]
        .iter()
        .find_map(|end| word.strip_suffix(end));
    key_sensitive(name) && rest.is_none_or(key_sensitive)
}

fn named(name: &str, kind: SampleKind) -> SampleField {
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

fn key(name: &str, kind: SampleKind) -> SampleField {
    SampleField {
        unique: true,
        ..named(name, kind)
    }
}

/// Limits that the generator can keep: whole numbers, or two decimal places, and never the wrong way round.
fn bounded(mut field: SampleField, node: &Value, places: f64) -> SampleField {
    let limit = |name: &str| {
        node[name]
            .as_f64()
            .filter(|n| n.abs() <= 1e9 && ((n * places).round() - n * places).abs() < 1e-6)
    };
    let (low, high) = (limit("minimum"), limit("maximum"));
    if low.zip(high).is_some_and(|(low, high)| low > high) {
        return field;
    }
    field.min = low.or_else(|| high.filter(|n| *n < 0.0));
    field.max = high;
    field
}

fn scalar(name: &str, node: &Value) -> Option<SampleField> {
    use SampleKind::*;
    let word = plain(name);
    let mut field = match types(node).find(|kind| *kind != "null").unwrap_or_else(|| {
        // Older descriptions often leave the type of a list of words out.
        if node["enum"][0].is_string() {
            "string"
        } else {
            ""
        }
    }) {
        "string" => {
            let mut choices: Vec<SampleChoice> = vec![];
            for value in array(&node["enum"]).iter().map(text) {
                let fits = !value.is_empty() && value.len() <= 128 && clean(value);
                if fits && choices.len() < 100 && choices.iter().all(|c| c.value != value) {
                    choices.push(SampleChoice {
                        value: value.into(),
                        weight: 1,
                    });
                }
            }
            if choices.is_empty() {
                named(
                    name,
                    match text(&node["format"]) {
                        "date" | "date-time" => Date,
                        "uuid" => Uuid,
                        "email" => Email,
                        _ if word.ends_with("email") => Email,
                        _ if word.ends_with("phone") => Phone,
                        _ if word == "firstname" => FirstName,
                        _ if word == "lastname" => LastName,
                        _ if word.ends_with("company") => Company,
                        _ if word.ends_with("address") => Address,
                        _ => Text,
                    },
                )
            } else {
                SampleField {
                    choices,
                    ..named(name, Choice)
                }
            }
        }
        "integer" => bounded(named(name, Integer), node, 1.0),
        "number" => bounded(named(name, Decimal), node, 100.0),
        "boolean" => named(name, Boolean),
        _ => return None,
    };
    if node["nullable"] == true || types(node).any(|kind| kind == "null") {
        field.empty = 10;
    }
    Some(field)
}

struct Link {
    from: usize,
    to: usize,
    field: String,
    /// What the field is when it can't be a link. A field that only came from a reference goes away.
    otherwise: Option<SampleField>,
}

fn reaches(links: &[Link], from: usize, to: usize) -> bool {
    let mut seen = vec![from];
    let mut at = 0;
    while let Some(&here) = seen.get(at) {
        if here == to {
            return true;
        }
        for link in links.iter().filter(|link| link.from == here) {
            if !seen.contains(&link.to) {
                seen.push(link.to);
            }
        }
        at += 1;
    }
    false
}

pub(crate) fn describe(input: &Input) -> Result<Value> {
    let mut bytes = vec![];
    std::fs::File::open(&input.path)?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err(FfError::invalid("Choose an API description up to 2 MiB."));
    }
    read(std::str::from_utf8(&bytes).map_err(|_| invalid())?)
}

fn read(source: &str) -> Result<Value> {
    let none = || FfError::invalid("Choose an OpenAPI 3 description that lists its schemas with their fields.");
    let root = document(source.trim_start_matches('\u{feff}').trim()).map_err(|_| none())?;
    let schemas = root["components"]["schemas"].as_object();
    let (true, Some(schemas)) = (text(&root["openapi"]).starts_with("3."), schemas) else {
        return Err(none());
    };
    let mut reader = Reader {
        schemas,
        left: STEPS,
        deep: false,
    };
    let mut found: Vec<(&str, String, Properties)> = vec![];
    let mut left_out = 0;
    for (name, schema) in schemas {
        let mut properties = Properties::new();
        reader.deep = false;
        reader.properties(schema, 0, &mut properties)?;
        left_out += usize::from(reader.deep);
        if properties.is_empty() {
            continue;
        }
        let table = name.replace('.', "_");
        if found.len() == TABLES || table.len() > 128 || !clean(&table) || found.iter().any(|(_, t, _)| *t == table) {
            left_out += 1;
            continue;
        }
        found.push((name, table, properties));
    }
    let position = |name: &str| found.iter().position(|(schema, ..)| *schema == name);
    // `customer_id` leads to Customer, also when the table has a name for many.
    let by_name = |field: &str| {
        let word = plain(field);
        let base = word.strip_suffix("id").filter(|base| !base.is_empty())?;
        found.iter().position(|(_, table, _)| {
            let table = plain(table);
            table == base || table.strip_suffix('s') == Some(base) || table.strip_suffix("es") == Some(base)
        })
    };
    let names = || found.iter().flat_map(|(_, _, fields)| fields.keys());
    let camel = !names().any(|name| name.contains('_')) && names().any(|name| name.contains(char::is_uppercase));
    let joined = |name: &str| {
        let mut letters = name.chars();
        let first = letters.next().into_iter().flat_map(char::to_lowercase);
        first.chain(letters).collect::<String>() + if camel { "Id" } else { "_id" }
    };
    let mut tables: Vec<Vec<SampleField>> = vec![];
    let mut wanted: Vec<Link> = vec![];
    let mut children = vec![];
    for (at, (_, _, properties)) in found.iter().enumerate() {
        let mut fields: Vec<SampleField> = vec![];
        for (&name, &node) in properties {
            if fields.len() >= FIELDS || name.trim().is_empty() || name.len() > 120 || !clean(name) || private(name) {
                left_out += 1;
                continue;
            }
            if let Some(to) = reader.reference(node).and_then(position) {
                let field = joined(name);
                // The number of the other record can be there beside the record itself.
                if !properties.contains_key(field.as_str()) {
                    wanted.push(Link {
                        from: at,
                        to,
                        field,
                        otherwise: None,
                    });
                }
                continue;
            }
            let node = reader.simple(node)?;
            if types(node).any(|kind| kind == "array") {
                if let Some(to) = reader.reference(&node["items"]).and_then(position) {
                    children.push((to, at));
                } else {
                    left_out += 1;
                }
                continue;
            }
            let Some(field) = scalar(name, node) else {
                left_out += 1;
                continue;
            };
            if plain(name) == "id" {
                let kind = if field.kind == SampleKind::Integer {
                    SampleKind::Sequence
                } else {
                    SampleKind::Uuid
                };
                fields.insert(0, key(name, kind));
            } else if let Some(to) = by_name(name) {
                wanted.push(Link {
                    from: at,
                    to,
                    field: name.into(),
                    otherwise: Some(field),
                });
            } else {
                fields.push(field);
            }
        }
        tables.push(fields);
    }
    // A list of records inside a record becomes a link from each of them back to it.
    for (from, to) in children {
        if !wanted.iter().any(|link| link.from == from && link.to == to) {
            wanted.push(Link {
                from,
                to,
                field: joined(&found[to].1),
                otherwise: None,
            });
        }
    }
    let mut links: Vec<Link> = vec![];
    for link in wanted {
        let taken = tables[link.from].iter().any(|f| f.name == link.field)
            || links.iter().any(|l| l.from == link.from && l.field == link.field);
        if taken || link.field.len() > 128 {
            left_out += 1;
        } else if reaches(&links, link.to, link.from) {
            // Rows are made one table after another, so a circle has to be open somewhere.
            match link.otherwise {
                Some(field) => tables[link.from].push(field),
                None => left_out += 1,
            }
        } else {
            links.push(link);
        }
    }
    for (at, fields) in tables.iter_mut().enumerate() {
        let target = links.iter().any(|link| link.to == at);
        if !fields.iter().any(|f| plain(&f.name) == "id") && (target || fields.is_empty()) {
            fields.insert(0, key("id", SampleKind::Sequence));
        }
    }
    for link in &links {
        let id = tables[link.to]
            .iter()
            .find(|f| plain(&f.name) == "id")
            .ok_or_else(invalid)?;
        let reference = Some(format!("{}.{}", found[link.to].1, id.name));
        let empty = link.otherwise.as_ref().map_or(0, |field| field.empty);
        tables[link.from].push(SampleField {
            reference,
            empty,
            ..named(&link.field, SampleKind::Link)
        });
    }
    if tables.is_empty() {
        return Err(none());
    }
    let count = links.len();
    let definition = SampleDefinition {
        seed: 1,
        tables: found
            .into_iter()
            .zip(tables)
            .enumerate()
            .map(|(at, ((_, name, _), fields))| SampleTable {
                name,
                rows: if links.iter().any(|link| link.from == at) {
                    30
                } else {
                    10
                },
                fields,
            })
            .collect(),
    };
    // Never offer tables that can't be filled.
    sample::generate(&definition, "json", None, || false)?;
    Ok(json!({"definition":definition,"links":count,"leftOut":left_out}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOP: &str = r##"
openapi: 3.0.3
info: {title: Shop, version: "1"}
paths: {}
components:
  schemas:
    State: {type: string, enum: [open, paid, open]}
    Customer:
      type: object
      properties:
        id: {type: integer}
        email: {type: string, example: person@synthetic-only.test}
        password: {type: string, default: synthetic-only}
        joined: {type: string, format: date-time, nullable: true}
        orders: {type: array, items: {$ref: "#/components/schemas/Order"}}
    Order:
      allOf:
        - type: object
          properties:
            id: {type: string, format: uuid}
            customer_id: {type: integer}
        - type: object
          properties:
            state: {$ref: "#/components/schemas/State"}
            total: {type: number, minimum: 1, maximum: 20}
            lines: {type: array, items: {$ref: "#/components/schemas/Line"}}
            tags: {type: array, items: {type: string}}
    Line:
      type: object
      properties:
        product: {$ref: "#/components/schemas/Product"}
        count: {type: integer, minimum: 1, maximum: 5}
    Product:
      type: object
      properties:
        title: {type: string}
        best_line: {$ref: "#/components/schemas/Line"}
"##;

    #[test]
    fn a_description_gives_tables_whose_links_all_lead_to_a_record() {
        let result = read(SHOP).unwrap();
        assert!(!result.to_string().contains("synthetic-only"));
        assert!(!result.to_string().contains("password"));
        // The password, the tags and the link that would close a circle.
        assert_eq!(
            (&result["links"], &result["leftOut"]),
            (&json!(3), &json!(3)),
            "{result}"
        );
        let definition: SampleDefinition = serde_json::from_value(result["definition"].clone()).unwrap();
        let rows: Value =
            serde_json::from_slice(&sample::generate(&definition, "json", None, || false).unwrap()).unwrap();
        let table = |name: &str| {
            let tables = rows["tables"].as_array().unwrap();
            tables.iter().find(|t| t["name"] == name).unwrap()["rows"]
                .as_array()
                .unwrap()
                .clone()
        };
        for (from, field, to) in [
            ("Order", "customer_id", "Customer"),
            ("Line", "order_id", "Order"),
            ("Line", "product_id", "Product"),
        ] {
            let ids: Vec<_> = table(to).iter().map(|row| row["id"].clone()).collect();
            assert_eq!(ids.len(), if to == "Order" { 30 } else { 10 });
            assert!(
                table(from).iter().all(|row| ids.contains(&row[field])),
                "{from}.{field}"
            );
        }
        for row in table("Order") {
            assert!(row["state"] == "open" || row["state"] == "paid");
            assert!((1.0..=20.0).contains(&row["total"].as_f64().unwrap()));
        }
    }

    #[test]
    fn an_ordinary_state_or_code_stays_and_a_code_to_sign_in_does_not() {
        for name in ["state", "orderState", "product_code"] {
            assert!(!private(name), "{name}");
        }
        for name in ["auth_code", "password", "api_key", "token"] {
            assert!(private(name), "{name}");
        }
    }

    #[test]
    fn a_description_made_to_go_round_in_circles_ends_at_once() {
        // Each schema takes the next one in eight times, which is more than a million looks without a limit.
        let mut schemas =
            json!({"A0":{"properties":{"id":{"type":"integer"},"self":{"$ref":"#/components/schemas/A0"}}}});
        for i in 1..=40 {
            let next = json!({"$ref":format!("#/components/schemas/A{}", i - 1)});
            schemas[format!("A{i}")] = json!({"allOf":vec![next; 8]});
        }
        let wide = json!({"openapi":"3.1.0","components":{"schemas":schemas}});
        assert!(read(&wide.to_string()).is_err());
        let round = r##"{"openapi":"3.1.0","components":{"schemas":{
            "A":{"$ref":"#/components/schemas/B"},"B":{"$ref":"#/components/schemas/A"},
            "Node":{"properties":{"nodeId":{"type":["integer","null"]},"parent":{"$ref":"#/components/schemas/Node"},
                "limit":{"type":"integer","minimum":9,"maximum":2}}}}}}"##;
        let result = read(round).unwrap();
        let tables = result["definition"]["tables"].as_array().unwrap();
        assert_eq!((tables.len(), &result["links"]), (1, &json!(0)));
        // Both schemas that only lead to each other, and the link of a node to itself.
        assert_eq!(result["leftOut"], 3);
        for wrong in [
            "{",
            "[]",
            "openapi: 3.0.0\npaths: {}",
            r#"{"swagger":"2.0","definitions":{"A":{"properties":{"id":{"type":"integer"}}}}}"#,
            r#"{"openapi":"3.0.0","components":{"schemas":{"A":{"type":"string"}}}}"#,
        ] {
            assert!(read(wrong).unwrap_err().to_string().contains("OpenAPI 3"), "{wrong}");
        }
    }
}
