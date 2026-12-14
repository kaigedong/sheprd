use super::*;
use crate::push::triggers::{EXCERPT_CHARS, excerpt, sentences, tag};
use sheprd_chat_protocol::{
    Change, Cost, Entry, EntryId, EntryKind, NoticeLevel, Permission, PermissionId, Question,
    QuestionOption, Status, Transcript, TurnEnd, TurnSummary, Usage,
};

const CHAT: Chat<'static> = Chat {
    agent: "Claude",
    pane: "w1-p3",
    title: "remote plan",
    workspace: "herdr-gpui",
};

fn permission(id: u64, title: &str) -> Permission {
    Permission {
        guest: None,
        call_id: None,
        id: PermissionId(id),
        options: Vec::new(),
        question: None,
        title: title.to_owned(),
    }
}

fn push(kind: EntryKind) -> Change {
    Change::Push {
        entry: Entry {
            id: EntryId(10),
            kind,
        },
    }
}

fn transcript_with_answer(text: &str) -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    transcript.entries.push(Entry {
        id: EntryId(1),
        kind: EntryKind::Agent {
            text: text.to_owned(),
        },
    });
    transcript.entries.push(Entry {
        id: EntryId(2),
        kind: EntryKind::Thought {
            text: "thinking".to_owned(),
        },
    });
    transcript.usage = Some(Usage {
        cost: Some(Cost {
            currency: "USD".to_owned(),
            micros: 420_000,
        }),
        size: 200_000,
        used: 1_000,
    });
    transcript
}

fn turn(end: TurnEnd) -> Change {
    push(EntryKind::Turn(TurnSummary {
        patch: None,
        ended_ms: None,
        duration_ms: 12_000,
        end,
        tokens: None,
    }))
}

#[test]
fn a_permission_is_an_urgent_question() {
    let before = Transcript::new("Claude");
    let mut asked = permission(1, "Run rm -rf target");
    asked.question = Some(Question {
        file_token: None,
        header: Some("Cleanup".to_owned()),
        multiple: false,
        options: vec![QuestionOption {
            description: Some("Remove build outputs".to_owned()),
            label: "Clean".to_owned(),
        }],
        text: "Run rm -rf target".to_owned(),
    });
    let change = Change::PermissionAsked {
        permission: asked.clone(),
    };
    let generic = decide(&CHAT, &before, &change, Privacy::Generic).unwrap();
    assert_eq!(generic.kind, Kind::Question);
    assert_eq!(generic.urgency, Urgency::High);
    assert!(!generic.clear);
    assert_eq!(generic.title, "herdr-gpui");
    assert_eq!(generic.body, "Needs an answer");
    assert!(generic.subtitle.is_empty());
    assert_eq!(generic.tag, "chat-w1-p3");
    let generic_permission = generic.permission.as_ref().unwrap();
    assert_eq!(generic_permission.title, "");
    assert_eq!(generic_permission.question, None);

    let excerpt = decide(&CHAT, &before, &change, Privacy::Excerpt).unwrap();
    assert_eq!(excerpt.title, "Run rm -rf target");
    assert_eq!(excerpt.body, "herdr-gpui · Needs an answer");
    assert_eq!(excerpt.permission, Some(asked));
}

#[test]
fn approvals_show_the_request_and_omit_the_generated_workspace() {
    let chat = Chat {
        workspace: "green-forest-f65b",
        ..CHAT
    };
    let before = Transcript::new("Claude");
    let change = Change::PermissionAsked {
        permission: permission(7, "Publish version 2.4?"),
    };
    let alert = decide(&chat, &before, &change, Privacy::Excerpt).unwrap();
    assert_eq!(alert.title, "Publish version 2.4?");
    assert_eq!(alert.body, "Needs approval");
    assert!(alert.subtitle.is_empty());
    let private = decide(&chat, &before, &change, Privacy::Generic).unwrap();
    assert_eq!(private.title, "Needs approval");
    assert!(private.body.is_empty() && private.subtitle.is_empty());
}

#[test]
fn auto_accepted_permissions_stay_quiet() {
    let mut before = Transcript::new("Claude");
    before.auto_accept = true;
    let change = Change::PermissionAsked {
        permission: permission(1, "Edit"),
    };
    assert_eq!(decide(&CHAT, &before, &change, Privacy::Generic), None);
}

#[test]
fn resolving_the_last_permission_clears_the_notification() {
    let mut before = Transcript::new("Claude");
    before.permissions = vec![permission(1, "a"), permission(2, "b")];
    let resolve = |id| Change::PermissionResolved {
        id: PermissionId(id),
    };
    assert_eq!(decide(&CHAT, &before, &resolve(1), Privacy::Generic), None);

    before.permissions.remove(0);
    let clear = decide(&CHAT, &before, &resolve(2), Privacy::Generic).unwrap();
    assert!(clear.clear);
    assert_eq!(clear.tag, tag(CHAT.pane));
    assert!(clear.title.is_empty() && clear.body.is_empty());
    // An unknown id is nothing to clear.
    assert_eq!(decide(&CHAT, &before, &resolve(9), Privacy::Generic), None);
}

#[test]
fn a_finished_turn_reports_its_summary() {
    let before = transcript_with_answer("All   tests\npass.");
    let generic = decide(&CHAT, &before, &turn(TurnEnd::Done), Privacy::Generic).unwrap();
    assert_eq!(generic.kind, Kind::TurnEnded);
    assert_eq!(generic.urgency, Urgency::Normal);
    assert_eq!(generic.title, "herdr-gpui");
    assert_eq!(generic.body, "Done");
    assert!(generic.subtitle.is_empty());
    assert!(!generic.body.contains("tests"));

    let excerpt = decide(&CHAT, &before, &turn(TurnEnd::Done), Privacy::Excerpt).unwrap();
    assert_eq!(excerpt.title, "All tests pass.");
    assert_eq!(excerpt.body, "herdr-gpui · Done");
}

#[test]
fn a_cancelled_turn_stays_quiet() {
    let before = transcript_with_answer("partial");
    assert_eq!(
        decide(&CHAT, &before, &turn(TurnEnd::Cancelled), Privacy::Generic),
        None
    );
    assert!(decide(&CHAT, &before, &turn(TurnEnd::Failed), Privacy::Generic).is_some());
}

#[test]
fn an_error_notice_is_an_error() {
    let before = Transcript::new("Claude");
    let change = push(EntryKind::Notice {
        answers: Vec::new(),
        details: None,
        level: NoticeLevel::Error,
        text: "Rate limited by the API".to_owned(),
    });
    let generic = decide(&CHAT, &before, &change, Privacy::Generic).unwrap();
    assert_eq!(generic.kind, Kind::Error);
    assert_eq!(generic.body, "Failed");
    assert!(!generic.body.contains("Rate"));
    let excerpt = decide(&CHAT, &before, &change, Privacy::Excerpt).unwrap();
    assert_eq!(excerpt.title, "Rate limited by the API");

    let warning = push(EntryKind::Notice {
        answers: Vec::new(),
        details: None,
        level: NoticeLevel::Warning,
        text: "slow".to_owned(),
    });
    assert_eq!(decide(&CHAT, &before, &warning, Privacy::Generic), None);
}

#[test]
fn failing_or_quitting_while_asking_is_an_error() {
    let mut before = Transcript::new("Claude");
    before.status = Status::Working;
    let failed = Change::Status {
        status: Status::Failed {
            message: "crashed".to_owned(),
            restarts: false,
        },
    };
    let exited = Change::Status {
        status: Status::Exited {
            message: "bye".to_owned(),
            restarts: false,
        },
    };
    assert_eq!(
        decide(&CHAT, &before, &failed, Privacy::Generic).map(|n| n.kind),
        Some(Kind::Error)
    );
    assert_eq!(decide(&CHAT, &before, &exited, Privacy::Generic), None);

    before.permissions.push(permission(1, "Edit"));
    let stopped = decide(&CHAT, &before, &exited, Privacy::Generic).unwrap();
    assert_eq!(stopped.body, "Stopped while asking");
}

#[test]
fn ordinary_changes_stay_quiet() {
    let before = transcript_with_answer("Hello");
    let quiet = [
        Change::Append {
            id: EntryId(1),
            text: " world".to_owned(),
        },
        push(EntryKind::Agent {
            text: "More".to_owned(),
        }),
        Change::Status {
            status: Status::Working,
        },
        Change::Status {
            status: Status::Idle,
        },
        Change::Clients { count: 2 },
        Change::Turn { turn: None },
    ];
    for change in quiet {
        assert_eq!(
            decide(&CHAT, &before, &change, Privacy::Excerpt),
            None,
            "{change:?}"
        );
    }
}

#[test]
fn excerpts_are_one_short_line() {
    assert_eq!(excerpt("  a\n\nb\tc  "), "a b c");
    let long = "word ".repeat(100);
    let cut = excerpt(&long);
    assert!(cut.chars().count() <= EXCERPT_CHARS);
    assert!(cut.ends_with("word\u{2026}"), "{cut}");
    let exact = "x".repeat(EXCERPT_CHARS);
    assert_eq!(excerpt(&exact), exact);
}

/// The phone matches a Live Activity's answer to the question by this cut
/// (`ActivityAnswer.excerpt`), which `SealedAlertTests.swift` pins to the
/// same literal.
#[test]
fn a_question_is_cut_where_the_phone_cuts_it() {
    let long = ["Run cargo test --workspace"; 10].join(" ");
    assert_eq!(
        excerpt(&long),
        "Run cargo test --workspace Run cargo test --workspace Run cargo test --workspace Run cargo test --workspace Run cargo t\u{2026}"
    );
}

#[test]
fn messages_link_to_the_chat() {
    let before = Transcript::new("Claude");
    let chat = Chat {
        pane: "a b/c",
        ..CHAT
    };
    let change = Change::PermissionAsked {
        permission: permission(1, "Edit"),
    };
    let message = decide(&chat, &before, &change, Privacy::Generic)
        .unwrap()
        .message(3);
    assert_eq!(message.url, "/chat/a%20b%2Fc");
    assert_eq!(message.badge, 3);
    let json = serde_json::to_value(&message).unwrap();
    assert_eq!(json["kind"], "question");
    assert_eq!(json["clear"], false);
    assert_eq!(json["tag"], "chat-a b/c");
    for key in ["title", "body"] {
        assert!(json[key].is_string(), "{key}");
    }
}

#[test]
fn a_bare_done_uses_the_task_and_the_web_message_has_the_same_status() {
    let before = transcript_with_answer("Done.");
    let ended = decide(&CHAT, &before, &turn(TurnEnd::Done), Privacy::Excerpt).unwrap();
    assert_eq!(ended.message(0).title, "remote plan");
    assert_eq!(ended.message(0).body, "herdr-gpui · Done");
}

#[test]
fn a_reply_leads_with_the_sentence_set_larger() {
    let before = transcript_with_answer(
        "I checked the branch. :big[All 214 tests pass] on main. Next: docs.",
    );
    let ended = decide(&CHAT, &before, &turn(TurnEnd::Done), Privacy::Excerpt).unwrap();
    assert_eq!(ended.title, "All 214 tests pass on main.");
}

#[test]
fn generated_names_and_elapsed_time_stay_out_of_every_turn_status() {
    let chat = Chat {
        workspace: "worktree-green-forest-f65b",
        ..CHAT
    };
    let before = transcript_with_answer("**Build signing key missing**. More details.");
    for (end, status) in [
        (TurnEnd::Failed, "Failed"),
        (TurnEnd::Refused, "Refused"),
        (TurnEnd::Limit, "Limit reached"),
        (TurnEnd::Other, "Stopped"),
    ] {
        let alert = decide(&chat, &before, &turn(end), Privacy::Excerpt).unwrap();
        assert_eq!(alert.title, "Build signing key missing.");
        assert_eq!(alert.body, status);
        assert!(alert.subtitle.is_empty());
        let private = decide(&chat, &before, &turn(end), Privacy::Generic).unwrap();
        assert_eq!(private.title, status);
        assert!(private.body.is_empty() && private.subtitle.is_empty());
    }
}

#[test]
fn agent_text_is_cut_at_a_sentence_end() {
    let first = "The worktree is clean and every commit is already on main now.";
    let text = format!(
        "{first} Nothing else needs to be done, so I stopped here without making any change."
    );
    assert_eq!(sentences(&text), first);
    // Too little fits before the first sentence ends: cut at a word.
    let long = format!("{} end. more", "word ".repeat(30));
    let cut = sentences(&long);
    assert!(cut.ends_with("word\u{2026}"), "{cut}");
}

#[test]
fn a_suggested_shortcut_becomes_its_text_or_goes() {
    use crate::control::shortcuts::{TextShortcut, TextShortcuts};
    let shortcut = |id: &str, text: String| TextShortcut {
        id: id.into(),
        title: "Title".into(),
        text,
        uses: 0,
        pinned: false,
    };
    let shortcuts = TextShortcuts::new(
        [
            shortcut("ship", "  Commit and open a PR\n".into()),
            shortcut("long", "x".repeat(500)),
        ],
        1,
    );
    let alert = Notification {
        next: vec![
            "shortcut:ship".into(),
            "Run it".into(),
            "shortcut:long".into(),
            "shortcut:gone".into(),
        ],
        ..Notification::outcome(&CHAT, Kind::TurnEnded, "Tests passed", "Done")
    }
    .with_shortcuts(&shortcuts);
    assert_eq!(alert.next, ["Commit and open a PR", "Run it"]);
}

#[test]
fn inbox_defer_skips_routine_finish_but_not_questions() {
    let mut before = transcript_with_answer("done");
    before.inbox = Some(sheprd_chat_protocol::inbox::State {
        until_ms: Some(500),
        ..Default::default()
    });
    assert!(decide(&CHAT, &before, &turn(TurnEnd::Done), Privacy::Generic).is_none());
    let question = Change::PermissionAsked {
        permission: permission(4, "Allow?"),
    };
    assert!(decide(&CHAT, &before, &question, Privacy::Generic).is_some());
}
