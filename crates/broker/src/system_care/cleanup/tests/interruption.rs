//! Stop, a crash, a full disk and a refused folder. Everything that was not finished is still there, once.
use super::super::super::activity::set_test_programs;
use super::*;
use crate::{Command, Event, Places, Reply, Settings};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicIsize, Ordering::SeqCst},
        Arc, OnceLock, Weak,
    },
};

/// Presses Stop as soon as a number of items is done, as a person who watches the progress can.
#[derive(Default)]
struct Watcher {
    files: Mutex<Vec<PathBuf>>,
    left: AtomicIsize,
    /// The plan or batch that the Stop is for.
    change: Mutex<String>,
    told: Mutex<Vec<String>>,
    broker: OnceLock<Weak<Broker>>,
}

impl Watcher {
    fn stop_after(&self, items: isize, change: &Value) {
        change.as_str().unwrap().clone_into(&mut self.change.lock().unwrap());
        self.left.store(items, SeqCst);
    }
}

impl crate::Shell for Watcher {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.files.lock().unwrap().clone()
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
    fn emit(&self, event: Event) {
        let Event::CareProgress { status, .. } = event else {
            return;
        };
        self.told.lock().unwrap().push(status);
        if self.left.fetch_sub(1, SeqCst) == 1 {
            stop_change(
                &self.broker.get().unwrap().upgrade().unwrap(),
                &self.change.lock().unwrap(),
            );
        }
    }
}

fn desk(base: &Path) -> (Arc<Watcher>, Arc<Broker>) {
    let shell = Arc::new(Watcher::default());
    let places = Places {
        worker: base.join("unused"),
        config: base.join("config"),
        cache: base.join("cache"),
        version: "test".into(),
    };
    let broker = Broker::new(shell.clone(), places).unwrap();
    shell.broker.set(Arc::downgrade(&broker)).unwrap();
    (shell, broker)
}

fn send(broker: &Broker, command: Value) -> Result<Value> {
    match broker.run(serde_json::from_value::<Command>(command).unwrap())? {
        Reply::Json(reply) => Ok(reply),
        Reply::Pixels(_) => panic!("no picture was asked for"),
    }
}

fn stop_change(broker: &Broker, change: &str) {
    send(
        broker,
        json!({"do": "cancelSystemCare", "id": "care-moves", "change": change}),
    )
    .unwrap();
}

fn choose(broker: &Broker, days: Option<u32>) {
    let settings = Settings {
        care_auto_release_days: days,
        care_protected_choice: Some(true),
        ..Default::default()
    };
    let settings = Box::new(settings);
    broker.run(Command::SetSettings { settings, review: None }).unwrap();
}

fn statuses(reply: &Value) -> Vec<&str> {
    let outcomes = reply["outcomes"].as_array().unwrap();
    outcomes.iter().map(|o| o["status"].as_str().unwrap()).collect()
}

fn ids(items: &Value) -> Vec<Value> {
    items.as_array().unwrap().iter().map(|i| i["id"].clone()).collect()
}

#[test]
fn only_a_checked_idle_cache_can_be_suggested_and_exclusions_cannot_be_bypassed() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().canonicalize().unwrap();
    let (_, broker) = desk(&home);
    let cleanup = Cleanup::default();
    let rule = catalog::rules::rule_by_name("Go build cache").unwrap();
    let dir = home.join(rule.place);
    let name = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad-d";
    let path = dir.join("ba").join(name);
    let write = |file: &Path, data: &[u8]| {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, data).unwrap();
        File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(100_000))
            .unwrap();
    };
    write(&path, b"abc");
    fs::write(dir.join("not-a-cache.pdf"), b"keep").unwrap();
    let stop = AtomicBool::new(false);
    let scan = || {
        catalog::scan(
            vec![catalog::Source {
                home: home.clone(),
                dir: dir.clone(),
                label: rule.name.into(),
                kind: rule.kind,
                locks: vec![],
            }],
            &stop,
        )
        .unwrap()
    };
    let review = || {
        let plan = cleanup.permit().publish(&broker, scan(), &stop).unwrap();
        assert_eq!(plan.items.len(), 1);
        plan
    };
    set_test_programs(&[]);
    let idle = review();
    let decision = idle.items[0].decision.as_ref().unwrap();
    assert!(decision.eligible && decision.suggested && decision.reversible && decision.discardable);
    assert!(!decision.typed && !decision.reason.is_empty());
    assert!(matches!(decision.destination, CareDestination::Recovery));
    // Stop after the new plan was stored, but before its token reached the page.
    let reviews = crate::system_care::Reviews::default();
    let stopped = reviews.plan_task("retry", None, &cleanup, |_, stop| {
        let fresh = cleanup.permit().publish(&broker, scan(), stop)?;
        assert!(cleanup.plans.lock().unwrap().contains_key(&fresh.plan));
        reviews.cancel("retry");
        Ok(fresh)
    });
    assert!(matches!(stopped, Err(FfError::Cancelled)));
    assert_eq!(cleanup.plans.lock().unwrap().len(), 1);
    let mut partial = scan();
    partial.sources[0].status = "Partial".into();
    let partial = cleanup.permit().publish(&broker, partial, &stop).unwrap();
    assert!(!partial.items[0].decision.as_ref().unwrap().suggested);
    set_test_programs(&["go"]);
    assert!(scan().picks.is_empty());
    set_test_programs(&[]);

    let settings = Box::new(Settings {
        care_ignored: vec![rule.name.into()],
        ..Default::default()
    });
    broker.run(Command::SetSettings { settings, review: None }).unwrap();
    let ignored = review();
    let decision = ignored.items[0].decision.as_ref().unwrap();
    assert!(!decision.eligible && !decision.suggested && !decision.discardable);
    let apply = |plan: &CarePlan| cleanup.apply(&broker, &plan.plan, vec![plan.items[0].id.clone()]);
    assert_eq!(apply(&idle).unwrap().outcomes[0].status, "skipped");
    choose(&broker, None);
    assert!(apply(&ignored).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"abc");
    assert_eq!(fs::read(dir.join("not-a-cache.pdf")).unwrap(), b"keep");

    let revoked = cleanup.permit().plan(scan(), |_| {
        cleanup.revoke();
        Ok(None)
    });
    assert!(matches!(revoked, Err(FfError::Cancelled)));
    assert!(cleanup.plans.lock().unwrap().is_empty());

    // A matching name outside the shard is not an output, even with matching bytes.
    // Nor is a file in the right place whose bytes changed without a size or time change.
    let pick = scan().picks.pop().unwrap();
    assert!(catalog::eligible_at(&home, &pick));
    write(&dir.join("notes").join(name), b"abc");
    write(&dir.join("aa").join(name), b"abc");
    write(&path, b"xyz");
    assert!(!catalog::eligible_at(&home, &pick));
    assert!(scan().picks.is_empty());
}

#[test]
fn a_gradle_archive_needs_review_and_a_live_build_keeps_it_out_of_the_plan() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().canonicalize().unwrap();
    let (_, broker) = desk(&home);
    let cleanup = Cleanup::default();
    let rule = catalog::rules::rule_by_name("Gradle build cache").unwrap();
    let dir = home.join(rule.place);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a".repeat(32));
    // A gzip-compressed tar containing one METADATA entry.
    let archive = [
        31, 139, 8, 0, 0, 0, 0, 0, 0, 255, 237, 206, 177, 13, 131, 48, 20, 4, 80, 106, 166, 200, 8, 150, 112, 72, 109,
        137, 148, 116, 44, 144, 130, 5, 192, 217, 31, 131, 20, 9, 209, 81, 144, 164, 120, 175, 185, 175, 223, 220, 245,
        207, 33, 117, 105, 72, 213, 133, 66, 209, 198, 184, 101, 113, 204, 226, 190, 187, 215, 255, 35, 196, 166, 186,
        133, 43, 71, 125, 188, 231, 252, 154, 74, 229, 55, 186, 254, 80, 30, 231, 92, 255, 122, 4, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 167, 45, 63, 205, 96, 105, 0, 40, 0, 0,
    ];
    fs::write(&path, archive).unwrap();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(100_000))
        .unwrap();
    let stop = AtomicBool::new(false);
    let scan = || {
        catalog::scan(
            vec![catalog::Source {
                home: home.clone(),
                dir: dir.clone(),
                label: rule.name.into(),
                kind: rule.kind,
                locks: vec![],
            }],
            &stop,
        )
        .unwrap()
    };
    set_test_programs(&[]);
    assert!(scan().picks.is_empty());
    fs::write(dir.join("build-cache-1.lock"), b"lock").unwrap();
    let idle = scan();
    assert!(!idle.picks[0].releases());
    assert!(catalog::eligible_at(&home, &idle.picks[0]));
    let plan = cleanup.permit().publish(&broker, idle, &stop).unwrap();
    let decision = plan.items[0].decision.as_ref().unwrap();
    assert!(decision.eligible && !decision.suggested);
    set_test_programs(&["java"]);
    let shared = cleanup.permit().publish(&broker, scan(), &stop).unwrap();
    let decision = shared.items[0].decision.as_ref().unwrap();
    assert!(decision.eligible && !decision.suggested && shared.items[0].open.is_some());
    set_test_programs(&["gradle"]);
    assert!(scan().picks.is_empty());
    set_test_programs(&[]);
    let pick = scan().picks.pop().unwrap();
    fs::remove_file(dir.join("build-cache-1.lock")).unwrap();
    assert!(!catalog::eligible_at(&home, &pick));
}

/// Five copies of one kept file, ready to move.
fn copies(base: &Path, shell: &Watcher, broker: &Broker) -> Value {
    let names = ["keep.pdf", "a.pdf", "b.pdf", "c.pdf", "d.pdf", "e.pdf"];
    for name in names {
        fs::write(base.join(name), b"the same words").unwrap();
    }
    *shell.files.lock().unwrap() = names.iter().map(|n| base.join(n)).collect();
    send(broker, json!({"do": "careCopies", "id": "copies"})).unwrap()
}

fn present(base: &Path) -> usize {
    ["a", "b", "c", "d", "e"]
        .iter()
        .filter(|n| fs::read(base.join(format!("{n}.pdf"))).is_ok_and(|b| b == b"the same words"))
        .count()
}

#[test]
fn stop_ends_a_move_a_restore_and_the_trash_before_the_next_item() {
    let d = tempfile::Builder::new().prefix("care-stop-").tempdir().unwrap();
    let base = d.path().canonicalize().unwrap();
    #[cfg(target_os = "linux")]
    move_file::set_test_trash_root(Some(base.join("test-trash")));
    let (shell, broker) = desk(&base);
    set_test_programs(&[]);
    let held = || send(&broker, json!({"do": "careRecovery"})).unwrap()["batches"][0].clone();

    let plan = copies(&base, &shell, &broker);
    shell.stop_after(2, &plan["plan"]);
    let moved = send(
        &broker,
        json!({"do": "careApply", "plan": plan["plan"], "items": ids(&plan["items"])}),
    )
    .unwrap();
    assert_eq!(statuses(&moved), ["moved", "moved", "stopped", "stopped", "stopped"]);
    assert_eq!((present(&base), held()["items"].as_array().unwrap().len()), (3, 2));
    assert!(moved["availableBefore"].is_u64() && moved["availableAfter"].is_u64());

    // That Stop is over. The next change runs, and is stopped by its own.
    let batch = &moved["batch"];
    shell.stop_after(1, batch);
    shell.told.lock().unwrap().clear();
    let back = json!({"do": "careRestore", "batch": batch, "items": ids(&held()["items"])});
    let restored = send(&broker, back).unwrap();
    assert_eq!(statuses(&restored), ["restored", "stopped"]);
    assert_eq!(*shell.told.lock().unwrap(), ["restored", "stopped"]);
    assert_eq!((present(&base), held()["items"].as_array().unwrap().len()), (4, 1));
    assert!(restored["availableChange"].is_i64());
    let back = json!({"do": "careRestore", "batch": batch, "items": ids(&held()["items"])});
    assert_eq!(statuses(&send(&broker, back).unwrap()), ["restored"]);
    assert_eq!(present(&base), 5);

    let plan = copies(&base, &shell, &broker);
    let moved = send(
        &broker,
        json!({"do": "careApply", "plan": plan["plan"], "items": ids(&plan["items"])}),
    )
    .unwrap();
    assert_eq!(present(&base), 0);
    shell.stop_after(1, &moved["batch"]);
    let bin = json!({"do": "careTrashItems", "batch": moved["batch"], "items": ids(&held()["items"])});
    let binned = send(&broker, bin).unwrap();
    for path in move_file::take_test_trashed() {
        let _ = fs::remove_file(path);
    }
    #[cfg(target_os = "linux")]
    move_file::set_test_trash_root(None);
    assert_eq!(
        statuses(&binned),
        ["trashed", "stopped", "stopped", "stopped", "stopped"]
    );
    assert!(binned["availableAfter"].is_u64());
    let back = json!({"do": "careRestore", "batch": moved["batch"], "items": ids(&held()["items"])});
    assert_eq!(statuses(&send(&broker, back).unwrap()), ["restored"; 4]);
    assert_eq!(present(&base), 4);
}

#[test]
fn stop_during_a_permanent_deletion_keeps_every_later_file() {
    let Some(base) = receipt_home() else { return };
    let (shell, broker) = desk(&base);
    choose(&broker, None);
    set_test_programs(&[]);
    let root = vault(broker.config(), true).unwrap();
    let picks: Vec<_> = (0..4)
        .map(|n| {
            let path = receipt_file(&base, "VS Code · compiled scripts", &format!("{n:016x}_0"));
            fs::write(&path, catalog::record(format!("script {n}").as_bytes())).unwrap();
            Pick {
                id: ff_jobs::id(),
                target: Target::new(&path).unwrap(),
                keeper: None,
                kind: Kind::Script,
                source: "VS Code · compiled scripts".into(),
            }
        })
        .collect();
    let receipt = Receipt { when: now(), picks };
    let batch = ff_jobs::id();
    let dir = journal(&root, &batch, &receipt).unwrap();
    for p in &receipt.picks {
        move_file::move_one(&p.target, &p.held(&dir).unwrap()).unwrap();
    }
    let items: Vec<_> = receipt.picks.iter().map(|p| p.id.clone()).collect();
    shell.stop_after(1, &json!(batch));
    let request = json!({"do": "careDiscardCache", "batch": batch, "items": items, "confirmation": "CONFIRM"});
    let reply = send(&broker, request).unwrap();
    assert_eq!(statuses(&reply), ["discarded", "stopped", "stopped", "stopped"]);
    for (n, p) in receipt.picks.iter().enumerate().skip(1) {
        assert_eq!(
            fs::read(p.held(&dir).unwrap().path()).unwrap(),
            catalog::record(format!("script {n}").as_bytes())
        );
    }
    let held = send(&broker, json!({"do": "careRecovery"})).unwrap();
    assert_eq!(held["batches"][0]["items"].as_array().unwrap().len(), 3);
    assert_eq!(held["unavailable"], 0);
}

#[test]
fn a_stop_that_overtakes_its_change_still_counts_and_an_old_one_does_not() {
    let d = tempfile::Builder::new().prefix("care-stop-").tempdir().unwrap();
    let base = d.path().canonicalize().unwrap();
    let (shell, broker) = desk(&base);
    set_test_programs(&[]);
    let plan = copies(&base, &shell, &broker);
    let apply = |plan: &Value| {
        let request = json!({"do": "careApply", "plan": plan["plan"], "items": ids(&plan["items"])});
        send(&broker, request).unwrap()
    };
    stop_change(&broker, plan["plan"].as_str().unwrap());
    let reply = apply(&plan);
    assert_eq!((statuses(&reply), present(&base)), (vec!["stopped"; 5], 5));
    assert_eq!(reply["batch"], "");
    assert!(!base.join("config/system-care").exists(), "nothing was written either");
    let plan = copies(&base, &shell, &broker);
    // A Stop that came too late for another change says nothing about this one.
    stop_change(&broker, "another");
    assert_eq!(statuses(&apply(&plan)), ["moved"; 5]);

    let cleanup = Cleanup::default();
    let long_ago = Instant::now().checked_sub(EARLY_STOP).unwrap();
    cleanup.gate.lock().unwrap().early = Some((long_ago, "one".into()));
    let running = cleanup.begin("one");
    cleanup.stop("of another tab");
    assert!(!cleanup.stopped(), "a Stop ends only the change it is for");
    cleanup.stop("one");
    assert!(cleanup.stopped());
    drop(running);
    let _next = cleanup.begin("one");
    assert!(!cleanup.stopped(), "a Stop ends with the change it was for");
}

#[test]
fn the_automatic_release_gives_way_in_the_middle_to_a_withdrawn_permission() {
    let Some(base) = receipt_home() else { return };
    let (_, broker) = desk(&base);
    set_test_programs(&[]);
    choose(&broker, Some(7));
    let root = vault(broker.config(), true).unwrap();
    let hold = |count: u64| {
        let picks: Vec<_> = (0..count)
            .map(|n| {
                let path = receipt_file(&base, "VS Code · compiled scripts", &format!("{n:016x}_0"));
                fs::write(&path, catalog::record(&n.to_le_bytes())).unwrap();
                Pick {
                    id: ff_jobs::id(),
                    target: Target::new(&path).unwrap(),
                    keeper: None,
                    kind: Kind::Script,
                    source: "VS Code · compiled scripts".into(),
                }
            })
            .collect();
        let receipt = Receipt {
            when: now() - 8 * DAY_MS,
            picks,
        };
        let dir = record(&root, &ff_jobs::id(), &receipt, Some(7)).unwrap();
        for p in &receipt.picks {
            move_file::move_one(&p.target, &p.held(&dir).unwrap()).unwrap();
        }
        (dir, receipt)
    };
    let (dir, receipt) = hold(1500);
    let first = std::ffi::OsString::from(receipt.picks[0].held(&dir).unwrap().leaf);
    let cleanup = Cleanup::default();
    let released = std::thread::scope(|scope| {
        scope.spawn(|| {
            let start = Instant::now();
            // Inspect the directory, never the file. A Windows delete needs exclusive access,
            // and an error while opening the file is not evidence that it disappeared.
            while fs::read_dir(&dir.path)
                .unwrap()
                .any(|e| e.unwrap().file_name() == first)
            {
                assert!(start.elapsed() < Duration::from_secs(30), "no item was released");
                std::thread::yield_now();
            }
            cleanup.revoke();
        });
        cleanup.release_expired(&broker, now()).unwrap()
    });
    let left = receipt
        .picks
        .iter()
        .filter(|p| p.held(&dir).unwrap().path().try_exists().unwrap())
        .count();
    assert!(released > 0 && left > 0, "{released} released, {left} left");
    assert_eq!(released + left, 1500);

    // Off keeps the rest, and so does an app that is closing.
    choose(&broker, None);
    assert_eq!(cleanup.release_expired(&broker, now()).unwrap(), 0);
    choose(&broker, Some(7));
    broker.close();
    assert_eq!(cleanup.release_expired(&broker, now()).unwrap(), 0);
    assert!(receipt.picks[1499].held(&dir).unwrap().path().exists());
}

const ROLE: &str = "QH_CARE_ROLE";
const HOLDS: usize = 6;
#[cfg(target_os = "linux")]
const BROWSER: (&str, &str) = (".cache/google-chrome", ".config/google-chrome");
#[cfg(target_os = "macos")]
const BROWSER: (&str, &str) = (
    "Library/Caches/Google/Chrome",
    "Library/Application Support/Google/Chrome",
);
#[cfg(windows)]
const BROWSER: (&str, &str) = (
    "AppData/Local/Google/Chrome/User Data",
    "AppData/Local/Google/Chrome/User Data",
);

/// Two made-up browser profiles with old cache entries, and beside them what must never be touched.
fn browser(home: &Path) {
    let put = |name: String, data: &[u8]| {
        let path = home.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, data).unwrap();
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(40 * 86_400))
            .unwrap();
    };
    let (cache, config) = BROWSER;
    for (i, profile) in ["Default", "Profile 1"].iter().enumerate() {
        catalog::split_index(&home.join(cache).join(profile).join("Cache/Cache_Data"));
        for n in 0..HOLDS / 2 {
            let n = i * 10 + n;
            put(
                format!("{cache}/{profile}/Cache/Cache_Data/{n:016x}_0"),
                &catalog::record(format!("entry {n} ").repeat(50 + n).as_bytes()),
            );
        }
        put(
            format!("{cache}/{profile}/Cache/Cookies"),
            format!("trap {i}").as_bytes(),
        );
        for name in ["Cookies", "Login Data", "History"] {
            put(
                format!("{config}/{profile}/{name}"),
                format!("private {name} {i}").as_bytes(),
            );
        }
    }
    put("Documents/letter.txt".into(), b"mine");
}

#[test]
fn an_ignored_chromium_profile_stays_protected_when_its_collision_number_changes() {
    let Some(home) = receipt_home() else { return };
    let (_, broker) = desk(&home);
    set_test_programs(&[]);
    let shown = "é".repeat(40);
    let title = format!("Chrome · {shown}");
    let numbered = format!("{title} (2)");
    let [first, second] = ["a", "b"].map(|tail| {
        let name = format!("{shown}{tail}");
        let profile = home.join(BROWSER.1).join(&name);
        fs::create_dir_all(&profile).unwrap();
        fs::write(profile.join("Preferences"), b"{}").unwrap();
        let dir = home.join(BROWSER.0).join(name).join("Cache/Cache_Data");
        catalog::split_index(&dir);
        let entry = dir.join("0000000000000001_0");
        fs::write(&entry, catalog::record(tail.as_bytes())).unwrap();
        File::options()
            .write(true)
            .open(&entry)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(100_000))
            .unwrap();
        entry
    });
    let ignore = |label: &str| {
        let settings = Box::new(Settings {
            care_auto_release_days: Some(7),
            care_protected_choice: Some(true),
            care_ignored: vec![label.into()],
            ..Default::default()
        });
        broker.run(Command::SetSettings { settings, review: None }).unwrap();
    };
    let scan = || send(&broker, json!({"do": "careCaches", "id": "profiles", "browser": true})).unwrap();
    choose(&broker, Some(7));
    let plan = scan();
    let item = &plan["items"][1];
    assert_eq!(item["source"], numbered);
    let moved = send(
        &broker,
        json!({"do": "careApply", "plan": plan["plan"], "items": [item["id"]]}),
    )
    .unwrap();
    assert_eq!(statuses(&moved), ["moved"]);
    fs::rename(first.parent().unwrap(), home.join("earlier")).unwrap();
    ignore(&title);
    let held = || send(&broker, json!({"do": "careRecovery"})).unwrap()["batches"][0].clone();
    assert_eq!(held()["items"][0]["discardable"], false);
    let request = json!({"do": "careDiscardCache", "batch": moved["batch"],
        "items": [item["id"]], "confirmation": "CONFIRM"});
    assert_eq!(statuses(&send(&broker, request).unwrap()), ["skipped"]);
    broker.release_held_caches(now() + 8 * DAY_MS);
    assert_eq!(held()["items"][0]["id"], item["id"]);
    assert_eq!(statuses(&restore_all(&broker)[0]), ["restored"]);
    assert_eq!(fs::read(second).unwrap(), catalog::record(b"b"));

    ignore(&numbered);
    let current = scan();
    assert_eq!(current["items"][0]["source"], title);
    assert_eq!(current["items"][0]["decision"]["eligible"], false);
    assert!(broker.care_ignored(&format!("{title} (12)")));
    for other in [" (1)", " (02)", " (+2)", " (13)", " · Flatpak", " · Snap"] {
        assert!(!broker.care_ignored(&format!("{title}{other}")));
    }
    assert!(!broker.care_ignored(&format!("Edge · {shown}")));
    ignore("Chrome · Work (2)");
    assert!(!broker.care_ignored("Chrome · Work"));
    ignore("Chrome · Work� (2)");
    assert!(broker.care_ignored("Chrome · Work�"));
    #[cfg(target_os = "linux")]
    {
        ignore(&format!("{title} · Flatpak (2)"));
        assert!(broker.care_ignored(&format!("{title} · Flatpak")));
        assert!(!broker.care_ignored(&title));
        ignore("Brave · Work · Snap");
        assert!(broker.care_ignored("Brave · Work · Snap (2)"));
        assert!(!broker.care_ignored("Brave · Work"));
    }
}

/// Every file with its whole content, without the records of QuireHut itself.
fn inventory(home: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, home: &Path, all: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path == home.join("qh") {
                continue;
            }
            if path.is_dir() {
                walk(&path, home, all);
            } else {
                all.insert(path.strip_prefix(home).unwrap().into(), fs::read(&path).unwrap());
            }
        }
    }
    let mut all = BTreeMap::new();
    walk(home, home, &mut all);
    all
}

/// What lies in Recovery now, under whatever name.
fn vaulted(home: &Path) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    for group in fs::read_dir(home.join("qh/config/system-care"))
        .into_iter()
        .flatten()
        .flatten()
    {
        for file in fs::read_dir(group.path()).into_iter().flatten().flatten() {
            if file.file_name() != "receipt.json" {
                all.push(fs::read(file.path()).unwrap());
            }
        }
    }
    all
}

/// This test again in a process of its own, so that the made-up home is never the home of another test.
fn child(test: &str, home: &Path, role: &str, halt: &str) -> std::process::Child {
    let (_, module) = module_path!().split_once("::").unwrap();
    std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("{module}::{test}"), "--nocapture"])
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env(ROLE, role)
        .env("QH_CARE_HALT", halt)
        .env("QH_CARE_HALTED", home.join("qh/halted"))
        .env_remove("XDG_CACHE_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap()
}

fn made_up_home() -> PathBuf {
    let home = std::env::home_dir().unwrap();
    assert!(home.join("qh").is_dir() && home.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    home
}

fn review_browser(broker: &Broker) -> Value {
    let plan = send(broker, json!({"do": "careCaches", "id": "check", "browser": true})).unwrap();
    assert_eq!(plan["items"].as_array().unwrap().len(), HOLDS, "{plan}");
    let mut decision = &Value::Null;
    for item in plan["items"].as_array().unwrap() {
        if item["repeat"] != true {
            decision = &item["decision"];
        }
        assert_eq!(decision["group"], "browser");
        assert_eq!(decision["eligible"], true);
        assert_eq!(decision["suggested"], false);
        assert_eq!(decision["typed"], false);
    }
    plan
}

fn hold_all(broker: &Broker) -> Value {
    let plan = review_browser(broker);
    send(
        broker,
        json!({"do": "careApply", "plan": plan["plan"], "items": ids(&plan["items"])}),
    )
    .unwrap()
}

fn restore_all(broker: &Broker) -> Vec<Value> {
    let held = send(broker, json!({"do": "careRecovery"})).unwrap();
    assert_eq!(held["unavailable"], 0, "{held}");
    let batches = held["batches"].as_array().unwrap();
    batches
        .iter()
        .map(|b| {
            send(
                broker,
                json!({"do": "careRestore", "batch": b["batch"], "items": ids(&b["items"])}),
            )
            .unwrap()
        })
        .collect()
}

#[test]
fn a_killed_change_comes_back_with_every_file_once_and_unchanged() {
    const NAME: &str = "a_killed_change_comes_back_with_every_file_once_and_unchanged";
    if let Ok(role) = std::env::var(ROLE) {
        let (_, broker) = desk(&made_up_home().join("qh"));
        set_test_programs(&[]);
        choose(&broker, None);
        if role == "return" {
            for reply in restore_all(&broker) {
                assert!(statuses(&reply).iter().all(|s| *s == "restored"), "{reply}");
            }
            let held = send(&broker, json!({"do": "careRecovery"})).unwrap();
            assert_eq!(held["batches"], json!([]));
            return;
        }
        let moved = hold_all(&broker);
        let request = json!({"do": "careDiscardCache", "batch": moved["batch"],
            "items": ids(&moved["outcomes"]), "confirmation": "CONFIRM"});
        if role == "delete" {
            send(&broker, request).unwrap();
        } else if role == "restore" {
            restore_all(&broker);
        }
        panic!("the process had to be killed before this");
    }
    // The role, the step, and how many files are then gone for good, in Recovery and back in their place.
    let all = HOLDS;
    let mut cases = vec![
        ("move", "receipt:0", (0, 0, all)),
        ("move", "moved:0", (0, 1, all - 1)),
        ("move", "moved:3", (0, 4, all - 4)),
        ("restore", "moved:8", (0, all - 3, 3)),
    ];
    // Windows deletes through the open file, without a waiting name.
    if cfg!(unix) {
        cases.push(("delete", "isolated:0", (0, all, 0)));
        cases.push(("delete", "isolated:2", (2, all - 2, 0)));
    }
    for (role, halt, (gone, held, back)) in cases {
        let d = tempfile::Builder::new().prefix("care-kill-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        fs::create_dir(home.join("qh")).unwrap();
        browser(&home);
        let before = inventory(&home);
        let mut process = child(NAME, &home, role, halt);
        let until = Instant::now() + Duration::from_secs(60);
        while !home.join("qh/halted").exists() {
            assert!(
                process.try_wait().unwrap().is_none(),
                "{role} {halt} ended before its step"
            );
            assert!(Instant::now() < until, "{role} {halt} never came to its step");
            std::thread::sleep(Duration::from_millis(5));
        }
        process.kill().unwrap();
        process.wait().unwrap();

        let (now, vault) = (inventory(&home), vaulted(&home));
        assert_eq!(vault.len(), held, "{role} {halt}");
        assert_eq!(now.len(), before.len() - all + back, "{role} {halt}");
        assert!(now.iter().all(|(path, data)| before.get(path) == Some(data)));
        let missing: Vec<_> = before
            .iter()
            .filter(|(path, _)| !now.contains_key(*path))
            .map(|(_, data)| data)
            .collect();
        assert!(
            vault.iter().all(|data| missing.contains(&data)),
            "nothing is there twice"
        );

        assert!(child(NAME, &home, "return", "").wait().unwrap().success());
        let after = inventory(&home);
        assert_eq!(after.len(), before.len() - gone, "{role} {halt}");
        assert!(after.iter().all(|(path, data)| before.get(path) == Some(data)));
        assert!(vaulted(&home).is_empty());
    }
}

#[cfg(unix)]
#[test]
fn a_full_disk_or_a_refused_folder_leaves_every_other_file_in_its_right_place() {
    use std::os::unix::fs::PermissionsExt;
    const NAME: &str = "a_full_disk_or_a_refused_folder_leaves_every_other_file_in_its_right_place";
    if std::env::var_os(ROLE).is_none() {
        let d = tempfile::Builder::new().prefix("care-refuse-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        fs::create_dir(home.join("qh")).unwrap();
        browser(&home);
        assert!(child(NAME, &home, "refuse", "").wait().unwrap().success());
        return;
    }
    let home = made_up_home();
    let before = inventory(&home);
    let (_, broker) = desk(&home.join("qh"));
    set_test_programs(&[]);
    choose(&broker, Some(30));
    let listed = || send(&broker, json!({"do": "careRecovery"})).unwrap();

    // No file can grow beyond a few bytes, so the receipt fails with a real error of the system.
    let plan = review_browser(&broker);
    let apply = json!({"do": "careApply", "plan": plan["plan"], "items": ids(&plan["items"])});
    let limit = |bytes: libc::rlim_t| {
        let mut now = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: both calls get a live structure, and ignoring the signal turns it into an error of the write.
        unsafe {
            libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
            assert_eq!(libc::getrlimit(libc::RLIMIT_FSIZE, &mut now), 0);
            now.rlim_cur = bytes.min(now.rlim_max);
            assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &now), 0);
        }
    };
    limit(64);
    let full = send(&broker, apply);
    limit(libc::RLIM_INFINITY);
    assert!(full.is_err());
    assert_eq!(inventory(&home), before);
    assert_eq!(
        (listed()["batches"].clone(), listed()["unavailable"].clone()),
        (json!([]), json!(0))
    );
    let groups = || {
        let held = fs::read_dir(home.join("qh/config/system-care")).unwrap();
        held.flatten().filter(|e| e.path().is_dir()).count()
    };
    assert_eq!(groups(), 0, "no empty record stays behind");

    // Recovery is full: refused before anything changes.
    let vault = home.join("qh/config/system-care");
    let filled: Vec<_> = (0..MAX_BATCHES).map(|_| vault.join(ff_jobs::id())).collect();
    for dir in &filled {
        fs::create_dir(dir).unwrap();
        fs::write(dir.join("unknown"), b"x").unwrap();
    }
    let plan = review_browser(&broker);
    let apply = json!({"do": "careApply", "plan": plan["plan"], "items": ids(&plan["items"])});
    assert!(send(&broker, apply).is_err());
    assert_eq!((inventory(&home), groups()), (before.clone(), MAX_BATCHES));
    for dir in filled {
        fs::remove_dir_all(dir).unwrap();
    }

    // One of two folders refuses the move. The other one goes on, and the result names both.
    let folder = |profile: &str| home.join(BROWSER.0).join(profile).join("Cache/Cache_Data");
    let allow = |profile: &str, mode| fs::set_permissions(folder(profile), fs::Permissions::from_mode(mode)).unwrap();
    let plan = review_browser(&broker);
    allow("Profile 1", 0o500);
    let apply = json!({"do": "careApply", "plan": plan["plan"], "items": ids(&plan["items"])});
    let reply = send(&broker, apply).unwrap();
    allow("Profile 1", 0o700);
    for (item, status) in plan["items"].as_array().unwrap().iter().zip(statuses(&reply)) {
        let denied = item["source"] == "Chrome · Profile 1";
        assert_eq!(status, if denied { "skipped" } else { "moved" });
    }
    let now = inventory(&home);
    assert_eq!(now.len(), before.len() - HOLDS / 2);
    assert!(now.iter().all(|(path, data)| before.get(path) == Some(data)));

    // The move was made with a term of 30 days, and the list says when that is over.
    let held = listed()["batches"][0].clone();
    assert_eq!(
        held["expires"].as_u64().unwrap(),
        held["when"].as_u64().unwrap() + 30 * DAY_MS
    );
    assert_eq!(held["items"][0]["releases"], true);

    // Its own folder refuses it on the way back, so it stays in Recovery until the folder is open again.
    allow("Default", 0o500);
    let reply = restore_all(&broker);
    allow("Default", 0o700);
    assert_eq!(statuses(&reply[0]), ["skipped"; HOLDS / 2]);
    assert_eq!(listed()["batches"][0]["items"].as_array().unwrap().len(), HOLDS / 2);
    assert_eq!(statuses(&restore_all(&broker)[0]), ["restored"; HOLDS / 2]);
    assert_eq!(inventory(&home), before);
}
