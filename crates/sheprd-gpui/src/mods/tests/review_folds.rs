//! The shipped chat rail folds resolved review findings under the open list.

use sheprd_mods::{Action, Chat, ChatLabels, ChatReviewFinding, ChatReviews, Mod, Node, State};
use std::time::SystemTime;

fn finding(id: &str, url: Option<&str>) -> ChatReviewFinding {
    ChatReviewFinding {
        id: format!("greptile:{id}"),
        sources: Vec::new(),
        source_names: "Greptile".into(),
        title: format!("Finding {id}"),
        severity: "P1".into(),
        tone: "warning".into(),
        location: Some(format!("src/{id}.rs:1")),
        rule: None,
        url: url.map(str::to_owned),
        is_security: false,
    }
}

/// Ids of `nodes` that are rows or columns, in order.
fn ids(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .filter_map(|node| match node {
            Node::Row(c) | Node::Column(c) => c.id.clone(),
            _ => None,
        })
        .collect()
}

fn section(module: &mut Mod, state: &State, now: SystemTime) -> Vec<Node> {
    let Some(Node::Column(root)) = module.view(state, now).unwrap() else {
        panic!("expected root column");
    };
    let Node::Column(section) = &root.children[0] else {
        panic!("expected the Review issues section");
    };
    section.children.clone()
}

fn body(module: &mut Mod, state: &State, now: SystemTime) -> Vec<Node> {
    let Node::Column(body) = &section(module, state, now)[1] else {
        panic!("expected the section body");
    };
    body.children.clone()
}

/// Sends the action of the row with `id` in `nodes`.
fn click(module: &mut Mod, nodes: &[Node], id: &str, now: SystemTime) {
    let action = nodes.iter().find_map(|node| match node {
        Node::Row(c) if c.id.as_deref() == Some(id) => c.action.clone(),
        _ => None,
    });
    let Some(Action::Message(msg)) = action else {
        panic!("expected a message on {id}");
    };
    module.update(&msg, now).unwrap();
}

#[test]
fn resolved_findings_fold_under_the_open_ones() {
    let sources = crate::mods::chat_rail::bundled_sources().unwrap();
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, crate::mods::chat_rail::rail_limits(), now).unwrap();
    let mut state = State {
        chat: Some(Chat {
            pane: "w1:p2".into(),
            reviews: Some(ChatReviews {
                pr_number: Some(17),
                findings: vec![finding("open", None)],
                resolved_findings: vec![finding("done", Some("https://github.com/a/b/pull/17"))],
                ..ChatReviews::default()
            }),
            labels: ChatLabels {
                review_resolved: "1 resolved".into(),
                ..ChatLabels::default()
            },
            ..Chat::default()
        }),
        ..State::default()
    };

    let folded = body(&mut module, &state, now);
    assert_eq!(
        ids(&folded),
        ["chat-rail-review-issue-0", "chat-rail-review-resolved-fold"]
    );

    click(&mut module, &folded, "chat-rail-review-resolved-fold", now);
    let open = body(&mut module, &state, now);
    assert_eq!(
        ids(&open),
        [
            "chat-rail-review-issue-0",
            "chat-rail-review-resolved-fold",
            "chat-rail-review-resolved-0",
        ]
    );
    let action = |id: &str| {
        open.iter().find_map(|node| match node {
            Node::Column(c) if c.id.as_deref() == Some(id) => c.action.clone(),
            _ => None,
        })
    };
    // A resolved finding opens its conversation instead of drafting a fix.
    assert_eq!(
        action("chat-rail-review-issue-0"),
        Some(Action::ChatDraftReview("greptile:open".into()))
    );
    assert_eq!(
        action("chat-rail-review-resolved-0"),
        Some(Action::OpenUrl("https://github.com/a/b/pull/17".into()))
    );

    let has_fix_all = |nodes: &[Node]| {
        let Node::Row(header) = &nodes[0] else {
            panic!("expected review header");
        };
        header.children.iter().any(|node| {
            matches!(
                node, Node::Button(button) if button.action == Action::ChatDraftAllReviews
            )
        })
    };
    let expanded = section(&mut module, &state, now);
    click(&mut module, &expanded, "chat-rail-section-7", now);
    let collapsed = section(&mut module, &state, now);
    assert_eq!(collapsed.len(), 1);
    assert!(has_fix_all(&collapsed));

    let reviews = state.chat.as_mut().unwrap().reviews.as_mut().unwrap();
    reviews.incomplete = true;
    assert!(!has_fix_all(&section(&mut module, &state, now)));
    let reviews = state.chat.as_mut().unwrap().reviews.as_mut().unwrap();
    reviews.incomplete = false;
    reviews.findings.clear();
    assert!(!has_fix_all(&section(&mut module, &state, now)));
}
