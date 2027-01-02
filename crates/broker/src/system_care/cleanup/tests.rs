use super::*;
mod interruption;

#[test]
fn revocation_blocks_late_scan_publication_and_private_probe_results() {
    let cleanup = Cleanup::default();
    let before = cleanup.permit();
    assert!(matches!(
        cleanup.checked(|| {
            cleanup.revoke();
            Ok(123)
        }),
        Err(FfError::Cancelled)
    ));
    let scan = || catalog::Scan {
        picks: vec![],
        sources: vec![],
        skipped: 0,
        limited: false,
    };
    assert!(matches!(before.plan(scan(), |_| Ok(None)), Err(FfError::Cancelled)));
    assert!(cleanup.permit().plan(scan(), |_| Ok(None)).is_ok());
    assert!(before.run(|| -> Result<()> { panic!("revoked move") }).is_err());
    for kind in [Kind::Firefox, Kind::Chromium, Kind::Script, Kind::Leftover] {
        assert!(protected_source(kind));
    }
    assert!(!protected_source(Kind::Npm));
}

#[test]
fn a_release_rule_is_not_permission_to_suggest_a_move() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().canonicalize().unwrap().join("record");
    fs::write(&path, b"fixture").unwrap();
    let mut pick = Pick {
        id: ff_jobs::id(),
        target: Target::new(&path).unwrap(),
        keeper: None,
        kind: Kind::Script,
        source: "Cursor · compiled scripts".into(),
    };
    assert!(pick.releases());
    for (kind, source, typed) in [
        (Kind::Script, "Cursor · compiled scripts", false),
        (Kind::Script, "Windsurf · compiled scripts", false),
        (Kind::Npm, "npm downloads", true),
        (Kind::SafeCache, "VS Code · old logs", true),
        (Kind::Thumbnail, "Thumbnail cache · normal", false),
    ] {
        pick.kind = kind;
        pick.source = source.into();
        let decision = catalog::decision(&pick, None, &ToolUse::Free, true);
        assert!(!decision.suggested, "{source}");
        assert_eq!(decision.eligible, kind != Kind::Thumbnail);
        assert_eq!(decision.discardable, kind != Kind::Thumbnail);
        assert_eq!(decision.typed, typed);
    }
}

#[test]
fn a_lock_ends_on_every_way_out_while_another_program_is_being_started() {
    let home = tempfile::tempdir().unwrap();
    let root = vault(home.path(), true).unwrap();
    for way in ["finished", "error", "cancelled", "panic"] {
        let mut other = None;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {
            let lock = lock_vault(&root)?;
            other = Some(starting(&lock));
            assert!(lock_vault(&root).is_err(), "the work under it still goes on");
            match way {
                "finished" => Ok(()),
                "error" => Err(changed()),
                "cancelled" => Err(FfError::Cancelled),
                _ => panic!("a made-up fault"),
            }
        }));
        assert_eq!(matches!(result, Ok(Ok(()))), way == "finished");
        assert!(other.as_mut().unwrap().runs());
        assert!(lock_vault(&root).is_ok(), "{way}");
    }
}

#[test]
fn thousands_of_selected_objects_share_one_restartable_record() {
    super::super::activity::set_test_programs(&[]);
    let home = tempfile::tempdir().unwrap();
    let base = home.path().canonicalize().unwrap();
    let cache = base.join("cache");
    catalog::split_index(&cache);
    for n in 0_u32..2048 {
        let mut item = File::create_new(cache.join(format!("{n:016x}_0"))).unwrap();
        std::io::Write::write_all(&mut item, &catalog::record(&n.to_le_bytes())).unwrap();
        item.set_modified(UNIX_EPOCH + Duration::from_secs(100_000)).unwrap();
    }
    let scan = catalog::scan(
        vec![catalog::Source {
            home: base.clone(),
            dir: cache,
            kind: Kind::Chromium,
            label: "Chrome · Default".into(),
            locks: vec![base.join("SingletonLock")],
        }],
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(!scan.limited);
    assert_eq!(scan.sources[0].count, 2048);
    let receipt = Receipt {
        when: now(),
        picks: scan.picks,
    };
    let ids = receipt.picks.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
    assert_eq!(checked_selection(&ids, &receipt.picks).unwrap().len(), 2048);
    assert!(checked_selection(&[ids[0].clone(), ids[0].clone()], &receipt.picks).is_err());
    assert!(checked_selection(&[ids[0].clone(), ff_jobs::id()], &receipt.picks).is_err());

    let root = vault(&base, true).unwrap();
    let batch = ff_jobs::id();
    let dir = journal(&root, &batch, &receipt).unwrap();
    let (original, changed, last) = (&receipt.picks[0], &receipt.picks[1], &receipt.picks[2047]);
    let before = fs::read(original.target.path()).unwrap();
    fs::write(changed.target.path(), b"replacement").unwrap();
    assert!(move_file::move_one(&changed.target, &changed.held(&dir).unwrap()).is_err());
    for p in [original, last] {
        move_file::move_one(&p.target, &p.held(&dir).unwrap()).unwrap();
    }
    assert!(capacity(&root, MAX_HELD - 1).is_err());
    let report = Cleanup::default().recovery(&base).unwrap();
    assert_eq!(report.unavailable, 0);
    assert_eq!(report.batches.len(), 1);
    assert_eq!(report.batches[0].items.len(), 2);
    let (saved_dir, saved) = read_receipt(&root, &batch).unwrap();
    let first = &saved.picks[0];
    move_file::move_one(&first.held(&saved_dir).unwrap(), &first.target).unwrap();
    assert_eq!(fs::read(first.target.path()).unwrap(), before);
    assert_eq!(fs::read(changed.target.path()).unwrap(), b"replacement");
    assert!(capacity(&root, MAX_HELD - 1).is_ok());
    let report = Cleanup::default().recovery(&base).unwrap();
    assert_eq!(report.batches[0].items.len(), 1);
    assert_eq!(report.batches[0].items[0].id, last.id);
}

#[test]
fn an_old_cache_snapshot_still_requires_an_unchanged_file_and_copy_consent_expires() {
    let home = tempfile::tempdir().unwrap();
    let base = home.path().canonicalize().unwrap();
    let path = base.join("example.txt");
    fs::write(&path, b"sample").unwrap();
    let target = Target::new(&path).unwrap();
    let mut pending = Pending {
        when: Instant::now(),
        picks: vec![Pick {
            target,
            id: ff_jobs::id(),
            keeper: None,
            kind: Kind::Npm,
            source: "npm downloads".into(),
        }],
    };
    assert!(!pending.expired_after(COPY_LIFETIME));
    fs::write(&path, b"something different").unwrap();
    assert!(pending.picks[0].target.open().is_err());
    pending.picks[0].kind = Kind::Copy;
    assert!(pending.expired_after(COPY_LIFETIME));
}

#[test]
fn project_sources_and_backups_cannot_be_chosen_as_redundant_personal_files() {
    let home = tempfile::Builder::new().prefix("sample-").tempdir().unwrap();
    let base = home.path().canonicalize().unwrap();
    let file = base.join("guide.md");
    fs::write(&file, b"example").unwrap();
    let target = Target::new(&file).unwrap();
    assert!(move_file::selectable(&target));
    for name in ["Backups", "OneDrive - Work", "Nextcloud"] {
        let dir = base.join(name);
        fs::create_dir(&dir).unwrap();
        let copy = dir.join("other.md");
        fs::write(&copy, b"example").unwrap();
        assert!(!move_file::selectable(&Target::new(&copy).unwrap()));
    }
    let source = base.join("main.ts");
    fs::write(&source, b"example").unwrap();
    assert!(!move_file::selectable(&Target::new(&source).unwrap()));
    fs::write(base.join("package.json"), b"{}").unwrap();
    assert!(!move_file::selectable(&target));
}

#[test]
fn recovery_refuses_a_truncated_or_oversized_record_without_touching_a_held_item() {
    let home = tempfile::tempdir().unwrap();
    let root = vault(home.path(), true).unwrap();
    let batch = ff_jobs::id();
    let dir = new_directory(&root.path.join(&batch)).unwrap();
    let held = dir.path.join(ff_jobs::id());
    fs::write(&held, b"keep").unwrap();
    let note = dir.path.join("receipt.json");
    fs::write(&note, br#"{"when":42,"picks":["#).unwrap();
    assert!(read_receipt(&root, &batch).is_err());
    File::options()
        .write(true)
        .open(note)
        .unwrap()
        .set_len(MAX_RECEIPT as u64 + 1)
        .unwrap();
    let report = Cleanup::default().recovery(home.path()).unwrap();
    assert_eq!(report.unavailable, 1);
    assert_eq!(fs::read(held).unwrap(), b"keep");
}

#[test]
fn recovery_lists_only_completed_moves_after_an_interruption() {
    let d = tempfile::tempdir().unwrap();
    let root = vault(d.path(), true).unwrap();
    let dir = new_directory(&root.path.join(ff_jobs::id())).unwrap();
    let make = |name: &str| {
        let path = d.path().join(name);
        fs::write(&path, b"cache entry").unwrap();
        Pick {
            id: ff_jobs::id(),
            target: Target::new(&path).unwrap(),
            keeper: None,
            kind: Kind::Thumbnail,
            source: "Thumbnails".into(),
        }
    };
    let r = Receipt {
        when: now(),
        picks: vec![make("one"), make("two")],
    };
    settings::write(&dir.path.join("receipt.json"), &r).unwrap();
    let held = r.picks[0].held(&dir).unwrap();
    move_file::move_one(&r.picks[0].target, &held).unwrap();
    let abandoned = new_directory(&root.path.join(ff_jobs::id())).unwrap();
    // The process ended while it wrote the receipt. Anything else beside such a file is never cleared away.
    let cut = new_directory(&root.path.join(ff_jobs::id())).unwrap();
    fs::write(cut.path.join(format!(".{}.tmp", ff_jobs::id())), b"{\"when\":1").unwrap();
    let journal = new_directory(&root.path.join(ff_jobs::id())).unwrap();
    settings::write(&journal.path.join("receipt.json"), &r).unwrap();
    let report = Cleanup::default().recovery(d.path()).unwrap();
    assert_eq!((report.batches.len(), report.unavailable), (1, 0));
    // Looking changes nothing. The next move clears the empty records away.
    assert!(abandoned.path.exists() && journal.path.exists());
    capacity(&root, 1).unwrap();
    assert!(!abandoned.path.exists() && !journal.path.exists() && !cut.path.exists());
    let strange = new_directory(&root.path.join(ff_jobs::id())).unwrap();
    for name in [format!(".{}.tmp", ff_jobs::id()), ff_jobs::id()] {
        fs::write(strange.path.join(name), b"unknown").unwrap();
    }
    capacity(&root, 1).unwrap();
    assert_eq!(fs::read_dir(&strange.path).unwrap().count(), 2);
    assert_eq!(Cleanup::default().recovery(d.path()).unwrap().unavailable, 1);
    assert!(report.batches[0].cache);
    assert_eq!(report.batches[0].items.len(), 1);
    assert_eq!(report.batches[0].items[0].discardable, Some(false));
    assert_eq!(fs::read(d.path().join("two")).unwrap(), b"cache entry");
    move_file::discard(&held).unwrap();
    assert!(!held.path().exists());
    tidy(&dir);
    assert!(!dir.path.exists());
}

pub(super) struct QuietShell;
impl crate::Shell for QuietShell {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        vec![]
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        None
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        None
    }
    fn open(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn reveal(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn open_website(&self) -> std::io::Result<()> {
        Ok(())
    }
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
    fn emit(&self, _: crate::Event) {}
}

#[test]
fn a_stopped_comparison_keeps_the_copy() {
    let d = tempfile::Builder::new().prefix("care-stop-").tempdir().unwrap();
    let base = d.path().canonicalize().unwrap();
    let cleanup = Cleanup::default();
    let make = |name: &str| {
        fs::write(base.join(name), b"the same words").unwrap();
        Target::new(&base.join(name)).unwrap()
    };
    let (keep, extra) = (make("keep.pdf"), make("extra.pdf"));
    assert!(compare(&keep, &extra, &cleanup.stop).unwrap());
    let _running = cleanup.begin("copies");
    cleanup.stop("copies");
    assert!(cleanup.stopped() && !compare(&keep, &extra, &cleanup.stop).unwrap_or(false));
}

#[test]
fn reviewed_copies_leftovers_and_project_files_move_to_trash_while_keeping_a_verified_original() {
    use std::sync::Arc;
    let d = tempfile::Builder::new().prefix("care-trash-").tempdir().unwrap();
    let base = d.path().canonicalize().unwrap();
    #[cfg(target_os = "linux")]
    move_file::set_test_trash_root(Some(base.join("test-trash")));
    struct CleanupGuard;
    impl Drop for CleanupGuard {
        fn drop(&mut self) {
            #[cfg(target_os = "linux")]
            move_file::set_test_trash_root(None);
            for path in move_file::take_test_trashed() {
                let _ = fs::remove_file(path);
            }
        }
    }
    let _cleanup = CleanupGuard;
    let broker = Broker::new(
        Arc::new(QuietShell),
        crate::Places {
            worker: base.join("unused"),
            config: base.join("config"),
            cache: base.join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    let root = vault(broker.config(), true).unwrap();

    allow_app_data(&broker, None);
    let original_ok = base.join("keep-ok.pdf");
    let copy_ok = base.join("extra-ok.pdf");
    fs::write(&original_ok, b"verified pdf bytes").unwrap();
    fs::write(&copy_ok, b"verified pdf bytes").unwrap();
    let leave = base.join("kept");
    fs::create_dir(&leave).unwrap();
    let kept = leave.join("extra.pdf");
    fs::write(&kept, b"verified pdf bytes").unwrap();

    let original_changed = base.join("keep-changed.pdf");
    let copy_changed = base.join("extra-changed.pdf");
    fs::write(&original_changed, b"before edit").unwrap();
    fs::write(&copy_changed, b"before edit").unwrap();

    let leftover_path = base.join("0011223344556677_0");
    fs::write(&leftover_path, b"old leftover cache").unwrap();
    let project_path = base.join("dep-graph.bin");
    fs::write(&project_path, b"RSIC compiler header").unwrap();
    let cache_path = base.join("npm-download.tgz");
    fs::write(&cache_path, b"package bytes").unwrap();

    let stage = |picks: Vec<Pick>| -> (String, Vec<String>) {
        let batch = ff_jobs::id();
        let receipt = Receipt { when: now(), picks };
        let dir = journal(&root, &batch, &receipt).unwrap();
        let mut ids = Vec::new();
        for p in &receipt.picks {
            let held = p.held(&dir).unwrap();
            move_file::move_one(&p.target, &held).unwrap();
            ids.push(p.id.clone());
        }
        (batch, ids)
    };

    let (copy_batch, copy_ids) = stage(vec![
        Pick {
            id: ff_jobs::id(),
            target: Target::new(&copy_ok).unwrap(),
            keeper: Some(Box::new(Target::new(&original_ok).unwrap())),
            kind: Kind::Copy,
            source: "Exact copy".into(),
        },
        Pick {
            id: ff_jobs::id(),
            target: Target::new(&copy_changed).unwrap(),
            keeper: Some(Box::new(Target::new(&original_changed).unwrap())),
            kind: Kind::Copy,
            source: "Exact copy".into(),
        },
        Pick {
            id: ff_jobs::id(),
            target: Target::new(&kept).unwrap(),
            keeper: Some(Box::new(Target::new(&original_ok).unwrap())),
            kind: Kind::Copy,
            source: "Exact copy".into(),
        },
    ]);
    settings::write(&broker.config().join("care-left-places.json"), &[leave]).unwrap();
    let (leftover_batch, leftover_ids) = stage(vec![Pick {
        id: ff_jobs::id(),
        target: Target::new(&leftover_path).unwrap(),
        keeper: None,
        kind: Kind::Leftover,
        source: "Discord".into(),
    }]);
    let (project_batch, project_ids) = stage(vec![Pick {
        id: ff_jobs::id(),
        target: Target::new(&project_path).unwrap(),
        keeper: None,
        kind: Kind::Project,
        source: "Rust · incremental builds".into(),
    }]);
    let (cache_batch, cache_ids) = stage(vec![Pick {
        id: ff_jobs::id(),
        target: Target::new(&cache_path).unwrap(),
        keeper: None,
        kind: Kind::Npm,
        source: "npm downloads".into(),
    }]);

    // Permanent deletion stays refused for copies, leftovers and project files.
    for (batch, ids) in [
        (&copy_batch, &copy_ids),
        (&leftover_batch, &leftover_ids),
        (&project_batch, &project_ids),
    ] {
        let discard: crate::Command = serde_json::from_value(serde_json::json!({
            "do": "careDiscardCache",
            "batch": batch,
            "items": ids,
            "confirmation": "DELETE",
        }))
        .unwrap();
        assert!(broker.run(discard).is_err());
    }

    // Modify the second keeper before trashing: its extra copy must stay in Recovery.
    fs::write(&original_changed, b"edited text").unwrap();

    let trash_cmd = |batch: &str, items: &[String]| -> Result<serde_json::Value> {
        let cmd: crate::Command = serde_json::from_value(serde_json::json!({
            "do": "careTrashItems",
            "batch": batch,
            "items": items,
        }))
        .map_err(|_| invalid())?;
        match broker.run(cmd)? {
            crate::Reply::Json(v) => Ok(v),
            _ => Err(invalid()),
        }
    };

    let copy_res = trash_cmd(&copy_batch, &copy_ids).unwrap();
    assert_eq!(copy_res["outcomes"][0]["status"], "trashed");
    assert_eq!(copy_res["outcomes"][1]["status"], "skipped");
    assert_eq!(copy_res["outcomes"][2]["status"], "skipped");
    let back = Cleanup::default()
        .finish(&broker, &copy_batch, &copy_ids[2..], false)
        .unwrap();
    assert_eq!(back.outcomes[0].status, "restored");
    assert_eq!(fs::read(&kept).unwrap(), b"verified pdf bytes");
    assert_eq!(fs::read(&original_ok).unwrap(), b"verified pdf bytes");
    assert_eq!(fs::read(&original_changed).unwrap(), b"edited text");

    let left_res = trash_cmd(&leftover_batch, &leftover_ids).unwrap();
    assert_eq!(left_res["outcomes"][0]["status"], "trashed");

    let proj_res = trash_cmd(&project_batch, &project_ids).unwrap();
    assert_eq!(proj_res["outcomes"][0]["status"], "trashed");

    // Caches must not be trashed through the Trash command.
    assert!(trash_cmd(&cache_batch, &cache_ids).is_err());

    // Recovery still holds only the skipped copy (whose keeper changed) and the untouched cache.
    let held = Cleanup::default().recovery(broker.config()).unwrap();
    assert_eq!(held.batches.len(), 2);
    let remaining_copy = held.batches.iter().find(|b| b.batch == copy_batch).unwrap();
    assert_eq!(remaining_copy.items.len(), 1);
    assert_eq!(remaining_copy.items[0].id, copy_ids[1]);
}

/// Receipts must refer to the current home. Set it only in a child running this one test.
pub(super) fn receipt_home() -> Option<PathBuf> {
    const HOME: &str = "QH_RECEIPT_HOME";
    if let Some(path) = std::env::var_os(HOME) {
        let home = catalog::home().unwrap();
        assert_eq!(home, PathBuf::from(path));
        assert!(home.starts_with(std::env::temp_dir().canonicalize().unwrap()));
        assert!(home.join("receipt-test").is_file());
        return Some(home);
    }
    let d = tempfile::tempdir().unwrap();
    let home = d.path().canonicalize().unwrap();
    fs::write(home.join("receipt-test"), b"").unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", std::thread::current().name().unwrap(), "--nocapture"])
        .env(HOME, &home)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .status()
        .unwrap();
    assert!(status.success());
    None
}

fn receipt_file(home: &Path, source: &str, name: &str) -> PathBuf {
    let path = home
        .join(catalog::rules::rule_by_name(source).unwrap().place)
        .join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    path
}

fn write_receipt_file(path: &Path, kind: Kind, body: &[u8]) {
    if matches!(kind, Kind::Script | Kind::Chromium) {
        fs::write(path, catalog::record(body)).unwrap();
    } else {
        fs::write(path, body).unwrap();
    }
}

#[test]
fn compiled_scripts_and_browser_caches_accept_button_confirm_while_package_downloads_require_typed_delete() {
    use std::sync::Arc;
    let Some(base) = receipt_home() else { return };
    let broker = Broker::new(
        Arc::new(QuietShell),
        crate::Places {
            worker: base.join("unused"),
            config: base.join("config"),
            cache: base.join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    let root = vault(broker.config(), true).unwrap();

    allow_app_data(&broker, None);
    let make_pick = |name: &str, kind: Kind, source: &str| {
        let p = receipt_file(&base, source, name);
        write_receipt_file(&p, kind, b"synthetic cache payload");
        Pick {
            id: ff_jobs::id(),
            target: Target::new(&p).unwrap(),
            keeper: None,
            kind,
            source: source.into(),
        }
    };
    let stage = |picks: Vec<Pick>| -> (String, Vec<String>) {
        let batch = ff_jobs::id();
        let receipt = Receipt { when: now(), picks };
        let dir = journal(&root, &batch, &receipt).unwrap();
        let mut ids = Vec::new();
        for p in &receipt.picks {
            move_file::move_one(&p.target, &p.held(&dir).unwrap()).unwrap();
            ids.push(p.id.clone());
        }
        (batch, ids)
    };
    let discard = |batch: &str, items: &[String], word: &str| -> Result<serde_json::Value> {
        let cmd: crate::Command = serde_json::from_value(serde_json::json!({
            "do": "careDiscardCache",
            "batch": batch,
            "items": items,
            "confirmation": word,
        }))
        .unwrap();
        match broker.run(cmd)? {
            crate::Reply::Json(v) => Ok(v),
            _ => Err(invalid()),
        }
    };

    let (script_batch, script_ids) = stage(vec![make_pick(
        "0123456789abcdef_0",
        Kind::Script,
        "VS Code · compiled scripts",
    )]);
    let (browser_batch, browser_ids) = stage(vec![make_pick(
        "fedcba9876543210_0",
        Kind::Chromium,
        "Chrome · Default",
    )]);
    let (mixed_batch, mixed_ids) = stage(vec![
        make_pick("1111111111111111_0", Kind::Script, "VS Code · compiled scripts"),
        make_pick(&format!("ab/cd/{}", "a".repeat(124)), Kind::Npm, "npm downloads"),
    ]);
    let held = Cleanup::default().review(&broker).unwrap();
    let mixed = held.batches.iter().find(|b| b.batch == mixed_batch).unwrap();
    assert_eq!(mixed.items[0].typed, Some(false));
    assert_eq!(mixed.items[1].typed, Some(true));
    assert!(mixed.items.iter().all(|item| item.discardable == Some(true)));
    assert!(mixed.items.iter().all(|item| item.decision.is_none()));

    // Empty or wrong case must always fail.
    assert!(discard(&script_batch, &script_ids, "").is_err());
    assert!(discard(&script_batch, &script_ids, "confirm").is_err());
    assert!(discard(&script_batch, &script_ids, "delete").is_err());

    // Rebuildable compiled scripts and browser page caches accept button confirmation ("CONFIRM").
    let s_res = discard(&script_batch, &script_ids, "CONFIRM").unwrap();
    assert_eq!(s_res["outcomes"][0]["status"], "discarded");
    let b_res = discard(&browser_batch, &browser_ids, "CONFIRM").unwrap();
    assert_eq!(b_res["outcomes"][0]["status"], "discarded");

    // Any batch selecting a package download refuses "CONFIRM" and still requires "DELETE".
    assert!(discard(&mixed_batch, &mixed_ids, "CONFIRM").is_err());
    assert!(discard(&mixed_batch, &[mixed_ids[1].clone()], "CONFIRM").is_err());
    use super::super::activity::set_test_programs;
    set_test_programs(&["npm"]);
    let busy = discard(&mixed_batch, &mixed_ids[1..], "DELETE").unwrap();
    assert_eq!(busy["outcomes"][0]["status"], "in-use");
    // Node alone is a question. Nothing of the batch changes before the answer.
    set_test_programs(&["node"]);
    let question = discard(&mixed_batch, &mixed_ids, "DELETE").unwrap();
    assert_eq!(question["batch"], "");
    assert_eq!(question["outcomes"][0]["status"], "waiting");
    assert_eq!(question["outcomes"][1]["status"], "ask");
    assert_eq!(question["outcomes"][1]["open"], serde_json::json!(["Node"]));
    broker
        .run(crate::Command::CareNothingInstalling {
            question: question["question"].as_str().unwrap().into(),
        })
        .unwrap();
    let m_res = discard(&mixed_batch, &mixed_ids, "DELETE").unwrap();
    assert_eq!(m_res["outcomes"][0]["status"], "discarded");
    assert_eq!(m_res["outcomes"][1]["status"], "discarded");
}

fn allow_app_data(broker: &Broker, days: Option<u32>) {
    let on = crate::Settings {
        care_auto_release_days: days,
        care_protected_choice: Some(true),
        ..Default::default()
    };
    assert!(on.check().is_ok());
    let settings = Box::new(on);
    broker
        .run(crate::Command::SetSettings { settings, review: None })
        .unwrap();
}

#[test]
fn gradle_never_expires_and_manual_release_waits_for_an_answer_about_java() {
    use super::super::activity::set_test_programs;
    let Some(base) = receipt_home() else { return };
    let broker = Broker::new(
        std::sync::Arc::new(QuietShell),
        crate::Places {
            worker: base.join("unused"),
            config: base.join("config"),
            cache: base.join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    let root = vault(broker.config(), true).unwrap();
    let file = receipt_file(&base, "Gradle build cache", "0123456789abcdef0123456789abcdef");
    fs::write(file.with_file_name("build-cache-1.lock"), b"lock").unwrap();
    // A gzip stream of three empty tar blocks.
    let archive = [
        0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 0x63, 0x60, 0x18, 5, 0xa3, 0x60, 0x14, 0x8c, 0x82, 0x51, 0x30, 0x12, 1, 0,
        0x7e, 0xe1, 0x1c, 0x6c, 0, 6, 0, 0,
    ];
    fs::write(&file, archive).unwrap();
    let receipt = Receipt {
        when: now().saturating_sub(10 * 86_400_000),
        picks: vec![Pick {
            id: ff_jobs::id(),
            target: Target::new(&file).unwrap(),
            keeper: None,
            kind: Kind::SafeCache,
            source: "Gradle build cache".into(),
        }],
    };
    let batch = ff_jobs::id();
    let dir = record(&root, &batch, &receipt, Some(7)).unwrap();
    allow_app_data(&broker, Some(7));
    let held = receipt.picks[0].held(&dir).unwrap();
    move_file::move_one(&receipt.picks[0].target, &held).unwrap();

    let cleanup = Cleanup::default();
    let ids = std::slice::from_ref(&receipt.picks[0].id);
    let listing = cleanup.review(&broker).unwrap();
    assert_eq!(listing.batches[0].items[0].discardable, Some(true));
    assert_eq!(listing.batches[0].expires, None);
    set_test_programs(&[]);
    assert_eq!(cleanup.release_expired(&broker, now()).unwrap(), 0);
    set_test_programs(&["java"]);
    let change = || cleanup.discard(&broker, &batch, ids, "CONFIRM").unwrap();
    let question = change().question.unwrap();
    assert_eq!(fs::read(held.path()).unwrap(), archive);
    cleanup.nothing_installing(&question).unwrap();
    assert_eq!(cleanup.release_expired(&broker, now()).unwrap(), 0);
    assert!(held.path().exists());
    assert_eq!(change().outcomes[0].status, "discarded");
    assert!(!held.path().exists());
}

#[test]
fn only_matching_unprotected_cache_records_can_expire_or_be_discarded() {
    let Some(base) = receipt_home() else { return };
    super::super::activity::set_test_programs(&[]);
    let broker = Broker::new(
        std::sync::Arc::new(QuietShell),
        crate::Places {
            worker: base.join("unused"),
            config: base.join("config"),
            cache: base.join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    allow_app_data(&broker, Some(7));
    let go = "Go build cache";
    let key = "ba/ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad-d";
    let pick = |path: PathBuf, kind, source: &str, bytes: &[u8]| {
        fs::write(&path, bytes).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(100_000))
            .unwrap();
        Pick {
            id: ff_jobs::id(),
            target: Target::new(&path).unwrap(),
            keeper: None,
            kind,
            source: source.into(),
        }
    };
    let scripts = "VS Code · compiled scripts";
    let cursor = "Cursor · compiled scripts";
    let kept = receipt_file(&base, scripts, "0000000000000001_0");
    let legacy = receipt_file(&base, cursor, "0000000000000004_0");
    let old_build = receipt_file(&base, go, &format!("aa/{}-d", "a".repeat(64)));
    let store = legacy.parent().unwrap();
    catalog::split_index(store);
    fs::create_dir_all(store.ancestors().nth(2).unwrap().join("User")).unwrap();
    let entry = catalog::record(b"script");
    let receipt = Receipt {
        when: now() - 10 * DAY_MS,
        picks: vec![
            pick(receipt_file(&base, go, key), Kind::SafeCache, go, b"abc"),
            pick(kept.clone(), Kind::Script, scripts, &entry),
            pick(base.join("0000000000000002_0"), Kind::Script, scripts, &entry),
            pick(base.join("unknown"), Kind::Script, "unknown", b"unknown"),
            pick(
                receipt_file(&base, cursor, "0000000000000003_0"),
                Kind::Chromium,
                cursor,
                &entry,
            ),
            pick(
                base.join("old.png"),
                Kind::Thumbnail,
                "Thumbnail cache · normal",
                b"old",
            ),
            pick(legacy.clone(), Kind::Script, cursor, b"not a cache"),
            pick(old_build.clone(), Kind::SafeCache, go, b"old result"),
        ],
    };
    let batch = ff_jobs::id();
    let dir = record(&vault(broker.config(), true).unwrap(), &batch, &receipt, Some(7)).unwrap();
    for p in &receipt.picks {
        move_file::move_one(&p.target, &p.held(&dir).unwrap()).unwrap();
    }
    settings::write(
        &broker.config().join("care-left-places.json"),
        &[kept.parent().unwrap()],
    )
    .unwrap();
    let cleanup = Cleanup::default();
    let listing = cleanup.review(&broker).unwrap();
    let items = &listing.batches[0].items;
    assert_eq!(items.len(), receipt.picks.len());
    assert_eq!(items[0].discardable, Some(true));
    let old = items.len() - 2;
    assert!(items[1..old]
        .iter()
        .all(|item| item.discardable == Some(false) && item.releases.is_none()));
    // Listing checks the record and settings. Only a disposal attempt examines held bytes.
    assert!(items[old..].iter().all(|item| item.discardable == Some(true)));
    assert_eq!(cleanup.release_expired(&broker, now()).unwrap(), 1);
    let ids: Vec<_> = receipt.picks[1..].iter().map(|p| p.id.clone()).collect();
    let result = cleanup.discard(&broker, &batch, &ids, "DELETE").unwrap();
    assert!(result.outcomes.iter().all(|outcome| outcome.status == "skipped"));
    for p in &receipt.picks[1..] {
        assert!(p.held(&dir).unwrap().open().is_ok());
    }
    let restored = cleanup.finish(&broker, &batch, &ids[ids.len() - 2..], false).unwrap();
    assert!(restored.outcomes.iter().all(|outcome| outcome.status == "restored"));
    assert_eq!(fs::read(legacy).unwrap(), b"not a cache");
    assert_eq!(fs::read(old_build).unwrap(), b"old result");
}

#[test]
fn a_build_folder_needs_an_answer_while_node_is_open_and_stays_while_a_build_tool_runs() {
    use super::super::activity::set_test_programs;
    let d = tempfile::Builder::new().prefix("care-build-").tempdir().unwrap();
    let base = d.path().canonicalize().unwrap();
    let broker = Broker::new(
        std::sync::Arc::new(QuietShell),
        crate::Places {
            worker: base.join("unused"),
            config: base.join("config"),
            cache: base.join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    let project = base.join("home/Projects/demo");
    let put = |name: &str, data: &[u8]| {
        let path = project.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, data).unwrap();
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(100_000)).unwrap();
    };
    put("package.json", b"{}");
    put(".gitignore", b"dist/\n");
    put(".git/config", b"[core]\n");
    put(".git/index", &[b"DIRC\0\0\0\x02\0\0\0\0".as_slice(), &[0; 20]].concat());
    put("dist/app.js", b"made up");
    let dist = project.join("dist");

    let find = || catalog::rules::discover_project_build_dirs(&base.join("home"), &AtomicBool::new(false));
    let review = |cleanup: &Cleanup| {
        let plan = cleanup.remember(find().0, 0, false, vec![]).unwrap();
        let decision = plan.items[0].decision.as_ref().unwrap();
        assert!(decision.eligible && !decision.suggested && !decision.discardable);
        assert!(matches!(decision.destination, CareDestination::Trash));
        (plan.plan, plan.items[0].id.clone(), plan.items[0].open.clone())
    };
    let node = Some(vec![CareProgram::Node]);
    let cleanup = Cleanup::default();
    let apply = |plan: &str, id: &str| cleanup.apply(&broker, plan, vec![id.to_owned()]).unwrap();

    // A build tool that runs keeps the folder out of the review.
    set_test_programs(&["cargo"]);
    assert_eq!((find().0.len(), find().1.status.as_str()), (0, "In use or locked"));

    // Without an answer the folder is found, and stays.
    set_test_programs(&["node"]);
    let (plan, id, open) = review(&cleanup);
    assert_eq!(open, node);
    let asked = apply(&plan, &id);
    assert!(asked.batch.is_empty() && dist.exists());
    assert_eq!(
        (asked.outcomes[0].status.as_str(), &asked.outcomes[0].open),
        ("ask", &node)
    );

    // The answer covers neither another process nor another program.
    let first = asked.question.unwrap();
    set_test_programs(&["node", "node", "java"]);
    cleanup.nothing_installing(&first).unwrap();
    assert!(cleanup.nothing_installing(&first).is_err());
    let asked = apply(&plan, &id);
    assert_eq!(asked.outcomes[0].open, Some(vec![CareProgram::Node, CareProgram::Java]));
    assert!(dist.exists());

    // A build tool that starts later still blocks, whatever was answered.
    cleanup.nothing_installing(&asked.question.unwrap()).unwrap();
    set_test_programs(&["node", "cargo"]);
    assert_eq!(apply(&plan, &id).outcomes[0].status, "in-use");
    assert!(dist.exists());

    set_test_programs(&["node"]);
    let (plan, id, _) = review(&cleanup);
    let moved = apply(&plan, &id);
    assert_eq!(moved.outcomes[0].status, "moved");
    assert!(!dist.exists() && project.join("package.json").exists());

    // It left the project already, so an open program is no reason to keep it out of the Trash.
    // Another folder in its place is refused, so this test ends before the real Trash and after the
    // check for programs.
    set_test_programs(&["cargo"]);
    let batch = vault(broker.config(), false).unwrap().path.join(&moved.batch);
    let held = batch.join(format!("project-{id}"));
    fs::rename(&held, base.join("aside")).unwrap();
    fs::create_dir(&held).unwrap();
    assert_eq!(
        cleanup.trash(&broker, &moved.batch, &[id]).unwrap().outcomes[0].status,
        "skipped"
    );
}

#[test]
fn a_folder_stays_while_a_file_inside_is_open_or_a_reference() {
    let d = tempfile::Builder::new().prefix("care-open-inside-").tempdir().unwrap();
    let base = d.path().canonicalize().unwrap();
    let broker = Broker::new(
        std::sync::Arc::new(QuietShell),
        crate::Places {
            worker: base.join("unused"),
            config: base.join("config"),
            cache: base.join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    let (open, reference, other) = (base.join("build"), base.join("dist"), base.join("target"));
    for dir in [&open, &reference, &other] {
        fs::create_dir_all(dir.join("inner")).unwrap();
        fs::write(dir.join("inner/report.pdf"), b"%PDF-1.4 made up").unwrap();
    }
    assert!(broker.care_free(&open) && broker.care_free(&reference));
    broker.opened(vec![open.join("inner/report.pdf")]);
    let reviews = crate::system_care::Reviews::default();
    let grant = reviews.grant(reference.join("inner")).unwrap().grant;
    reviews.reference(&grant, true).unwrap();
    assert!(!broker.care_free(&open), "a document inside is open");
    assert!(reviews.references_inside(&reference) && !reviews.references_inside(&other));
    assert!(broker.care_free(&other));
}

#[test]
fn only_the_background_frees_expired_rebuildable_caches_and_opening_recovery_never_does() {
    use std::sync::Arc;
    let Some(base) = receipt_home() else { return };
    let broker = Broker::new(
        Arc::new(QuietShell),
        crate::Places {
            worker: base.join("unused"),
            config: base.join("config"),
            cache: base.join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    let root = vault(broker.config(), true).unwrap();

    let current_ms = now();
    let old_ms = current_ms.saturating_sub(10 * 86_400_000);
    let fresh_ms = current_ms.saturating_sub(2 * 86_400_000);

    let keep_orig = base.join("orig.pdf");
    fs::write(&keep_orig, b"important").unwrap();

    let hold = |name: &str, kind: Kind, source: &str, when: u64, keeper: Option<Target>, term: Option<u32>| {
        let p = match kind {
            Kind::Script | Kind::Chromium => receipt_file(&base, source, &format!("{:0>16}_0", &name[1..])),
            Kind::Npm => receipt_file(&base, source, &format!("ab/cd/{}", "a".repeat(124))),
            _ => base.join(name),
        };
        write_receipt_file(&p, kind, b"important");
        let pick = Pick {
            id: ff_jobs::id(),
            target: Target::new(&p).unwrap(),
            keeper: keeper.map(Box::new),
            kind,
            source: source.into(),
        };
        let batch = ff_jobs::id();
        let receipt = Receipt {
            when,
            picks: vec![pick],
        };
        let dir = record(&root, &batch, &receipt, term).unwrap();
        move_file::move_one(&receipt.picks[0].target, &receipt.picks[0].held(&dir).unwrap()).unwrap();
        batch
    };
    // Moved while the release was on with 7 days.
    let stage = |name: &str, kind: Kind, source: &str, when: u64, keeper: Option<Target>| {
        hold(name, kind, source, when, keeper, Some(7))
    };

    let old_script = stage("s1", Kind::Script, "VS Code · compiled scripts", old_ms, None);
    let old_browser = stage("b1", Kind::Chromium, "Chrome · Default", old_ms, None);
    let fresh_script = stage("s2", Kind::Script, "VS Code · compiled scripts", fresh_ms, None);
    let old_npm = stage("n1", Kind::Npm, "npm downloads", old_ms, None);
    let old_copy = stage(
        "c1.pdf",
        Kind::Copy,
        "Exact copy",
        old_ms,
        Some(Target::new(&keep_orig).unwrap()),
    );
    let old_leftover = stage("l1", Kind::Leftover, "Discord", old_ms, None);
    let old_project = stage("p1", Kind::Project, "Rust · incremental builds", old_ms, None);

    let ahead = stage(
        "s3",
        Kind::Script,
        "VS Code · compiled scripts",
        current_ms + 86_400_000,
        None,
    );
    // Moved before the person turned it on, or while the days were 30. A later choice changes neither.
    let scripts = "VS Code · compiled scripts";
    let before_it_was_on = hold("s4", Kind::Script, scripts, old_ms, None, None);
    let longer_term = hold("s5", Kind::Script, scripts, old_ms, None, Some(30));
    let strange_term = hold("s6", Kind::Script, scripts, old_ms, None, Some(1));
    let listed = || {
        let reply = broker.run(crate::Command::CareRecovery).unwrap();
        let crate::Reply::Json(val) = reply else { panic!("json") };
        val
    };
    assert_eq!(listed()["batches"].as_array().unwrap().len(), 11);

    // Off by default: the background releases nothing, and no date is shown.
    assert!(listed()["batches"]
        .as_array()
        .unwrap()
        .iter()
        .all(|b| b.get("expires").is_none()));
    assert_eq!(broker.care_monitor().settings.weekly, None);
    broker.release_held_caches(current_ms);
    assert_eq!(listed()["batches"].as_array().unwrap().len(), 11);

    // Invalid day choices are rejected; 7 and 30 are accepted.
    let bad = crate::Settings {
        care_auto_release_days: Some(14),
        ..Default::default()
    };
    assert!(bad.check().is_err());

    // Turn on 7-day automatic release via settings.
    allow_app_data(&broker, Some(7));
    let val = listed();
    let date = |batch: &str| {
        let all = val["batches"].as_array().unwrap();
        all.iter().find(|b| b["batch"] == batch).unwrap()["expires"].as_u64()
    };
    assert_eq!(date(&fresh_script), Some(fresh_ms + 7 * 86_400_000));
    assert_eq!(date(&longer_term), Some(old_ms + 30 * 86_400_000));
    for never in [&before_it_was_on, &strange_term, &old_npm, &old_copy] {
        assert_eq!(date(never), None, "no date for {never}");
    }

    // Opening Recovery shows expired caches and leaves them.
    for _ in 0..2 {
        let val = listed();
        assert_eq!(val["batches"].as_array().unwrap().len(), 11);
        assert_eq!(val["released"], 0);
    }

    // A clock that jumps ahead makes everything look expired. Nothing goes until it ran evenly again.
    let (mut clock, minute) = (super::super::release::EvenClock::default(), 60_000);
    clock.release(&broker, current_ms - 400 * 86_400_000, 0);
    clock.release(&broker, current_ms, 20 * minute);
    clock.release(&broker, current_ms + 10 * minute, 30 * minute);
    assert_eq!(listed()["batches"].as_array().unwrap().len(), 11);

    // The weekly check is off, and the background releases all the same.
    clock.release(&broker, current_ms + 15 * minute, 35 * minute);
    let val = listed();
    let remaining: Vec<&str> = val["batches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["batch"].as_str().unwrap())
        .collect();
    assert!(!remaining.contains(&old_script.as_str()));
    assert!(!remaining.contains(&old_browser.as_str()));
    assert_eq!(val["released"], 2, "the person is told what was released");
    for kept in [
        &fresh_script,
        &old_npm,
        &old_copy,
        &old_leftover,
        &old_project,
        &ahead,
        &before_it_was_on,
        &longer_term,
        &strange_term,
    ] {
        assert!(remaining.contains(&kept.as_str()), "must keep {kept}");
    }
}

#[test]
fn moving_a_batch_syncs_once_per_directory_and_recovers_if_stopped_before_final_sync() {
    let d = tempfile::Builder::new().prefix("care-fast-move-").tempdir().unwrap();
    let base = d.path().canonicalize().unwrap();
    let src = base.join("cache");
    fs::create_dir(&src).unwrap();
    let mut picks = Vec::with_capacity(64);
    for n in 0_u32..64 {
        let path = src.join(format!("{n:016x}_0"));
        fs::write(&path, format!("item-{n}")).unwrap();
        picks.push(Pick {
            id: ff_jobs::id(),
            target: Target::new(&path).unwrap(),
            keeper: None,
            kind: Kind::Chromium,
            source: "Chrome · Default".into(),
        });
    }
    let root = vault(&base, true).unwrap();
    let batch = ff_jobs::id();
    let receipt = Receipt { when: now(), picks };
    let dir = journal(&root, &batch, &receipt).unwrap();

    let before = move_file::dir_sync_count();
    // Simulate stopping halfway through the batch before the final directory sync.
    for p in &receipt.picks[..32] {
        move_file::move_one(&p.target, &p.held(&dir).unwrap()).unwrap();
    }
    let after_half = move_file::dir_sync_count();
    // Recovery still sees the 32 completed moves after a crash before the final sync.
    let report = Cleanup::default().recovery(&base).unwrap();
    assert_eq!(report.unavailable, 0);
    assert_eq!(report.batches.len(), 1);
    assert_eq!(report.batches[0].items.len(), 32);
    // Unmoved files remain untouched at their original paths.
    assert_eq!(fs::read(receipt.picks[32].target.path()).unwrap(), b"item-32");
    // Finish the remaining moves and sync each directory once at the end.
    for p in &receipt.picks[32..] {
        move_file::move_one(&p.target, &p.held(&dir).unwrap()).unwrap();
    }
    move_file::sync(&dir.path).unwrap();
    move_file::sync(&src).unwrap();
    let total_syncs = move_file::dir_sync_count() - before;
    assert!(
        after_half == before && total_syncs == 2,
        "expected no per-file syncs; got {total_syncs} syncs for 64 moves"
    );
    // Restore one item from the batch and verify identical bytes.
    let first = &receipt.picks[0];
    move_file::move_one(&first.held(&dir).unwrap(), &first.target).unwrap();
    assert_eq!(fs::read(first.target.path()).unwrap(), b"item-0");
}

#[test]
fn a_real_batch_of_moves_syncs_each_folder_once_and_not_once_for_each_file() {
    use std::sync::Arc;
    let d = tempfile::Builder::new().prefix("care-batch-sync-").tempdir().unwrap();
    let base = d.path().canonicalize().unwrap();
    let broker = Broker::new(
        Arc::new(QuietShell),
        crate::Places {
            worker: base.join("unused"),
            config: base.join("config"),
            cache: base.join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    let count = 12;
    let groups = (0..count)
        .map(|n| {
            ["keep", "extra"].map(|word| {
                let path = base.join(format!("{word}-{n}.pdf"));
                fs::write(&path, format!("same bytes {n}")).unwrap();
                let identity = Identity::of(&path).unwrap();
                (path, identity)
            })
        })
        .map(Vec::from)
        .collect();
    let cleanup = Cleanup::default();
    let plan = cleanup.with_keepers(&broker, groups, &AtomicBool::new(false)).unwrap();
    for item in &plan.items {
        let decision = item.decision.as_ref().unwrap();
        assert!(decision.eligible && decision.reversible && !decision.suggested && !decision.discardable);
        assert!(matches!(decision.group, CareGroup::Other));
    }
    let ids = plan.items.iter().map(|i| i.id.clone()).collect();
    let before = move_file::dir_sync_count();
    let done = cleanup.apply(&broker, &plan.plan, ids).unwrap();
    assert_eq!(done.outcomes.iter().filter(|o| o.status == "moved").count(), count);
    // Two for the record before the first move, then one for each of the two folders.
    assert_eq!(move_file::dir_sync_count() - before, 4);
}

#[test]
fn an_item_returns_to_its_own_place_before_the_trash_takes_it() {
    let d = tempfile::Builder::new().prefix("care-origin-").tempdir().unwrap();
    let base = d.path().canonicalize().unwrap();
    #[cfg(target_os = "linux")]
    move_file::set_test_trash_root(Some(base.join("test-trash")));
    struct CleanupGuard;
    impl Drop for CleanupGuard {
        fn drop(&mut self) {
            #[cfg(target_os = "linux")]
            move_file::set_test_trash_root(None);
            for path in move_file::take_test_trashed() {
                let _ = fs::remove_file(path);
            }
        }
    }
    let _cleanup = CleanupGuard;
    let root = vault(&base, true).unwrap();
    let hold = |path: &Path| {
        let pick = Pick {
            id: ff_jobs::id(),
            target: Target::new(path).unwrap(),
            keeper: None,
            kind: Kind::Leftover,
            source: "Example".into(),
        };
        let held = pick.held(&root).unwrap();
        move_file::move_one(&pick.target, &held).unwrap();
        (pick, held)
    };
    let free = base.join("0011223344556677_0");
    fs::write(&free, b"free place").unwrap();
    let (pick, held) = hold(&free);
    move_file::trash(&held, &pick.target).unwrap();
    assert!(!held.path().exists() && !free.exists());
    #[cfg(not(target_os = "linux"))]
    assert_eq!(move_file::take_trash_origins(), std::slice::from_ref(&free));
    #[cfg(target_os = "linux")]
    {
        let info = fs::read_to_string(base.join("test-trash/info/0011223344556677_0.trashinfo")).unwrap();
        assert!(info.contains(&format!("Path={}\n", free.display())));
        assert!(!info.contains("1970"));
    }

    // Something new at that place stays untouched, and the item still reaches the Trash.
    let taken = base.join("8899aabbccddeeff_0");
    fs::write(&taken, b"old").unwrap();
    let (pick, held) = hold(&taken);
    fs::write(&taken, b"new").unwrap();
    move_file::trash(&held, &pick.target).unwrap();
    assert!(!held.path().exists());
    assert_eq!(fs::read(&taken).unwrap(), b"new");
}

#[test]
fn old_and_new_receipts_read_in_both_versions() {
    let d = tempfile::tempdir().unwrap();
    let root = vault(d.path(), true).unwrap();
    let path = d.path().join("one");
    fs::write(&path, b"made up").unwrap();
    let receipt = Receipt {
        when: 1_000,
        picks: vec![Pick {
            id: ff_jobs::id(),
            target: Target::new(&path.canonicalize().unwrap()).unwrap(),
            keeper: None,
            kind: Kind::Script,
            source: "VS Code · compiled scripts".into(),
        }],
    };
    let note = |dir: &Root| fs::read(dir.path.join("receipt.json")).unwrap();
    let (old, new) = (ff_jobs::id(), ff_jobs::id());
    let plain = journal(&root, &old, &receipt).unwrap();
    // An earlier version writes and reads exactly these two fields.
    assert_eq!(note(&plain), serde_json::to_vec(&receipt).unwrap());
    assert_eq!(read_record(&root, &old).unwrap().1.expires(), None);
    let dated = record(&root, &new, &receipt, Some(7)).unwrap();
    let earlier: Receipt = serde_json::from_slice(&note(&dated)).unwrap();
    assert_eq!(earlier.picks[0].id, receipt.picks[0].id);
    // Its own release skips a group without a time. Otherwise going back would delete what was promised to stay.
    assert_eq!(earlier.when, 0);
    assert_eq!(read_record(&root, &new).unwrap().1.receipt.when, 1_000);
    assert_eq!(read_record(&root, &new).unwrap().1.expires(), Some(1_000 + 7 * DAY_MS));
}
