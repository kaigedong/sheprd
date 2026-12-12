use super::*;

fn shortcut(id: &str, title: &str, text: &str) -> TextShortcut {
    TextShortcut {
        id: id.into(),
        title: title.into(),
        text: text.into(),
        uses: 0,
        pinned: false,
    }
}

fn used(id: &str, title: &str, text: &str, uses: u64) -> TextShortcut {
    TextShortcut {
        id: id.into(),
        title: title.into(),
        text: text.into(),
        uses,
        pinned: false,
    }
}

fn pinned(id: &str, title: &str, text: &str, uses: u64) -> TextShortcut {
    TextShortcut {
        id: id.into(),
        title: title.into(),
        text: text.into(),
        uses,
        pinned: true,
    }
}

#[test]
fn shortcuts_are_tidied_within_bounds() {
    let kept = TextShortcuts::new(
        [
            shortcut("a1", "  Carry   on ", "Carry on with the plan."),
            shortcut("b2", "Blank", "  \n "),
            shortcut("a1", "Again", "a repeated id"),
            shortcut("not plain!", "Odd id", "text"),
            shortcut("", "No id", "text"),
            shortcut("c3", "Bell\u{7}", "Run CI\u{7}\n\tthen stop."),
        ],
        5,
    );
    assert_eq!(kept.updated_ms, 5);
    assert_eq!(
        kept.shortcuts,
        [
            shortcut("a1", "Carry on", "Carry on with the plan."),
            shortcut("c3", "", "Run CI\n\tthen stop."),
        ]
    );
}

#[test]
fn limits_count_characters() {
    let long = TextShortcuts::new(
        [shortcut(
            "x",
            &"é".repeat(MAX_TITLE_CHARS + 9),
            &"ü".repeat(MAX_TEXT_CHARS + 9),
        )],
        1,
    );
    assert_eq!(long.shortcuts[0].title.chars().count(), MAX_TITLE_CHARS);
    assert_eq!(long.shortcuts[0].text.chars().count(), MAX_TEXT_CHARS);
    let many = (0..MAX_SHORTCUTS + 5).map(|index| shortcut(&format!("s{index}"), "", "go"));
    assert_eq!(TextShortcuts::new(many, 1).shortcuts.len(), MAX_SHORTCUTS);
}

#[test]
fn a_blank_title_shows_the_start_of_the_text() {
    assert_eq!(shortcut("a", "Run CI", "just ci").label(), "Run CI");
    assert_eq!(
        shortcut("a", "", "\n  Explain   what you changed\nand why").label(),
        "Explain what you changed"
    );
    let label = shortcut("a", "", &"word ".repeat(40)).label();
    assert_eq!(label.chars().count(), MAX_TITLE_CHARS);
    assert!(label.ends_with('…'));
}

#[test]
fn the_latest_edit_wins_whole() {
    let stored = TextShortcuts::new([shortcut("a", "Carry on", "Carry on.")], 100);
    let newer = TextShortcuts::new([shortcut("b", "Review", "Review the diff.")], 200);
    assert_eq!(stored.clone().merged(newer.clone(), 1_000), newer);
    assert_eq!(
        newer.clone().merged(stored.clone(), 1_000),
        newer,
        "an older edit loses"
    );
    assert_eq!(
        stored.clone().merged(stored.clone(), 1_000),
        stored,
        "a tie keeps the stored copy"
    );
    let ahead = TextShortcuts::new([shortcut("c", "", "From the future")], 9_999);
    assert_eq!(
        stored.merged(ahead, 1_000).updated_ms,
        1_000,
        "a clock ahead counts as now"
    );
}

#[test]
fn the_wire_takes_a_missing_title() {
    let parsed: TextShortcuts =
        serde_json::from_str(r#"{"shortcuts":[{"id":"a","text":"go"}],"updated_ms":3}"#).unwrap();
    assert_eq!(parsed.shortcuts, [shortcut("a", "", "go")]);
}

#[test]
fn the_largest_list_fits_its_requests() {
    let wide = "𝄞".repeat(MAX_TEXT_CHARS);
    let title = "𝄞".repeat(MAX_TITLE_CHARS);
    let full = TextShortcuts::new(
        (0..MAX_SHORTCUTS).map(|index| shortcut(&format!("{index:0>64}"), &title, &wide)),
        u64::MAX,
    );
    assert_eq!(full.shortcuts.len(), MAX_SHORTCUTS);
    assert!(serde_json::to_vec(&full).unwrap().len() < MAX_WIRE_BYTES);
    let lines = TextShortcuts::new([shortcut("n", "", &"\n".repeat(MAX_TEXT_CHARS / 2))], 1);
    assert!(serde_json::to_vec(&lines).unwrap().len() < MAX_WIRE_BYTES / MAX_SHORTCUTS);
}

#[test]
fn an_edit_after_a_clock_went_back_still_wins() {
    // Saved at 1000; both clocks now read 900. The phone stamps its edit
    // just after the copy it replaces.
    let saved = TextShortcuts::new([shortcut("a", "", "old")], 1_000);
    let edit = TextShortcuts::new([shortcut("a", "", "new")], 1_001);
    assert_eq!(saved.clone().merged(edit.clone(), 900), edit);
    // A clock far ahead still counts as just after the saved copy, not as
    // its own time.
    let ahead = TextShortcuts::new([shortcut("b", "", "ahead")], 9_999);
    assert_eq!(saved.merged(ahead, 900).updated_ms, 1_001);
}

#[test]
fn shortcuts_order_most_used_first_and_record_use_breaks_ties_by_recency() {
    let list = TextShortcuts::new(
        [
            used("a", "A", "one", 1),
            used("b", "B", "two", 4),
            used("c", "C", "three", 1),
            used("d", "D", "four", 0),
        ],
        10,
    );
    let ids = |items: &[TextShortcut]| items.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&list.shortcuts), ["b", "a", "c", "d"]);

    let after_d = record_use(&list.shortcuts, ShortcutSort::MostUsed, "d").unwrap();
    assert_eq!(ids(&after_d), ["b", "d", "a", "c"]);
    assert_eq!(after_d[1].uses, 1);

    let after_c = record_use(&after_d, ShortcutSort::MostUsed, "c").unwrap();
    assert_eq!(ids(&after_c), ["b", "c", "d", "a"]);
    assert_eq!(after_c[1].uses, 2);

    assert_eq!(
        record_use(&after_c, ShortcutSort::MostUsed, "missing"),
        None
    );

    // Zero uses, false pinned, and default sort stay omitted on the wire;
    // non-default values round-trip.
    let encoded = serde_json::to_string(&TextShortcuts::new(
        [used("a", "", "go", 0), used("b", "", "stay", 3)],
        7,
    ))
    .unwrap();
    assert!(encoded.contains(r#""uses":3"#));
    assert!(!encoded.contains(r#""uses":0"#));
    assert!(!encoded.contains(r#""pinned""#));
    assert!(!encoded.contains(r#""sort""#));
    let decoded: TextShortcuts = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded.sort, ShortcutSort::MostUsed);
    assert_eq!(decoded.shortcuts[0].id, "b");
    assert_eq!(decoded.shortcuts[0].uses, 3);
    assert_eq!(decoded.shortcuts[1].uses, 0);
}

#[test]
fn pinned_shortcuts_stay_at_the_top_under_both_sorts() {
    let ids = |items: &[TextShortcut]| items.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    // Under MostUsed: pinned come first (sorted by uses desc), then unpinned
    // (sorted by uses desc), even when an unpinned shortcut has more uses.
    let most_used = TextShortcuts::with_sort(
        [
            used("u1", "High", "high", 10),
            pinned("p1", "Pin Low", "pl", 1),
            used("u2", "Zero", "zero", 0),
            pinned("p2", "Pin Mid", "pm", 3),
        ],
        ShortcutSort::MostUsed,
        10,
    );
    assert_eq!(ids(&most_used.shortcuts), ["p2", "p1", "u1", "u2"]);

    // Using an unpinned shortcut never pushes it above pinned ones.
    let after_u2 = record_use(&most_used.shortcuts, ShortcutSort::MostUsed, "u2").unwrap();
    assert_eq!(ids(&after_u2), ["p2", "p1", "u1", "u2"]);
    assert_eq!(after_u2[3].uses, 1);

    // Under Manual: pinned stay at top in manual order; unpinned follow in
    // manual order; record_use bumps count without reordering.
    let manual = TextShortcuts::with_sort(
        [
            used("u1", "First", "one", 1),
            pinned("p1", "Pin A", "pa", 0),
            used("u2", "Second", "two", 9),
            pinned("p2", "Pin B", "pb", 5),
        ],
        ShortcutSort::Manual,
        20,
    );
    assert_eq!(ids(&manual.shortcuts), ["p1", "p2", "u1", "u2"]);
    let after_manual_use = record_use(&manual.shortcuts, ShortcutSort::Manual, "u2").unwrap();
    assert_eq!(ids(&after_manual_use), ["p1", "p2", "u1", "u2"]);
    assert_eq!(after_manual_use[3].uses, 10);

    // Moving stays within each pinned/unpinned group.
    assert_eq!(
        ids(&move_shortcut(&manual.shortcuts, "p2", true)),
        ["p2", "p1", "u1", "u2"]
    );
    assert_eq!(
        ids(&move_shortcut(&manual.shortcuts, "p2", false)),
        ["p1", "p2", "u1", "u2"],
        "cannot move pinned below unpinned"
    );
    assert_eq!(
        ids(&move_shortcut(&manual.shortcuts, "u1", true)),
        ["p1", "p2", "u1", "u2"],
        "cannot move unpinned above pinned"
    );
    assert_eq!(
        ids(&move_shortcut(&manual.shortcuts, "u2", true)),
        ["p1", "p2", "u2", "u1"]
    );

    // Toggling pin moves the shortcut across the boundary cleanly.
    let after_pin = toggle_pin(&manual.shortcuts, ShortcutSort::Manual, "u2").unwrap();
    assert_eq!(ids(&after_pin), ["p1", "p2", "u2", "u1"]);
    assert!(after_pin[2].pinned);
    let after_unpin = toggle_pin(&after_pin, ShortcutSort::Manual, "p1").unwrap();
    assert_eq!(ids(&after_unpin), ["p2", "u2", "p1", "u1"]);
    assert!(!after_unpin[2].pinned);

    // Manual sort and pinned flags round-trip on the wire.
    let encoded = serde_json::to_string(&manual).unwrap();
    assert!(encoded.contains(r#""sort":"manual""#));
    assert!(encoded.contains(r#""pinned":true"#));
    let decoded: TextShortcuts = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, manual);
}

#[test]
fn older_daemon_without_metadata_still_matches_same_ordered_entries() {
    let local = TextShortcuts::with_sort(
        [pinned("b", "B", "two", 3), used("a", "A", "one", 1)],
        ShortcutSort::Manual,
        10,
    );
    let stripped = TextShortcuts::new([shortcut("b", "B", "two"), shortcut("a", "A", "one")], 10);
    let reordered = TextShortcuts::new([shortcut("a", "A", "one"), shortcut("b", "B", "two")], 10);
    let nonzero = TextShortcuts::new([used("b", "B", "two", 2), used("a", "A", "one", 1)], 10);
    assert!(same_or_stripped(&local, &local));
    assert!(same_or_stripped(&stripped, &local));
    assert!(!same_or_stripped(&reordered, &local));
    assert!(!same_or_stripped(&nonzero, &local));
}

fn issue_prompt() -> TextShortcut {
    shortcut(
        ISSUE_PROMPT_ID,
        "Issue worktree prompt",
        "Work on {repository}#{number}: {url}",
    )
}

#[test]
fn the_issue_prompt_is_reserved_kept_and_not_visible() {
    assert!(issue_prompt().is_reserved());
    assert!(!shortcut("a", "", "go").is_reserved());
    let list = TextShortcuts::new([shortcut("a", "", "go"), issue_prompt()], 1);
    assert_eq!(list.shortcuts.len(), 2, "kept like any shortcut");
    let shown: Vec<_> = list.visible().map(|own| own.id.as_str()).collect();
    assert_eq!(shown, ["a"]);
}

#[test]
fn the_issue_prompt_records_no_use() {
    let list = [shortcut("a", "", "go"), issue_prompt()];
    for sort in [ShortcutSort::MostUsed, ShortcutSort::Manual] {
        assert_eq!(record_use(&list, sort, ISSUE_PROMPT_ID), None);
        let next = record_use(&list, sort, "a").unwrap();
        assert!(
            next.iter()
                .any(|own| own.id == ISSUE_PROMPT_ID && own.uses == 0)
        );
    }
}

#[test]
fn moving_skips_the_hidden_issue_prompt() {
    let list = [
        shortcut("a", "", "go"),
        issue_prompt(),
        shortcut("b", "", "stop"),
    ];
    let ids =
        |list: &[TextShortcut]| -> Vec<String> { list.iter().map(|own| own.id.clone()).collect() };
    // `b` trades places with `a`, the shortcut shown above it; the prompt
    // stays put.
    let up = move_shortcut(&list, "b", true);
    assert_eq!(ids(&up), ["b", ISSUE_PROMPT_ID, "a"]);
    let down = move_shortcut(&list, "a", false);
    assert_eq!(ids(&down), ["b", ISSUE_PROMPT_ID, "a"]);
    // At the ends of what is shown, nothing moves.
    let first = [issue_prompt(), shortcut("a", "", "go")];
    assert_eq!(
        ids(&move_shortcut(&first, "a", true)),
        [ISSUE_PROMPT_ID, "a"]
    );
    // The prompt itself is never moved.
    assert_eq!(
        ids(&move_shortcut(&list, ISSUE_PROMPT_ID, true)),
        ids(&list)
    );
}

#[test]
fn pinning_and_sorting_keep_the_issue_prompt() {
    let list = [shortcut("a", "", "go"), issue_prompt()];
    let pinned = toggle_pin(&list, ShortcutSort::MostUsed, "a").unwrap();
    assert!(pinned.contains(&issue_prompt()));
    let manual = TextShortcuts::with_sort(pinned, ShortcutSort::Manual, 2);
    assert!(manual.shortcuts.contains(&issue_prompt()));
}

#[test]
fn hints_list_pinned_then_most_used_without_the_issue_prompt() {
    let mut list = TextShortcuts::with_sort(
        [
            used("rare", "Rare", "r", 1),
            shortcut(ISSUE_PROMPT_ID, "Issue", "{number}"),
            used("often", "", "Carry on with the plan", 9),
            pinned("pin", "Pinned", "p", 0),
        ],
        ShortcutSort::Manual,
        1,
    );
    list.shortcuts
        .extend((0..20).map(|n| shortcut(&format!("n{n}"), "More", "m")));
    let hints = list.hints();
    let ids: Vec<&str> = hints.iter().map(|hint| hint.id.as_str()).collect();
    assert_eq!(&ids[..3], ["pin", "often", "rare"]);
    assert_eq!(hints[1].title, "Carry on with the plan");
    assert_eq!(
        hints.len(),
        sheprd_chat_protocol::shortcut_hint::MAX_SHORTCUT_HINTS
    );
    assert!(!ids.contains(&ISSUE_PROMPT_ID));
}

#[test]
fn a_suggestion_names_a_shortcut_this_list_holds() {
    let list = TextShortcuts::new([shortcut("ship", "Ship", "Commit, push, open a PR")], 1);
    assert_eq!(
        list.named_by("shortcut:ship").map(|s| s.text.as_str()),
        Some("Commit, push, open a PR")
    );
    assert!(list.named_by("shortcut:gone").is_none());
    assert!(list.named_by("Ship").is_none());
    let reserved = TextShortcuts::new([shortcut(ISSUE_PROMPT_ID, "", "x")], 1);
    assert!(
        reserved
            .named_by(&format!("shortcut:{ISSUE_PROMPT_ID}"))
            .is_none()
    );
}
