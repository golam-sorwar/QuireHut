use super::*;

fn tree(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let mut all = vec![];
    for dir in ["", ASSETS, ATTACHMENTS, PROJECTS, DELETED] {
        for item in fs::read_dir(folder.join(dir)).into_iter().flatten().flatten() {
            if item.path().is_file() {
                let name = format!("{dir}/{}", item.file_name().to_string_lossy());
                all.push((name, fs::read(item.path()).unwrap()));
            }
        }
    }
    all.sort();
    all
}
fn note(id: char, title: &str, text: &str) -> String {
    let id = id.to_string().repeat(32);
    format!(
        "---\nnote: {{\"id\":\"{id}\",\"title\":\"{title}\",\"tags\":[],\"pinned\":false,\"links\":[]}}\n---\n{text}"
    )
}

/// A notebook in which a restore does one of everything: a new note, a second one, two that are replaced, one that
/// comes back from Deleted, one that does so with other words, and a file that takes the place of another.
fn scene(dir: &Path) -> (Book, Plan, Choices) {
    let folder = dir.join("Notes");
    let files = dir.join("files");
    for made in [
        &folder.join(ATTACHMENTS),
        &folder.join(DELETED),
        &files.join(ATTACHMENTS),
    ] {
        fs::create_dir_all(made).unwrap();
    }
    for (name, now, then) in [
        ("One.md", note('1', "One", "New"), note('1', "One", "Old")),
        ("Two.md", note('2', "Two", "New"), note('2', "Two", "Old")),
        ("Loose.md", "New".into(), "Old".into()),
        ("attachments/a.txt", "New".into(), "Old".into()),
    ] {
        fs::write(folder.join(name), now).unwrap();
        fs::write(files.join(name), then).unwrap();
    }
    for (id, name, now) in [('3', "Three", "Old"), ('4', "Four", "New")] {
        fs::write(folder.join(format!("Deleted/{name}.md")), note(id, name, now)).unwrap();
        fs::write(files.join(format!("{name}.md")), note(id, name, "Old")).unwrap();
    }
    fs::write(files.join("Five.md"), note('5', "Five", "Old")).unwrap();
    let work = Private::new(dir.join("work")).unwrap();
    let out = work.0.join("out");
    fs::create_dir(&out).unwrap();
    let mut plan = Plan {
        token: "token".into(),
        out,
        items: look(&files).unwrap().items,
        kept: None,
        _work: work,
    };
    let mut book = Book::new(fs::canonicalize(&folder).unwrap());
    book.scan().unwrap();
    book.compare(&mut plan.items, None, &[]).unwrap();
    let use_backup = ["Two.md", "Loose.md", "Four.md", "attachments/a.txt"];
    let choices = use_backup.map(|n| (n.to_owned(), BackupChoice::UseBackup)).into();
    (book, plan, choices)
}

/// Everything up to the first step, as a restore does it.
fn begun(book: &Book, steps: &[(Step, PathBuf)], old: &Path) -> Files {
    let mut files = Files::new(
        format!("{STAGE}{}", ff_jobs::id()),
        steps.iter().map(|(s, _)| s.clone()).collect(),
    );
    book.begin(&mut files, steps, old).unwrap();
    files
}
/// A restore that has come to its end and was stopped before anything else.
fn stopped_at_the_end(dir: &Path) -> (Book, PathBuf, PathBuf, Files) {
    let config = dir.join("settings");
    fs::create_dir(&config).unwrap();
    let (mut book, plan, choices) = scene(dir);
    let old = journal(&config, &book.folder);
    std::mem::forget(Private::new(old.clone()).unwrap());
    let steps = book.prepare(&plan, &choices, &old).unwrap().steps;
    let files = begun(&book, &steps, &old);
    for i in 0..steps.len() {
        book.step(i, &files, &old).unwrap();
    }
    (book, config, old, files)
}
fn stages(folder: &Path) -> usize {
    let all = fs::read_dir(folder).unwrap().flatten();
    all.filter(|e| e.file_name().to_string_lossy().starts_with(".note-"))
        .count()
}

#[test]
fn a_restore_that_is_stopped_after_any_step_leaves_the_notebook_as_it_was() {
    for stop in 0.. {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("settings");
        fs::create_dir(&config).unwrap();
        let (mut book, plan, choices) = scene(tmp.path());
        let before = tree(&book.folder);
        let old = journal(&config, &book.folder);
        let kept = Private::new(old.clone()).unwrap();
        let steps = book.prepare(&plan, &choices, &old).unwrap().steps;
        assert_eq!(steps.len(), 9);
        if stop > steps.len() {
            break;
        }
        let files = begun(&book, &steps, &old);
        for i in 0..stop {
            book.step(i, &files, &old).unwrap();
        }
        assert_eq!(tree(&book.folder) == before, stop == 0);
        // The program is gone here. The next one opens the same notebook.
        std::mem::forget(kept);
        let mut next = Book::new(book.folder.clone());
        drop(book);
        next.end_restore(&config).unwrap();
        assert_eq!(tree(&next.folder), before, "stopped after {stop}");
        assert!(!old.exists());
        assert_eq!(stages(&next.folder), 0);
        assert_eq!((next.unfinished.state, next.unfinished.count), (Some(State::Ended), 0));
        next.end_restore(&config).unwrap();
    }
}

#[test]
fn what_cannot_be_compared_stays_and_does_not_stop_the_others() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut book, mut plan, _) = scene(tmp.path());
    let at = |name: &str| book.folder.join(name);
    for name in ["Two.md", "Loose.md", "attachments/a.txt"] {
        fs::remove_file(at(name)).unwrap();
    }
    fs::create_dir(at("attachments/a.txt")).unwrap();
    let picture = format!("{ASSETS}/{}.png", "7".repeat(32));
    let files = tmp.path().join("files");
    fs::create_dir(files.join(ASSETS)).unwrap();
    let bytes = b"\x89PNG\r\n\x1a\n made up";
    fs::write(files.join(&picture), bytes).unwrap();
    fs::write(files.join("Five.md"), note('5', "Five", &format!("![x]({picture})"))).unwrap();
    plan.items = look(&files).unwrap().items;
    fs::create_dir_all(at(&picture)).unwrap();
    fs::write(at("Loose.md"), [0xff]).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(at("One.md"), at("Two.md")).unwrap();
    #[cfg(windows)]
    fs::create_dir(at("Two.md")).unwrap();
    book.scan().unwrap();
    book.compare(&mut plan.items, None, &[]).unwrap();
    for item in &plan.items {
        let odd = ["Two.md", "Loose.md", "attachments/a.txt"].contains(&&*item.entry.name);
        assert!(
            !odd || item.entry.state == Some(BackupState::New),
            "{}",
            item.entry.name
        );
    }
    // Also when a person asked for the backup everywhere.
    let choices = plan
        .items
        .iter()
        .map(|i| (i.entry.name.clone(), BackupChoice::UseBackup));
    let choices: Choices = choices.collect();
    let old = tmp.path().join("old");
    let kept = Private::new(old.clone()).unwrap();
    let steps = book.prepare(&plan, &choices, &old).unwrap().steps;
    book.carry_out(&steps, kept).unwrap();
    let folder = &book.folder;
    assert_eq!(fs::read(folder.join("Loose.md")).unwrap(), [0xff]);
    assert_eq!(fs::read(folder.join("Loose (2).md")).unwrap(), b"Old");
    assert!(folder.join("attachments/a.txt").is_dir());
    assert_eq!(fs::read(folder.join("attachments/a (2).txt")).unwrap(), b"Old");
    // A note shows a picture only under a name of the usual form.
    let five = fs::read_to_string(folder.join("Five.md")).unwrap();
    let shown = five.split("![x](").nth(1).unwrap().split(')').next().unwrap();
    assert_ne!(shown, picture);
    let id = shown.strip_prefix("assets/").unwrap().strip_suffix(".png").unwrap();
    assert!(super::super::is_id(id), "{shown}");
    assert_eq!(fs::read(folder.join(shown)).unwrap(), bytes);
    assert!(!folder.join("Two.md").symlink_metadata().unwrap().is_file());
    let two = fs::read_to_string(folder.join("Two (2).md")).unwrap();
    assert_eq!(two, note('2', "Two", "Old"));
    assert_eq!(
        fs::read_to_string(folder.join("One.md")).unwrap(),
        note('1', "One", "Old")
    );
}

#[test]
fn a_step_that_fails_takes_back_the_ones_before_it() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut book, plan, choices) = scene(tmp.path());
    let before = tree(&book.folder);
    let old = tmp.path().join("old");
    let kept = Private::new(old.clone()).unwrap();
    let mut steps = book.prepare(&plan, &choices, &old).unwrap().steps;
    // The unpacked file of the last step is gone, as after a drive that failed.
    steps.last_mut().unwrap().1 = tmp.path().join("nothing");
    assert!(book.carry_out(&steps, kept).is_err());
    assert_eq!(tree(&book.folder), before);
    assert!(!old.exists());
    assert_eq!(stages(&book.folder), 0);
    // Without the failure the same plan goes through.
    let kept = Private::new(old.clone()).unwrap();
    fs::remove_dir_all(&plan.out).unwrap();
    fs::create_dir(&plan.out).unwrap();
    book.scan().unwrap();
    let steps = book.prepare(&plan, &choices, &old).unwrap().steps;
    let done = book.carry_out(&steps, kept).unwrap();
    let kept = book.keep_restore(done, &Merged::default()).unwrap();
    assert_eq!(stages(&book.folder), 0);
    assert!(!kept.0.join(STEPS).exists());
    book.scan().unwrap();
    let words = |at: &str| read_note(&book.folder.join(at)).unwrap().1.text;
    assert_eq!(
        ["One.md", "Two.md", "Three.md", "Four.md", "Five.md"].map(words),
        ["New", "Old", "Old", "Old", "Old"]
    );
    assert_eq!(words("One (backup).md"), "Old");
    assert_eq!(words("Loose.md"), "Old");
    assert_eq!(book.unread, 0);
}

#[test]
fn a_file_that_somebody_changed_after_a_stop_is_never_taken_back() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("settings");
    fs::create_dir(&config).unwrap();
    let (mut book, plan, choices) = scene(tmp.path());
    let old = journal(&config, &book.folder);
    std::mem::forget(Private::new(old.clone()).unwrap());
    let steps = book.prepare(&plan, &choices, &old).unwrap().steps;
    let files = begun(&book, &steps, &old);
    for i in 0..steps.len() {
        book.step(i, &files, &old).unwrap();
    }
    fs::write(book.folder.join("Two.md"), "Mine").unwrap();
    fs::write(book.folder.join("Five.md"), "Mine too").unwrap();
    book.end_restore(&config).unwrap();
    assert_eq!(fs::read(book.folder.join("Two.md")).unwrap(), b"Mine");
    assert_eq!(fs::read(book.folder.join("Five.md")).unwrap(), b"Mine too");
    assert_eq!(fs::read(book.folder.join("Loose.md")).unwrap(), b"New");
    assert_eq!((book.unfinished.state, book.unfinished.count), (Some(State::Ended), 2));
}

#[test]
fn a_step_that_fails_in_the_middle_takes_back_the_ones_before_it() {
    for stop in 0..9 {
        let tmp = tempfile::tempdir().unwrap();
        let (mut book, plan, choices) = scene(tmp.path());
        let before = tree(&book.folder);
        let old = tmp.path().join("old");
        let kept = Private::new(old.clone()).unwrap();
        let steps = book.prepare(&plan, &choices, &old).unwrap().steps;
        let files = begun(&book, &steps, &old);
        let waiting = book.folder.join(&files.stage).join(stop.to_string());
        // A step that moves a file has nothing waiting. The one after it fails then.
        let _ = fs::remove_file(waiting);
        let failed = (0..9).find(|i| book.step(*i, &files, &old).is_err());
        assert!(failed.is_none_or(|i| i == stop));
        assert_eq!(book.abandon(&files, kept, FfError::InputChanged), FfError::InputChanged);
        assert_eq!(tree(&book.folder), before, "failed at {stop}");
        assert!(!old.exists() && book.unfinished.nothing());
        assert_eq!(stages(&book.folder), 0);
    }
}

#[test]
fn a_restore_that_is_stopped_before_its_first_step_leaves_no_hidden_files() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut book, _, _) = scene(tmp.path());
    let before = tree(&book.folder);
    let config = tmp.path().join("settings");
    fs::create_dir(&config).unwrap();
    let old = journal(&config, &book.folder);
    for made in [false, true] {
        std::mem::forget(Private::new(old.clone()).unwrap());
        let stage = format!("{STAGE}{}", ff_jobs::id());
        if made {
            fs::create_dir(book.folder.join(&stage)).unwrap();
            fs::write(book.folder.join(&stage).join("0"), "Hal").unwrap();
        }
        write_down(&old, &Journal::Files(Files::new(stage, vec![]))).unwrap();
        assert!(stopped(&config));
        book.end_restore(&config).unwrap();
        assert_eq!(tree(&book.folder), before);
        assert_eq!(stages(&book.folder), 0);
        assert!(!stopped(&config));
    }
}

#[test]
fn taking_back_can_itself_be_stopped_after_any_step() {
    for stop in 0..=9 {
        let tmp = tempfile::tempdir().unwrap();
        let (fresh, _, _) = scene(&tmp.path().join("same"));
        let before = tree(&fresh.folder);
        let dir = tmp.path().join("one");
        fs::create_dir(&dir).unwrap();
        let (mut book, config, old, files) = stopped_at_the_end(&dir);
        for i in (9 - stop..9).rev() {
            assert!(book.take_step(i, &files, &old).unwrap());
        }
        let mut next = Book::new(book.folder.clone());
        next.end_restore(&config).unwrap();
        assert_eq!(tree(&next.folder), before, "stopped after {stop}");
        assert_eq!((next.unfinished.state, next.unfinished.count), (Some(State::Ended), 0));
    }
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_put_back_does_not_keep_the_others_from_it_and_is_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let (fresh, _, _) = scene(&tmp.path().join("same"));
    let before = tree(&fresh.folder);
    let (book, config, old, _) = stopped_at_the_end(tmp.path());
    let folder = book.folder.clone();
    let mode = |mode| fs::set_permissions(folder.join(DELETED), fs::Permissions::from_mode(mode)).unwrap();
    mode(0o555);
    let mut next = Book::new(folder.clone());
    assert!(next.end_restore(&config).is_err());
    // The two notes and the file that belong into the locked folder, or come from it, have to wait.
    assert_eq!(
        (next.unfinished.state, next.unfinished.count),
        (Some(State::Waiting), 3)
    );
    assert!(next.unfinished.waits() && old.join(STEPS).exists());
    assert_eq!(fs::read(folder.join("Loose.md")).unwrap(), b"New");
    assert!(!folder.join("Five.md").exists() && !folder.join("One (backup).md").exists());
    // The person goes on working in between.
    fs::write(folder.join("Later.md"), "Later").unwrap();
    fs::write(folder.join("Loose.md"), "Newer").unwrap();
    mode(0o755);
    next.end_restore(&config).unwrap();
    assert!(!old.exists() && !next.unfinished.waits());
    assert_eq!(fs::read(folder.join("Later.md")).unwrap(), b"Later");
    assert_eq!(fs::read(folder.join("Loose.md")).unwrap(), b"Newer");
    fs::remove_file(folder.join("Later.md")).unwrap();
    fs::write(folder.join("Loose.md"), "New").unwrap();
    assert_eq!(tree(&folder), before);
}

#[test]
fn a_folder_that_is_away_or_steps_that_cannot_be_read_are_said_and_tried_again() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut book, config, old, _) = stopped_at_the_end(tmp.path());
    let away = tmp.path().join("Away");
    fs::rename(&book.folder, &away).unwrap();
    assert!(book.end_restore(&config).is_err());
    assert_eq!(book.unfinished.state, Some(State::Waiting));
    fs::rename(&away, &book.folder).unwrap();
    let steps = fs::read(old.join(STEPS)).unwrap();
    fs::write(old.join(STEPS), "[").unwrap();
    let now = tree(&book.folder);
    assert!(book.end_restore(&config).is_err());
    assert_eq!(book.unfinished.state, Some(State::Unreadable));
    assert_eq!(tree(&book.folder), now);
    fs::write(old.join(STEPS), steps).unwrap();
    book.end_restore(&config).unwrap();
    assert!(!book.folder.join("Five.md").exists());
}

#[test]
fn a_file_with_the_same_bytes_from_another_program_is_never_taken_for_one_of_the_restore() {
    for crashed in [true, false] {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("settings");
        fs::create_dir(&config).unwrap();
        let (mut book, plan, choices) = scene(tmp.path());
        let old = journal(&config, &book.folder);
        let kept = Private::new(old.clone()).unwrap();
        let steps = book.prepare(&plan, &choices, &old).unwrap().steps;
        let files = begun(&book, &steps, &old);
        // A sync program brings a new note, and a newer version of another one, right before their steps.
        for name in ["Five.md", "Two.md"] {
            fs::copy(tmp.path().join("files").join(name), book.folder.join(name)).unwrap();
        }
        if crashed {
            std::mem::forget(kept);
            let mut next = Book::new(book.folder.clone());
            next.end_restore(&config).unwrap();
            assert_eq!((next.unfinished.state, next.unfinished.count), (Some(State::Ended), 2));
        } else {
            let failed = (0..9).find(|i| book.step(*i, &files, &old).is_err());
            assert!(failed.is_some());
            book.abandon(&files, kept, FfError::InputChanged);
        }
        for name in ["Five.md", "Two.md"] {
            let theirs = fs::read(tmp.path().join("files").join(name)).unwrap();
            assert_eq!(fs::read(book.folder.join(name)).unwrap(), theirs);
        }
        assert_eq!(fs::read(book.folder.join("Loose.md")).unwrap(), b"New");
        assert!(!old.exists());
    }
}

#[test]
fn an_undo_that_stops_half_way_can_be_tried_again() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut book, _, _, files) = stopped_at_the_end(tmp.path());
    let Step::Move { to, digest: before, .. } = &files.steps[0] else {
        panic!()
    };
    let at = "attachments/a.txt".to_owned();
    let digest = digest(&book.folder.join(&at)).unwrap();
    let mut left = vec![Back::File {
        at,
        digest,
        instead: Some((to.clone(), before.clone())),
    }];
    assert!(book.untouched(&left));
    // The file from before can't be reached at the moment that it should come back.
    let (from, aside) = (book.folder.join(to), tmp.path().join("aside"));
    fs::rename(&from, &aside).unwrap();
    assert!(book.undone(&mut left[0]).is_err());
    assert!(!book.untouched(&left));
    fs::rename(&aside, &from).unwrap();
    assert!(book.untouched(&left));
    // Something else in the place is not written over.
    fs::write(book.folder.join("attachments/a.txt"), "Mine").unwrap();
    assert!(!book.untouched(&left) && book.undone(&mut left[0]).is_err());
    assert_eq!(fs::read(book.folder.join("attachments/a.txt")).unwrap(), b"Mine");
    fs::remove_file(book.folder.join("attachments/a.txt")).unwrap();
    book.undone(&mut left[0]).unwrap();
    assert_eq!(fs::read(book.folder.join("attachments/a.txt")).unwrap(), b"New");
}

#[cfg(unix)]
#[test]
fn an_undo_that_cannot_move_a_note_to_deleted_can_be_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let (mut book, _, old, files) = stopped_at_the_end(tmp.path());
    book.scan().unwrap();
    let words = files.steps.iter().find_map(|s| match s {
        Step::Replace { at, old, .. } if at == "Four.md" => Some(old.clone()),
        _ => None,
    });
    let (id, revision) = book.revision_at("Four.md").unwrap();
    let mut left = vec![Back::Words {
        id,
        revision,
        old: old.join(words.unwrap()),
        deleted: true,
    }];
    let deleted = book.folder.join(DELETED);
    fs::set_permissions(&deleted, fs::Permissions::from_mode(0o555)).unwrap();
    assert!(book.untouched(&left) && book.undone(&mut left[0]).is_err());
    fs::set_permissions(&deleted, fs::Permissions::from_mode(0o755)).unwrap();
    book.scan().unwrap();
    assert!(book.untouched(&left));
    book.undone(&mut left[0]).unwrap();
    assert_eq!(read_note(&deleted.join("Four.md")).unwrap().1.text, "New");
    assert!(!book.folder.join("Four.md").exists());
}

fn reminder(id: &str, note: &str) -> Reminder {
    serde_json::from_value(
        serde_json::json!({"id":id,"note":note,"title":"Read","date":"2099-04-04","time":null,
            "zone":"UTC","repeat":"once","state":"waiting","laterUntil":null,"shown":[]}),
    )
    .unwrap()
}

#[test]
fn a_reminder_finds_its_note_again_after_a_restore_was_taken_back() {
    use super::super::moves::tests::{app, json, reminders};
    let loose = |list: &serde_json::Value| {
        let all = list["notes"].as_array().unwrap();
        all.iter().find(|n| n["title"] == "Loose").unwrap()["id"].clone()
    };
    // Stopped before any step, after all of them, and after the reminders had followed the note already. The last
    // one fails without a stop, so everything happens in one run.
    for case in 0..4 {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let config = dir.join("settings");
        let (book, plan, choices) = scene(&dir);
        fs::create_dir(&config).unwrap();
        settings::write(&config.join("notebook.json"), &book.folder).unwrap();
        let first = app(&dir);
        let id = loose(&json(first.notebook(NotebookAsk::List {}).unwrap()));
        let r = reminder("a", id.as_str().unwrap());
        reminders(&first, serde_json::json!({"act":"save","reminder":r}));
        {
            let mut active = first.notebook.0.lock().unwrap();
            let book = active.as_mut().unwrap();
            let old = journal(&config, &book.folder);
            let kept = Private::new(old.clone()).unwrap();
            let steps = book.prepare(&plan, &choices, &old).unwrap().steps;
            let files = begun(book, &steps, &old);
            for i in 0..if case == 0 { 0 } else { steps.len() } {
                book.step(i, &files, &old).unwrap();
            }
            if case > 1 {
                first.follow(book);
            }
            if case == 3 {
                book.abandon(&files, kept, FfError::InputChanged);
                first.follow(book);
            } else {
                std::mem::forget(kept);
            }
        }
        let again = if case == 3 {
            first
        } else {
            drop(first);
            app(&dir)
        };
        let kept = reminders(&again, serde_json::json!({"act":"list"}))[0]["note"].clone();
        let list = json(again.notebook(NotebookAsk::List {}).unwrap());
        assert_eq!(kept, loose(&list), "case {case}");
        assert_eq!(list["restore"]["state"] == "ended", case != 3);
        let read = NotebookAsk::Read {
            id: kept.as_str().unwrap().into(),
        };
        assert_eq!(json(again.notebook(read).unwrap())["text"], "New");
        assert!(!again.unfinished_moves());
    }
}

#[test]
fn reminders_that_a_stopped_restore_did_not_add_are_added_at_the_next_start() {
    use super::super::moves::tests::{app, json, reminders};
    for added in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let (mut book, config, old, files) = stopped_at_the_end(&dir);
        settings::write(&config.join("notebook.json"), &book.folder).unwrap();
        let first = app(&dir);
        let incoming = vec![reminder("a", &"5".repeat(32)), reminder("b", &"5".repeat(32))];
        let changes = first.plan_reminders(&HashMap::new(), incoming, false).unwrap();
        std::mem::forget(book.keep_restore((Private(old.clone()), files), &changes).unwrap());
        if added {
            first.change_reminders(&changes, false).unwrap();
        }
        drop(first);
        let now = tree(&book.folder);
        // A list that can't be read keeps them waiting, and nothing is written over it.
        let path = config.join("reminders.json");
        let good = fs::read(&path).ok();
        fs::write(&path, "{").unwrap();
        // A person can go on without them, and nothing asks for them again.
        let copy = tempfile::tempdir().unwrap();
        fs::copy(old.join(STEPS), copy.path().join(STEPS)).unwrap();
        let other = app(&dir);
        let seen = || json(other.notebook(NotebookAsk::List {}).unwrap())["restore"].clone();
        assert_eq!(seen()["state"], "remindersWaiting");
        other.notebook(NotebookAsk::LeaveRestore {}).unwrap();
        assert!(seen().is_null() && !old.exists());
        assert_eq!(tree(&book.folder), now);
        drop(other);
        fs::create_dir(&old).unwrap();
        fs::copy(copy.path().join(STEPS), old.join(STEPS)).unwrap();
        let again = app(&dir);
        let list = || json(again.notebook(NotebookAsk::List {}).unwrap());
        assert_eq!(list()["restore"]["state"], "remindersWaiting");
        assert_eq!(fs::read(&path).unwrap(), b"{");
        match good {
            Some(good) => fs::write(&path, good).unwrap(),
            None => fs::remove_file(&path).unwrap(),
        }
        assert_eq!(list()["restore"]["state"], "finished");
        let all = reminders(&again, serde_json::json!({"act":"list"}));
        assert_eq!(all.as_array().unwrap().len(), 2);
        assert_eq!(tree(&book.folder), now);
        assert!(!old.exists());
    }
}

/// The steps of a restore can't be removed, and a person deletes a reminder that came with it.
#[cfg(unix)]
#[test]
fn a_restored_reminder_that_a_person_deletes_does_not_come_back() {
    use super::super::moves::tests::{app, json, reminders};
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let (mut book, config, old, files) = stopped_at_the_end(&dir);
    settings::write(&config.join("notebook.json"), &book.folder).unwrap();
    let first = app(&dir);
    let incoming = vec![reminder("a", &"5".repeat(32)), reminder("b", &"5".repeat(32))];
    let changes = first.plan_reminders(&HashMap::new(), incoming, false).unwrap();
    std::mem::forget(book.keep_restore((Private(old.clone()), files), &changes).unwrap());
    drop(first);
    let steps = fs::read(old.join(STEPS)).unwrap();
    let allow = |mode| fs::set_permissions(&old, fs::Permissions::from_mode(mode)).unwrap();
    let path = config.join("reminders.json");
    let count = |app: &Broker| {
        reminders(app, serde_json::json!({"act":"list"}))
            .as_array()
            .unwrap()
            .len()
    };
    let again = app(&dir);
    let state = || json(again.notebook(NotebookAsk::List {}).unwrap())["restore"]["state"].clone();
    allow(0o500);
    if fs::write(old.join("probe"), "").is_ok() {
        // An administrator may write anywhere, so nothing can fail here.
        return;
    }
    assert_eq!(state(), "remindersWaiting");
    assert_eq!(count(&again), 2);
    let mut all: Vec<Reminder> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    all.pop();
    settings::write(&path, &all).unwrap();
    assert_eq!((state(), count(&again)), ("remindersWaiting".into(), 1));
    allow(0o700);
    assert_eq!((state(), count(&again)), ("finished".into(), 1));
    assert!(!old.exists());
    drop(again);
    // The same after a new start, when only the word that all was done could be written.
    fs::create_dir(&old).unwrap();
    fs::write(old.join(STEPS), &steps).unwrap();
    write_down(&old, &Journal::RemindersDone {}).unwrap();
    assert_eq!(count(&app(&dir)), 1);
    assert!(!old.exists());
}

/// Asks as the page does.
fn ask(app: &Broker, ask: serde_json::Value) -> Result<serde_json::Value> {
    let ask = serde_json::from_value(ask).map_err(|_| FfError::InputChanged)?;
    app.notebook(ask).map(super::super::moves::tests::json)
}
#[cfg(unix)]
fn titles(list: &serde_json::Value, group: &str) -> Vec<String> {
    let mut all: Vec<_> = list[group]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["title"].as_str().unwrap().to_owned())
        .collect();
    all.sort();
    all
}

#[cfg(unix)]
#[test]
fn a_note_that_a_person_brings_back_while_another_file_waits_is_not_moved_again() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let (book, config, old, _) = stopped_at_the_end(&dir);
    settings::write(&config.join("notebook.json"), &book.folder).unwrap();
    let locked = book.folder.join(ATTACHMENTS);
    let mode = |mode| fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o555);
    let mut again = super::super::moves::tests::app(&dir);
    let list = |app: &Broker| ask(app, serde_json::json!({"act":"list"})).unwrap();
    let first = list(&again);
    assert_eq!(
        (&first["restore"]["state"], &first["restore"]["count"]),
        (&"waiting".into(), &1.into())
    );
    assert!(titles(&first, "deleted").contains(&"Three".to_owned()));
    ask(&again, serde_json::json!({"act":"restore","id":"3".repeat(32)})).unwrap();
    for restart in [false, true] {
        if restart {
            drop(again);
            again = super::super::moves::tests::app(&dir);
        }
        let next = list(&again);
        assert_eq!(next["restore"]["state"], "waiting");
        assert!(
            titles(&next, "notes").contains(&"Three".to_owned()),
            "restart {restart}"
        );
    }
    mode(0o755);
    let last = list(&again);
    assert_eq!(
        (&last["restore"]["state"], &last["restore"]["count"]),
        (&"ended".into(), &0.into())
    );
    assert!(titles(&last, "notes").contains(&"Three".to_owned()));
    // The file that had to wait is back, and so is the one whose place it had taken.
    assert_eq!(fs::read(locked.join("a.txt")).unwrap(), b"New");
    assert!(!book.folder.join("Deleted/a.txt").exists() && !old.exists());
}

#[test]
fn a_person_can_keep_the_notebook_as_it_is_and_restore_again_after_the_steps_were_damaged() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let (book, config, old, _) = stopped_at_the_end(&dir);
    settings::write(&config.join("notebook.json"), &book.folder).unwrap();
    fs::write(old.join(STEPS), "[").unwrap();
    let words = |dir: &Path| {
        let all = fs::read_dir(dir).unwrap().flatten().filter(|e| e.file_name() != STEPS);
        let mut all: Vec<_> = all.map(|e| (e.file_name(), fs::read(e.path()).unwrap())).collect();
        all.sort();
        all
    };
    let earlier = words(&old);
    assert_eq!(earlier.len(), 3);
    let zip = dir.join("Notes.zip");
    ff_export::pack::pack(&[(dir.join("files/One.md"), "One.md".into())], &zip).unwrap();
    let app = super::super::moves::tests::app(&dir);
    let restore = || {
        let key = ask(&app, serde_json::json!({"act":"preferences"}))?["book"].clone();
        let handle = app.add(vec![zip.clone()]).pop().unwrap().handle;
        let plan = ask(
            &app,
            serde_json::json!({"act":"previewRestore","book":key,"handle":handle}),
        )?;
        ask(
            &app,
            serde_json::json!({"act":"restoreBackup","token":plan["token"],"choices":{}}),
        )
    };
    let list = || ask(&app, serde_json::json!({"act":"list"})).unwrap();
    assert_eq!(list()["restore"]["state"], "unreadable");
    assert!(restore().is_err());
    let now = tree(&book.folder);
    ask(&app, serde_json::json!({"act":"leaveRestore"})).unwrap();
    assert_eq!(tree(&book.folder), now);
    assert!(list().get("restore").is_none() && !stopped(&config));
    // Everything that the restore had kept is still in the settings folder.
    let aside: Vec<_> = fs::read_dir(&config).unwrap().flatten().map(|e| e.path()).collect();
    let aside = aside.iter().find(|p| {
        p.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("kept-note-restore-")
    });
    assert_eq!(words(aside.unwrap()), earlier);
    assert_eq!(restore().unwrap()["count"]["both"], 1);
    assert!(list().get("restore").is_none());
    // Asked once more, it touches nothing of the restore that can still be undone.
    ask(&app, serde_json::json!({"act":"leaveRestore"})).unwrap();
    assert!(old.exists());
}

#[test]
fn a_stop_between_the_two_names_of_a_file_can_be_taken_back() {
    for stop in 0..9 {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("settings");
        fs::create_dir(&config).unwrap();
        let (mut book, plan, choices) = scene(tmp.path());
        let before = tree(&book.folder);
        let old = journal(&config, &book.folder);
        std::mem::forget(Private::new(old.clone()).unwrap());
        let steps = book.prepare(&plan, &choices, &old).unwrap().steps;
        let files = begun(&book, &steps, &old);
        for i in 0..stop {
            book.step(i, &files, &old).unwrap();
        }
        // A drive without an exclusive rename gives the file its second name before the first one goes.
        let (from, to) = match &files.steps[stop] {
            Step::New { at, .. } => (format!("{}/{stop}", files.stage), at),
            Step::Move { from, to, .. } => (from.clone(), to),
            Step::Replace { .. } => continue,
        };
        fs::hard_link(book.folder.join(from), book.folder.join(to)).unwrap();
        let mut next = Book::new(book.folder.clone());
        next.end_restore(&config).unwrap();
        assert_eq!(tree(&next.folder), before, "stopped at {stop}");
        assert_eq!((next.unfinished.state, next.unfinished.count), (Some(State::Ended), 0));
        assert_eq!(stages(&next.folder), 0);
    }
}

/// The folders of restores that were given up.
fn kept_folders(config: &Path) -> Vec<PathBuf> {
    let all = fs::read_dir(config).unwrap().flatten();
    all.filter(|e| e.file_name().to_string_lossy().starts_with(KEPT))
        .map(|e| e.path())
        .collect()
}

#[cfg(unix)]
#[test]
fn a_step_that_is_done_is_not_done_again_when_that_cannot_be_written_down() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let (book, config, old, _) = stopped_at_the_end(tmp.path());
    let folder = book.folder.clone();
    let mode = |dir: &Path, mode| fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
    mode(&folder.join(ATTACHMENTS), 0o555);
    mode(&old, 0o555);
    let mut next = Book::new(folder.clone());
    assert!(next.end_restore(&config).is_err());
    fs::rename(folder.join("Deleted/Three.md"), folder.join("Three.md")).unwrap();
    assert!(next.end_restore(&config).is_err());
    assert!(folder.join("Three.md").exists());
    mode(&old, 0o755);
    mode(&folder.join(ATTACHMENTS), 0o755);
    next.end_restore(&config).unwrap();
    assert!(folder.join("Three.md").exists() && !old.exists());
    assert_eq!(fs::read(folder.join("attachments/a.txt")).unwrap(), b"New");
}

#[test]
fn a_restore_whose_kept_words_are_damaged_waits_and_can_be_left() {
    let tmp = tempfile::tempdir().unwrap();
    let (book, config, old, files) = stopped_at_the_end(tmp.path());
    let words = files.steps.iter().find_map(|s| match s {
        Step::Replace { at, old, .. } if at == "Four.md" => Some(old.clone()),
        _ => None,
    });
    fs::write(old.join(words.unwrap()), "Damaged").unwrap();
    let mut next = Book::new(book.folder.clone());
    for _ in 0..2 {
        assert!(next.end_restore(&config).is_err());
        // Its place among the deleted notes has to wait with it, and is not counted as another file.
        assert_eq!(
            (next.unfinished.state, next.unfinished.count),
            (Some(State::Waiting), 1)
        );
        assert_eq!(fs::read(book.folder.join("Loose.md")).unwrap(), b"New");
        assert_eq!(read_note(&book.folder.join("Four.md")).unwrap().1.text, "Old");
    }
    next.leave_restore(&config).unwrap();
    assert!(next.unfinished.nothing() && !old.exists());
    assert_eq!(kept_folders(&config).len(), 1);
    next.end_restore(&config).unwrap();
    assert!(book.folder.join("Four.md").exists());
}

#[test]
fn earlier_words_that_nothing_else_shows_are_kept_when_their_note_was_overwritten() {
    for (stopped, gone) in [(true, false), (true, true), (false, false)] {
        let tmp = tempfile::tempdir().unwrap();
        let (mut book, config, old, files) = stopped_at_the_end(tmp.path());
        let loose = book.folder.join("Loose.md");
        if gone {
            fs::remove_file(&loose).unwrap();
        } else {
            fs::write(&loose, "Theirs").unwrap();
        }
        if stopped {
            book = Book::new(book.folder.clone());
            book.end_restore(&config).unwrap();
        } else {
            book.abandon(&files, Private(old.clone()), FfError::InputChanged);
        }
        assert_eq!(fs::read(&loose).ok(), (!gone).then(|| b"Theirs".to_vec()));
        assert_eq!(book.unfinished.state, Some(State::Ended));
        assert_eq!(
            (book.unfinished.count, book.unfinished.words),
            (usize::from(!gone), true)
        );
        assert!(!old.exists());
        let kept = kept_folders(&config);
        let mut words = fs::read_dir(&kept[0]).unwrap().flatten();
        assert!(words.any(|e| fs::read(e.path()).unwrap() == b"New"));
        // Nothing of it is taken up again.
        let mut next = Book::new(book.folder.clone());
        next.end_restore(&config).unwrap();
        assert!(next.unfinished.nothing() && kept[0].exists());
    }
}

#[test]
fn a_stop_between_the_hidden_folder_and_the_reminders_leaves_nothing_behind() {
    let tmp = tempfile::tempdir().unwrap();
    let (fresh, _, _) = scene(&tmp.path().join("same"));
    let before = tree(&fresh.folder);
    let (book, config, old, files) = stopped_at_the_end(tmp.path());
    book.clean(&files.stage).unwrap();
    assert_eq!(stages(&book.folder), 0);
    let mut next = Book::new(book.folder.clone());
    next.end_restore(&config).unwrap();
    assert_eq!(tree(&next.folder), before);
    assert!(stages(&next.folder) == 0 && !old.exists());
}

#[test]
fn steps_that_could_not_be_read_again_are_refused_and_the_ones_from_before_stay() {
    let tmp = tempfile::tempdir().unwrap();
    let step = Step::New {
        at: "a".repeat(200),
        digest: "b".repeat(64),
        own: None,
    };
    let short = Files::new("stage".into(), vec![step.clone()]);
    write_down(tmp.path(), &Journal::Files(short)).unwrap();
    let before = fs::read(tmp.path().join(STEPS)).unwrap();
    let long = Files::new("stage".into(), vec![step; 5_000]);
    assert!(write_down(tmp.path(), &Journal::Files(long)).is_err());
    assert_eq!(fs::read(tmp.path().join(STEPS)).unwrap(), before);
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
}

#[test]
fn an_undo_that_was_stopped_is_said_at_the_next_start() {
    for stop in 0..=5 {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let config = dir.join("settings");
        let (book, _, _) = scene(&dir);
        fs::create_dir(&config).unwrap();
        settings::write(&config.join("notebook.json"), &book.folder).unwrap();
        let zip = dir.join("Notes.zip");
        let names = ["One.md", "Two.md", "Three.md", "Four.md", "Five.md"];
        let files: Vec<_> = names.map(|n| (dir.join("files").join(n), n.to_owned())).into();
        ff_export::pack::pack(&files, &zip).unwrap();
        let app = super::super::moves::tests::app(&dir);
        let key = ask(&app, serde_json::json!({"act":"preferences"})).unwrap()["book"].clone();
        let handle = app.add(vec![zip]).pop().unwrap().handle;
        let look = serde_json::json!({"act":"previewRestore","book":key,"handle":handle});
        let token = ask(&app, look).unwrap()["token"].clone();
        let choices = serde_json::json!({"Two.md":"useBackup","Four.md":"useBackup"});
        let restore = serde_json::json!({"act":"restoreBackup","token":token,"choices":choices});
        ask(&app, restore).unwrap();
        {
            let mut active = app.notebook.0.lock().unwrap();
            let book = active.as_mut().unwrap();
            let mut undo = book.restored.take().unwrap();
            assert_eq!(undo.left.len(), 5);
            undo.begin().unwrap();
            for _ in 0..stop {
                book.undone(undo.left.last_mut().unwrap()).unwrap();
                undo.left.pop();
            }
            // The program is gone here.
            std::mem::forget(undo);
        }
        drop(app);
        let now = tree(&book.folder);
        for expected in ["undoStopped", ""] {
            let next = super::super::moves::tests::app(&dir);
            let list = ask(&next, serde_json::json!({"act":"list"})).unwrap();
            assert_eq!(list["restore"]["state"].as_str().unwrap_or(""), expected);
            assert_eq!(tree(&book.folder), now);
            assert!(!stopped(&config));
        }
    }
}

#[test]
fn a_restore_that_is_refused_at_its_end_takes_back_a_note_that_links_to_a_replaced_one() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let config = dir.join("settings");
    let folder = dir.join("Notes");
    fs::create_dir(&config).unwrap();
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("Loose.md"), "New").unwrap();
    settings::write(&config.join("notebook.json"), &folder).unwrap();
    // So many reminders that what the restore does to them can't be written down.
    let many = |title: &str| {
        let mut one = reminder("", &"1".repeat(32));
        one.title = title.into();
        one.shown = vec!["2026-01-01".into(); 400];
        let all = (0..150).map(|i| Reminder {
            id: i.to_string(),
            ..one.clone()
        });
        all.collect::<Vec<_>>()
    };
    fs::write(
        config.join("reminders.json"),
        serde_json::to_vec(&many("Here")).unwrap(),
    )
    .unwrap();
    let app = super::super::moves::tests::app(&dir);
    let list = ask(&app, serde_json::json!({"act":"list"})).unwrap();
    let link = serde_json::json!({"version":1,"note":list["notes"][0]["id"]}).to_string();
    let header = serde_json::json!({"id":"5".repeat(32),"title":"Link","tags":[],"pinned":false,"links":[link]});
    // The names of fields come in the order that a note is written in.
    let header = format!(
        "{{\"id\":{},\"title\":\"Link\",\"tags\":[],\"pinned\":false,\"links\":{}}}",
        header["id"], header["links"]
    );
    fs::write(dir.join("Link.md"), format!("---\nnote: {header}\n---\nSee")).unwrap();
    fs::write(dir.join("Old.md"), "Old").unwrap();
    let kept = Kept {
        format: FORMAT,
        reminders: many("Backup"),
        files: Default::default(),
    };
    fs::write(dir.join("kept.json"), serde_json::to_vec(&kept).unwrap()).unwrap();
    let zip = dir.join("Notes.zip");
    let files = [("Link.md", "Link.md"), ("Old.md", "Loose.md"), ("kept.json", REMINDERS)];
    let files = files.map(|(from, to)| (dir.join(from), to.to_owned()));
    ff_export::pack::pack(&files, &zip).unwrap();
    let before = tree(&folder);
    let key = ask(&app, serde_json::json!({"act":"preferences"})).unwrap()["book"].clone();
    let handle = app.add(vec![zip]).pop().unwrap().handle;
    let look = serde_json::json!({"act":"previewRestore","book":key,"handle":handle});
    let token = ask(&app, look).unwrap()["token"].clone();
    let choices = serde_json::json!({"Loose.md":"useBackup",REMINDERS:"useBackup"});
    let restore = serde_json::json!({"act":"restoreBackup","token":token,"choices":choices});
    let refused = format!("{:?}", ask(&app, restore).unwrap_err());
    assert!(refused.contains("too much at once"), "{refused}");
    assert_eq!(tree(&folder), before);
    assert_eq!(stages(&folder), 0);
    assert!(!stopped(&config));
}

#[test]
fn a_backup_above_the_limits_of_a_restore_does_not_fit() {
    let entry = |kind, bytes| BackupEntry {
        name: "a".into(),
        kind,
        bytes,
        digest: String::new(),
        title: None,
        state: None,
    };
    let file = |bytes| entry(BackupKind::Attachment, bytes);
    assert!(fits(&vec![file(64 << 20); 16], 0).is_ok());
    assert!(fits(&vec![file(64 << 20); 16], 1).is_err());
    assert!(fits(&[file((64 << 20) + 1)], 0).is_err());
    assert!(fits(&[entry(BackupKind::Reminders, LIST + 1)], 0).is_err());
    assert!(fits(&[], LIST + 1).is_err());
    assert!(fits(&vec![file(1); 99_998], 0).is_ok());
    assert!(fits(&vec![file(1); 99_999], 0).is_err());
}
