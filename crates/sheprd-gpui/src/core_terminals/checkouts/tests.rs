use crate::core_terminals::checkouts::*;

#[cfg(unix)]
mod renamed;

#[test]
fn folders_are_asked_once_then_again_when_stale() {
    let mut checkouts = Checkouts::default();
    let now = Instant::now();
    let folder = std::env::temp_dir().display().to_string();
    checkouts.poll(vec![folder.clone()], now);
    let asking = checkouts.asking.take().unwrap();
    let answers = asking.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(answers.folders.len(), 1);
    assert_eq!(
        answers.home,
        sheprd_client::local_path::home_dir().map(|home| home.to_string_lossy().into_owned())
    );
    // A finished batch lands on the next poll.
    let (send, receive) = mpsc::sync_channel(1);
    send.send(Answers {
        recovered: Default::default(),
        folders: vec![Answer {
            cwd: folder.clone(),
            identity: Lookup::Ready(None),
            upstream: None,
        }],
        home: None,
    })
    .unwrap();
    checkouts.asking = Some(receive);
    assert!(checkouts.poll(vec![folder.clone()], now));
    assert!(
        checkouts.asking.is_none(),
        "fresh answers are not asked again"
    );
    assert!(checkouts.get(&folder).is_none(), "not a checkout");
    checkouts.poll(vec![folder.clone()], now + REFRESH);
    assert!(checkouts.asking.is_some(), "stale answers are");
}

#[test]
fn a_folder_no_longer_listed_is_forgotten() {
    let mut checkouts = Checkouts::default();
    let identity = Identity {
        branch: Some("main".into()),
        key: "/src/app/.git".into(),
        label: "app".into(),
        linked: false,
        root: "/src/app".into(),
    };
    checkouts.seed("/src/app", Some(identity));
    assert_eq!(checkouts.get("/src/app").unwrap().label, "app");
    assert!(checkouts.poll(Vec::new(), Instant::now()));
    assert!(checkouts.get("/src/app").is_none());
}

#[test]
fn home_answers_are_cached_per_host_and_survive_a_failed_lookup() {
    fn receive(checkouts: &mut Checkouts, home: Option<&str>) -> bool {
        let (send, receiver) = mpsc::sync_channel(1);
        send.send(Answers {
            recovered: Default::default(),
            folders: Vec::new(),
            home: home.map(str::to_owned),
        })
        .unwrap();
        checkouts.asking = Some(receiver);
        checkouts.poll(Vec::new(), Instant::now())
    }
    let mut local = Checkouts::default();
    let mut remote = Checkouts::default();
    assert!(receive(&mut local, Some("/Users/alice")));
    assert!(receive(&mut remote, Some("/home/alice")));
    assert_eq!(local.home(), Some("/Users/alice"));
    assert_eq!(remote.home(), Some("/home/alice"));
    assert!(!receive(&mut remote, None));
    assert_eq!(remote.home(), Some("/home/alice"));
    assert!(!receive(&mut remote, Some("/home/alice")));
}

#[test]
fn one_answer_keeps_home_identity_and_upstream_counts_together() {
    let mut checkouts = Checkouts::default();
    let folder = "/work/repo/src".to_owned();
    let now = Instant::now();
    checkouts.asked = Some(now);
    for counts in [Some((3, 2)), None] {
        let (send, receive) = mpsc::sync_channel(1);
        send.send(Answers {
            recovered: Default::default(),
            home: Some("/home/alice".into()),
            folders: vec![Answer {
                cwd: folder.clone(),
                upstream: counts,
                identity: Lookup::Ready(Some(Identity {
                    branch: Some("feature".into()),
                    key: "/work/repo/.git".into(),
                    label: "repo".into(),
                    linked: false,
                    root: "/work/repo".into(),
                })),
            }],
        })
        .unwrap();
        checkouts.asking = Some(receive);
        assert!(checkouts.poll(vec![folder.clone()], now));
        assert_eq!(checkouts.home(), Some("/home/alice"));
        assert_eq!(checkouts.get(&folder).unwrap().root, "/work/repo");
        assert_eq!(checkouts.upstream(&folder), counts);
    }
}

#[test]
fn failures_keep_checkout_names_but_confirmed_plain_folders_clear_them() {
    let now = Instant::now();
    let cwd = "/work/repo/src";
    for linked in [false, true] {
        let mut checkouts = Checkouts::default();
        checkouts.seed(
            cwd,
            Some(Identity {
                branch: Some("feature".into()),
                key: "/work/repo/.git".into(),
                label: "repo".into(),
                linked,
                root: "/work/repo".into(),
            }),
        );
        for (identity, remains) in [(Lookup::Unavailable, true), (Lookup::Ready(None), false)] {
            let (send, receive) = mpsc::sync_channel(1);
            send.send(Answers {
                recovered: Default::default(),
                home: None,
                folders: vec![Answer {
                    cwd: cwd.into(),
                    identity,
                    upstream: None,
                }],
            })
            .unwrap();
            checkouts.asking = Some(receive);
            checkouts.poll(vec![cwd.into()], now);
            if remains {
                let retained = checkouts.get(cwd).unwrap();
                assert_eq!(retained.root, "/work/repo");
                assert_eq!(retained.linked, linked);
            } else {
                assert!(checkouts.get(cwd).is_none());
            }
            assert!(
                checkouts.asking.is_none(),
                "failures retain the normal retry interval"
            );
        }
    }
}

fn create_git_worktree_fixture(dir: &std::path::Path) -> Vec<String> {
    let repo = dir.join("repo");
    std::fs::create_dir(&repo).unwrap();
    let run_git = |cwd: &std::path::Path, args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(cwd)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let wt1 = dir.join("wt-1");
    let wt2 = dir.join("wt-2");
    run_git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/one",
            wt1.to_str().unwrap(),
        ],
    );
    run_git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/two",
            wt2.to_str().unwrap(),
        ],
    );
    [repo, wt1, wt2]
        .into_iter()
        .map(|p| p.to_str().unwrap().to_owned())
        .collect()
}

fn finish_poll(checkouts: &mut Checkouts, folders: &[String], now: Instant) {
    let asking = checkouts.asking.take().unwrap();
    let answers = asking.recv_timeout(Duration::from_secs(10)).unwrap();
    let (send, recv) = mpsc::sync_channel(1);
    send.send(answers).unwrap();
    checkouts.asking = Some(recv);
    if let Some(saving) = checkouts.saving.take() {
        let outcome = saving.recv_timeout(Duration::from_secs(10)).ok();
        if let Some(outcome) = outcome {
            let (save_send, save_recv) = mpsc::sync_channel(1);
            save_send.send(outcome).unwrap();
            checkouts.saving = Some(save_recv);
        }
    }
    checkouts.poll(folders.to_vec(), now);
}

#[test]
fn cached_checkouts_seed_identities_before_first_poll_and_persist_updates() {
    let dir = tempfile::tempdir().unwrap();
    let folders = create_git_worktree_fixture(dir.path());
    let cache_path = crate::cache::path_in(dir.path());

    let mut cold = Checkouts::from_cached(
        &CachedCheckouts::load_from(cache_path.clone()),
        &sheprd_client::ConnectTarget::Local,
    );
    assert!(cold.get(&folders[1]).is_none(), "cold cache starts empty");
    let now = Instant::now();
    cold.poll(folders.clone(), now);
    finish_poll(&mut cold, &folders, now);

    // Next start loads every worktree's identity immediately from SQLite before polling.
    let warm = Checkouts::from_cached(
        &CachedCheckouts::load_from(cache_path),
        &sheprd_client::ConnectTarget::Local,
    );
    assert_eq!(
        warm.get(&folders[0]).unwrap().branch.as_deref(),
        Some("main")
    );
    assert!(!warm.get(&folders[0]).unwrap().linked);
    assert_eq!(
        warm.get(&folders[1]).unwrap().branch.as_deref(),
        Some("feat/one")
    );
    assert!(warm.get(&folders[1]).unwrap().linked);
    assert_eq!(
        warm.get(&folders[2]).unwrap().branch.as_deref(),
        Some("feat/two")
    );
    assert!(warm.get(&folders[2]).unwrap().linked);
    assert!(
        warm.asked.is_none(),
        "warm cache still refreshes in background"
    );
}

#[test]
fn failed_cache_save_is_retried_on_next_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let folders = create_git_worktree_fixture(dir.path());
    let cache_path = crate::cache::path_in(dir.path());
    // Create the private cache directory, then block the database file with a directory so
    // SQLite open_at fails on the first refresh across all platforms.
    drop(crate::cache::Cache::open_at(&cache_path).unwrap());
    let _ = std::fs::remove_file(&cache_path);
    std::fs::create_dir(&cache_path).unwrap();

    let mut checkouts = Checkouts::from_cached(
        &CachedCheckouts::load_from(cache_path.clone()),
        &sheprd_client::ConnectTarget::Local,
    );
    let now = Instant::now();
    checkouts.poll(folders.clone(), now);
    finish_poll(&mut checkouts, &folders, now);
    assert_eq!(
        checkouts.get(&folders[1]).unwrap().branch.as_deref(),
        Some("feat/one"),
        "live answers still reach the UI when cache write fails"
    );
    assert!(
        checkouts.persisted.is_empty(),
        "failed writes must not be marked persisted"
    );

    // Clear the blocker and trigger the next refresh; unchanged live answers are retried and saved.
    std::fs::remove_dir(&cache_path).unwrap();
    let later = now + REFRESH;
    checkouts.poll(folders.clone(), later);
    finish_poll(&mut checkouts, &folders, later);
    assert_eq!(checkouts.persisted.len(), 3);

    let reloaded = Checkouts::from_cached(
        &CachedCheckouts::load_from(cache_path),
        &sheprd_client::ConnectTarget::Local,
    );
    assert_eq!(
        reloaded.get(&folders[1]).unwrap().branch.as_deref(),
        Some("feat/one")
    );
}

#[test]
fn live_answers_arrive_before_blocked_cache_write() {
    let dir = tempfile::tempdir().unwrap();
    let folders = create_git_worktree_fixture(dir.path());
    let cache_path = crate::cache::path_in(dir.path());
    // Initialize the cache database and hold an exclusive write transaction on it.
    let blocker = crate::cache::Cache::open_at(&cache_path).unwrap();
    blocker.lock_exclusive_for_test().unwrap();

    let mut checkouts = Checkouts::from_cached(
        &CachedCheckouts::load_from(cache_path.clone()),
        &sheprd_client::ConnectTarget::Local,
    );
    let now = Instant::now();
    checkouts.poll(folders.clone(), now);
    let asking = checkouts.asking.take().unwrap();
    // Answers must arrive without waiting on SQLite's 5-second busy timeout.
    let answers = asking.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(answers.folders.len(), 3);

    // Release the lock so the background save finishes cleanly.
    blocker.unlock_for_test().unwrap();
    drop(blocker);
    if let Some(saving) = checkouts.saving.take() {
        let outcome = saving.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(outcome.saved_at.is_some());
    }
}

#[test]
fn unchanged_checkout_renews_after_refresh_age_passes() {
    let dir = tempfile::tempdir().unwrap();
    let folders = create_git_worktree_fixture(dir.path());
    let cache_path = crate::cache::path_in(dir.path());

    let mut checkouts = Checkouts::from_cached(
        &CachedCheckouts::load_from(cache_path.clone()),
        &sheprd_client::ConnectTarget::Local,
    );
    let now = Instant::now();
    checkouts.poll(folders.clone(), now);
    finish_poll(&mut checkouts, &folders, now);

    // Simulate a long-running session where an unchanged checkout ages past CHECKOUT_REFRESH_AGE.
    let stale_time = chrono::Utc::now() - chrono::Duration::days(10);
    checkouts.persisted.get_mut(&folders[0]).unwrap().saved_at = stale_time;

    let later = now + REFRESH;
    checkouts.poll(folders.clone(), later);
    finish_poll(&mut checkouts, &folders, later);

    let renewed = checkouts.persisted.get(&folders[0]).unwrap().saved_at;
    assert!(
        renewed > stale_time,
        "unchanged kept checkout should renew saved_at once it ages past CHECKOUT_REFRESH_AGE"
    );
}

#[test]
fn closed_worktrees_are_pruned_from_checkout_cache() {
    let dir = tempfile::tempdir().unwrap();
    let folders = create_git_worktree_fixture(dir.path());
    let cache_path = crate::cache::path_in(dir.path());

    let mut checkouts = Checkouts::from_cached(
        &CachedCheckouts::load_from(cache_path.clone()),
        &sheprd_client::ConnectTarget::Local,
    );
    let now = Instant::now();
    checkouts.poll(folders.clone(), now);
    finish_poll(&mut checkouts, &folders, now);

    // Close the two linked worktrees and keep only the main checkout.
    let kept = vec![folders[0].clone()];
    let later = now + REFRESH;
    checkouts.poll(kept.clone(), later);
    finish_poll(&mut checkouts, &kept, later);

    let reloaded = Checkouts::from_cached(
        &CachedCheckouts::load_from(cache_path),
        &sheprd_client::ConnectTarget::Local,
    );
    assert!(reloaded.get(&folders[0]).is_some());
    assert!(
        reloaded.get(&folders[1]).is_none(),
        "closed worktree should be pruned from cache.sqlite3"
    );
    assert!(
        reloaded.get(&folders[2]).is_none(),
        "closed worktree should be pruned from cache.sqlite3"
    );
}
