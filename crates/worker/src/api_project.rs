//! Only the typed project may leave the worker. Never echo file contents in errors.
use ff_core::{protocol::Input, ApiProject, FfError, Result};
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
    let invalid = || FfError::invalid("Choose a JSON file saved by API Studio.");
    let project: ApiProject = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if project.requests.is_empty() || project.environments.is_empty() {
        return Err(invalid());
    }
    serde_json::to_value(project).map_err(|_| invalid())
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
}
