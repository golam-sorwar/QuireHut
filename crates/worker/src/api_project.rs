//! Only the typed project may leave the worker. Never echo file contents in errors.
use ff_core::{
    protocol::Input, ApiCheck, ApiEnvironment, ApiFolder, ApiProject, ApiRequest, FfError, MockRoute, Result,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::io::Read;

pub(crate) fn open(inputs: &[Input]) -> Result<Value> {
    let [input] = inputs else {
        return Err(FfError::invalid("Choose one API project."));
    };
    let mut bytes = Vec::new();
    std::fs::File::open(&input.path)?
        .take((4 << 20) + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 4 << 20 {
        return Err(FfError::invalid("Choose an API project up to 4 MiB."));
    }
    let project: ApiProject = serde_json::from_slice(&bytes).map_err(|e| wrong(&bytes, &e))?;
    project.check_opening()?;
    serde_json::to_value(project).map_err(|_| FfError::invalid("Choose a JSON file saved by API Studio."))
}

/// Says where a project file is wrong. The reader's own message can quote the file,
/// so only the line, the column and names from the format itself are passed on.
fn wrong(bytes: &[u8], error: &serde_json::Error) -> FfError {
    let line = error.line();
    if !error.is_data() {
        return FfError::invalid(format!(
            "The file is not complete JSON. Look at line {line}, column {}.",
            error.column()
        ));
    }
    let message = error.to_string();
    let missing = message
        .strip_prefix("missing field `")
        .and_then(|rest| rest.split('`').next());
    let what = match missing {
        Some(name) => format!("“{name}” is missing"),
        None if message.starts_with("unknown field") => "there is a field that API Studio does not know".into(),
        None => "a value has the wrong type".into(),
    };
    let place = serde_json::from_slice(bytes)
        .ok()
        .and_then(|value| place(&value))
        .map(|place| format!("In {place}, "))
        .unwrap_or_default();
    let text = format!("{place}{what}. Look at line {line}.");
    let mut letters = text.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    FfError::invalid(first + letters.as_str())
}

/// The entry of a project that cannot be read, by its number.
fn place(project: &Value) -> Option<String> {
    fn bad<T: DeserializeOwned>(project: &Value, list: &str, name: &str) -> Option<String> {
        let at = project[list]
            .as_array()?
            .iter()
            .position(|entry| T::deserialize(entry).is_err())?;
        Some(format!("{name} {}", at + 1))
    }
    bad::<ApiEnvironment>(project, "environments", "environment")
        .or_else(|| bad::<ApiRequest>(project, "requests", "request"))
        .or_else(|| bad::<MockRoute>(project, "routes", "mock route"))
        .or_else(|| bad::<ApiFolder>(project, "groups", "folder"))
        .or_else(|| bad::<Vec<ApiCheck>>(project, "checks", "the checks of request"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_core::Secret;
    use serde_json::json;
    use std::fs;

    #[test]
    fn opening_a_project_keeps_templates_and_rejects_embedded_secret_values() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Orders.json");
        let input = Input {
            path: file.clone(),
            name: "Orders.json".into(),
            password: Secret::default(),
        };
        let mut project = json!({
          "name":"Orders",
          "environments":[{"name":"Local","variables":[{"kind":"secret","name":"token"}]}],
          "requests":[{"name":"All","address":"http://localhost:9001/orders","method":"GET","body":"","format":"text",
              "query":[],"headers":[{"kind":"plain","name":"Authorization","value":"Bearer {{token}}"}]}],
          "samples":{"seed":7,"tables":[]},"routes":[]
        });
        fs::write(&file, serde_json::to_vec(&project).unwrap()).unwrap();
        assert_eq!(open(std::slice::from_ref(&input)).unwrap(), project);
        project["environments"][0]["variables"][0]["value"] = json!("synthetic-only");
        fs::write(&file, serde_json::to_vec(&project).unwrap()).unwrap();
        let error = open(std::slice::from_ref(&input)).unwrap_err();
        assert!(!error.to_string().contains("synthetic-only"));
        fs::write(&file, [b' '; 30]).unwrap();
        assert!(open(std::slice::from_ref(&input)).is_err());
        let file = fs::File::create(&file).unwrap();
        file.set_len((4 << 20) + 1).unwrap();
        assert!(open(&[input]).is_err());
    }

    #[test]
    fn a_file_that_cannot_be_read_names_the_line_and_the_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Orders.json");
        let read = |text: &str| {
            fs::write(&path, text).unwrap();
            let input = Input {
                path: path.clone(),
                name: "Orders.json".into(),
                password: Secret::default(),
            };
            open(&[input]).unwrap_err().to_string()
        };
        let project = |request: &str| {
            format!(
                "{{\"name\":\"Orders\",\"environments\":[{{\"name\":\"Local\",\"variables\":[]}}],\n\
                 \"samples\":{{\"seed\":1,\"tables\":[]}},\"routes\":[],\n\"requests\":[\n{request}\n]}}"
            )
        };
        let cut = read(&project("{\"name\":\"synthetic-only\","));
        assert!(cut.contains("line 5, column 1"), "{cut}");
        let missing = read(&project(
            "{\"name\":\"One\",\"method\":\"GET\",\"query\":[],\"headers\":[],\"body\":\"\",\"format\":\"text\"}",
        ));
        assert!(
            missing.contains("In request 1, “address” is missing. Look at line 4."),
            "{missing}"
        );
        for wrong in [
            "{\"name\":\"One\",\"method\":\"GET\",\"query\":\"synthetic-only\"}",
            "{\"synthetic-only\":1}",
        ] {
            let text = read(&project(wrong));
            assert!(text.contains("In request 1, ") && text.contains("line 4"), "{text}");
            assert!(!text.contains("synthetic-only"), "{text}");
        }
        assert!(read("[1]").contains("Look at line 1."));
    }
}
