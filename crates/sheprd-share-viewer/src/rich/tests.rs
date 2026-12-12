use super::{Block, Button, Card, read};

fn markdown(text: &str) -> Block {
    Block::Markdown { text: text.into() }
}

#[test]
fn next_lines_are_offered_and_hidden() {
    let rich = read(
        "Tests pass.\n::next Commit and open a PR\n::next Run it again\n::next Commit and open a PR\n",
    );
    assert_eq!(rich.blocks, vec![markdown("Tests pass.\n")]);
    assert_eq!(rich.next, ["Commit and open a PR", "Run it again"]);
}

#[test]
fn buttons_make_one_row_across_blank_lines() {
    let rich = read(
        "Ready.\n::button[Install](https://a.example/ota)\n\n::button[Open the PR](https://github.com/o/r/pull/1)\nAfter.\n",
    );
    assert_eq!(
        rich.blocks,
        vec![
            markdown("Ready.\n"),
            Block::Buttons {
                buttons: vec![
                    Button {
                        label: "Install".into(),
                        url: "https://a.example/ota".into(),
                        expires: None
                    },
                    Button {
                        label: "Open the PR".into(),
                        url: "https://github.com/o/r/pull/1".into(),
                        expires: None
                    },
                ]
            },
            markdown("After.\n"),
        ]
    );
}

#[test]
fn past_eight_buttons_a_line_is_a_link() {
    let text: String = (0..9)
        .map(|n| format!("::button[B{n}](https://x.example/{n})\n"))
        .collect();
    let rich = read(&text);
    let Some(Block::Buttons { buttons }) = rich.blocks.first() else {
        panic!("{:?}", rich.blocks);
    };
    assert_eq!(buttons.len(), 8);
    assert_eq!(rich.blocks[1], markdown("[B8](https://x.example/8)\n"));
}

#[test]
fn bubbles_and_their_slips_play() {
    let rich =
        read(":::slam\nFound it.\n:::\n:::loud Rotate the key. :::\n:::ink\nSecret plan. :::\n");
    assert_eq!(
        rich.blocks,
        vec![
            Block::Bubble {
                effect: "slam",
                text: "Found it.\n".into()
            },
            Block::Bubble {
                effect: "loud",
                text: "Rotate the key.\n".into()
            },
            Block::Bubble {
                effect: "ink",
                text: "Secret plan.\n".into()
            },
        ]
    );
}

#[test]
fn a_streaming_bubble_reaches_the_end() {
    let rich = read("Before.\n:::gentle\nStill writing");
    assert_eq!(
        rich.blocks,
        vec![
            markdown("Before.\n"),
            Block::Bubble {
                effect: "gentle",
                text: "Still writing\n".into()
            }
        ]
    );
}

#[test]
fn interaction_blocks_keep_their_lines() {
    let rich = read(":::progress Building\npercent: 68\nstep: Linking\n::next Hidden\n:::\nDone.");
    assert_eq!(
        rich.blocks,
        vec![
            Block::Interaction(Card {
                kind: "progress",
                title: "Building".into(),
                percent: Some(68),
                step: "Linking".into(),
                ..Card::default()
            }),
            markdown("Done.\n"),
        ]
    );
    assert_eq!(rich.next, ["Hidden"]);
}

#[test]
fn screen_effects_and_cues_are_hidden() {
    let rich = read("All 214 tests pass.\n::confetti\n::fireworks\n::wizz\n::cue done\n");
    assert_eq!(rich.blocks, vec![markdown("All 214 tests pass.\n")]);
    assert_eq!(rich.screen, Some("confetti"));
    assert!(rich.wizz);
}

#[test]
fn directives_in_code_stay_as_written() {
    let text = "```markdown\n::next Not a suggestion\n::confetti\n:::slam\n```\n";
    let rich = read(text);
    assert_eq!(rich.blocks, vec![markdown(text)]);
    assert!(rich.next.is_empty() && rich.screen.is_none());
}

#[test]
fn inline_backticks_leave_later_directives_active() {
    let rich = read("```literal```\n::button[Open](https://x.example)\n::next Continue");
    assert_eq!(rich.blocks[0], markdown("```literal```\n"));
    assert!(matches!(rich.blocks[1], Block::Buttons { .. }));
    assert_eq!(rich.next, ["Continue"]);

    let fenced = "~~~with `backticks`\n::next Keep as code\n~~~\n";
    assert_eq!(read(fenced).blocks, vec![markdown(fenced)]);
}

#[test]
fn a_fence_inside_a_bubble_does_not_end_it() {
    let rich = read(":::gentle\n```\n:::\n```\nafter\n:::\n");
    assert_eq!(
        rich.blocks,
        vec![Block::Bubble {
            effect: "gentle",
            text: "```\n:::\n```\nafter\n".into()
        }]
    );
}

#[test]
fn indented_or_unknown_directives_are_prose() {
    let text = "    ::next code\n::sparkles\n:::\n";
    assert_eq!(read(text).blocks, vec![markdown(text)]);
}

fn card_of(text: &str) -> Card {
    match read(text).blocks.into_iter().next() {
        Some(Block::Interaction(card)) => card,
        other => panic!("not a card: {other:?}"),
    }
}

#[test]
fn a_question_offers_its_choices_and_prose() {
    let card = card_of(":::modal\nchoices: Ship | Wait |  \nscope: all\nShip the fix now?\n:::");
    assert_eq!(card.title, "Agent needs your attention");
    assert_eq!(card.choices, ["Ship", "Wait"]);
    assert_eq!(card.body, "Ship the fix now?");
}

#[test]
fn a_checklist_keeps_who_does_each_step() {
    let card =
        card_of(":::runbook Release\n- [x] agent: Tag\n- [ ] you: Approve\n- [ ] Publish\n:::");
    let steps: Vec<_> = card
        .steps
        .iter()
        .map(|s| (s.label.as_str(), s.human, s.done))
        .collect();
    assert_eq!(
        steps,
        [
            ("Tag", false, true),
            ("Approve", true, false),
            ("Publish", true, false)
        ]
    );
}

#[test]
fn a_guest_never_sees_codes_links_or_where_secrets_go() {
    for text in [
        ":::oauth Sign in\nurl: https://idp.example/device\ncode: ABCD-1234\nOpen the page.\n:::",
        ":::secret API key\nkey: OPENAI_API_KEY\ndest: ~/.env\nPaste it.\n:::",
        ":::otp\ncode: 123456\n:::",
    ] {
        let json = serde_json::to_string(&read(text)).unwrap();
        for hidden in ["idp.example", "ABCD", "OPENAI", ".env", "123456"] {
            assert!(!json.contains(hidden), "{hidden} in {json}");
        }
    }
}

#[test]
fn settings_end_where_prose_starts() {
    let card =
        card_of(":::countdown Deploy\nseconds: 900\nDeploying at noon: be ready.\nnote: kept\n:::");
    assert_eq!(card.seconds, Some(300));
    assert_eq!(card.body, "Deploying at noon: be ready.\nnote: kept");
    let diff = card_of(":::diff\nfile: src/a.rs\n-old\n+new\n:::");
    assert_eq!(
        (diff.detail.as_str(), diff.body.as_str()),
        ("src/a.rs", "-old\n+new")
    );
}

#[test]
fn a_button_keeps_its_expiry() {
    let rich = read("::button[Install](https://x.example/ota){expires=2026-12-11T18:42:00Z}\n");
    let Some(Block::Buttons { buttons }) = rich.blocks.first() else {
        panic!("{rich:?}");
    };
    assert_eq!(buttons[0].expires, Some(1_797_014_520));
}

#[test]
fn a_button_in_a_bubble_is_a_link() {
    let rich = read(
        ":::slam\nShipped.\n::button[Open](https://x.example/pr)\n```\n::button[Kept](https://x.example)\n```\n:::\n",
    );
    assert_eq!(
        rich.blocks,
        vec![Block::Bubble {
            effect: "slam",
            text: "Shipped.\n[Open](https://x.example/pr)\n```\n::button[Kept](https://x.example)\n```\n".into(),
        }]
    );
}
