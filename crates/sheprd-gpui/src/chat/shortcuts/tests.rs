use crate::chat::shortcuts::*;
use core::prelude::v1::test;

fn shortcut(id: &str, title: &str, text: &str) -> TextShortcut {
    TextShortcut {
        id: id.into(),
        title: title.into(),
        text: text.into(),
        uses: 0,
        pinned: false,
    }
}

fn transcript(commands: &[&str]) -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.commands = commands
        .iter()
        .map(|name| SlashCommand {
            name: (*name).into(),
            description: String::new(),
            hint: None,
        })
        .collect();
    transcript
}

fn completions<'a>(
    shortcuts: &'a [TextShortcut],
    transcript: &'a Transcript,
    text: &str,
    resume: bool,
) -> Vec<Completion<'a>> {
    let Some(query) = slash_query(text) else {
        return Vec::new();
    };
    choices(
        shortcuts,
        transcript,
        Filter {
            query,
            category: None,
            inline: true,
            resume,
            suggestions: true,
            live: true,
        },
    )
}

#[test]
fn a_slash_groups_agent_commands_before_shortcuts() {
    let shortcuts = [
        shortcut("a", "Carry on", "Please continue"),
        shortcut("b", "Review", "Review the diff"),
    ];
    let transcript = transcript(&["review", "compact"]);
    let found = completions(&shortcuts, &transcript, "/", false);
    assert_eq!(
        found,
        [
            Completion::Command(&transcript.commands[0]),
            Completion::Command(&transcript.commands[1]),
            Completion::Shortcut(&shortcuts[0]),
            Completion::Shortcut(&shortcuts[1]),
        ]
    );
    let found = completions(&shortcuts, &transcript, "/rev", false);
    assert_eq!(
        found,
        [
            Completion::Command(&transcript.commands[0]),
            Completion::Shortcut(&shortcuts[1]),
        ]
    );
    // The query matches a shortcut's text as well as its label.
    let found = completions(&shortcuts, &transcript, "/continue", false);
    assert_eq!(found, [Completion::Shortcut(&shortcuts[0])]);
}

#[test]
fn only_a_lone_slash_word_opens_the_list() {
    let shortcuts = [shortcut("a", "Carry on", "Please continue")];
    let transcript = transcript(&["review"]);
    assert!(completions(&shortcuts, &transcript, "", false).is_empty());
    assert!(completions(&shortcuts, &transcript, "carry", false).is_empty());
    assert!(completions(&shortcuts, &transcript, "/carry on", false).is_empty());
}

#[test]
fn the_slash_list_shows_a_bounded_number_of_shortcuts() {
    let shortcuts: Vec<_> = (0..12)
        .map(|index| shortcut(&format!("s{index}"), "", "text"))
        .collect();
    let transcript = transcript(&[]);
    assert_eq!(
        completions(&shortcuts, &transcript, "/", false)
            .iter()
            .filter(|row| matches!(row, Completion::Shortcut(_)))
            .count(),
        2
    );
}

#[test]
fn the_popover_finds_shortcuts_in_order() {
    let shortcuts = [
        shortcut("a", "Carry on", "Please continue"),
        shortcut("b", "", "Review the diff"),
        shortcut("c", "Explain", "Explain what you changed"),
    ];
    let ids = |query| {
        found(&shortcuts, query)
            .map(|shortcut| shortcut.id.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(""), ["a", "b", "c"]);
    assert_eq!(ids("e"), ["a", "b", "c"]);
    assert_eq!(ids("CHANGED"), ["c"]);
    assert!(ids("nothing").is_empty());
}

#[test]
fn skills_are_distinct_deduplicated_and_searchable_by_name_hint_or_description() {
    let mut t = transcript(&[
        "review",
        "skill:review",
        "skill:review",
        "skill:",
        "",
        "skill:ship",
        "skill:test",
    ]);
    t.commands[1].description = "Inspect changes".into();
    t.commands[1].hint = Some("branch".into());
    assert_eq!(
        completions(&[], &t, "/review", false),
        [
            Completion::Command(&t.commands[0]),
            Completion::Command(&t.commands[1])
        ]
    );
    assert_eq!(
        completions(&[], &t, "/skill:rev", false),
        [Completion::Command(&t.commands[1])]
    );
    for (query, count) in [("", 3), ("inspect", 1), ("BRANCH", 1)] {
        let rows = choices(
            &[],
            &t,
            Filter {
                query,
                category: Some(Category::Skills),
                inline: false,
                resume: true,
                suggestions: true,
                live: true,
            },
        );
        assert_eq!(rows.len(), count);
        assert!(rows.iter().all(|r| r.category() == Category::Skills));
    }
    assert!(
        choices(
            &[],
            &t,
            Filter {
                query: "",
                category: Some(Category::Skills),
                inline: false,
                resume: true,
                suggestions: true,
                live: false
            }
        )
        .is_empty()
    );
    assert!(completions(&[], &t, "/review/file", false).is_empty());
}

#[test]
fn resume_comes_after_the_agents_commands_and_replaces_its_own() {
    let transcript = transcript(&["review", "resume", "clear"]);
    // Tab on `/re` still completes the agent's first command.
    assert_eq!(
        completions(&[], &transcript, "/re", true),
        [
            Completion::Command(&transcript.commands[0]),
            Completion::Resume
        ]
    );
    assert_eq!(
        completions(&[], &transcript, "/res", true),
        [Completion::Resume]
    );
    // Where no session can be resumed, the agent's own `/resume` stays.
    assert_eq!(
        completions(&[], &transcript, "/res", false),
        [Completion::Command(&transcript.commands[1])]
    );
    assert!(
        completions(&[], &transcript, "/cl", true)
            .iter()
            .all(|row| *row != Completion::Resume)
    );
}

#[test]
fn the_reserved_issue_prompt_is_never_offered() {
    use sheprd_remote_control::control::shortcuts::ISSUE_PROMPT_ID;
    let shortcuts = [
        shortcut(ISSUE_PROMPT_ID, "Issue worktree prompt", "Work on {url}"),
        shortcut("a", "Carry on", "Please continue"),
    ];
    let transcript = transcript(&[]);
    assert_eq!(
        completions(&shortcuts, &transcript, "/", false),
        [Completion::Suggestions, Completion::Shortcut(&shortcuts[1])]
    );
    assert!(completions(&shortcuts, &transcript, "/issue", false).is_empty());
    let ids: Vec<_> = found(&shortcuts, "").map(|own| own.id.as_str()).collect();
    assert_eq!(ids, ["a"]);
    assert_eq!(found(&shortcuts, "worktree").count(), 0);
}

#[test]
fn suggestions_opens_locally_even_with_a_matching_command_or_shortcut() {
    let shortcuts = [shortcut("a", "Review", "Review my suggestions")];
    let transcript = transcript(&["suggestions"]);
    assert_eq!(
        completions(&[], &transcript, "/sug", false),
        [Completion::Suggestions]
    );
    assert_eq!(
        completions(&shortcuts, &transcript, "/suggestions", false),
        [Completion::Suggestions]
    );
    assert!(completions(&[], &transcript, "/suggestions extra", true).is_empty());
}
