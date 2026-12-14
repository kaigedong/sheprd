use crate::pull_request::tests::*;
use crate::pull_request::{ReviewDecision, Tone, View};

#[test]
fn a_pull_request_is_found_by_its_address_whichever_checkout_asked() {
    let mut cache = Cache::default();
    let input = Input {
        checkout: None,
        repo_key: Some("/repo/.git".into()),
        branch: "feature".into(),
    };
    assert!(
        cache
            .by_url("https://github.com/example/project/pull/8")
            .is_none()
    );
    cache.seed(input, fixture().unwrap(), Instant::now());
    let found = cache.by_url("https://github.com/Example/Project/pull/8");
    assert_eq!(found.map(|pr| pr.number), Some(8));
    assert!(
        cache
            .by_url("https://github.com/example/project/pull/9")
            .is_none()
    );
}

#[test]
fn two_checkout_inputs_for_the_same_pr_read_one_stored_status() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let by_dir = Input {
        checkout: Some("/worktrees/feature".into()),
        repo_key: None,
        branch: "feature".into(),
    };
    let by_key = Input {
        checkout: None,
        repo_key: Some("/repo/.git".into()),
        branch: "feature".into(),
    };
    let mut stale = fixture().unwrap();
    stale.state = State::Open;
    stale.merge_state_status = MergeState::Dirty;
    assert_eq!(stale.tone(), Tone::Attention);

    let mut fresh = fixture().unwrap();
    fresh.state = State::Open;
    fresh.merge_state_status = MergeState::Clean;
    fresh.review_decision = ReviewDecision::Approved;
    fresh.status_check_rollup = Some(Vec::new());
    assert_eq!(fresh.tone(), Tone::Ready);

    cache.seed(by_dir.clone(), stale, now);
    cache.seed(by_key.clone(), fresh, now + Duration::from_secs(30));

    let view = View::default();
    assert_eq!(
        cache.store.borrow().pull_requests.len(),
        1,
        "PR status is stored once for the view and branch"
    );
    assert_eq!(
        cache.peek_input(&view, &by_dir).map(|pr| pr.tone()),
        Some(Tone::Ready),
        "updating via repo_key updates the directory-keyed entry too"
    );
    assert_eq!(
        cache.peek_input(&view, &by_key).map(|pr| pr.tone()),
        Some(Tone::Ready)
    );
    assert_eq!(
        cache
            .by_url("https://github.com/example/project/pull/8")
            .map(|pr| pr.tone()),
        Some(Tone::Ready)
    );

    // Dropping one checkout entry keeps the shared PR while the other stays,
    // and dropping both prunes the stored PR record cleanly.
    cache.retain(|input| input == &by_key);
    assert_eq!(cache.store.borrow().pull_requests.len(), 1);
    assert_eq!(
        cache.peek_input(&view, &by_key).map(|pr| pr.tone()),
        Some(Tone::Ready)
    );
    cache.retain(|_| false);
    assert!(cache.store.borrow().pull_requests.is_empty());
}

#[test]
fn by_url_returns_the_freshest_status_across_views() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let input = Input {
        checkout: None,
        repo_key: Some("/repo/.git".into()),
        branch: "feature".into(),
    };

    let mut older = fixture().unwrap();
    older.merge_state_status = MergeState::Dirty;
    assert_eq!(older.tone(), Tone::Attention);
    cache.scope(
        (0, 1, "local".into()),
        Arc::new("token".into()),
        "user",
        Origin::Local,
    );
    cache.seed(input.clone(), older, now);

    let mut newer = fixture().unwrap();
    newer.merge_state_status = MergeState::Clean;
    newer.review_decision = ReviewDecision::Approved;
    newer.status_check_rollup = Some(Vec::new());
    assert_eq!(newer.tone(), Tone::Ready);
    cache.scope(
        (1, 1, "ssh".into()),
        Arc::new("token".into()),
        "user",
        Origin::Ssh("box".into()),
    );
    cache.seed(input, newer, now + Duration::from_secs(60));

    assert_eq!(
        cache
            .by_url("https://github.com/example/project/pull/8")
            .map(|pr| pr.tone()),
        Some(Tone::Ready)
    );
}

#[test]
fn a_dropped_pull_request_still_answers_by_address_until_a_new_answer_or_sign_out() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let input = Input {
        checkout: None,
        repo_key: Some("/repo/.git".into()),
        branch: "feature".into(),
    };
    let url = "https://github.com/example/project/pull/8";
    let mut first = fixture().unwrap();
    first.title = "first".into();
    cache.seed(input.clone(), first, now);

    assert!(cache.has_live(url));
    // Evicted, as a full cache does: the rail keeps the last answer.
    cache.retain(|_| false);
    assert!(!cache.has_live(url), "only remembered now");
    assert!(cache.store.borrow().pull_requests.is_empty());
    assert_eq!(
        cache.by_url(url).map(|pr| pr.title.clone()),
        Some("first".into())
    );
    assert!(
        cache.peek_input(&View::default(), &input).is_none(),
        "checkout rows do not read what no lookup holds"
    );

    // A new answer replaces it.
    let mut second = fixture().unwrap();
    second.title = "second".into();
    cache.seed(input, second, now + Duration::from_secs(1));
    assert!(cache.store.borrow().recent.is_empty());
    assert_eq!(
        cache.by_url(url).map(|pr| pr.title.clone()),
        Some("second".into())
    );

    // Signing out forgets both.
    cache.retain(|_| false);
    assert!(cache.by_url(url).is_some());
    cache.clear();
    assert!(cache.by_url(url).is_none());
}

#[test]
fn dropped_pull_requests_are_bounded() {
    let mut store = crate::pull_request::store::Store::default();
    let now = Instant::now();
    for number in 0..40u64 {
        let mut pr = fixture().unwrap();
        pr.url = format!("https://github.com/example/project/pull/{number}");
        let input = Input {
            checkout: None,
            repo_key: Some("/repo/.git".into()),
            branch: format!("b{number}"),
        };
        store.record(
            &View::default(),
            input,
            Some(Some(pr)),
            None,
            (now + Duration::from_secs(number), now),
        );
        store.entries.clear();
        store.prune_pull_requests();
    }
    assert_eq!(store.recent.len(), 32);
    assert!(
        store
            .by_url("https://github.com/example/project/pull/39")
            .is_some()
    );
    assert!(
        store
            .by_url("https://github.com/example/project/pull/0")
            .is_none()
    );
}

#[test]
fn confirmed_merge_survives_stale_reads_and_branch_reuse() {
    let mut cache = Cache::default();
    let now = Instant::now();
    let input = Input {
        checkout: None,
        repo_key: Some("/repo/.git".into()),
        branch: "feature".into(),
    };
    let mut pr = fixture().unwrap();
    pr.state = State::Open;
    let url = pr.url.clone();
    cache.seed(input.clone(), pr.clone(), now);
    cache.mark_merged(&url.to_ascii_lowercase());
    assert!(cache.store.borrow().confirmed_merged(&url));
    assert_eq!(cache.by_url(&url).unwrap().tone(), Tone::Merged);
    cache.seed(input.clone(), pr.clone(), now);
    assert_eq!(cache.by_url(&url).unwrap().state, State::Merged);
    pr.number = 9;
    pr.url = "https://github.com/example/project/pull/9".into();
    cache.seed(input.clone(), pr, now);
    assert_eq!(
        cache.peek_input(&View::default(), &input).unwrap().state,
        State::Open
    );
}
