use super::*;

fn workspace(id: &str, label: &str, key: Option<&str>) -> Workspace {
    Workspace {
        id: id.to_owned(),
        label: label.to_owned(),
        path: None,
        repo_key: key.map(str::to_owned),
    }
}

fn ids(spaces: &Spaces) -> Vec<&str> {
    spaces
        .passes
        .iter()
        .map(|space| space.id.as_str())
        .collect()
}

#[test]
fn named_spaces_keep_their_order_and_missing_ones_are_reported() {
    let open = vec![
        workspace("w1", "app", None),
        workspace("w2", "", None),
        workspace("w3", "docs", None),
    ];
    let wanted = ["w3".to_owned(), "gone".to_owned(), "w2".to_owned()];
    let spaces = choose(open, None, Some(&wanted));
    assert_eq!(ids(&spaces), ["w3", "w2"]);
    assert_eq!(spaces.missing, ["gone"]);
    // A space without a label is named by its id.
    assert_eq!(spaces.passes[1].name, "w2");
}

#[cfg(unix)]
#[test]
fn without_names_a_repository_script_takes_its_own_spaces() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("app");
    crate::testing::git(dir.path(), &["init", "-q", repo.to_str().unwrap()]);
    let key = repo.join(".git");
    let open = vec![
        workspace("w1", "app", key.to_str()),
        workspace("w2", "other", Some("/elsewhere/.git")),
        workspace("w3", "app-feature", key.to_str()),
    ];
    let spaces = choose(open.clone(), Some(&repo), None);
    assert_eq!(ids(&spaces), ["w1", "w3"]);
    // A personal script takes every space.
    assert_eq!(ids(&choose(open, None, None)), ["w1", "w2", "w3"]);
}

#[test]
fn at_most_sixteen_spaces_run() {
    let open = (0..20)
        .map(|n| workspace(&format!("w{n}"), "s", None))
        .collect();
    let spaces = choose(open, None, None);
    assert_eq!(spaces.passes.len(), MAX_PASSES);
    // The rest are named, so the run can say which it left out.
    assert_eq!(spaces.over_limit, ["w16", "w17", "w18", "w19"]);
}

#[test]
fn workspace_list_results_parse() {
    let result = serde_json::json!({ "type": "workspace_list", "workspaces": [
        { "workspace_id": "w4Y", "label": "moonframe",
          "worktree": { "checkout_path": "/code/moonframe", "repo_key": "/code/moonframe/.git" } },
        { "workspace_id": "w9", "label": "scratch" },
        { "label": "no id" }
    ] });
    let parsed = crate::herdr::parse_workspaces(&result);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].path.as_deref(), Some("/code/moonframe"));
    assert_eq!(parsed[0].repo_key.as_deref(), Some("/code/moonframe/.git"));
    assert_eq!(parsed[1].path, None);
}

#[cfg(unix)]
#[test]
fn herdr_core_spaces_resolve_existing_checkouts_and_report_missing() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("green-harbor");
    crate::testing::git(
        dir.path(),
        &["init", "-q", "-b", "feat/actions", repo.to_str().unwrap()],
    );
    let missing = dir.path().join("does-not-exist");
    let spaces = choose_core_refs(&[
        ItemRef::Space {
            id: Some("space-1".to_owned()),
            path: Some(repo.to_string_lossy().into_owned()),
            name: Some("Green Harbor".to_owned()),
        },
        ItemRef::Space {
            id: None,
            path: Some(missing.to_string_lossy().into_owned()),
            name: None,
        },
    ]);
    assert_eq!(spaces.passes.len(), 1);
    assert_eq!(spaces.passes[0].id, "space-1");
    assert_eq!(spaces.passes[0].name, "Green Harbor");
    assert_eq!(spaces.passes[0].branch, "feat/actions");
    assert_eq!(spaces.passes[0].keeper, "herdr-core");
    assert!(!spaces.passes[0].repo.is_empty());
    assert_eq!(spaces.missing.len(), 1);
}

#[test]
fn personal_scripts_only_see_spaces_of_registered_repositories() {
    let space = |repo: &str| SpaceValues {
        repo: repo.to_owned(),
        ..SpaceValues::default()
    };
    let registered = [PathBuf::from("/code/app")];
    assert!(in_repos(&space("/code/app"), &registered));
    assert!(!in_repos(&space("/code/scratch"), &registered));
    assert!(!in_repos(&space(""), &registered));
    assert!(!in_repos(&space("/code/app"), &[]));
}

#[cfg(unix)]
#[test]
fn a_repository_registered_through_a_worktree_keeps_its_spaces() {
    let fixture = crate::testing::Fixture::new();
    let repo = fixture.repo();
    let worktree = fixture.root().join("linked");
    crate::testing::git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "side",
            &worktree.to_string_lossy(),
        ],
    );
    let roots = roots(std::slice::from_ref(&worktree));
    let space = SpaceValues {
        repo: repo.to_string_lossy().into_owned(),
        ..SpaceValues::default()
    };
    assert!(in_repos(&space, &roots), "{roots:?} vs {}", space.repo);
}

#[cfg(unix)]
#[test]
fn a_crafted_git_file_does_not_pull_in_another_repository() {
    let fixture = crate::testing::Fixture::new();
    let private = fixture.repo();
    let crafted = fixture.root().join("download");
    std::fs::create_dir_all(&crafted).unwrap();
    std::fs::write(
        crafted.join(".git"),
        format!("gitdir: {}\n", private.join(".git").display()),
    )
    .unwrap();
    // Pointing at a real worktree's folder does not help either: that one
    // points back to its own checkout, not here.
    let real = fixture.root().join("real");
    crate::testing::git(
        &private,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "real",
            &real.to_string_lossy(),
        ],
    );
    let other = fixture.root().join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(
        other.join(".git"),
        format!(
            "gitdir: {}\n",
            private.join(".git/worktrees/real").display()
        ),
    )
    .unwrap();

    let space = SpaceValues {
        repo: private.to_string_lossy().into_owned(),
        ..SpaceValues::default()
    };
    assert!(!in_repos(&space, &roots(&[crafted])));
    assert!(!in_repos(&space, &roots(&[other])));
    assert!(in_repos(&space, &roots(&[real])));
}

#[cfg(unix)]
#[test]
fn a_repository_with_a_separate_git_dir_keeps_its_spaces() {
    let fixture = crate::testing::Fixture::new();
    let checkout = fixture.root().join("app");
    let git_dir = fixture.root().join("app-git");
    std::fs::create_dir_all(&checkout).unwrap();
    crate::testing::git(
        &checkout,
        &[
            "init",
            "-q",
            "--separate-git-dir",
            &git_dir.to_string_lossy(),
        ],
    );
    let space = SpaceValues {
        path: checkout.to_string_lossy().into_owned(),
        repo: repo_root_of(&checkout)
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        ..SpaceValues::default()
    };
    let chosen = Chosen::of(std::slice::from_ref(&checkout));
    assert!(chosen.holds(&space));
    // Another checkout is still not chosen.
    let elsewhere = SpaceValues {
        path: fixture.root().join("other").to_string_lossy().into_owned(),
        ..space
    };
    assert!(!chosen.holds(&elsewhere));
}

#[cfg(unix)]
#[test]
fn a_repository_nested_in_a_chosen_one_stays_unchosen() {
    let fixture = crate::testing::Fixture::new();
    let app = fixture.root().join("app");
    let nested = app.join("vendor").join("lib");
    std::fs::create_dir_all(&nested).unwrap();
    crate::testing::git(&app, &["init", "-q"]);
    crate::testing::git(&nested, &["init", "-q"]);
    let space_of = |path: &Path| SpaceValues {
        path: path.to_string_lossy().into_owned(),
        repo: repo_root_of(path).unwrap().to_string_lossy().into_owned(),
        ..SpaceValues::default()
    };
    let chosen = Chosen::of(std::slice::from_ref(&app));
    assert!(chosen.holds(&space_of(&app)));
    assert!(!chosen.holds(&space_of(&nested)));
}
