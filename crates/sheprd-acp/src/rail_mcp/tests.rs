#![allow(clippy::expect_used)]

use crate::rail_mcp::*;
use serde_json::json;

#[test]
fn rail_upsert_schema_documents_all_components_actions_and_below_header() {
    let mut handler = RailHandler {
        address: PathBuf::from("/nonexistent"),
    };
    let tools = handler.tools();
    let upsert = tools
        .iter()
        .find(|tool| tool.name == UPSERT)
        .expect("rail_upsert tool");

    let schema = &upsert.input_schema;
    assert_eq!(
        schema["properties"]["below_header"]["$ref"].as_str(),
        Some("#/$defs/progress")
    );
    assert_eq!(
        schema["properties"]["scope"]["enum"],
        json!(["tab", "worktree"])
    );
    assert_eq!(
        schema["properties"]["body"]["items"]["$ref"].as_str(),
        Some("#/$defs/component")
    );

    let component_types: Vec<&str> = schema["$defs"]["component"]["oneOf"]
        .as_array()
        .expect("component oneOf")
        .iter()
        .filter_map(|variant| variant["properties"]["type"]["const"].as_str())
        .collect();
    assert_eq!(
        component_types,
        vec![
            "text",
            "progress",
            "score",
            "stat_strip",
            "checklist",
            "list",
            "grid",
            "metric",
            "kv",
            "callout",
            "group",
            "choice",
            "toggle",
            "actions",
            "table",
            "log",
            "divider",
        ]
    );

    let action_kinds: Vec<&str> = schema["$defs"]["action"]["oneOf"]
        .as_array()
        .expect("action oneOf")
        .iter()
        .filter_map(|variant| variant["properties"]["kind"]["const"].as_str())
        .collect();
    assert_eq!(
        action_kinds,
        vec!["draft", "send", "open_url", "copy", "merge_pull_request"]
    );
    let when_kinds: Vec<&str> = schema["$defs"]["when"]["oneOf"]
        .as_array()
        .expect("when oneOf")
        .iter()
        .filter_map(|variant| variant["properties"]["kind"]["const"].as_str())
        .collect();
    assert_eq!(
        when_kinds,
        vec![
            "pr_ready",
            "pr_conflicts",
            "checks_failed",
            "greptile_below"
        ]
    );
    assert_eq!(
        schema["$defs"]["button"]["properties"]["when"]["items"]["$ref"],
        "#/$defs/when"
    );
}

#[test]
fn payload_following_published_schema_validates_all_component_types() {
    let payload = json!({
        "id": "schema-check",
        "title": "Schema check",
        "badge": { "text": "ok", "tone": "success" },
        "below_header": { "value": 3, "max": 4, "tone": "accent" },
        "body": [
            { "type": "text", "text": "Summary", "bold": true },
            { "type": "progress", "label": "Build", "value": 75, "max": 100 },
            { "type": "score", "label": "Quality", "value": 4, "max": 5, "tone": "success" },
            { "type": "stat_strip", "items": [{ "label": "3 checks", "tone": "success" }] },
            { "type": "checklist", "items": [{ "id": "a", "label": "Lint", "checked": true, "interactive": true }] },
            { "type": "list", "items": [{ "title": "main.rs", "dot": "accent", "action": { "kind": "copy", "text": "main.rs" } }] },
            { "type": "grid", "cols": 2, "items": [{ "label": "Tests", "value": "42" }] },
            { "type": "metric", "label": "Latency", "value": "12ms" },
            { "type": "kv", "rows": [{ "key": "Branch", "value": "main", "mono": true, "copy": true }] },
            { "type": "callout", "tone": "warning", "title": "Note", "text": "Check CI" },
            { "type": "group", "title": "Checks", "open": true, "items": [{ "id": "b", "label": "Unit", "checked": true }] },
            { "type": "choice", "id": "env", "options": ["dev", "prod"], "value": "dev" },
            { "type": "toggle", "id": "watch", "label": "Watch", "value": true },
            { "type": "actions", "buttons": [
                { "label": "Fix", "tone": "accent", "action": { "kind": "draft", "prompt": "Fix it" } },
                { "label": "Docs", "action": { "kind": "open_url", "url": "https://example.com" } }
            ]},
            { "type": "table", "columns": ["Crate", "Status"], "rows": [["acp", { "text": "ok", "tone": "success" }]] },
            { "type": "log", "lines": [{ "text": "passed", "tone": "success" }] },
            { "type": "divider" }
        ]
    });
    let panel: RailPanel = serde_json::from_value(payload).expect("deserialize panel");
    panel.validate().expect("validate panel");
}

#[test]
fn rail_mcp_rejects_unknown_scope() {
    let handler = RailHandler {
        address: PathBuf::from("/nonexistent"),
    };
    let args = json!({
        "scope": "global",
        "id": "x",
        "title": "X",
        "body": []
    })
    .as_object()
    .expect("json object")
    .clone();
    let result = handler.upsert(&args);
    assert!(result.is_error);
}

fn shown(id: &str, source: &str) -> Result<(String, String), String> {
    let args = json!({ "id": id, "source": source });
    show::checked(args.as_object().expect("an object"))
}

#[test]
fn the_show_tool_documents_every_element_and_its_example_works() {
    shown("example", show::EXAMPLE).expect("the example");
    let tool = show::tool();
    for element in sheprd_mods::Element::NAMES {
        assert!(tool.description.contains(element), "{element}");
    }
}

#[test]
fn a_component_that_fails_is_explained_to_the_agent() {
    let error = shown(
        "a",
        "return sheprd.mod { view = function() return nope.x end }",
    )
    .expect_err("an undefined global");
    assert!(error.contains("main.luau:1"), "{error}");
    let broken_click = show::EXAMPLE.replace("state[msg.id] = msg.value", "error(\"oops\")");
    let error = shown("a", &broken_click).expect_err("a control that fails");
    assert!(
        error.contains("after the message") && error.contains("oops"),
        "{error}"
    );
    assert!(shown("a", "return sheprd.mod { view = function() end }").is_err());
    assert!(shown("not an id", show::EXAMPLE).is_err());
}

#[test]
fn merge_request_offers_only_a_native_confirmation_for_the_exact_pr() {
    use sheprd_chat_protocol::{RailAction, RailComponent};

    let mut handler = RailHandler {
        address: PathBuf::new(),
    };
    let tool = handler
        .tools()
        .into_iter()
        .find(|t| t.name == "request_pull_request_merge")
        .expect("merge tool");
    assert_eq!(tool.input_schema["required"], json!(["url"]));
    assert_eq!(tool.input_schema["additionalProperties"], false);
    let url = "https://github.com/one/repo/pull/7";
    let panel = merge::merge_panel(url).expect("canonical URL");
    panel.validate().expect("valid panel");
    assert_eq!(panel.title, "one/repo#7");
    assert_eq!(merge::merge_panel(url), Some(panel.clone()));
    assert_ne!(
        panel.id,
        merge::merge_panel("https://github.com/two/repo/pull/7")
            .expect("other repo")
            .id
    );
    let [RailComponent::Actions { buttons }] = panel.body.as_slice() else {
        panic!("one action row")
    };
    assert_eq!(buttons.len(), 1);
    assert_eq!(
        buttons[0].action,
        RailAction::MergePullRequest { url: url.into() }
    );
    for invalid in [
        "",
        "https://example.org/o/r/pull/7",
        "https://github.com/o/r/pull/0",
        "https://github.com/o/r/pull/7/files",
        "https://github.com/o/r/issues/7",
    ] {
        assert!(merge::merge_panel(invalid).is_none(), "{invalid}");
    }
}
