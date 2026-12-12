#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{
    ACTIVE_CAP, Query, Range, WORK_GAP,
    counts::{self, Counts},
    prompt,
};
use crate::{Host, Root, Store, index, redact::Redactor};
use sheprd_client::herdr::AgentKind;
use std::{fs, path::Path};

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
/// 2026-11-17T12:00:00Z.
const NOW: i64 = 1_794_916_800_000;

#[test]
fn machine_messages_are_no_prompts() {
    for text in [
        "<task-notification>\n<task-id>b1</task-id>",
        "<command-name>/model</command-name>",
        "<local-command-stdout>Set model</local-command-stdout>",
        "This session is being continued from a previous conversation that ran out",
        "Review this change for security vulnerabilities.",
        "   ",
    ] {
        assert_eq!(prompt([text]), None, "{text}");
    }
    let typed = prompt(["Fix the slow UI, please"]).unwrap();
    assert_eq!(typed.words, 5);
    assert_eq!(typed.device, None);
}

#[test]
fn joined_blocks_count_only_what_the_person_wrote() {
    // Codex and Pi index one text: note, quoted context, the prompt, a file.
    let joined = "<sheprd device=\"desktop\" sum=\"a\">note</sheprd>\n\
        [Context from Sheprd, not a request] You are taking over.\n\
        <<<quote b1\n> lots of quoted words here\nquote b1>>>\n\
        ship it now\n<file path=\"/tmp/a.png\">\nmany file words here\n</file>\n\
        <system-reminder>ignore these words</system-reminder> thanks";
    let found = prompt([joined]).unwrap();
    assert_eq!(found.words, 4);
    assert_eq!(found.device, Some("desktop"));
    assert!(found.image);
    // Context with nothing typed after it is no prompt.
    assert_eq!(
        prompt(["[Context from Sheprd, not a request] Quoted."]),
        None
    );
    // A file the index cut off ends the count.
    assert_eq!(
        prompt(["fix this <file path=\"x.rs\">fn main"])
            .unwrap()
            .words,
        2
    );
}

#[test]
fn a_message_from_sheprd_counts_once_with_its_device() {
    let blocks = [
        "<sheprd device=\"phone_app\" paths=\"elsewhere\" sum=\"ab\">\nNote for the agent.\n</sheprd>",
        "[Context from Sheprd, not a request] You are taking over",
        "Commit and push",
        "<file path=\"/tmp/herdr-chat/shot.PNG\">…</file>",
    ];
    let found = prompt(blocks).unwrap();
    assert_eq!(found.device, Some("phone_app"));
    assert!(found.from_phone());
    assert_eq!(found.words, 3);
    assert!(found.image);
    // A note whose prompt was cut off by the index's bound still counts.
    let cut = prompt(["<sheprd device=\"desktop\" sum=\"x\">long note"]).unwrap();
    assert_eq!((cut.device, cut.words), (Some("desktop"), 0));
    assert!(prompt(["Look [Image #1]"]).unwrap().image);
    // Only `device` names the device, not an attribute ending in it.
    let other = prompt(["<sheprd xdevice=\"a\" device=\"b\">x</sheprd> hi"]).unwrap();
    assert_eq!(other.device, Some("b"));
}

fn host() -> Host {
    Host {
        id: Host::id_of("box"),
        label: "box".into(),
        os: "linux".into(),
        user: "me@box".into(),
    }
}

fn time(at: i64) -> String {
    chrono::DateTime::from_timestamp_millis(at)
        .unwrap()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

fn user(cwd: &str, at: i64, content: &str) -> String {
    format!(
        r#"{{"type":"user","sessionId":"s","cwd":"{cwd}","timestamp":"{}","message":{{"role":"user","content":{content}}}}}"#,
        time(at)
    )
}

fn reply(at: i64) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"m{at}","model":"claude-opus-5-5","role":"assistant","content":[{{"type":"text","text":"ok"}}]}}}}"#,
        time(at)
    )
}

fn session(dir: &Path, name: &str, lines: &[String]) {
    fs::write(dir.join(name), lines.join("\n") + "\n").unwrap();
}

fn indexed(dir: &Path) -> Store {
    let mut store = Store::in_memory().unwrap();
    let roots = [Root {
        agent: AgentKind::Claude,
        dir: dir.to_owned(),
    }];
    index(&mut store, &host(), &roots, &Redactor::new(None), NOW).unwrap();
    store
}

#[test]
fn history_already_indexed_fills_the_summary() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = "/home/me/.herdr/worktrees/app/feature-x";
    let today = NOW - 2 * 60 * MINUTE;
    let yesterday = today - DAY;
    session(
        dir.path(),
        "s.jsonl",
        &[
            // Yesterday: one prompt, then four minutes of work.
            user(cwd, yesterday, r#""Add a test""#),
            reply(yesterday + 2 * MINUTE),
            reply(yesterday + 4 * MINUTE),
            // Today, from the phone, split into blocks like Sheprd sends it.
            user(
                cwd,
                today,
                r#"[{"type":"text","text":"<sheprd device=\"phone_app\" sum=\"a\">note</sheprd>"},{"type":"text","text":"Ship it now"}]"#,
            ),
            reply(today + MINUTE),
            // A pause longer than WORK_GAP is not work.
            reply(today + MINUTE + WORK_GAP + MINUTE),
            // Fifteen minutes after the last prompt: the person's time stops
            // at ACTIVE_CAP, and the wait for this prompt is not the
            // agent's work.
            user(
                cwd,
                today + MINUTE + WORK_GAP + 4 * MINUTE,
                r#""and the docs""#,
            ),
            reply(today + MINUTE + WORK_GAP + 5 * MINUTE),
            user(
                cwd,
                today + MINUTE + WORK_GAP + 6 * MINUTE,
                r#""<task-notification>done""#,
            ),
        ],
    );
    let store = indexed(dir.path());
    let summary = store
        .habits(&Query::ending(Range::Week, NOW, 0, None))
        .unwrap();
    let totals = &summary.totals;
    assert_eq!(totals.prompts, 3);
    assert_eq!(totals.phone_prompts, 1);
    assert_eq!(totals.words, 3 + 3 + 3);
    assert_eq!(totals.sessions, 1);
    assert_eq!(totals.active_days, 2);
    assert_eq!(totals.worktrees, 1);
    assert_eq!(totals.active_ms, 3 * ACTIVE_CAP);
    assert_eq!(totals.agent_ms, 4 * MINUTE + MINUTE + MINUTE);
    assert_eq!(summary.history_since, Some(yesterday));
    assert_eq!(summary.days.len(), 7);
    assert_eq!(summary.days[6].prompts, 2);
    assert_eq!(summary.days[5].prompts, 1);
    assert_eq!(summary.hours[10], 3);
    assert_eq!(summary.streak.current, 2);
    assert_eq!(summary.streak.longest, 2);
    assert_eq!(summary.devices[0].label, "other");
    assert_eq!(summary.agents[0].label, "claude");
    assert_eq!(summary.models[0].label, "claude-opus-5-5");
    assert_eq!(summary.projects[0].label, "app");
    assert!(totals.leverage().is_some());
    // A month later the same history is the previous span's.
    let later = store
        .habits(&Query::ending(Range::Week, NOW + 7 * DAY, 0, None))
        .unwrap();
    assert_eq!(later.totals.prompts, 0);
    assert_eq!(later.previous.prompts, 3);
    assert_eq!(later.streak.current, 0);
}

#[test]
fn a_summary_names_its_machine_and_lists_every_machine() {
    let dir = tempfile::tempdir().unwrap();
    let today = NOW - 2 * 60 * MINUTE;
    session(
        dir.path(),
        "s.jsonl",
        &[
            user("/w/app", today, r#""one""#),
            user("/w/app", today + MINUTE, r#""two""#),
        ],
    );
    let store = indexed(dir.path());
    let id = host().id;
    let all = store
        .habits(&Query::ending(Range::Week, NOW, 0, None))
        .unwrap();
    assert_eq!(all.host, None);
    let listed = vec![super::Machine {
        id: id.clone(),
        label: "box".into(),
        prompts: 2,
        previous_prompts: 0,
    }];
    assert_eq!(all.hosts, listed);
    let mine = store
        .habits(&Query::ending(Range::Week, NOW, 0, Some(id.clone())))
        .unwrap();
    assert_eq!(mine.host.as_deref(), Some(id.as_str()));
    assert_eq!(mine.totals.prompts, 2);
    // Another machine's read has none of this one's prompts, yet still
    // lists every machine of the span.
    let other = store
        .habits(&Query::ending(
            Range::Week,
            NOW,
            0,
            Some("elsewhere".into()),
        ))
        .unwrap();
    assert_eq!(other.host.as_deref(), Some("elsewhere"));
    assert_eq!(other.totals.prompts, 0);
    assert_eq!(other.hosts, listed);
    // A week on, the machine has prompts only in the span before, and is
    // still listed, so the phones count its previous prompts once.
    let later = store
        .habits(&Query::ending(
            Range::Week,
            NOW + 7 * DAY,
            0,
            Some("elsewhere".into()),
        ))
        .unwrap();
    assert_eq!(
        later.hosts,
        vec![super::Machine {
            id: id.clone(),
            label: "box".into(),
            prompts: 0,
            previous_prompts: 2,
        }]
    );
}

#[test]
fn a_posted_summary_defaults_and_is_bounded() {
    use super::{MAX_DAYS, MAX_LABEL, MAX_POSTED, Share, Summary};
    // An older computer's summary, or a phone's, may leave anything out.
    let summary: Summary = serde_json::from_str(r#"{"totals":{"prompts":3}}"#).unwrap();
    assert_eq!(summary.totals.prompts, 3);
    assert_eq!((summary.host, summary.hosts.len()), (None, 0));
    let mut long = Summary {
        hours: vec![1; 30],
        agents: vec![
            Share {
                label: "é".repeat(MAX_LABEL + 10),
                count: 1,
            };
            MAX_POSTED + 5
        ],
        ..Summary::default()
    }
    .bounded()
    .unwrap();
    assert_eq!(long.hours.len(), 24);
    assert_eq!(long.agents.len(), MAX_POSTED);
    assert_eq!(long.agents.remove(0).label.chars().count(), MAX_LABEL);
    let short = Summary::default().bounded().unwrap();
    assert_eq!(short.hours, vec![0; 24]);
    let too_many = Summary {
        days: vec![super::Day::default(); MAX_DAYS + 1],
        ..Summary::default()
    };
    assert!(too_many.bounded().is_err());
}

#[test]
fn sessions_in_a_worktree_subdirectory_count_for_the_worktree() {
    use super::worktree;
    let root = "/home/me/.herdr/worktrees/app/feature-x";
    assert_eq!(worktree(root), Some(root));
    assert_eq!(worktree(&format!("{root}/crates/core")), Some(root));
    assert_eq!(worktree(&format!("{root}/")), Some(root));
    assert_eq!(
        worktree("C:\\w\\worktrees\\app\\x\\src"),
        Some("C:\\w\\worktrees\\app\\x")
    );
    assert_eq!(worktree("/home/me/.herdr/worktrees/app"), None);
    assert_eq!(worktree("/home/me/code/app"), None);
}

#[test]
fn days_start_at_local_midnight() {
    let query = Query::ending(Range::Week, NOW, 2 * 60 * MINUTE, None);
    assert_eq!((query.since + query.offset).rem_euclid(DAY), 0);
    assert_eq!(query.date(NOW), "2026-11-17");
    assert_eq!(query.date(NOW + 10 * 60 * MINUTE), "2026-11-18");
    assert_eq!(query.previous().since, query.since - 7 * DAY);
}

#[test]
fn counts_add_up_and_stay_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("habits").join(counts::FILE);
    let mut delta = counts::Day {
        clicks: 3,
        keys: 10,
        shortcuts: 2,
        pointer: counts::POINTS_PER_METER,
        ..counts::Day::default()
    };
    delta.commands.insert("NewWorktree".into(), 1);
    Counts::add(&path, "2026-11-16", &delta).unwrap();
    Counts::add(&path, "2026-11-17", &delta).unwrap();
    Counts::add(&path, "2026-11-17", &delta).unwrap();
    Counts::add(&path, "2026-11-17", &counts::Day::default()).unwrap();
    let saved = Counts::load(&path).unwrap();
    let totals = saved.totals("2026-11-17", "2026-11-17");
    assert_eq!((totals.clicks, totals.keys, totals.shortcuts), (6, 20, 4));
    assert!((totals.pointer_meters - 2.0).abs() < 1e-9);
    assert_eq!(totals.commands[0].count, 2);
    assert_eq!(totals.since.as_deref(), Some("2026-11-16"));
    assert_eq!(saved.totals("2026-11-01", "2026-11-30").clicks, 9);

    let mut many = counts::Day::default();
    for index in 0..counts::MAX_COMMANDS + 5 {
        many.commands.insert(format!("c{index}"), 1);
    }
    let mut day = counts::Day::default();
    day.add(&many);
    assert_eq!(day.commands.len(), counts::MAX_COMMANDS);
}

#[test]
fn a_damaged_counts_file_is_set_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("habits").join(counts::FILE);
    Counts::add(
        &path,
        "2026-11-16",
        &counts::Day {
            keys: 1,
            ..counts::Day::default()
        },
    )
    .unwrap();
    fs::write(&path, b"{not json").unwrap();
    let delta = counts::Day {
        clicks: 1,
        ..counts::Day::default()
    };
    Counts::add(&path, "2026-11-17", &delta).unwrap();
    assert!(path.with_extension("json.bad").exists());
    assert_eq!(Counts::load(&path).unwrap().days.len(), 1);
}

#[test]
fn the_post_and_persona_hold_only_totals() {
    use super::{Summary, share};
    let mut summary = Summary::empty(&Query::ending(Range::Month, NOW, 0, None));
    assert_eq!(share::persona(&summary), "Just getting started");
    summary.totals.prompts = 2876;
    summary.totals.active_ms = 164 * 3_600_000;
    summary.totals.agent_ms = 387 * 3_600_000;
    summary.streak.current = 30;
    summary.hours[23] = 10;
    summary.hours[14] = 10;
    summary.projects = vec![super::Share {
        label: "secret-project".into(),
        count: 1,
    }];
    assert_eq!(share::persona(&summary), "Night Owl");
    let text = share::text(&summary);
    assert_eq!(
        text,
        "My last 30 days with Sheprd: 2,876 prompts, 2.4× leverage (387 agent hours to my 164), a 30-day streak. https://sheprd.org"
    );
    let intent = share::intent(&summary);
    assert!(intent.starts_with("https://x.com/intent/post?text=My%20last%2030%20days"));
    assert!(intent.contains("%C3%97"));
    summary.totals.agent_ms = 900 * 3_600_000;
    assert_eq!(share::persona(&summary), "The Conductor");
    #[cfg(feature = "card")]
    {
        use super::card::{Design, svg};
        let classic = svg(&summary, Design::Classic);
        assert!(classic.contains("5.5×"));
        assert!(classic.contains("THE CONDUCTOR"));
        for design in Design::ALL {
            let svg = svg(&summary, design);
            assert!(!svg.contains("secret-project"), "{design:?}");
            assert!(svg.contains("sheprd.org"), "{design:?}");
            let (width, height) = design.size();
            assert!(svg.contains(&format!("width=\"{width}\" height=\"{height}\"")));
            assert_eq!(Design::parse(design.as_str()), Some(design));
        }
    }
}

#[test]
fn the_daily_average_counts_only_days_since_history_began() {
    let query = Query::ending(Range::Month, NOW, 0, None);
    let mut summary = super::Summary::empty(&query);
    summary.totals.active_ms = 20 * 60 * MINUTE;
    summary.totals.agent_ms = 50 * 60 * MINUTE;
    // No history: nothing to average.
    assert_eq!(super::Daily::of(&summary), super::Daily::default());
    // History began ten days before the span ended, midway through a day.
    summary.history_since = Some(summary.days[20].at + 5 * 60 * MINUTE);
    let daily = super::Daily::of(&summary);
    assert_eq!(daily.days, 10);
    assert_eq!(daily.active_ms, 2 * 60 * MINUTE);
    assert_eq!(daily.agent_ms, 5 * 60 * MINUTE);
    // Older history counts the whole span.
    summary.history_since = Some(query.since - 40 * DAY);
    assert_eq!(super::Daily::of(&summary).days, 30);
    summary.daily = super::Daily::of(&summary);
    summary.totals.prompts = 12;
    assert_eq!(
        super::share::text(&summary),
        "My last 30 days with Sheprd: 12 prompts, 2.5× leverage (50 agent hours to my 20), 40 min a day. https://sheprd.org"
    );
    assert_eq!(super::share::per_day(90 * MINUTE), "1.5 h");
    assert_eq!(super::share::per_day(59 * MINUTE), "59 min");
}
