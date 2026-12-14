use super::*;
use crate::push::directives::{next_steps, without_directives, without_next_steps, wizzes};

/// The main suggestion `text` offers.
fn next_step(text: &str) -> Option<String> {
    next_steps(text).into_iter().next()
}
use sheprd_chat_protocol::next_step::MAX_NEXT_CHARS;
use sheprd_chat_protocol::{Change, Entry, EntryId, EntryKind, Transcript, TurnEnd, TurnSummary};

#[test]
fn a_wizz_line_asks_for_attention() {
    assert!(wizzes("I need you\n::wizz"));
    assert!(wizzes("  ::wizz  \nCome look"));
    assert!(!wizzes("::confetti\nDone"));
    assert!(!wizzes("say ::wizz in a sentence"));
    assert!(!wizzes(":::wizz\nnot a bubble\n:::"));
}

#[test]
fn a_wizz_in_code_or_indented_as_code_is_not_one() {
    assert!(!wizzes("```\n::wizz\n```"));
    assert!(!wizzes("~~~md\n::wizz\n~~~"));
    assert!(!wizzes("    ::wizz"));
    assert!(wizzes("```\ncode\n```\n::wizz"));
    // A longer fence holds a shorter one, as a Markdown example does.
    assert!(!wizzes("````md\n```\n::wizz\n```\n````"));
    assert!(!wizzes("```\n~~~\n::wizz\n```"));
    assert!(!wizzes("```\n``` not a close\n::wizz\n```"));
    assert!(wizzes("````\nx\n`````\n::wizz"));
}

#[test]
fn directives_leave_the_text_a_notification_shows() {
    assert_eq!(
        without_directives(":::slam\nFound it\n:::\n::confetti\n::wizz"),
        "Found it"
    );
    // In code, and in prose, they stay as written.
    assert_eq!(without_directives("```\n::wizz\n```"), "```\n::wizz\n```");
    assert_eq!(without_directives("a ::wizz b"), "a ::wizz b");
    assert_eq!(
        without_directives(":::urgent Tap your YubiKey\nWaiting on git push\n:::\n::cue yubikey"),
        "Tap your YubiKey\nWaiting on git push"
    );
    assert!(wizzes(":::urgent Tap your YubiKey\nBlocked\n:::"));
    assert!(wizzes(
        ":::secret Provide STRIPE_TEST_KEY\nkey: STRIPE_TEST_KEY\n:::"
    ));
    assert!(!wizzes(":::modal Review diff\nReady\n:::"));
}

#[test]
fn a_bubble_written_on_one_line_leaves_only_its_text() {
    assert_eq!(
        without_directives(":::slam loud Rotate the key. :::\nAfter"),
        "Rotate the key.\nAfter"
    );
    assert_eq!(
        without_directives(":::gentle\nSoft note. :::\nAfter"),
        "Soft note.\nAfter"
    );
    // A code fence opened beside the name holds its own `:::`, and the
    // bubble's end after it is still left out.
    assert_eq!(
        without_directives(":::slam ```text\n:::\n```\n:::\nAfter"),
        "```text\n:::\n```\nAfter"
    );
    // Inline code beside the name is no fence: what follows still counts.
    assert_eq!(
        without_directives(":::slam ```git status``` is clean\n:::\nAfter"),
        "```git status``` is clean\nAfter"
    );
    assert!(wizzes(":::slam ```git status```\n:::\n::wizz"));
    assert!(wizzes("```inline``` code\n::wizz"));
    // A name no reader knows stays as written, as the chat shows it.
    assert_eq!(without_directives("::sparkles\nHi"), "::sparkles\nHi");
}

const CHAT: Chat<'static> = Chat {
    agent: "Claude",
    pane: "w1-p3",
    title: "plan",
    workspace: "herdr-gpui",
};

fn ended(answer: &str, privacy: Privacy) -> Notification {
    ended_after(
        vec![EntryKind::Agent {
            text: answer.to_owned(),
        }],
        privacy,
    )
}

/// The push for a turn ending after `entries`.
fn ended_after(entries: Vec<EntryKind>, privacy: Privacy) -> Notification {
    let mut before = Transcript::new("Claude");
    before.entries = entries
        .into_iter()
        .zip(1..)
        .map(|(kind, id)| Entry {
            id: EntryId(id),
            kind,
        })
        .collect();
    let turn = Change::Push {
        entry: Entry {
            id: EntryId(100),
            kind: EntryKind::Turn(TurnSummary {
                patch: None,
                ended_ms: None,
                duration_ms: 1_000,
                end: TurnEnd::Done,
                tokens: None,
            }),
        },
    };
    decide(&CHAT, &before, &turn, privacy).unwrap()
}

#[test]
fn an_earlier_turns_wizz_does_not_nudge_again() {
    let later = ended_after(
        vec![
            EntryKind::Agent {
                text: "Need you\n::wizz".to_owned(),
            },
            EntryKind::User {
                guest: None,
                text: "on it".to_owned(),
                files: 0,
                note: None,
            },
        ],
        Privacy::Excerpt,
    );
    assert!(!later.wizz);
    assert_eq!(later.title, "plan", "never reuse an earlier reply");
    assert_eq!(later.urgency, Urgency::Normal);
}

#[test]
fn a_turn_ending_in_a_wizz_is_urgent_whatever_the_privacy() {
    for privacy in [Privacy::Excerpt, Privacy::Generic] {
        let wizz = ended("Come look at this\n::wizz", privacy);
        assert!(wizz.wizz);
        assert_eq!(wizz.kind, Kind::TurnEnded);
        assert_eq!(wizz.urgency, Urgency::High);
    }
    let plain = ended("All done", Privacy::Excerpt);
    assert!(!plain.wizz);
    assert_eq!(plain.urgency, Urgency::Normal);
}

#[test]
fn a_finished_turns_excerpt_leaves_out_its_directives() {
    let wizz = ended(":::slam\nCome look\n:::\n::wizz", Privacy::Excerpt);
    assert_eq!(wizz.title, "Come look");
    let sized = ended(":big[All clean.] On `main`\n::confetti", Privacy::Excerpt);
    assert_eq!(sized.title, "All clean.");
}

#[test]
fn a_wizz_is_never_held_back_by_the_throttle() {
    let mut throttle = Throttle::default();
    let plain = ended("one", Privacy::Excerpt);
    assert!(throttle.offer(plain.clone(), 0).is_some());
    assert!(throttle.offer(plain, 1_000).is_none());
    assert!(
        throttle
            .offer(ended("now\n::wizz", Privacy::Excerpt), 2_000)
            .is_some()
    );
}

#[test]
fn a_next_line_suggests_the_persons_next_message() {
    assert_eq!(
        next_step("Done.\n::next Commit and open a PR").as_deref(),
        Some("Commit and open a PR")
    );
    assert_eq!(next_step("   ::next\t Run it  ").as_deref(), Some("Run it"));
    // Up to three, in the order written; one with no text suggests nothing.
    assert_eq!(
        next_steps("::next First\nText\n::next Second\n::next\n::next First"),
        ["First", "Second"]
    );
    assert_eq!(
        next_steps("::next A\n::next B\n::next C\n::next D"),
        ["A", "B", "C"]
    );
    assert_eq!(next_step("::next"), None);
    assert_eq!(next_step("::next   "), None);
    assert_eq!(next_step("::nextCommit"), None);
    assert_eq!(next_step("say ::next Commit in prose"), None);
    // In code, or indented as code, it is not one.
    assert_eq!(next_step("```\n::next Commit\n```"), None);
    assert_eq!(next_step("    ::next Commit"), None);
    assert_eq!(next_step("\t::next Commit"), None);
    // Inside an interaction block it still counts.
    assert_eq!(
        next_step(":::bubble\nHi\n::next Ship it\n:::").as_deref(),
        Some("Ship it")
    );
}

#[test]
fn a_next_step_longer_than_the_limit_is_dropped_not_cut() {
    let fits = "é".repeat(MAX_NEXT_CHARS);
    assert_eq!(next_step(&format!("::next {fits}")), Some(fits.clone()));
    let long = "é".repeat(MAX_NEXT_CHARS + 1);
    assert_eq!(next_step(&format!("::next {long}")), None);
    assert_eq!(without_directives(&format!("Done\n::next {long}")), "Done");
}

#[test]
fn a_next_line_never_reaches_a_notifications_text() {
    assert_eq!(
        without_directives("All done.\n::next Commit and open a PR\n::next"),
        "All done."
    );
    assert_eq!(
        without_directives("```\n::next Commit\n```"),
        "```\n::next Commit\n```"
    );
    let ended = ended("All done.\n::next Commit and open a PR", Privacy::Excerpt);
    assert!(!ended.title.contains("Commit"));
    assert!(!ended.body.contains("Commit"), "{}", ended.body);
    assert!(!ended.message(0).body.contains("Commit"));
}

#[test]
fn a_finished_turn_carries_its_own_next_step_under_excerpt_privacy() {
    let ended_with = |privacy| ended("All done.\n::next Commit and open a PR", privacy);
    assert_eq!(ended_with(Privacy::Excerpt).next, ["Commit and open a PR"]);
    assert!(ended_with(Privacy::Generic).next.is_empty());
    assert!(ended("All done.", Privacy::Excerpt).next.is_empty());
    let three = ended(
        "Done.\n::next Commit\n::next Run it\n::next Port it",
        Privacy::Excerpt,
    );
    assert_eq!(three.next, ["Commit", "Run it", "Port it"]);
    // An earlier turn's suggestion was already offered.
    let later = ended_after(
        vec![
            EntryKind::Agent {
                text: "Done\n::next Commit".to_owned(),
            },
            EntryKind::User {
                guest: None,
                text: "commit".to_owned(),
                files: 0,
                note: None,
            },
        ],
        Privacy::Excerpt,
    );
    assert!(later.next.is_empty());
}

#[test]
fn a_client_showing_text_as_written_loses_only_next_lines() {
    assert_eq!(
        without_next_steps("Done.\n::next Commit\n::wizz\n::next"),
        "Done.\n::wizz"
    );
    assert_eq!(
        without_next_steps("```\n::next Commit\n```"),
        "```\n::next Commit\n```"
    );
}

#[test]
fn an_action_button_reads_as_its_label_or_link() {
    let reply = "Ready.\n::button[Install with OTA](https://x.test/ota)\n```\n::button[Code](https://x.test)\n```";
    assert_eq!(
        without_directives(reply),
        "Ready.\nInstall with OTA\n```\n::button[Code](https://x.test)\n```"
    );
    assert_eq!(
        without_next_steps(reply),
        "Ready.\n[Install with OTA](https://x.test/ota)\n```\n::button[Code](https://x.test)\n```"
    );
}

#[test]
fn the_web_app_draws_rows_of_openable_buttons() {
    use crate::push::directives::{Segment, segments};
    use sheprd_chat_protocol::action_button::ActionButton;
    let reply = "Ready.\n::button[A](https://a.test)\n\n::button[B](https://b.test)\n::button[C](sheprd://chat/p)\n::next Ship it\nAfter.\n```\n::button[D](https://d.test)\n```";
    let got = segments(reply, |url| url.starts_with("https://"));
    assert_eq!(
        got,
        vec![
            Segment::Markdown("Ready.".to_owned()),
            Segment::Buttons(vec![
                ActionButton {
                    label: "A",
                    url: "https://a.test",
                    expires: None,
                },
                ActionButton {
                    label: "B",
                    url: "https://b.test",
                    expires: None,
                },
            ]),
            Segment::Markdown(
                "[C](sheprd://chat/p)\nAfter.\n```\n::button[D](https://d.test)\n```".to_owned()
            ),
        ]
    );
    let many: String = (0..10)
        .map(|i| format!("::button[{i}](https://x.test/{i})\n"))
        .collect();
    let got = segments(&many, |_| true);
    assert!(matches!(&got[0], Segment::Buttons(row) if row.len() == 8));
    assert_eq!(
        got[1],
        Segment::Markdown("[8](https://x.test/8)\n[9](https://x.test/9)".to_owned())
    );
}
