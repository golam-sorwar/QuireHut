use super::*;

fn dir_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn swapping_two_files_preserves_contents_and_undo_restores_originals() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.txt");
    let b = dir.path().join("b.txt");
    fs::write(&a, b"alpha").unwrap();
    fs::write(&b, b"beta").unwrap();

    let mut pairs = BTreeMap::new();
    pairs.insert("a.txt".into(), "b.txt".into());
    pairs.insert("b.txt".into(), "a.txt".into());
    let rules = [RenameRule::Mapping { pairs }];
    let paths = [a.clone(), b.clone()];

    let items = preview(&paths, &rules).unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|i| i.changed && i.cycle && i.error.is_none()));

    let manifest = apply(&paths, &rules).unwrap();
    assert_eq!(manifest.entries.len(), 2);
    assert_eq!(fs::read(&a).unwrap(), b"beta");
    assert_eq!(fs::read(&b).unwrap(), b"alpha");
    assert_eq!(dir_names(dir.path()), ["a.txt", "b.txt"]);

    let restored = undo(&manifest).unwrap();
    assert_eq!(restored, 2);
    assert_eq!(fs::read(&a).unwrap(), b"alpha");
    assert_eq!(fs::read(&b).unwrap(), b"beta");
    assert_eq!(dir_names(dir.path()), ["a.txt", "b.txt"]);
}

#[test]
fn case_only_rename_works_even_on_case_insensitive_filesystems() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("Report.txt");
    fs::write(&src, b"quarterly numbers").unwrap();

    let rules = [RenameRule::Case {
        mode: RenameCase::Lower,
    }];
    let paths = [src];

    let items = preview(&paths, &rules).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].original_name, "Report.txt");
    assert_eq!(items[0].proposed_name, "report.txt");
    assert!(items[0].changed);
    assert!(items[0].case_only);
    assert!(items[0].error.is_none());

    let manifest = apply(&paths, &rules).unwrap();
    assert_eq!(dir_names(dir.path()), ["report.txt"]);
    assert_eq!(fs::read(dir.path().join("report.txt")).unwrap(), b"quarterly numbers");

    let restored = undo(&manifest).unwrap();
    assert_eq!(restored, 1);
    assert_eq!(dir_names(dir.path()), ["Report.txt"]);
    assert_eq!(fs::read(dir.path().join("Report.txt")).unwrap(), b"quarterly numbers");
}

#[test]
fn external_collision_is_rejected_without_touching_any_file() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.txt");
    let existing = dir.path().join("pre_a.txt");
    fs::write(&a, b"source").unwrap();
    fs::write(&existing, b"keep me").unwrap();

    let rules = [RenameRule::Prefix { text: "pre_".into() }];
    let paths = [a.clone()];

    let items = preview(&paths, &rules).unwrap();
    assert_eq!(items.len(), 1);
    assert!(items[0].error.is_some());

    assert!(apply(&paths, &rules).is_err());
    assert_eq!(fs::read(&a).unwrap(), b"source");
    assert_eq!(fs::read(&existing).unwrap(), b"keep me");
    assert_eq!(dir_names(dir.path()), ["a.txt", "pre_a.txt"]);
}

#[test]
fn illegal_and_reserved_names_are_flagged_in_preview_and_rejected_by_apply() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.txt");
    let b = dir.path().join("b.txt");
    let c = dir.path().join("c.txt");
    fs::write(&a, b"1").unwrap();
    fs::write(&b, b"2").unwrap();
    fs::write(&c, b"3").unwrap();

    let mut pairs = BTreeMap::new();
    pairs.insert("a.txt".into(), "CON.txt".into());
    pairs.insert("b.txt".into(), "bad/name.txt".into());
    pairs.insert("c.txt".into(), "trailing.".into());
    let rules = [RenameRule::Mapping { pairs }];
    let paths = [a.clone(), b.clone(), c.clone()];

    let items = preview(&paths, &rules).unwrap();
    assert_eq!(items.len(), 3);
    assert!(items[0].error.is_some(), "CON.txt must be rejected");
    assert!(items[1].error.is_some(), "bad/name.txt must be rejected");
    assert!(items[2].error.is_some(), "trailing dot must be rejected");

    assert!(apply(&paths, &rules).is_err());
    assert_eq!(dir_names(dir.path()), ["a.txt", "b.txt", "c.txt"]);
}

#[test]
fn undo_refuses_when_a_renamed_file_was_modified_afterwards() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("first.txt");
    let b = dir.path().join("second.txt");
    fs::write(&a, b"one").unwrap();
    fs::write(&b, b"two").unwrap();

    let rules = [RenameRule::Prefix { text: "done_".into() }];
    let manifest = apply(&[a.clone(), b.clone()], &rules).unwrap();

    let renamed_b = dir.path().join("done_second.txt");
    fs::write(&renamed_b, b"edited by user afterwards").unwrap();

    let err = undo(&manifest).unwrap_err();
    assert_eq!(err, FfError::InputChanged);
    assert_eq!(fs::read(&renamed_b).unwrap(), b"edited by user afterwards");
    assert_eq!(dir_names(dir.path()), ["done_first.txt", "done_second.txt"]);
}

#[test]
fn csv_mapping_parses_headers_and_renames_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("IMG_001.jpg");
    let b = dir.path().join("IMG_002.jpg");
    fs::write(&a, b"jpg1").unwrap();
    fs::write(&b, b"jpg2").unwrap();

    let csv = "old,new\nIMG_001.jpg,sunset.jpg\nIMG_002,mountains\n";
    let pairs = parse_mapping_csv(csv).unwrap();
    assert_eq!(pairs.len(), 2);

    let rules = [RenameRule::Mapping { pairs }];
    let manifest = apply(&[a, b], &rules).unwrap();
    assert_eq!(dir_names(dir.path()), ["mountains.jpg", "sunset.jpg"]);
    assert_eq!(fs::read(dir.path().join("sunset.jpg")).unwrap(), b"jpg1");
    assert_eq!(fs::read(dir.path().join("mountains.jpg")).unwrap(), b"jpg2");

    assert_eq!(undo(&manifest).unwrap(), 2);
    assert_eq!(dir_names(dir.path()), ["IMG_001.jpg", "IMG_002.jpg"]);
}

#[test]
fn rules_support_numbering_regex_case_pattern_and_date_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("Draft Report 01.pdf");
    let b = dir.path().join("Draft Report 02.pdf");
    fs::write(&a, b"pdf-one").unwrap();
    fs::write(&b, b"pdf-two-longer").unwrap();

    let rules = [
        RenameRule::Replace {
            find: r"draft\s+".into(),
            replace: String::new(),
            case_sensitive: false,
            regex: true,
        },
        RenameRule::Case { mode: RenameCase::Slug },
        RenameRule::Number {
            start: 1,
            pad: 3,
            separator: "_".into(),
            at_start: true,
        },
        RenameRule::Suffix { text: "_final".into() },
    ];
    let items = preview(&[a.clone(), b.clone()], &rules).unwrap();
    assert_eq!(items[0].proposed_name, "001_report-01_final.pdf");
    assert_eq!(items[1].proposed_name, "002_report-02_final.pdf");
    assert!(items.iter().all(|i| i.error.is_none()));

    let pattern_items = preview(
        std::slice::from_ref(&a),
        &[RenameRule::Pattern {
            template: "{n}_{stem}_{size}.{ext}".into(),
        }],
    )
    .unwrap();
    assert_eq!(pattern_items[0].proposed_name, "1_Draft Report 01_7.pdf");

    let date_items = preview(
        &[a],
        &[RenameRule::DatePrefix {
            format: "YYYYMMDD".into(),
        }],
    )
    .unwrap();
    assert!(date_items[0].error.is_none());
    assert!(date_items[0].proposed_name.ends_with("_Draft Report 01.pdf"));
    assert_eq!(date_items[0].proposed_name.split('_').next().unwrap().len(), 8);
}

#[test]
fn internal_case_insensitive_collision_flags_both_items() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("first.txt");
    let b = dir.path().join("second.txt");
    fs::write(&a, b"1").unwrap();
    fs::write(&b, b"2").unwrap();

    let mut pairs = BTreeMap::new();
    pairs.insert("first.txt".into(), "Same.txt".into());
    pairs.insert("second.txt".into(), "same.txt".into());
    let rules = [RenameRule::Mapping { pairs }];
    let items = preview(&[a, b], &rules).unwrap();
    assert!(items[0].error.is_some());
    assert!(items[1].error.is_some());
}

#[test]
fn three_way_cycle_renames_and_undoes_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.txt");
    let b = dir.path().join("b.txt");
    let c = dir.path().join("c.txt");
    fs::write(&a, b"A").unwrap();
    fs::write(&b, b"B").unwrap();
    fs::write(&c, b"C").unwrap();

    let pairs = parse_mapping_csv("from\tto\na.txt\tb.txt\nb.txt\tc.txt\nc.txt\ta.txt\n").unwrap();
    let rules = [RenameRule::Mapping { pairs }];
    let paths = [a.clone(), b.clone(), c.clone()];

    let items = preview(&paths, &rules).unwrap();
    assert!(items.iter().all(|i| i.cycle && i.error.is_none()));

    let manifest = apply(&paths, &rules).unwrap();
    assert_eq!(fs::read(&a).unwrap(), b"C");
    assert_eq!(fs::read(&b).unwrap(), b"A");
    assert_eq!(fs::read(&c).unwrap(), b"B");

    assert_eq!(undo(&manifest).unwrap(), 3);
    assert_eq!(fs::read(&a).unwrap(), b"A");
    assert_eq!(fs::read(&b).unwrap(), b"B");
    assert_eq!(fs::read(&c).unwrap(), b"C");
}

#[test]
fn undo_refuses_when_original_slot_is_occupied_by_an_unrelated_file() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("orig.txt");
    fs::write(&a, b"old data").unwrap();

    let manifest = apply(
        std::slice::from_ref(&a),
        &[RenameRule::Prefix { text: "moved_".into() }],
    )
    .unwrap();
    fs::write(&a, b"unrelated newcomer").unwrap();

    let err = undo(&manifest).unwrap_err();
    assert_eq!(err, FfError::DestinationExists);
    assert_eq!(fs::read(&a).unwrap(), b"unrelated newcomer");
    assert_eq!(fs::read(dir.path().join("moved_orig.txt")).unwrap(), b"old data");
}

#[test]
fn invalid_regex_returns_error_without_panicking() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("sample.txt");
    fs::write(&a, b"x").unwrap();

    let rules = [RenameRule::Replace {
        find: "[unclosed".into(),
        replace: "ok".into(),
        case_sensitive: true,
        regex: true,
    }];
    assert!(matches!(preview(&[a], &rules), Err(FfError::InvalidRequest { .. })));
}

fn prefixed(dir: &Path, names: &[&str]) -> Vec<(PathBuf, PathBuf)> {
    names
        .iter()
        .map(|n| (dir.join(n), dir.join(format!("n_{n}"))))
        .collect()
}

fn put(dir: &Path, name: &str, text: &str) {
    fs::write(dir.join(name), text).unwrap();
}

fn read(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap()
}

thread_local! {
    /// How many moves this thread may still make before it is stopped.
    static STEPS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

pub(super) fn count_step() {
    STEPS.with(|left| match left.get() {
        Some(0) => {
            left.set(None);
            panic!("stopped here on purpose");
        }
        Some(n) => left.set(Some(n - 1)),
        None => {}
    });
}

/// Runs `work`, stopping it where its move number `moves + 1` would be made. `true` if it got that far.
fn stopped_after(moves: usize, work: impl FnOnce()) -> bool {
    STEPS.with(|left| left.set(Some(moves)));
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_err();
    STEPS.with(|left| left.set(None));
    stopped
}

/// Four files that nothing but their contents tells apart, renamed in a circle and one onwards.
fn alike(d: &Path) -> Vec<(PathBuf, PathBuf)> {
    let when = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    for name in ["a", "b", "c", "d"] {
        put(d, &format!("{name}.txt"), name);
        let file = fs::OpenOptions::new().write(true).open(d.join(format!("{name}.txt")));
        file.unwrap().set_modified(when).unwrap();
    }
    [("a", "b"), ("b", "c"), ("c", "a"), ("d", "e")]
        .iter()
        .map(|(from, to)| (d.join(format!("{from}.txt")), d.join(format!("{to}.txt"))))
        .collect()
}

fn assert_as_before(d: &Path, when: &str) {
    assert_eq!(dir_names(d), ["a.txt", "b.txt", "c.txt", "d.txt"], "{when}");
    for name in ["a", "b", "c", "d"] {
        assert_eq!(read(d, &format!("{name}.txt")), name, "{when}");
    }
}

#[test]
fn files_of_one_size_and_date_get_their_own_names_back_wherever_the_rename_stops() {
    for moves in 0.. {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let ops = alike(d);
        if !stopped_after(moves, || execute_two_phase(&ops).unwrap()) {
            assert!(moves >= 10, "the rename was never stopped");
            break;
        }
        let done = recover(d).unwrap();
        assert_eq!(done.left, Vec::<String>::new(), "stopped after {moves} moves");
        assert_as_before(d, &format!("stopped after {moves} moves"));
    }
}

#[test]
fn putting_names_back_can_itself_be_stopped_and_done_again() {
    for moves in 0..12 {
        for again in 0.. {
            let dir = tempfile::tempdir().unwrap();
            let d = dir.path();
            let ops = alike(d);
            if !stopped_after(moves, || execute_two_phase(&ops).unwrap()) {
                return;
            }
            let stopped = stopped_after(again, || {
                recover(d).unwrap();
            });
            let done = recover(d).unwrap();
            let when = format!("stopped after {moves} moves, then after {again}");
            assert_eq!(done.left, Vec::<String>::new(), "{when}");
            assert_as_before(d, &when);
            if !stopped {
                break;
            }
        }
    }
}

/// Stops at the second new name, after `meanwhile` has had its way with the folder.
fn stop_at_second(ops: &[(PathBuf, PathBuf)], meanwhile: impl Fn()) -> Result<()> {
    let mut n = 0;
    execute_with(ops, |from, to| {
        n += 1;
        if n == 2 {
            meanwhile();
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        rename_no_replace(from, to)
    })
}

#[test]
fn a_rename_that_stops_puts_every_name_back() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    put(d, "a.txt", "A");
    put(d, "b.txt", "B");
    let err = stop_at_second(&prefixed(d, &["a.txt", "b.txt"]), || {}).unwrap_err();
    assert!(matches!(err, FfError::Io { .. }), "{err:?}");
    assert_eq!(dir_names(d), ["a.txt", "b.txt"]);
    assert_eq!((read(d, "a.txt"), read(d, "b.txt")), ("A".into(), "B".into()));
}

#[test]
fn putting_names_back_never_writes_over_a_file_that_appeared_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    put(d, "a.txt", "old A");
    put(d, "b.txt", "old B");
    let err = stop_at_second(&prefixed(d, &["a.txt", "b.txt"]), || {
        put(d, "a.txt", "newer A");
        fs::create_dir(d.join("b.txt")).unwrap();
    })
    .unwrap_err();
    let FfError::InvalidRequest { detail } = err else {
        panic!("{err:?}");
    };
    assert!(
        detail.contains("a.txt is taken, so your file is now a (2).txt"),
        "{detail}"
    );
    assert!(
        detail.contains("b.txt is taken, so your file is now b (2).txt"),
        "{detail}"
    );
    assert_eq!(dir_names(d), ["a (2).txt", "a.txt", "b (2).txt", "b.txt"]);
    assert_eq!(read(d, "a.txt"), "newer A");
    assert_eq!(
        (read(d, "a (2).txt"), read(d, "b (2).txt")),
        ("old A".into(), "old B".into())
    );
}

/// Ends a rename the way a killed process would: nothing after this point runs.
fn killed_at(n: usize, ops: &[(PathBuf, PathBuf)]) {
    let mut seen = 0;
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        execute_with(ops, |from, to| {
            seen += 1;
            assert!(seen != n, "stopped here on purpose");
            rename_no_replace(from, to)
        })
    }));
    assert!(ran.is_err());
}

#[test]
fn a_killed_rename_is_put_back_from_its_record() {
    // Killed before the first new name, and after one of two.
    for stop in [1, 2] {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        put(d, "a.txt", "A");
        put(d, "b.txt", "BB");
        killed_at(stop, &prefixed(d, &["a.txt", "b.txt"]));
        assert!(unfinished(d));
        let done = recover(d).unwrap();
        assert_eq!((done.restored, done.left.len()), (2, 0), "{done:?}");
        assert_eq!(dir_names(d), ["a.txt", "b.txt"]);
        assert_eq!((read(d, "a.txt"), read(d, "b.txt")), ("A".into(), "BB".into()));
    }
}

#[test]
fn a_killed_swap_is_put_back_and_the_record_can_be_named() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    put(d, "a.txt", "A");
    put(d, "b.txt", "BB");
    killed_at(
        2,
        &[(d.join("a.txt"), d.join("b.txt")), (d.join("b.txt"), d.join("a.txt"))],
    );
    let record = fs::read_dir(d)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| is_record(p))
        .unwrap();
    assert_eq!(restore(&record).unwrap().restored, 2);
    assert_eq!(dir_names(d), ["a.txt", "b.txt"]);
    assert_eq!((read(d, "a.txt"), read(d, "b.txt")), ("A".into(), "BB".into()));
}

#[test]
fn the_next_rename_in_the_folder_first_undoes_a_killed_one() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    put(d, "a.txt", "A");
    put(d, "b.txt", "BB");
    put(d, "c.txt", "C");
    killed_at(1, &prefixed(d, &["a.txt", "b.txt"]));
    let rules = [RenameRule::Prefix { text: "x_".into() }];
    let err = apply(&[d.join("c.txt")], &rules).unwrap_err();
    assert!(matches!(err, FfError::InvalidRequest { .. }), "{err:?}");
    assert_eq!(dir_names(d), ["a.txt", "b.txt", "c.txt"]);
    apply(&[d.join("c.txt")], &rules).unwrap();
    assert_eq!(dir_names(d), ["a.txt", "b.txt", "x_c.txt"]);
}

#[test]
fn a_rename_still_at_work_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    put(d, "a.txt", "A");
    let mut seen = false;
    execute_with(&prefixed(d, &["a.txt"]), |from, to| {
        seen = true;
        assert_eq!(recover(d).unwrap(), Restored::default());
        rename_no_replace(from, to)
    })
    .unwrap();
    assert!(seen);
    assert_eq!(dir_names(d), ["n_a.txt"]);
}

/// Nothing moves unless the record of it could be written first.
#[cfg(unix)]
#[test]
fn a_folder_that_takes_no_record_is_left_as_it_is() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().join("locked");
    fs::create_dir(&d).unwrap();
    put(&d, "a.txt", "A");
    fs::set_permissions(&d, fs::Permissions::from_mode(0o500)).unwrap();
    if fs::File::create(d.join("probe")).is_ok() {
        eprintln!("not run: this account may write anywhere");
        return;
    }
    let out = execute_two_phase(&prefixed(&d, &["a.txt"]));
    fs::set_permissions(&d, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(out.is_err());
    assert_eq!(dir_names(&d), ["a.txt"]);
}

#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_stops_a_rename_before_any_file_moves() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let at = std::ffi::CString::new(d.to_str().unwrap()).unwrap();
    let kind = c"tmpfs".as_ptr();
    // SAFETY: all strings end with a zero byte and live until the call returns.
    let mounted = unsafe { libc::mount(kind, at.as_ptr(), kind, 0, c"size=64k".as_ptr().cast()) } == 0;
    if !mounted {
        eprintln!("not run: making a drive needs an administrator");
        return;
    }
    put(d, "a.txt", "A");
    let filled = fs::write(d.join("fill"), vec![0u8; 1 << 20]);
    let out = execute_two_phase(&prefixed(d, &["a.txt"]));
    let names = dir_names(d);
    // SAFETY: the path ends with a zero byte.
    unsafe { libc::umount(at.as_ptr()) };
    assert!(filled.is_err());
    assert!(out.is_err(), "{out:?}");
    assert_eq!(names, ["a.txt", "fill"]);
}

#[test]
fn a_hard_link_under_another_name_is_an_external_collision() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let a = d.join("a.txt");
    let alias = d.join("alias.txt");
    fs::write(&a, b"original").unwrap();
    fs::hard_link(&a, &alias).unwrap();
    let mut pairs = BTreeMap::new();
    pairs.insert("a.txt".into(), "alias.txt".into());
    let rules = [RenameRule::Mapping { pairs }];
    let items = preview(std::slice::from_ref(&a), &rules).unwrap();
    assert!(items[0].error.is_some(), "a separate hard link is still a name in use");
    assert!(apply(std::slice::from_ref(&a), &rules).is_err());
    assert_eq!(fs::read(&a).unwrap(), b"original");
    assert_eq!(fs::read(&alias).unwrap(), b"original");
    assert_eq!(dir_names(d), ["a.txt", "alias.txt"]);
}

#[test]
fn unicode_normalisation_collisions_are_flagged_in_preview() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let a = d.join("first.txt");
    let b = d.join("second.txt");
    fs::write(&a, b"1").unwrap();
    fs::write(&b, b"2").unwrap();
    let mut pairs = BTreeMap::new();
    pairs.insert("first.txt".into(), "caf\u{e9}.txt".into());
    pairs.insert("second.txt".into(), "cafe\u{301}.txt".into());
    let rules = [RenameRule::Mapping { pairs }];
    let items = preview(&[a.clone(), b.clone()], &rules).unwrap();
    assert!(items.iter().all(|item| item.error.is_some()));
    assert!(apply(&[a, b], &rules).is_err());
    assert_eq!(dir_names(d), ["first.txt", "second.txt"]);
}
