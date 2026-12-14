use super::*;

#[test]
fn changes_are_per_topic() {
    let before = State::default();
    let after = State {
        focus: Some(Focus {
            host: "local".to_owned(),
            workspace: None,
            tab: None,
            name: None,
            path: None,
        }),
        ..State::default()
    };
    let changed = Topic::ALL
        .iter()
        .copied()
        .filter(|topic| before.changed(&after, *topic))
        .collect::<Vec<_>>();
    assert_eq!(changed, [Topic::Focus]);
}

#[test]
fn every_topic_reaches_the_view() {
    let watch = Topic::NAMES
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let main = format!(
        "local ui = require(\"@sheprd/ui\")\n\
         return sheprd.mod {{ watch = {{ {watch} }}, view = function(_, app)\n\
           return ui.text(app.hosts[1].name .. app.workspaces[1].tabs[1].name\n\
             .. app.agents.idle[1].name .. app.focus.host .. app.usage[1].used\n\
             .. app.pull_request.number .. app.chat.plan[1].content\n\
             .. app.chat.subagents[1].state .. app.chat.changed[1].short_path\n\
             .. app.chat.pull_requests[1].number\n\
             .. app.workspaces[1].keeper .. app.workspaces[1].tabs[1].backend\n\
             .. app.agents.idle[1].backend)\n\
         end }}"
    );
    let state = State {
        hosts: vec![Host {
            id: "h".to_owned(),
            name: "H".to_owned(),
            connected: true,
        }],
        workspaces: vec![Workspace {
            id: "w".to_owned(),
            host: "h".to_owned(),
            name: "W".to_owned(),
            focused: true,
            keeper: Keeper::Sheprd,
            tabs: vec![Tab {
                id: "t".to_owned(),
                name: "T".to_owned(),
                focused: true,
                backend: Backend::Tmux,
            }],
        }],
        agents: vec![Agent {
            id: "p".to_owned(),
            host: "h".to_owned(),
            workspace: "w".to_owned(),
            name: "A".to_owned(),
            status: AgentStatus::Idle,
            backend: Backend::Core,
        }],
        focus: Some(Focus {
            host: "F".to_owned(),
            workspace: None,
            tab: None,
            name: None,
            path: None,
        }),
        usage: vec![Usage {
            provider: "claude".to_owned(),
            label: "Session".to_owned(),
            used: 0.5,
            resets_at: None,
        }],
        pull_request: Some(PullRequest {
            number: 7,
            title: "x".to_owned(),
            url: "https://example.com".to_owned(),
            state: "open".to_owned(),
            checks: None,
        }),
        chat: Some(Chat {
            pane: "w1:p1".to_owned(),
            busy: true,
            read_only: false,
            plan: vec![ChatPlanItem {
                content: "P".to_owned(),
                status: ChatPlanStatus::InProgress,
            }],
            subagents: vec![ChatActivity {
                call_id: "c1".to_owned(),
                label: "explore".to_owned(),
                detail: Some("searching".to_owned()),
                state: ChatActivityState::Running,
                elapsed: "3s".to_owned(),
                stoppable: true,
                stop_label: "Stop explore".to_owned(),
            }],
            shells: Vec::new(),
            monitors: Vec::new(),
            tasks: Vec::new(),
            changed: vec![ChatChangedFile {
                path: "src/lib.rs".to_owned(),
                short_path: "src/lib.rs".to_owned(),
                added: Some(4),
                removed: Some(1),
            }],
            pull_requests: vec![ChatPullRequest {
                number: 42,
                title: "Add rail".to_owned(),
                repo: "sheprd".to_owned(),
                url: "https://github.com/sheprd-labs/sheprd/pull/42".to_owned(),
                tone: Some("accent".to_owned()),
                mentioned: false,
            }],
            reviews: None,
            main_ci: None,
            labels: ChatLabels::default(),
        }),
    };
    let node = load(&main)
        .unwrap()
        .view(&state, SystemTime::UNIX_EPOCH)
        .unwrap();
    // Who keeps the workspace, and what runs its tab and its agent.
    assert_eq!(
        node,
        Some(text("HTAF0.57Prunningsrc/lib.rs42sheprdtmuxcore"))
    );
}

#[test]
fn chat_rail_place_actions_and_effects_validate() {
    let manifest =
        Manifest::parse("name = \"my-rail\"\napi = 1\nplaces = [\"chat_rail\"]\n").unwrap();
    assert_eq!(manifest.places, [Place::ChatRail]);

    let node = view(
        "ui.row { id = 'row-1', expanded = true, aria_label = 'Section', inspect = 'call-1', \
          ui.text { text = 'done', strike = true }, \
          ui.button { id = 'stop-1', name = 'stop', aria_label = 'Stop work', stop = 'call-1' } }",
    )
    .unwrap();
    let Node::Row(row) = node else {
        panic!("expected row");
    };
    assert_eq!(row.id.as_deref(), Some("row-1"));
    assert_eq!(row.expanded, Some(true));
    assert_eq!(row.aria_label.as_deref(), Some("Section"));
    assert_eq!(row.action, Some(Action::ChatInspect("call-1".to_owned())));
    assert!(matches!(&row.children[0], Node::Text(t) if t.strike));
    assert!(matches!(
        &row.children[1],
        Node::Button(b) if b.id.as_deref() == Some("stop-1")
            && b.aria_label.as_deref() == Some("Stop work")
            && b.action == Action::ChatStop("call-1".to_owned())
    ));

    // Greptile draft, trigger & refresh actions validate on rows and buttons.
    let greptile_node = view(
        "ui.row { draft_greptile = 'sec-1', \
          ui.text('SQLi'), \
          ui.button { label = 'Review', trigger_greptile = true }, \
          ui.button { label = 'Refresh', refresh_greptile = true } }",
    )
    .unwrap();
    let Node::Row(g_row) = greptile_node else {
        panic!("expected row");
    };
    assert_eq!(
        g_row.action,
        Some(Action::ChatDraftReview("sec-1".to_owned()))
    );
    assert!(matches!(
        &g_row.children[1],
        Node::Button(b) if b.action == Action::ChatTriggerReview
    ));
    assert!(matches!(
        &g_row.children[2],
        Node::Button(b) if b.action == Action::ChatRefreshReviews
    ));
    assert!(view("ui.row { draft_greptile = '   ', ui.text('x') }").is_err());

    // Malformed URLs with whitespace or newlines are refused at parse time.
    assert!(view("ui.row { open_url = 'https://example.com/a b', ui.text('x') }").is_err());
    assert!(view("ui.row { open_url = 'https://example.com/a\\nb', ui.text('x') }").is_err());

    let mut module = load(
        "local ui = require('@sheprd/ui')\n\
         return sheprd.mod {\n\
           update = function(state, msg)\n\
             return state, { sheprd.chat_inspect('c1'), sheprd.chat_stop('c2'), sheprd.open_url('https://example.com'), sheprd.chat_draft_greptile('sec-1'), sheprd.chat_refresh_greptile(), sheprd.chat_trigger_greptile() }\n\
           end,\n\
           view = function() return ui.text('ok') end\n\
         }",
    )
    .unwrap();
    let effects = module
        .update(&Data::String("go".into()), SystemTime::UNIX_EPOCH)
        .unwrap();
    assert_eq!(
        effects,
        [
            Effect::ChatInspect("c1".to_owned()),
            Effect::ChatStop("c2".to_owned()),
            Effect::OpenUrl("https://example.com".to_owned()),
            Effect::ChatDraftReview("sec-1".to_owned()),
            Effect::ChatRefreshReviews,
            Effect::ChatTriggerReview,
        ]
    );

    let mut bad_url = load(
        "local ui = require('@sheprd/ui')\n\
         return sheprd.mod {\n\
           update = function(state, msg)\n\
             return state, { sheprd.open_url('https://example.com/a b') }\n\
           end,\n\
           view = function() return ui.text('ok') end\n\
         }",
    )
    .unwrap();
    assert!(
        bad_url
            .update(&Data::String("go".into()), SystemTime::UNIX_EPOCH)
            .is_err()
    );
}

#[test]
fn review_actions_and_effects_take_their_new_names() {
    let node = view(
        "ui.row { draft_review = 'mine:sec-1', \
          ui.button { label = 'Review', trigger_review = true }, \
          ui.button { label = 'Refresh', refresh_reviews = true } }",
    )
    .unwrap();
    let Node::Row(row) = node else {
        panic!("expected row");
    };
    assert_eq!(
        row.action,
        Some(Action::ChatDraftReview("mine:sec-1".to_owned()))
    );
    assert!(matches!(&row.children[0], Node::Button(b) if b.action == Action::ChatTriggerReview));
    assert!(matches!(&row.children[1], Node::Button(b) if b.action == Action::ChatRefreshReviews));
    assert!(matches!(
        view("ui.button { label = 'Fix all', draft_all_reviews = true }").unwrap(),
        Node::Button(b) if b.action == Action::ChatDraftAllReviews
    ));
    assert!(view("ui.row { draft_review = 'a', draft_all_reviews = true, ui.text('x') }").is_err());
    // A row takes one action, whatever names it uses.
    assert!(view("ui.row { draft_review = 'a', draft_greptile = 'b', ui.text('x') }").is_err());

    let mut module = load(
        "local ui = require('@sheprd/ui')\n\
         return sheprd.mod {\n\
           update = function(state, msg)\n\
             return state, { sheprd.chat_draft_review('mine:sec-1'), sheprd.chat_refresh_reviews(), sheprd.chat_trigger_review() }\n\
           end,\n\
           view = function() return ui.text('ok') end\n\
         }",
    )
    .unwrap();
    let effects = module
        .update(&Data::String("go".into()), SystemTime::UNIX_EPOCH)
        .unwrap();
    assert_eq!(
        effects,
        [
            Effect::ChatDraftReview("mine:sec-1".to_owned()),
            Effect::ChatRefreshReviews,
            Effect::ChatTriggerReview,
        ]
    );
}
