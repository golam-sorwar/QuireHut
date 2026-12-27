//! The care command accepts observations only, without naming or changing files.
use std::{
    fs,
    path::Path,
    process::{Command, Output},
    time::{Duration, UNIX_EPOCH},
};

fn query(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quirehut-cli"))
        .current_dir(home)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .arg("care")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn cache_totals_never_return_personal_names_or_a_cleanup_capability() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    let base = if cfg!(windows) {
        "AppData/Local/npm-cache"
    } else {
        ".npm"
    };
    let cache = home.join(base).join("_cacache/content-v2/sha512/aa/bb");
    fs::create_dir_all(&cache).unwrap();
    let entry = cache.join("a".repeat(124));
    fs::write(&entry, b"example payload").unwrap();
    fs::File::options()
        .write(true)
        .open(&entry)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(100_000))
        .unwrap();
    fs::write(cache.join("private.txt"), b"keep").unwrap();
    let result = query(&home, &["caches", "--json"]);
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "question": "caches",
            "caches": {"items":1,"bytes":15,"partial":false},
            "browsers": {"items":0,"bytes":0,"partial":false}
        })
    );
    assert_eq!(fs::read(&entry).unwrap(), b"example payload");
    assert_eq!(fs::read(cache.join("private.txt")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(&home).unwrap().count(), 1);
}

#[test]
fn an_unreadable_cache_is_reported_as_unknown_instead_of_empty() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    let blocked = home.join(if cfg!(windows) { "AppData" } else { ".npm" });
    fs::write(&blocked, b"not a folder").unwrap();
    let result = query(&home, &["caches", "--json"]);
    assert!(result.status.success());
    let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(
        json["caches"],
        serde_json::json!({"items":null,"bytes":null,"partial":true})
    );
    assert_eq!(fs::read(blocked).unwrap(), b"not a folder");
}

#[test]
fn questions_need_no_input_files_and_never_accept_write_options() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    for question in ["space", "speed"] {
        let result = query(&home, &[question, "--json"]);
        assert!(result.status.success());
        let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(json["question"], question);
        assert!(json
            .as_object()
            .unwrap()
            .values()
            .all(|v| v.is_number() || v.is_null() || v == question));
    }
    let plain = query(&home, &["space"]);
    assert!(plain.status.success());
    assert!(String::from_utf8(plain.stdout).unwrap().contains("Home drive"));
    for args in [
        vec!["delete"],
        vec!["caches", "--apply"],
        vec!["space", "--out", "my-data"],
    ] {
        assert_eq!(query(&home, &args).status.code(), Some(2));
    }
    assert!(fs::read_dir(home).unwrap().next().is_none());
}
