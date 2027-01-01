use super::*;

#[test]
fn interrupted_sync_resumes_from_checkpoint_without_recopying_completed_file() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let ckpt_path = state.path().join("sync-checkpoint.json");

    fs::write(left.path().join("01_first.txt"), b"first payload").unwrap();
    fs::write(left.path().join("02_second.txt"), b"second payload").unwrap();
    fs::write(left.path().join("03_third.txt"), b"third payload").unwrap();

    let plan = plan_sync(left.path(), right.path(), &SyncOptions::default()).unwrap();
    assert_eq!(plan.copy_count, 3);
    assert_eq!(plan.items.len(), 3);

    // Interrupt immediately after the first file finishes its verified atomic commit.
    let first_dst = right.path().join("01_first.txt");
    let first_run = execute_sync(&plan, Some(&ckpt_path), &|| first_dst.exists()).unwrap();

    assert!(first_run.cancelled);
    assert_eq!(first_run.copied_count, 1);
    assert_eq!(first_run.remaining_count, 2);
    assert!(first_dst.exists());
    assert!(!right.path().join("02_second.txt").exists());
    assert!(!right.path().join("03_third.txt").exists());

    let checkpoint: SyncCheckpoint = serde_json::from_slice(&fs::read(&ckpt_path).unwrap()).unwrap();
    assert_eq!(checkpoint.completed.len(), 1);
    assert!(checkpoint.completed.contains_key("01_first.txt"));

    let first_identity_before_resume = Identity::of(&first_dst).unwrap();

    // Resume with the same checkpoint; only the remaining 2 files should be copied.
    let resumed = execute_sync(&plan, Some(&ckpt_path), &|| false).unwrap();
    assert!(!resumed.cancelled);
    assert_eq!(resumed.resumed_from_checkpoint, 1);
    assert_eq!(resumed.copied_count, 2);
    assert_eq!(resumed.remaining_count, 0);
    assert_eq!(resumed.failed_count, 0);

    // First file must not have been overwritten or recopied.
    assert_eq!(Identity::of(&first_dst).unwrap(), first_identity_before_resume);
    assert_eq!(fs::read(right.path().join("01_first.txt")).unwrap(), b"first payload");
    assert_eq!(fs::read(right.path().join("02_second.txt")).unwrap(), b"second payload");
    assert_eq!(fs::read(right.path().join("03_third.txt")).unwrap(), b"third payload");

    // No temporary staging files remain in the destination.
    let left_behind: Vec<_> = fs::read_dir(right.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    assert!(left_behind.is_empty());
}

#[test]
fn conflicting_edits_with_keep_both_preserve_both_versions_intact() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();

    fs::write(left.path().join("notes.txt"), b"left edit").unwrap();
    fs::write(right.path().join("notes.txt"), b"right edit").unwrap();

    let preview = plan_sync(
        left.path(),
        right.path(),
        &SyncOptions {
            direction: SyncDirection::TwoWayReviewed,
            conflict_policy: SyncConflictPolicy::Preview,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(preview.conflict_count, 1);
    assert_eq!(preview.items[0].action, SyncActionKind::Conflict);

    let keep_both_plan = plan_sync(
        left.path(),
        right.path(),
        &SyncOptions {
            direction: SyncDirection::TwoWayReviewed,
            conflict_policy: SyncConflictPolicy::KeepBoth,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(keep_both_plan.keep_both_count, 1);
    assert_eq!(keep_both_plan.items[0].action, SyncActionKind::KeepBoth);
    assert_eq!(
        keep_both_plan.items[0].conflict_copy_path.as_deref(),
        Some("notes (conflict copy).txt")
    );

    let exec = execute_sync(&keep_both_plan, None, &|| false).unwrap();
    assert_eq!(exec.kept_both_count, 1);
    assert_eq!(exec.failed_count, 0);

    // Both originals stay completely intact, and each folder receives the other's edit as a conflict copy.
    assert_eq!(fs::read(left.path().join("notes.txt")).unwrap(), b"left edit");
    assert_eq!(fs::read(right.path().join("notes.txt")).unwrap(), b"right edit");
    assert_eq!(
        fs::read(right.path().join("notes (conflict copy).txt")).unwrap(),
        b"left edit"
    );
    assert_eq!(
        fs::read(left.path().join("notes (conflict copy).txt")).unwrap(),
        b"right edit"
    );
}

#[test]
fn deletions_are_blocked_by_default_until_explicitly_confirmed() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();

    fs::write(left.path().join("keep.txt"), b"same").unwrap();
    fs::write(right.path().join("keep.txt"), b"same").unwrap();
    fs::write(right.path().join("extra.txt"), b"preserve me").unwrap();

    // Default options never delete.
    let default_plan = plan_sync(left.path(), right.path(), &SyncOptions::default()).unwrap();
    assert_eq!(default_plan.delete_count, 0);
    assert!(!default_plan.delete_confirmation_required);
    assert!(!default_plan.deletes_confirmed);
    let default_exec = execute_sync(&default_plan, None, &|| false).unwrap();
    assert_eq!(default_exec.deleted_count, 0);
    assert!(right.path().join("extra.txt").exists());

    // Requesting deletes without explicit confirmation flags confirmation required and still deletes nothing.
    let unconfirmed_plan = plan_sync(
        left.path(),
        right.path(),
        &SyncOptions {
            allow_deletes: true,
            confirm_deletes: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(unconfirmed_plan.delete_confirmation_required);
    assert!(!unconfirmed_plan.deletes_confirmed);
    assert_eq!(unconfirmed_plan.delete_count, 0);
    assert_eq!(unconfirmed_plan.pending_delete_count, 1);
    assert!(unconfirmed_plan
        .items
        .iter()
        .all(|i| !matches!(i.action, SyncActionKind::DeleteLeft | SyncActionKind::DeleteRight)));

    let unconfirmed_exec = execute_sync(&unconfirmed_plan, None, &|| false).unwrap();
    assert_eq!(unconfirmed_exec.deleted_count, 0);
    assert!(right.path().join("extra.txt").exists());

    // Even a tampered plan with DeleteRight cannot delete while deletes_confirmed is false.
    let mut tampered = unconfirmed_plan.clone();
    tampered.items[0].action = SyncActionKind::DeleteRight;
    assert_eq!(execute_sync(&tampered, None, &|| false), Err(FfError::InputChanged));
    assert!(right.path().join("extra.txt").exists());
    // Even a recalculated preview identifier cannot bypass the confirmation guard.
    let roots = (Root::new(left.path()).unwrap(), Root::new(right.path()).unwrap());
    tampered.plan_id = compute_plan_id(&roots, tampered.direction, &tampered.items, &tampered.source_checks).unwrap();
    let tampered_exec = execute_sync(&tampered, None, &|| false).unwrap();
    assert_eq!(tampered_exec.deleted_count, 0);
    assert!(right.path().join("extra.txt").exists());

    // Only explicit allow_deletes + confirm_deletes removes the extra file.
    let confirmed_plan = plan_sync(
        left.path(),
        right.path(),
        &SyncOptions {
            allow_deletes: true,
            confirm_deletes: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!confirmed_plan.delete_confirmation_required);
    assert!(confirmed_plan.deletes_confirmed);
    assert_eq!(confirmed_plan.delete_count, 1);
    assert_eq!(confirmed_plan.items[0].action, SyncActionKind::DeleteRight);

    let confirmed_exec = execute_sync(&confirmed_plan, None, &|| false).unwrap();
    assert_eq!(confirmed_exec.deleted_count, 1);
    assert!(!right.path().join("extra.txt").exists());
    assert!(right.path().join("keep.txt").exists());
}

#[test]
fn unexpected_source_change_after_planning_is_reported_as_conflict() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();

    let src = left.path().join("report.txt");
    fs::write(&src, b"planned content").unwrap();

    let plan = plan_sync(left.path(), right.path(), &SyncOptions::default()).unwrap();
    assert_eq!(plan.copy_count, 1);

    // Mutate the source after planning and before execution.
    fs::write(&src, b"unexpected concurrent modification").unwrap();

    let exec = execute_sync(&plan, None, &|| false).unwrap();
    assert_eq!(exec.copied_count, 0);
    assert_eq!(exec.conflict_count, 1);
    assert!(!right.path().join("report.txt").exists());
}

#[test]
fn two_way_baseline_distinguishes_single_side_edit_from_conflict() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();

    fs::write(left.path().join("left_edit.txt"), b"left updated").unwrap();
    fs::write(right.path().join("left_edit.txt"), b"base").unwrap();

    fs::write(left.path().join("right_edit.txt"), b"base").unwrap();
    fs::write(right.path().join("right_edit.txt"), b"right updated").unwrap();

    fs::write(left.path().join("both_edit.txt"), b"left new").unwrap();
    fs::write(right.path().join("both_edit.txt"), b"right new").unwrap();

    let base_hash = crate::folder_diff::sha256_regular_file(&right.path().join("left_edit.txt")).unwrap();
    let base_entry = SyncBaselineEntry {
        size: 4,
        modified_secs: None,
        modified_nanos: None,
        sha256: Some(base_hash),
    };

    let mut baseline = BTreeMap::new();
    baseline.insert("left_edit.txt".into(), base_entry.clone());
    baseline.insert("right_edit.txt".into(), base_entry.clone());
    baseline.insert("both_edit.txt".into(), base_entry);

    let plan = plan_sync(
        left.path(),
        right.path(),
        &SyncOptions {
            direction: SyncDirection::TwoWayReviewed,
            conflict_policy: SyncConflictPolicy::Preview,
            baseline,
            ..Default::default()
        },
    )
    .unwrap();

    let action_for = |name: &str| {
        plan.items
            .iter()
            .find(|i| i.relative_path == name)
            .map(|i| i.action)
            .unwrap()
    };
    assert_eq!(action_for("left_edit.txt"), SyncActionKind::CopyLeftToRight);
    assert_eq!(action_for("right_edit.txt"), SyncActionKind::CopyRightToLeft);
    assert_eq!(action_for("both_edit.txt"), SyncActionKind::Conflict);
}

#[test]
fn checkpoint_does_not_vouch_for_same_length_different_bytes() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let ckpt = state.path().join("sync.json");
    fs::write(left.path().join("data"), b"mine").unwrap();
    let plan = plan_sync(left.path(), right.path(), &SyncOptions::default()).unwrap();
    execute_sync(&plan, Some(&ckpt), &|| false).unwrap();
    fs::write(right.path().join("data"), b"edit").unwrap();
    let report = execute_sync(&plan, Some(&ckpt), &|| false).unwrap();
    assert_eq!(report.resumed_from_checkpoint, 0);
    assert_eq!(report.conflict_count, 1);
    assert_eq!(fs::read(right.path().join("data")).unwrap(), b"edit");
}

#[test]
fn a_reviewed_sync_does_not_write_to_a_replacement_folder() {
    let dir = tempfile::tempdir().unwrap();
    let left = dir.path().join("left");
    let right = dir.path().join("right");
    fs::create_dir(&left).unwrap();
    fs::create_dir(&right).unwrap();
    fs::write(left.join("data"), b"mine").unwrap();
    let plan = plan_sync(&left, &right, &SyncOptions::default()).unwrap();
    fs::rename(&right, dir.path().join("disconnected")).unwrap();
    fs::create_dir(&right).unwrap();
    assert!(execute_sync(&plan, None, &|| false).is_err());
    assert!(!right.join("data").exists());
}

#[test]
fn sync_never_overwrites_a_destination_edited_during_staging() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    let target = right.path().join("data");
    fs::write(&target, b"before").unwrap();
    fs::write(left.path().join("data"), b"new").unwrap();
    let opts = SyncOptions {
        conflict_policy: SyncConflictPolicy::PreferLeft,
        ..Default::default()
    };
    let plan = plan_sync(left.path(), right.path(), &opts).unwrap();
    assert_eq!(plan.copy_count, 1);
    let report = execute_sync(&plan, None, &|| {
        if fs::read_dir(right.path()).unwrap().count() > 1 {
            fs::write(&target, b"concurrent edit").unwrap();
        }
        false
    })
    .unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"concurrent edit");
    assert_eq!(report.conflict_count, 1);
}

#[test]
fn newer_right_file_is_not_overwritten_without_review() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    let l = left.path().join("report.txt");
    let r = right.path().join("report.txt");
    fs::write(&l, b"older left").unwrap();
    fs::write(&r, b"newer right work").unwrap();
    let old = fs::metadata(&l).unwrap().modified().unwrap();
    File::options().write(true).open(&l).unwrap().set_modified(old).unwrap();
    let newer = old + std::time::Duration::from_secs(60);
    File::options()
        .write(true)
        .open(&r)
        .unwrap()
        .set_modified(newer)
        .unwrap();

    let plan = plan_sync(left.path(), right.path(), &SyncOptions::default()).unwrap();
    assert_eq!(plan.items[0].action, SyncActionKind::Conflict);
    assert_eq!(plan.copy_count, 0);
    let report = execute_sync(&plan, None, &|| false).unwrap();
    assert_eq!(report.conflict_count, 1);
    assert_eq!(fs::read(&r).unwrap(), b"newer right work");
}

#[test]
fn metadata_cannot_authorise_deleting_a_mirror() {
    let l = tempfile::tempdir().unwrap();
    let r = tempfile::tempdir().unwrap();
    for n in 0..200 {
        fs::write(r.path().join(n.to_string()), n.to_string()).unwrap();
    }
    let opts = SyncOptions {
        allow_deletes: true,
        confirm_deletes: true,
        ..Default::default()
    };
    for name in [".DS_Store", "Thumbs.db", "desktop.ini", ".hidden"] {
        fs::write(l.path().join(name), b"metadata").unwrap();
        let plan = plan_sync(l.path(), r.path(), &opts).unwrap();
        assert_eq!(plan.delete_count, 0);
        assert_eq!(execute_sync(&plan, None, &|| false).unwrap().deleted_count, 0);
        assert_eq!(fs::read_dir(r.path()).unwrap().count(), 200);
        for n in 0..200 {
            assert_eq!(fs::read_to_string(r.path().join(n.to_string())).unwrap(), n.to_string());
        }
    }
    fs::write(l.path().join("ignored.tmp"), b"ignored").unwrap();
    let excludes = SyncOptions {
        exclude: vec!["*.tmp".into()],
        ..opts.clone()
    };
    assert_eq!(plan_sync(l.path(), r.path(), &excludes).unwrap().delete_count, 0);
    fs::remove_file(l.path().join("ignored.tmp")).unwrap();
    fs::write(l.path().join("0"), b"0").unwrap();
    let plan = plan_sync(l.path(), r.path(), &opts).unwrap();
    assert!(plan.large_delete);
    assert_eq!(plan.delete_count, 199);
    fs::remove_file(l.path().join("0")).unwrap();
    assert_eq!(execute_sync(&plan, None, &|| false).unwrap().deleted_count, 0);
}

#[test]
fn empty_or_incomplete_source_never_deletes_destination_files() {
    // An unexpectedly empty source keeps the destination instead of deleting everything.
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    fs::write(right.path().join("keep.txt"), b"keep").unwrap();
    let opts = SyncOptions {
        allow_deletes: true,
        confirm_deletes: true,
        ..Default::default()
    };
    let plan = plan_sync(left.path(), right.path(), &opts).unwrap();
    assert_eq!(plan.delete_count, 0);
    assert!(plan.warnings.iter().any(|w| w.contains("deletion blocked")));
    assert_eq!(plan.items[0].action, SyncActionKind::Skip);
    execute_sync(&plan, None, &|| false).unwrap();
    assert_eq!(fs::read(right.path().join("keep.txt")).unwrap(), b"keep");

    // A source whose subfolder could not be read is incomplete and must not delete either.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        struct Restore(PathBuf, u32);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(self.1));
            }
        }
        let left = tempfile::tempdir().unwrap();
        let right = tempfile::tempdir().unwrap();
        fs::write(left.path().join("keep.txt"), b"same").unwrap();
        fs::write(right.path().join("keep.txt"), b"same").unwrap();
        let locked = left.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::write(locked.join("secret.txt"), b"left secret").unwrap();
        fs::create_dir(right.path().join("locked")).unwrap();
        fs::write(right.path().join("locked/secret.txt"), b"right secret").unwrap();
        let _restore = Restore(locked.clone(), 0o755);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read_dir(&locked).is_ok() {
            return;
        }
        let plan = plan_sync(left.path(), right.path(), &opts).unwrap();
        assert_eq!(plan.delete_count, 0);
        assert!(plan.warnings.iter().any(|w| w.contains("deletion blocked")));
        execute_sync(&plan, None, &|| false).unwrap();
        assert_eq!(
            fs::read(right.path().join("locked/secret.txt")).unwrap(),
            b"right secret"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_link_in_the_source_also_blocks_destination_deletion() {
    use std::os::unix::fs::symlink;
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    fs::write(left.path().join("keep.txt"), b"same").unwrap();
    fs::write(right.path().join("keep.txt"), b"same").unwrap();
    symlink("missing-target", left.path().join("ghost.txt")).unwrap();
    fs::write(right.path().join("ghost.txt"), b"must stay").unwrap();
    let plan = plan_sync(
        left.path(),
        right.path(),
        &SyncOptions {
            allow_deletes: true,
            confirm_deletes: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(plan.delete_count, 0);
    execute_sync(&plan, None, &|| false).unwrap();
    assert_eq!(fs::read(right.path().join("ghost.txt")).unwrap(), b"must stay");
}

#[test]
fn names_that_differ_only_by_case_are_not_copied_over_each_other() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    fs::write(left.path().join("Report.txt"), b"left report").unwrap();
    fs::write(right.path().join("report.txt"), b"right report").unwrap();
    let plan = plan_sync(
        left.path(),
        right.path(),
        &SyncOptions {
            allow_deletes: true,
            confirm_deletes: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(plan.copy_count, 0);
    assert_eq!(plan.delete_count, 0);
    assert!(plan.items.iter().all(|item| item.action == SyncActionKind::Skip));
    execute_sync(&plan, None, &|| false).unwrap();
    assert_eq!(fs::read(right.path().join("report.txt")).unwrap(), b"right report");
    assert_eq!(fs::read(left.path().join("Report.txt")).unwrap(), b"left report");
}

#[cfg(unix)]
#[test]
fn one_readable_file_does_not_hide_an_unreadable_source_file() {
    use std::os::unix::fs::PermissionsExt;
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    let locked = left.path().join("zz.txt");
    fs::write(&locked, b"cannot copy").unwrap();
    fs::write(left.path().join("keep.txt"), b"same").unwrap();
    fs::write(right.path().join("keep.txt"), b"same").unwrap();
    let extra = right.path().join("a.txt");
    fs::write(&extra, b"keep me").unwrap();
    let opts = SyncOptions {
        allow_deletes: true,
        confirm_deletes: true,
        ..Default::default()
    };
    let before = plan_sync(left.path(), right.path(), &opts).unwrap();
    assert_eq!(before.delete_count, 1);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if File::open(&locked).is_ok() {
        return;
    }
    let after = plan_sync(left.path(), right.path(), &opts).unwrap();
    assert_eq!(after.delete_count, 0);
    assert!(after.warnings.iter().any(|w| w.contains("deletion blocked")));
    for plan in [before, after] {
        let result = execute_sync(&plan, None, &|| false).unwrap();
        assert_eq!(result.deleted_count, 0);
        assert_eq!(fs::read(&extra).unwrap(), b"keep me");
    }
}

#[test]
fn a_failed_copy_blocks_even_an_alphabetically_earlier_deletion() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    fs::write(left.path().join("b"), b"same").unwrap();
    fs::write(right.path().join("b"), b"same").unwrap();
    fs::write(left.path().join("z"), b"copy").unwrap();
    fs::write(right.path().join("a"), b"keep").unwrap();
    let plan = plan_sync(
        left.path(),
        right.path(),
        &SyncOptions {
            allow_deletes: true,
            confirm_deletes: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(plan.delete_count, 1);
    fs::write(right.path().join("z"), b"newer").unwrap();
    let result = execute_sync(&plan, None, &|| false).unwrap();
    assert_eq!(result.deleted_count, 0);
    assert_eq!(fs::read(right.path().join("a")).unwrap(), b"keep");
    assert_eq!(fs::read(right.path().join("z")).unwrap(), b"newer");
}

#[test]
fn a_staging_name_is_not_permission_to_delete_a_file() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    fs::write(left.path().join("copy.txt"), b"new").unwrap();
    let sentinel = right.path().join(".12345678901234567890123456789012.tmp");
    fs::write(&sentinel, b"unrelated").unwrap();
    let plan = plan_sync(left.path(), right.path(), &SyncOptions::default()).unwrap();
    let report = execute_sync(&plan, None, &|| false).unwrap();
    assert_eq!(report.copied_count, 1);
    assert_eq!(fs::read(&sentinel).unwrap(), b"unrelated");
}

#[test]
fn an_active_or_changed_partial_copy_is_left_alone() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let path = state.path().join("checkpoint.stage");
    fs::write(left.path().join("a"), b"original").unwrap();
    let plan = plan_sync(left.path(), right.path(), &SyncOptions::default()).unwrap();
    let roots = (Root::new(left.path()).unwrap(), Root::new(right.path()).unwrap());
    let name = staged_name();
    let partial = right.path().join(&name);
    fs::write(&partial, b"ori").unwrap();
    let receipt = StageReceipt {
        plan: plan.plan_id.clone(),
        to_left: false,
        relative: "a".into(),
        name,
        key: Identity::of(&partial).unwrap().file_key().unwrap(),
    };
    let active = receipt.save(&path).unwrap();
    assert!(recover_stage(&plan, &roots, &path, &|| false).is_err());
    assert_eq!(fs::read(&partial).unwrap(), b"ori");
    drop(active);
    fs::write(&path, serde_json::to_vec(&receipt).unwrap()).unwrap();
    fs::write(&partial, b"new").unwrap();
    assert!(recover_stage(&plan, &roots, &path, &|| false).is_err());
    assert_eq!(fs::read(&partial).unwrap(), b"new");
    fs::rename(&partial, right.path().join("elsewhere")).unwrap();
    fs::write(&partial, b"ori").unwrap();
    assert!(recover_stage(&plan, &roots, &path, &|| false).is_err());
    assert_eq!(fs::read(&partial).unwrap(), b"ori");
}

#[test]
fn an_interrupted_copy_or_delete_is_finished_from_the_destination_state() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let ckpt = state.path().join("sync.json");
    fs::write(left.path().join("copied.txt"), b"finished bytes").unwrap();
    fs::write(left.path().join("keep.txt"), b"same").unwrap();
    fs::write(right.path().join("keep.txt"), b"same").unwrap();
    fs::write(right.path().join("gone.txt"), b"delete me").unwrap();

    let opts = SyncOptions {
        allow_deletes: true,
        confirm_deletes: true,
        ..Default::default()
    };
    let plan = plan_sync(left.path(), right.path(), &opts).unwrap();
    // Simulate a stop after the copy and delete were durable, before the checkpoint was saved.
    fs::copy(left.path().join("copied.txt"), right.path().join("copied.txt")).unwrap();
    fs::remove_file(right.path().join("gone.txt")).unwrap();
    let stale = right.path().join(format!(".{}.tmp", "ab".repeat(16)));
    fs::write(&stale, b"finish").unwrap();
    let receipt = StageReceipt {
        plan: plan.plan_id.clone(),
        to_left: false,
        relative: "copied.txt".into(),
        name: stale.file_name().unwrap().to_string_lossy().into_owned(),
        key: Identity::of(&stale).unwrap().file_key().unwrap(),
    };
    fs::write(
        ckpt.with_added_extension("stage"),
        serde_json::to_vec(&receipt).unwrap(),
    )
    .unwrap();

    let report = execute_sync(&plan, Some(&ckpt), &|| false).unwrap();
    assert_eq!(report.conflict_count, 0);
    assert_eq!(report.failed_count, 0);
    assert_eq!(report.resumed_from_checkpoint, 1);
    assert_eq!(report.deleted_count, 1);
    assert_eq!(fs::read(right.path().join("copied.txt")).unwrap(), b"finished bytes");
    assert!(!stale.exists(), "stale staging file is removed");
    let saved: SyncCheckpoint = serde_json::from_slice(&fs::read(&ckpt).unwrap()).unwrap();
    assert!(saved.completed.contains_key("copied.txt"));
    assert!(saved.completed.contains_key("gone.txt"));
}

#[test]
fn a_volume_number_alone_cannot_identify_a_staging_file() {
    let identity: Identity = serde_json::from_str(r#"{"len":0,"modified":null,"unique":[4294967296,0]}"#).unwrap();
    assert_eq!(stage_key(&identity), None);
}

#[test]
fn a_mirror_never_deletes_the_version_it_promised_to_keep() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let ckpt = state.path().join("sync.json");
    fs::write(left.path().join("report.txt"), b"A").unwrap();
    fs::write(right.path().join("report.txt"), b"B").unwrap();
    let existing = right.path().join("report (conflict copy).txt");
    fs::write(&existing, b"A").unwrap();
    let opts = SyncOptions {
        conflict_policy: SyncConflictPolicy::KeepBoth,
        allow_deletes: true,
        confirm_deletes: true,
        ..Default::default()
    };
    let plan = plan_sync(left.path(), right.path(), &opts).unwrap();
    for _ in 0..2 {
        let result = execute_sync(&plan, Some(&ckpt), &|| false).unwrap();
        let keep = result
            .items
            .iter()
            .find(|r| r.action == SyncActionKind::KeepBoth)
            .unwrap();
        assert_eq!(keep.saved_paths.len(), 1);
        let name = keep.saved_paths[0].strip_prefix("right:").unwrap();
        assert_eq!(fs::read(right.path().join(name)).unwrap(), b"A");
        assert_eq!(fs::read(right.path().join("report.txt")).unwrap(), b"B");
        assert_eq!(fs::read_dir(right.path()).unwrap().count(), 2);
    }
}

#[test]
fn a_file_returning_on_the_source_side_stops_a_reviewed_deletion() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    fs::write(left.path().join("anchor"), b"same").unwrap();
    fs::write(right.path().join("anchor"), b"same").unwrap();
    fs::write(right.path().join("data"), b"old").unwrap();
    let opts = SyncOptions {
        allow_deletes: true,
        confirm_deletes: true,
        ..Default::default()
    };
    let plan = plan_sync(left.path(), right.path(), &opts).unwrap();
    assert_eq!(plan.delete_count, 1);
    fs::write(left.path().join("data"), b"new").unwrap();
    let result = execute_sync(&plan, None, &|| false).unwrap();
    assert_eq!(result.deleted_count, 0);
    assert_eq!(result.conflict_count, 1);
    assert_eq!(fs::read(right.path().join("data")).unwrap(), b"old");
    assert_eq!(fs::read(left.path().join("data")).unwrap(), b"new");
}

#[test]
fn an_interrupted_keep_both_does_not_make_a_second_conflict_copy() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let ckpt = state.path().join("sync.json");
    fs::write(left.path().join("notes.txt"), b"left edit").unwrap();
    fs::write(right.path().join("notes.txt"), b"right edit").unwrap();
    let plan = plan_sync(
        left.path(),
        right.path(),
        &SyncOptions {
            direction: SyncDirection::TwoWayReviewed,
            conflict_policy: SyncConflictPolicy::KeepBoth,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(plan.keep_both_count, 1);
    // One side was already copied before a stop.
    fs::write(right.path().join("notes (conflict copy).txt"), b"left edit").unwrap();

    let report = execute_sync(&plan, Some(&ckpt), &|| false).unwrap();
    assert_eq!(report.failed_count, 0);
    assert_eq!(report.conflict_count, 0);
    assert_eq!(
        fs::read(right.path().join("notes (conflict copy).txt")).unwrap(),
        b"left edit"
    );
    assert!(!right.path().join("notes (conflict copy 2).txt").exists());
    assert_eq!(
        fs::read(left.path().join("notes (conflict copy).txt")).unwrap(),
        b"right edit"
    );
    assert_eq!(fs::read(left.path().join("notes.txt")).unwrap(), b"left edit");
    assert_eq!(fs::read(right.path().join("notes.txt")).unwrap(), b"right edit");

    let again = execute_sync(&plan, Some(&ckpt), &|| false).unwrap();
    assert_eq!(again.resumed_from_checkpoint, 1);
    assert!(!right.path().join("notes (conflict copy 2).txt").exists());
}
