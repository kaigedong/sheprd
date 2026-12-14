//! Complete JSON Schema for `rail_upsert` so MCP agents can discover every
//! component `type`, nested field, tone, and action `kind` without guessing.

use serde_json::{Value, json};
use sheprd_chat_protocol::rail::{
    MAX_ACTION_PROMPT_BYTES, MAX_ACTIONS, MAX_CHOICES, MAX_CONDITIONS, MAX_ID_BYTES,
    MAX_LABEL_BYTES, MAX_PANEL_COMPONENTS, MAX_PANEL_ITEMS, MAX_SEGMENTS, MAX_TABLE_COLUMNS,
    MAX_TEXT_BYTES,
};

fn id_str() -> Value {
    json!({
        "type": "string",
        "minLength": 1,
        "maxLength": MAX_ID_BYTES,
        "pattern": "^[A-Za-z0-9_-]+$"
    })
}

fn label_str() -> Value {
    json!({ "type": "string", "minLength": 1, "maxLength": MAX_LABEL_BYTES })
}

fn opt_label_str() -> Value {
    json!({ "type": "string", "maxLength": MAX_LABEL_BYTES })
}

fn text_str() -> Value {
    json!({ "type": "string", "minLength": 1, "maxLength": MAX_TEXT_BYTES })
}

fn https_url() -> Value {
    json!({
        "type": "string",
        "pattern": "^https://",
        "maxLength": MAX_TEXT_BYTES
    })
}

pub(super) fn pull_request_url() -> Value {
    json!({
        "type": "string",
        "pattern": "^https://github\\.com/[^/]+/[^/]+/pull/[0-9]+$",
        "description": "A GitHub pull request: https://github.com/OWNER/REPO/pull/N"
    })
}

/// A condition the client checks live; a button with some shows while any
/// holds.
fn when_schema() -> Value {
    let simple = |kind: &str, description: &str| {
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["kind", "url"],
            "description": description,
            "properties": { "kind": { "const": kind }, "url": pull_request_url() }
        })
    };
    json!({
        "oneOf": [
            simple("pr_ready", "Open, not a draft, every check passed, and GitHub can merge it cleanly"),
            simple("pr_conflicts", "Its branch conflicts with its base"),
            simple("checks_failed", "A check failed"),
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "url", "score"],
                "description": "Greptile's confidence in it is below `score` of 5",
                "properties": {
                    "kind": { "const": "greptile_below" },
                    "url": pull_request_url(),
                    "score": { "type": "integer", "minimum": 1, "maximum": 5 }
                }
            }
        ]
    })
}

fn ref_def(name: &str) -> Value {
    json!({ "$ref": format!("#/$defs/{name}") })
}

fn action_schema() -> Value {
    json!({
        "oneOf": [
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "prompt"],
                "properties": {
                    "kind": { "const": "draft" },
                    "prompt": { "type": "string", "minLength": 1, "maxLength": MAX_ACTION_PROMPT_BYTES }
                }
            },
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "prompt"],
                "properties": {
                    "kind": { "const": "send" },
                    "prompt": { "type": "string", "minLength": 1, "maxLength": MAX_ACTION_PROMPT_BYTES }
                }
            },
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "url"],
                "properties": {
                    "kind": { "const": "open_url" },
                    "url": https_url()
                }
            },
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "text"],
                "properties": {
                    "kind": { "const": "copy" },
                    "text": text_str()
                }
            },
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "url"],
                "description": "Buttons only. The user confirms, and the app merges only a pull request it sees open, green, and free of conflicts, with the repository's first allowed method or its merge queue",
                "properties": {
                    "kind": { "const": "merge_pull_request" },
                    "url": pull_request_url()
                }
            }
        ]
    })
}

fn component_schemas() -> Value {
    let variants = vec![
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "text"],
            "properties": {
                "type": { "const": "text" },
                "text": text_str(),
                "tone": ref_def("tone"),
                "bold": { "type": "boolean" },
                "mono": { "type": "boolean" }
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type"],
            "properties": {
                "type": { "const": "progress" },
                "id": id_str(),
                "label": opt_label_str(),
                "value": { "type": "integer", "minimum": 0 },
                "max": { "type": "integer", "minimum": 1, "default": 100 },
                "caption": opt_label_str(),
                "tone": ref_def("tone"),
                "segments": { "type": "array", "maxItems": MAX_SEGMENTS, "items": ref_def("segment") },
                "indeterminate": { "type": "boolean" }
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "value"],
            "properties": {
                "type": { "const": "score" },
                "id": id_str(),
                "label": opt_label_str(),
                "value": { "type": "integer", "minimum": 0, "maximum": MAX_SEGMENTS },
                "max": { "type": "integer", "minimum": 1, "maximum": MAX_SEGMENTS, "default": 5 },
                "tone": ref_def("tone"),
                "hint": opt_label_str()
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "items"],
            "properties": {
                "type": { "const": "stat_strip" },
                "items": { "type": "array", "maxItems": MAX_PANEL_ITEMS, "items": ref_def("stat") }
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "items"],
            "properties": {
                "type": { "const": "checklist" },
                "id": id_str(),
                "items": { "type": "array", "maxItems": MAX_PANEL_ITEMS, "items": ref_def("check_item") }
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "items"],
            "properties": {
                "type": { "const": "list" },
                "id": id_str(),
                "items": { "type": "array", "maxItems": MAX_PANEL_ITEMS, "items": ref_def("list_item") }
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "items"],
            "properties": {
                "type": { "const": "grid" },
                "cols": { "type": "integer", "minimum": 2, "maximum": 3, "default": 2 },
                "items": { "type": "array", "maxItems": MAX_PANEL_ITEMS, "items": ref_def("metric") }
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "label", "value"],
            "properties": {
                "type": { "const": "metric" },
                "label": label_str(),
                "value": label_str(),
                "delta": opt_label_str(),
                "tone": ref_def("tone")
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "rows"],
            "properties": {
                "type": { "const": "kv" },
                "rows": { "type": "array", "maxItems": MAX_PANEL_ITEMS, "items": ref_def("kv_row") }
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "text"],
            "properties": {
                "type": { "const": "callout" },
                "tone": ref_def("tone"),
                "title": opt_label_str(),
                "text": text_str()
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "title", "items"],
            "properties": {
                "type": { "const": "group" },
                "id": id_str(),
                "title": label_str(),
                "badge": ref_def("badge"),
                "open": { "type": "boolean" },
                "items": { "type": "array", "maxItems": MAX_PANEL_ITEMS, "items": ref_def("check_item") }
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "id", "options"],
            "properties": {
                "type": { "const": "choice" },
                "id": id_str(),
                "options": { "type": "array", "minItems": 1, "maxItems": MAX_CHOICES, "items": label_str() },
                "value": opt_label_str()
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "id", "label"],
            "properties": {
                "type": { "const": "toggle" },
                "id": id_str(),
                "label": label_str(),
                "value": { "type": "boolean" }
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "buttons"],
            "properties": {
                "type": { "const": "actions" },
                "buttons": { "type": "array", "minItems": 1, "maxItems": MAX_ACTIONS, "items": ref_def("button") }
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "columns", "rows"],
            "properties": {
                "type": { "const": "table" },
                "columns": { "type": "array", "minItems": 1, "maxItems": MAX_TABLE_COLUMNS, "items": label_str() },
                "rows": {
                    "type": "array",
                    "maxItems": MAX_PANEL_ITEMS,
                    "items": { "type": "array", "maxItems": MAX_TABLE_COLUMNS, "items": ref_def("cell") }
                }
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type", "lines"],
            "properties": {
                "type": { "const": "log" },
                "lines": { "type": "array", "maxItems": MAX_PANEL_ITEMS, "items": ref_def("log_line") }
            }
        }),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["type"],
            "properties": { "type": { "const": "divider" } }
        }),
    ];
    json!({ "oneOf": variants })
}

fn defs() -> Value {
    let mut map = serde_json::Map::new();
    map.insert(
        "tone".into(),
        json!({
            "type": "string",
            "enum": ["normal", "muted", "accent", "success", "warning", "danger", "purple"]
        }),
    );
    map.insert(
        "badge".into(),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["text"],
            "properties": { "text": label_str(), "tone": ref_def("tone") }
        }),
    );
    map.insert(
        "segment".into(),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["label", "value"],
            "properties": {
                "label": label_str(),
                "value": { "type": "integer", "minimum": 0 },
                "tone": ref_def("tone")
            }
        }),
    );
    map.insert(
        "progress".into(),
        json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "id": id_str(),
                "label": opt_label_str(),
                "value": { "type": "integer", "minimum": 0 },
                "max": { "type": "integer", "minimum": 1, "default": 100 },
                "caption": opt_label_str(),
                "tone": ref_def("tone"),
                "segments": { "type": "array", "maxItems": MAX_SEGMENTS, "items": ref_def("segment") },
                "indeterminate": { "type": "boolean" }
            }
        }),
    );
    map.insert(
        "stat".into(),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["label"],
            "properties": { "icon": opt_label_str(), "label": label_str(), "tone": ref_def("tone") }
        }),
    );
    map.insert("action".into(), action_schema());
    map.insert("when".into(), when_schema());
    map.insert(
        "check_item".into(),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["id", "label"],
            "properties": {
                "id": id_str(),
                "label": label_str(),
                "detail": text_str(),
                "checked": { "type": "boolean" },
                "interactive": { "type": "boolean" },
                "badge": ref_def("badge")
            }
        }),
    );
    map.insert(
        "list_item".into(),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["title"],
            "properties": {
                "title": label_str(),
                "subtitle": text_str(),
                "value": opt_label_str(),
                "dot": ref_def("tone"),
                "badge": ref_def("badge"),
                "spark": { "type": "integer", "minimum": 0, "maximum": 100 },
                "mono": { "type": "boolean" },
                "action": ref_def("action")
            }
        }),
    );
    map.insert(
        "metric".into(),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["label", "value"],
            "properties": {
                "label": label_str(),
                "value": label_str(),
                "delta": opt_label_str(),
                "tone": ref_def("tone")
            }
        }),
    );
    map.insert(
        "kv_row".into(),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["key", "value"],
            "properties": {
                "key": label_str(),
                "value": text_str(),
                "mono": { "type": "boolean" },
                "copy": { "type": "boolean" },
                "url": https_url(),
                "badge": ref_def("badge")
            }
        }),
    );
    map.insert(
        "button".into(),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["label", "action"],
            "properties": {
                "label": label_str(),
                "tone": ref_def("tone"),
                "action": ref_def("action"),
                "when": {
                    "type": "array",
                    "maxItems": MAX_CONDITIONS,
                    "description": "Show the button only while any of these holds; the app checks them live, also after you stop. Omit to always show it",
                    "items": ref_def("when")
                }
            }
        }),
    );
    map.insert(
        "cell".into(),
        json!({ "oneOf": [{ "type": "string", "maxLength": MAX_LABEL_BYTES }, ref_def("badge")] }),
    );
    map.insert(
        "log_line".into(),
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["text"],
            "properties": {
                "text": { "type": "string", "maxLength": MAX_TEXT_BYTES },
                "tone": ref_def("tone")
            }
        }),
    );
    map.insert("component".into(), component_schemas());
    Value::Object(map)
}

/// JSON Schema for the `rail_upsert` MCP tool arguments.
pub(super) fn upsert_input_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["id", "title", "body"],
        "properties": {
            "scope": {
                "type": "string",
                "enum": ["tab", "worktree"],
                "default": "tab",
                "description": "`tab` (default) shows the panel in this chat tab only; `worktree` shares it across every chat tab in the same worktree."
            },
            "id": id_str(),
            "title": label_str(),
            "icon": opt_label_str(),
            "pinned": { "type": "boolean" },
            "badge": ref_def("badge"),
            "below_header": ref_def("progress"),
            "body": {
                "type": "array",
                "maxItems": MAX_PANEL_COMPONENTS,
                "items": ref_def("component")
            }
        },
        "$defs": defs()
    })
}
