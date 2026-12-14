//! Ask the signed-in client to offer a merge. The agent never receives a
//! GitHub credential or a way to confirm its own request.

use crate::rail_mcp::{RailHandler, schema, send_command};
use serde_json::{Map, Value, json};
use sheprd_chat_protocol::{
    Command, PullRequest, RailAction, RailButton, RailComponent, RailPanel, RailTone,
};
use sheprd_mcp::{Annotations, Tool, ToolResult};

pub(super) const NAME: &str = "request_pull_request_merge";

pub(super) fn tool() -> Tool {
    Tool {
        name: NAME.to_owned(),
        title: Some("Request a merge in Sheprd".into()),
        description: "When the person asks to merge a GitHub pull request, use this tool with \
                      its exact URL. Sheprd uses its own GitHub sign-in when the person confirms \
                      on desktop or mobile. This request alone never merges or queues anything."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": { "url": schema::pull_request_url() },
            "required": ["url"],
            "additionalProperties": false
        }),
        annotations: Some(Annotations {
            read_only_hint: false,
            destructive_hint: false,
            idempotent_hint: true,
            open_world_hint: false,
        }),
    }
}

impl RailHandler {
    pub(super) fn request_merge(&self, args: &Map<String, Value>) -> ToolResult {
        let Some(url) = args
            .get("url")
            .and_then(Value::as_str)
            .filter(|_| args.len() == 1)
        else {
            return ToolResult::error("Give only the GitHub pull request URL as `url`.");
        };
        let Some(panel) = merge_panel(url) else {
            return ToolResult::error("Expected https://github.com/OWNER/REPO/pull/N.");
        };
        let command = Command::UpsertRailPanel {
            panel: Box::new(panel),
        };
        match send_command(&self.address, command) {
            Ok(()) => ToolResult::text(format!(
                "Requested confirmation for {url}. No merge has run. Tell the person to confirm \
                 with Merge in the desktop sidebar or open the PR in the phone's Pull requests."
            )),
            Err(error) => ToolResult::error(error),
        }
    }
}

pub(super) fn merge_panel(url: &str) -> Option<RailPanel> {
    let pull = PullRequest::parse(url).filter(|pull| pull.url == url)?;
    let key = crate::context::checksum(&url.to_ascii_lowercase());
    Some(RailPanel {
        id: format!("merge-{key:016x}"),
        title: format!("{}#{}", pull.repo, pull.number),
        icon: None,
        badge: None,
        pinned: false,
        below_header: None,
        body: vec![RailComponent::Actions {
            buttons: vec![RailButton {
                label: "Merge".into(),
                tone: RailTone::Success,
                action: RailAction::MergePullRequest { url: pull.url },
                when: Vec::new(),
            }],
        }],
    })
}
