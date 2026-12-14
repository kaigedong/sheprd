use super::*;

#[test]
fn rename_regroups_only_registered_worktrees_and_leaves_git_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let mut folders = create_git_worktree_fixture(&root);
    let moved = root.join("sheprd 'new'");
    let clone = root.join("independent");
    let git = |cwd: &std::path::Path, args: &[&str]| {
        assert!(
            std::process::Command::new("git")
                .current_dir(cwd)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    };
    git(&root, &["clone", "-q", "repo", "independent"]);
    git(
        &clone,
        &[
            "remote",
            "set-url",
            "origin",
            "https://example.invalid/shared",
        ],
    );
    git(
        &root.join("repo"),
        &["remote", "add", "origin", "https://example.invalid/shared"],
    );
    let mut known = Checkouts::default();
    let now = Instant::now();
    known.poll(folders.clone(), now);
    finish_poll(&mut known, &folders, now);
    let original = known.get(&folders[1]).unwrap().key.clone();
    std::fs::rename(&folders[0], &moved).unwrap();
    folders[0] = moved.to_str().unwrap().into();
    folders.push(clone.to_str().unwrap().into());
    let pointer = root.join("wt-1/.git");
    let before = std::fs::read(&pointer).unwrap();
    for mut checkouts in [known, Checkouts::default()] {
        checkouts.poll(folders.clone(), now + REFRESH);
        finish_poll(&mut checkouts, &folders, now + REFRESH);
        let key = checkouts.group(&folders[0]).unwrap().tree.key;
        assert_ne!(key, original);
        for path in &folders[1..3] {
            let group = checkouts.group(path).unwrap();
            assert!(group.tree.linked);
            assert_eq!(group.tree.key, key);
            assert_eq!(group.tree.label, "sheprd 'new'");
        }
        assert_ne!(checkouts.group(&folders[3]).unwrap().tree.key, key);
    }
    assert_eq!(std::fs::read(pointer).unwrap(), before);
    // A copy of the administrative entry in a different clone is ambiguous.
    let duplicate = clone.join(".git/worktrees/wt-1");
    std::fs::create_dir_all(&duplicate).unwrap();
    for file in ["HEAD", "commondir", "gitdir"] {
        std::fs::copy(
            moved.join(".git/worktrees/wt-1").join(file),
            duplicate.join(file),
        )
        .unwrap();
    }
    let mut ambiguous = Checkouts::default();
    ambiguous.poll(folders.clone(), now);
    finish_poll(&mut ambiguous, &folders, now);
    assert!(ambiguous.group(&folders[1]).is_none());
    std::fs::remove_file(duplicate.join("gitdir")).unwrap();
    std::fs::write(
        moved.join(".git/worktrees/wt-1/gitdir"),
        "/elsewhere/.git\n",
    )
    .unwrap();
    let mut cold = Checkouts::default();
    cold.poll(folders.clone(), now);
    finish_poll(&mut cold, &folders, now);
    assert!(cold.group(&folders[1]).is_none());
    assert!(cold.group(&folders[2]).is_some());
}

#[test]
fn reported_key_changes_only_after_the_original_checkout_disappears() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let folders = create_git_worktree_fixture(&root);
    let mut snapshot = crate::sidebar::layout_tests::snapshot(6);
    let old = root.join("old");
    std::fs::create_dir(&old).unwrap();
    let old_key = old.join(".git").display().to_string();
    for (workspace, cwd) in snapshot.workspaces[3..].iter_mut().zip(&folders) {
        workspace.new_workspace_cwd.clone_from(cwd);
        workspace
            .worktree
            .as_mut()
            .unwrap()
            .key
            .clone_from(&old_key);
    }
    let target = sheprd_client::ConnectTarget::Local;
    let answers = probe_folders(&target, folders.clone());
    let resolve = || super::super::renamed::resolve(&target, &answers, Some(&snapshot));
    assert!(resolve().is_empty(), "a cd is not a rename");
    std::fs::remove_dir(old).unwrap();
    let found = resolve();
    assert_eq!(found.len(), 3);
    let session = crate::session_model::of_snapshot_with(&snapshot, &found);
    for workspace in &session.workspaces[3..] {
        let tree = workspace.worktree.as_ref().unwrap();
        assert_eq!(tree.key, format!("{}/.git", folders[0]));
        assert_eq!(tree.linked, workspace.id != "w3");
    }
}
