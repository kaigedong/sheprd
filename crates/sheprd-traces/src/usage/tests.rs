#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{
    Speed, Tokens, Usage, project,
    summary::{Query, Range},
};
use crate::{Host, Root, Store, index, parse::Parser, redact::Redactor};
use sheprd_client::herdr::AgentKind;
use std::{fs, path::Path};

/// 2026-11-17T12:00:00Z, after every fixture record.
const NOW: i64 = 1_794_916_800_000;

fn host(name: &str) -> Host {
    Host {
        id: Host::id_of(name),
        label: name.into(),
        os: "linux".into(),
        user: format!("me@{name}"),
    }
}

fn read(agent: AgentKind, lines: &[&str]) -> Vec<Usage> {
    let mut parser = Parser::new();
    let (mut events, mut usage) = (Vec::new(), Vec::new());
    let mut offset = 0;
    for line in lines {
        parser.read(
            agent,
            offset,
            line,
            &Redactor::new(None),
            &mut events,
            &mut usage,
        );
        offset += line.len() as u64 + 1;
    }
    usage
}

fn claude(id: &str, model: &str, at: &str, usage: &str) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{at}","message":{{"id":"{id}","model":"{model}","role":"assistant","content":[],"usage":{usage}}}}}"#
    )
}

fn claude_root(dir: &Path) -> Root {
    Root {
        agent: AgentKind::Claude,
        dir: dir.to_owned(),
    }
}

/// One Claude session file under `dir` with a fast and a standard reply.
fn claude_session(dir: &Path) {
    let lines = [
        r#"{"type":"user","sessionId":"s1","cwd":"/home/me/.herdr/worktrees/app/feature-x","timestamp":"2026-11-17T10:00:00.000Z","message":{"role":"user","content":"Go"}}"#.to_owned(),
        claude("m1", "claude-opus-5-5", "2026-11-17T10:00:05.000Z", r#"{"input_tokens":10,"cache_creation_input_tokens":300,"cache_creation":{"ephemeral_5m_input_tokens":100,"ephemeral_1h_input_tokens":200},"cache_read_input_tokens":1000,"output_tokens":50,"output_tokens_details":{"thinking_tokens":20},"speed":"fast"}"#),
        claude("m1", "claude-opus-5-5", "2026-11-17T10:00:06.000Z", r#"{"input_tokens":10,"cache_creation_input_tokens":300,"cache_read_input_tokens":1000,"output_tokens":50}"#),
        claude("m2", "claude-opus-5-5", "2026-11-17T11:00:00.000Z", r#"{"input_tokens":5,"cache_creation_input_tokens":0,"cache_read_input_tokens":2000,"output_tokens":10}"#),
    ];
    fs::write(dir.join("s1.jsonl"), lines.join("\n") + "\n").unwrap();
}

#[test]
fn projects_name_worktrees_by_their_repository() {
    assert_eq!(
        project("/home/me/.herdr/worktrees/herdr-gpui/worktree-a"),
        "herdr-gpui"
    );
    assert_eq!(project("/home/me/code/app"), "app");
    assert_eq!(project("C:\\code\\app\\"), "app");
    assert_eq!(project(""), "");
}

#[test]
fn claude_counts_a_message_once_with_its_cache_split_and_speed() {
    let lines = [
        claude("m1", "claude-opus-5-5", "2026-11-17T10:00:05.000Z", r#"{"input_tokens":10,"cache_creation_input_tokens":300,"cache_creation":{"ephemeral_5m_input_tokens":100,"ephemeral_1h_input_tokens":200},"cache_read_input_tokens":1000,"output_tokens":50,"output_tokens_details":{"thinking_tokens":20},"speed":"fast"}"#),
        claude("m1", "claude-opus-5-5", "2026-11-17T10:00:06.000Z", r#"{"input_tokens":10,"cache_creation_input_tokens":300,"cache_read_input_tokens":1000,"output_tokens":50}"#),
        // A subagent's reply is still spent, and an old record without the
        // split writes to the 5-minute cache.
        r#"{"type":"assistant","isSidechain":true,"timestamp":"2026-11-17T10:00:07.000Z","message":{"id":"m2","model":"claude-haiku-5-5","content":[],"usage":{"input_tokens":1,"cache_creation_input_tokens":7,"output_tokens":2}}}"#.to_owned(),
    ];
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let usage = read(AgentKind::Claude, &lines);
    assert_eq!(usage.len(), 2, "{usage:?}");
    assert_eq!(usage[0].model, "claude-opus-5-5");
    assert_eq!(usage[0].speed, Speed::Fast);
    assert_eq!(
        usage[0].tokens,
        Tokens {
            input: 10,
            cache_write_5m: 100,
            cache_write_1h: 200,
            cache_read: 1000,
            output: 50,
            reasoning: 20,
        }
    );
    assert_eq!(
        (usage[1].model.as_str(), usage[1].tokens.cache_write_5m),
        ("claude-haiku-5-5", 7)
    );
    assert_ne!(usage[0].seq, usage[1].seq);
}

#[test]
fn codex_counts_the_change_in_its_cumulative_totals() {
    let count = |at: &str, input: i64, cached: i64, output: i64, reasoning: i64| {
        format!(
            r#"{{"timestamp":"{at}","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{input},"cached_input_tokens":{cached},"output_tokens":{output},"reasoning_output_tokens":{reasoning}}}}}}}}}"#
        )
    };
    let lines = [
        r#"{"timestamp":"2026-11-17T10:00:00.000Z","type":"turn_context","payload":{"model":"gpt-6-sol"}}"#.to_owned(),
        count("2026-11-17T10:00:01.000Z", 1000, 600, 100, 40),
        // Repeated totals used nothing new.
        count("2026-11-17T10:00:02.000Z", 1000, 600, 100, 40),
        count("2026-11-17T10:00:03.000Z", 1500, 1000, 130, 40),
    ];
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let usage = read(AgentKind::Codex, &lines);
    let tokens: Vec<(i64, i64, i64, i64)> = usage
        .iter()
        .map(|u| {
            (
                u.tokens.input,
                u.tokens.cache_read,
                u.tokens.output,
                u.tokens.reasoning,
            )
        })
        .collect();
    assert_eq!(tokens, [(400, 600, 100, 40), (100, 400, 30, 0)]);
    assert!(usage.iter().all(|u| u.model == "gpt-6-sol"));
}

#[test]
fn indexing_keeps_usage_and_a_rescan_adds_none() {
    let dir = tempfile::tempdir().unwrap();
    claude_session(dir.path());
    let mut store = Store::in_memory().unwrap();
    let roots = [claude_root(dir.path())];
    index(&mut store, &host("box"), &roots, &Redactor::new(None), NOW).unwrap();
    index(&mut store, &host("box"), &roots, &Redactor::new(None), NOW).unwrap();
    let query = Query::ending(Range::Day, NOW, 0, None);
    let summary = store.usage_summary(&query).unwrap();
    let totals = &summary.totals;
    assert_eq!(totals.tokens.input, 15);
    assert_eq!(totals.tokens.cache_read, 3000);
    assert_eq!(totals.processed, 15 + 300 + 3000 + 60);
    assert_eq!(totals.sessions, 1);
    assert!(totals.fast_cost > 0. && totals.fast_premium > 0.);
    assert_eq!(summary.projects[0].key, "app");
    assert_eq!(summary.hosts[0].label, "box");
    assert_eq!(summary.machines.len(), 1);
    assert_eq!(summary.sessions.len(), 1);
    assert_eq!(summary.series.len(), 24);
    // The replies land in the 10:00 and 11:00 hours; 12:00 is last.
    let used: Vec<usize> = summary
        .series
        .iter()
        .enumerate()
        .filter(|(_, point)| !point.agents.is_empty())
        .map(|(index, _)| index)
        .collect();
    assert_eq!(used, [21, 22]);
}

#[test]
fn files_indexed_before_usage_count_it_once() {
    let dir = tempfile::tempdir().unwrap();
    claude_session(dir.path());
    let mut store = Store::in_memory().unwrap();
    let roots = [claude_root(dir.path())];
    index(&mut store, &host("box"), &roots, &Redactor::new(None), NOW).unwrap();
    let query = Query::ending(Range::Week, NOW, 0, None);
    let before = store.usage_summary(&query).unwrap().totals;
    // As a store kept before schema 4 would be.
    store
        .connection
        .execute_batch("DELETE FROM usage; UPDATE file_cursors SET counted = 0;")
        .unwrap();
    assert_eq!(store.usage_summary(&query).unwrap().totals.processed, 0);
    let report = index(&mut store, &host("box"), &roots, &Redactor::new(None), NOW).unwrap();
    assert_eq!((report.changed, report.events), (1, 0));
    index(&mut store, &host("box"), &roots, &Redactor::new(None), NOW).unwrap();
    assert_eq!(store.usage_summary(&query).unwrap().totals, before);
}

#[test]
fn usage_replicates_to_peers_and_filters_by_machine() {
    let dir = tempfile::tempdir().unwrap();
    claude_session(dir.path());
    let (mut a, mut b) = (Store::in_memory().unwrap(), Store::in_memory().unwrap());
    index(
        &mut a,
        &host("a"),
        &[claude_root(dir.path())],
        &Redactor::new(None),
        NOW,
    )
    .unwrap();
    for _ in 0..100 {
        let request = a.sync_request("B").unwrap();
        let copy = crate::sync::decode(&crate::sync::encode(&request).unwrap()).unwrap();
        let response = b.sync_respond(copy).unwrap();
        if !a.sync_complete("B", &request, response, NOW).unwrap() {
            break;
        }
    }
    let query = Query::ending(Range::Month, NOW, 0, None);
    let (from_a, from_b) = (
        a.usage_summary(&query).unwrap(),
        b.usage_summary(&query).unwrap(),
    );
    assert!(from_a.totals.processed > 0);
    assert_eq!(from_b.totals, from_a.totals);
    let only_a = Query::ending(Range::Month, NOW, 0, Some(host("a").id));
    assert_eq!(b.usage_summary(&only_a).unwrap().totals, from_a.totals);
    let other = Query::ending(Range::Month, NOW, 0, Some(host("c").id));
    let filtered = b.usage_summary(&other).unwrap();
    assert_eq!(filtered.totals.processed, 0);
    assert_eq!(filtered.machines, from_a.machines);
}

#[test]
fn usage_counts_a_session_once_across_days_models_and_speeds_in_each_span() {
    let dir = tempfile::tempdir().unwrap();
    claude_session(dir.path());
    let mut store = Store::in_memory().unwrap();
    index(
        &mut store,
        &host("box"),
        &[claude_root(dir.path())],
        &Redactor::new(None),
        NOW,
    )
    .unwrap();
    let query = Query::ending(Range::Month, NOW, -8 * 3_600_000, None);
    let day = 86_400_000;
    let previous = query.previous();
    // Add a second model across local midnight in each span, plus two
    // out-of-range replies. Only the current span has the two original speeds.
    for (seq, at) in [
        previous.since,
        previous.since + day - 1,
        previous.since + day,
        previous.until + 1,
        query.since,
        query.since + day - 1,
        query.since + day,
        query.until + 1,
    ]
    .into_iter()
    .enumerate()
    {
        store
            .connection
            .execute(
                "INSERT INTO usage SELECT session_id, ?1, ?2, 'claude-haiku-5-5',
                 'standard', 100, 0, 0, 0, 0, 0 FROM sessions",
                rusqlite::params![seq as i64 + 100, at],
            )
            .unwrap();
    }
    let summary = store.usage_summary(&query).unwrap();
    assert_eq!(summary.previous.sessions, 1);
    assert_eq!(summary.previous.processed, 300);
    assert_eq!(summary.previous.active, 2);
    assert_eq!(summary.totals.sessions, 1);
    assert_eq!(summary.totals.active, 3);
    assert_eq!(summary.totals.processed, 3675);
    assert_eq!(summary.series[0].agents[0].tokens, 200);
    assert_eq!(summary.series[1].agents[0].tokens, 100);
    assert_eq!(summary.sessions.len(), 1);
    assert_eq!(summary.sessions[0].tokens, summary.totals.processed);
    assert!((summary.sessions[0].cost - summary.totals.cost.total()).abs() < 1e-9);
}

#[test]
fn the_credit_estimate_reads_only_this_computers_replies() {
    let dir = tempfile::tempdir().unwrap();
    claude_session(dir.path());
    let (mut a, mut b) = (Store::in_memory().unwrap(), Store::in_memory().unwrap());
    let roots = [claude_root(dir.path())];
    index(&mut a, &host("a"), &roots, &Redactor::new(None), NOW).unwrap();
    for _ in 0..100 {
        let request = a.sync_request("B").unwrap();
        let copy = crate::sync::decode(&crate::sync::encode(&request).unwrap()).unwrap();
        let response = b.sync_respond(copy).unwrap();
        if !a.sync_complete("B", &request, response, NOW).unwrap() {
            break;
        }
    }
    let replies = a.local_replies(0, 10).unwrap();
    assert_eq!(replies.len(), 2);
    assert!(replies[0].at < replies[1].at, "oldest first");
    assert!(replies.iter().all(|reply| reply.session == "s1"));
    assert_eq!(replies[0].speed, Speed::Fast);
    assert_eq!(replies[1].tokens.cache_read, 2000);
    assert_eq!(a.local_replies(0, 1).unwrap(), replies[1..], "the newest");
    assert!(
        b.local_replies(0, 10).unwrap().is_empty(),
        "a peer's replies"
    );

    let ledger = crate::credit::Ledger::in_memory(NOW).unwrap();
    let estimate = crate::credit::learn(&a, &ledger, NOW).unwrap();
    assert_eq!(estimate.provider("claude").unwrap().per_dollar, None);
    assert_eq!(estimate.session("s1").unwrap().replies, 2);
}

#[test]
fn days_start_at_the_viewers_midnight_and_the_previous_span_is_compared() {
    // 01:00 UTC is 02:00 for a viewer one hour east: the same local day.
    let now = 1_794_877_200_000; // 2026-11-17T01:00:00Z
    let hour = 3_600_000;
    let query = Query::ending(Range::Week, now, hour, None);
    assert_eq!((query.since + hour) % (24 * hour), 0);
    assert_eq!(query.bucket_of(now), query.since + 6 * 24 * hour);
    let previous = query.previous();
    assert_eq!(query.since - previous.since, 7 * 24 * hour);
    // Two hours into today compares with two hours into that day.
    assert_eq!(query.until - query.since, previous.until - previous.since);
    assert_eq!(previous.until, now - 7 * 24 * hour);
}

#[test]
fn the_costliest_session_leads_even_with_fewer_tokens() {
    let dir = tempfile::tempdir().unwrap();
    // Seventy sessions writing a lot with Haiku: many tokens, cheap.
    for index in 0..70 {
        let line = claude(
            &format!("cheap{index}"),
            "claude-haiku-5-5",
            "2026-11-17T10:00:00.000Z",
            r#"{"input_tokens":0,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":10000000}"#,
        );
        fs::write(dir.path().join(format!("cheap{index}.jsonl")), line + "\n").unwrap();
    }
    // One writing a little with Opus: fewer tokens, far costlier.
    let line = claude(
        "dear",
        "claude-opus-5-5",
        "2026-11-17T10:00:00.000Z",
        r#"{"input_tokens":0,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":1000000}"#,
    );
    fs::write(dir.path().join("dear.jsonl"), line + "\n").unwrap();
    let mut store = Store::in_memory().unwrap();
    index(
        &mut store,
        &host("box"),
        &[claude_root(dir.path())],
        &Redactor::new(None),
        NOW,
    )
    .unwrap();
    let summary = store
        .usage_summary(&Query::ending(Range::Week, NOW, 0, None))
        .unwrap();
    assert_eq!(summary.totals.sessions, 71);
    let first = &summary.sessions[0];
    assert_eq!((first.tokens, first.cost), (1_000_000, 20.));
}
