use crate::reviews::threads::{
    Author, MAX_THREAD_PAGES, PageInfo, Thread, Threads, apply, collect_threads, reconcile,
};
use serde_json::json;
use sheprd_review::{
    ChatInsights, Finding, FindingKind, FindingStatus, PullRequestTarget, Severity,
};

fn target() -> PullRequestTarget {
    PullRequestTarget::from_url("https://github.com/o/r/pull/1391", None)
        .unwrap_or_else(|error| panic!("invalid pull request fixture: {error}"))
}

fn pair(path: &str, title: &str, start: u32, end: u32) -> (Finding, Thread) {
    let row = Finding {
        id: format!("provider-{start}"),
        title: title.into(),
        body: String::new(),
        severity: Severity::P2,
        kind: FindingKind::Review,
        status: FindingStatus::Open,
        file_path: Some(path.into()),
        line_start: Some(start),
        line_end: Some(end),
        repository: Some("o/r".into()),
        pr_number: Some(1391),
        url: None,
        suggested_code: None,
        rule: None,
        created_at: None,
    };
    let thread = serde_json::from_value(json!({
        "path":path, "originalStartLine":start,"originalLine":end,
        "line":null,"startLine":null,"isResolved":true,
        "comments":{"nodes":[{
            "author":{"__typename":"Bot","login":"greptile-apps"},
            "url":format!("https://github.com/o/r/pull/1391#discussion_r{start}"),
            "body":format!("<a href=\"\"><img alt=\"P2\"></a> **{title}**\n\nDetails")
        }]}
    }))
    .unwrap_or_else(|error| panic!("invalid GitHub thread fixture: {error}"));
    (row, thread)
}

#[test]
fn original_ranges_resolve_once_and_reopened_threads_return_to_fix_all() {
    let (mut rows, mut threads): (Vec<_>, Vec<_>) = [
        pair("server/sheprd.rs", "Larger attachments fail", 499, 502),
        pair(
            "Relay/RelayProxy.swift",
            "Networking breaks the iOS requirement",
            12,
            16,
        ),
        pair(
            "relay-smoke/host.rs",
            "Helper messages lack checked fields",
            102,
            107,
        ),
        pair(
            "server/sheprd.rs",
            "Relay failures lose their cause",
            298,
            304,
        ),
        pair(
            "settings/main.luau",
            "Pairing errors blame the helper",
            366,
            368,
        ),
    ]
    .into_iter()
    .unzip();
    threads[0].start_line = Some(499);
    threads[0].line = Some(610);
    threads[1].start_line = Some(12);
    threads[1].line = Some(16);
    let mut alias = rows[0].clone();
    alias.id = "499".into();
    alias.line_start = None;
    rows.push(alias);
    apply(&mut rows, &target(), &threads);
    let mut insights = ChatInsights::default();
    insights.set_findings(rows.clone());
    assert_eq!(insights.total_open(), 0);
    assert_eq!(insights.resolved_findings.len(), 5);
    threads[2].is_resolved = false;
    apply(&mut rows, &target(), &threads);
    insights.set_findings(rows);
    assert_eq!(insights.total_open(), 1);
    assert_eq!(insights.review_findings[0].line_start, Some(102));
    assert_eq!(insights.resolved_findings.len(), 4);
}

#[test]
fn ambiguous_threads_security_and_unrelated_reports_are_untouched() {
    let (row, thread) = pair("a", "Title", 1, 2);
    let mut rows = vec![row.clone(); 5];
    rows[0].kind = FindingKind::Security;
    rows[1].pr_number = Some(1);
    rows[2].title = "Other".into();
    rows[3].line_start = Some(3);
    rows[4].url = Some("https://github.com/o/r/pull/1391#discussion_r9".into());
    apply(&mut rows, &target(), std::slice::from_ref(&thread));
    assert!(rows.iter().all(|r| r.status == FindingStatus::Open));
    let (_, mut other) = pair("a", "Title", 1, 2);
    other.is_resolved = false;
    rows.push(row);
    apply(&mut rows, &target(), &[thread, other]);
    assert_eq!(rows.len(), 6);
    assert!(rows.iter().all(|r| r.status == FindingStatus::Open));
    let mut insights = ChatInsights::default();
    insights.set_findings(rows);
    reconcile(&mut insights, &[target()], None);
    assert!(insights.incomplete);
    assert_eq!(insights.total_open(), 6);
}

fn page(nodes: Vec<Thread>, next: Option<&str>) -> Threads {
    Threads {
        nodes,
        page_info: PageInfo {
            has_next_page: next.is_some(),
            end_cursor: next.map(str::to_owned),
        },
    }
}

#[test]
fn trusted_bot_on_later_page_resolves_and_reopens_the_discussion() {
    for login in [
        "greptile",
        "Greptile[bot]",
        "greptile-apps",
        "greptile-apps[bot]",
    ] {
        let (mut finding, mut thread) = pair("file", "Title", 1, 2);
        finding.url = Some(thread.comments.nodes[0].url.clone());
        finding.line_start = None;
        thread.comments.nodes[0].author = Some(Author {
            kind: "Bot".into(),
            login: login.into(),
        });
        let mut pages = [page(Vec::new(), Some("cursor")), page(vec![thread], None)].into_iter();
        let mut cursors = Vec::new();
        let Some(mut threads) = collect_threads(|after| {
            cursors.push(after.map(str::to_owned));
            pages.next()
        }) else {
            panic!("expected complete thread pages");
        };
        assert_eq!(cursors, [None, Some("cursor".into())]);
        let mut rows = vec![finding];
        apply(&mut rows, &target(), &threads);
        assert_eq!(rows[0].status, FindingStatus::Addressed);
        threads[0].is_resolved = false;
        apply(&mut rows, &target(), &threads);
        assert_eq!(rows[0].status, FindingStatus::Open);
    }
}

#[test]
fn all_pages_participate_in_uniqueness_and_only_bot_logins_count() {
    let (finding, thread) = pair("file", "Title", 1, 2);
    let (_, mut second) = pair("file", "Title", 1, 2);
    second.comments.nodes[0].url.push('9');
    let mut first = vec![thread];
    for (kind, login) in [
        ("User", "greptile"),
        ("Bot", "not-greptile"),
        ("User", "greptile-apps"),
    ] {
        let (_, mut other) = pair("file", "Title", 1, 2);
        other.comments.nodes[0].author = Some(Author {
            kind: kind.into(),
            login: login.into(),
        });
        first.push(other);
    }
    let mut pages = [page(first, Some("more")), page(vec![second], None)].into_iter();
    let Some(threads) = collect_threads(|_| pages.next()) else {
        panic!("expected both pages");
    };
    assert_eq!(threads.len(), 2);
    let mut rows = vec![finding];
    apply(&mut rows, &target(), &threads);
    assert_eq!(rows[0].status, FindingStatus::Open);
}

#[test]
fn incomplete_or_nonprogressing_pages_never_return_partial_matches() {
    let (_, thread) = pair("file", "Title", 1, 2);
    let mut first = Some(page(vec![thread], Some("next")));
    assert!(collect_threads(|_| first.take()).is_none());
    let mut broken = page(Vec::new(), None);
    broken.page_info.has_next_page = true;
    let mut missing_cursor = Some(broken);
    assert!(collect_threads(|_| missing_cursor.take()).is_none());
    assert!(collect_threads(|_| Some(page(Vec::new(), Some("same")))).is_none());
    let mut count = 0;
    assert!(
        collect_threads(|_| {
            count += 1;
            Some(page(Vec::new(), Some(&count.to_string())))
        })
        .is_none()
    );
    assert_eq!(count, MAX_THREAD_PAGES);
}

#[test]
fn exact_discussion_wins_over_repeated_ranges_in_either_order() {
    let (mut finding, resolved) = pair("file", "Repeated", 1, 2);
    let (_, mut reopened) = pair("file", "Repeated", 1, 2);
    reopened.comments.nodes[0].url.push('9');
    reopened.is_resolved = false;
    let mut threads = [resolved, reopened];
    for _ in 0..2 {
        finding.id = "1".into();
        finding.status = FindingStatus::Open;
        let mut rows = vec![finding.clone()];
        apply(&mut rows, &target(), &threads);
        assert_eq!(rows[0].status, FindingStatus::Addressed);

        finding.id = "19".into();
        finding.status = FindingStatus::Addressed;
        let mut rows = vec![finding.clone()];
        apply(&mut rows, &target(), &threads);
        assert_eq!(rows[0].status, FindingStatus::Open);
        threads.reverse();
    }

    // A provider ID may be unrelated to GitHub's numeric ID.
    finding.url = Some(threads[0].comments.nodes[0].url.clone());
    finding.status = FindingStatus::Open;
    let mut rows = vec![finding];
    apply(&mut rows, &target(), &threads);
    assert_eq!(rows[0].status, FindingStatus::Addressed);
}
