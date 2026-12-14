//! Expose Codex operations through ACP. The skill: namespace keeps workspace
//! skills distinct from built-ins and avoids sending local paths to clients.
use crate::codex::bridge::{Bridge, Pending};
use crate::harness::{Out, out};
use acp::v1 as wire;
use serde_json::{Value, json};

impl Bridge {
    pub(super) fn list_skills(&mut self) -> Out {
        self.call("skills/list", json!({"cwds":[self.cwd]}), Pending::Skills)
    }

    pub(super) fn palette(&mut self, result: &Value) -> Out {
        self.skills.clear();
        let mut commands = vec![
            wire::AvailableCommand::new("review", "Review uncommitted changes"),
            wire::AvailableCommand::new(
                "compact",
                "Summarize this conversation to free up context",
            ),
        ];
        for skill in result
            .pointer("/data/0/skills")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(name) = skill["name"].as_str() else {
                continue;
            };
            if skill["enabled"] != true
                || name.is_empty()
                || name.len() > 128
                || name.chars().any(|c| c.is_whitespace() || c.is_control())
                || !self.skills.insert(name.to_owned())
            {
                continue;
            }
            let description = skill
                .pointer("/interface/shortDescription")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| skill["description"].as_str())
                .unwrap_or_default();
            commands.push(wire::AvailableCommand::new(
                format!("skill:{name}"),
                description.chars().take(320).collect::<String>(),
            ));
            if self.skills.len() >= 256 {
                break;
            }
        }
        out::update(
            self.session(),
            wire::SessionUpdate::AvailableCommandsUpdate(wire::AvailableCommandsUpdate::new(
                commands,
            )),
        )
    }

    pub(super) fn slash(&mut self, blocks: &mut [wire::ContentBlock]) -> Option<Out> {
        let (first, rest) = blocks.split_first_mut()?;
        let wire::ContentBlock::Text(content) = first else {
            return None;
        };
        let text = content.text.trim_start();
        let name = text.split_whitespace().next()?;
        if let Some(skill) = name.strip_prefix("/skill:") {
            if self.skills.contains(skill) {
                content.text = format!("${}", text.strip_prefix("/skill:")?);
                return None;
            }
            return self.reject_command("That skill is no longer available.");
        }
        if !matches!(name, "/review" | "/compact") {
            return None;
        }
        if !rest.is_empty() || text.trim_end() != name {
            return self
                .reject_command("Send this command by itself, without arguments or attachments.");
        }
        let thread = self.session();
        let (method, params) = if name == "/review" {
            (
                "review/start",
                json!({"threadId":thread, "target":{"type":"uncommittedChanges"}, "delivery":"inline"}),
            )
        } else {
            ("thread/compact/start", json!({"threadId":thread}))
        };
        Some(self.call(method, params, Pending::Turn))
    }

    fn reject_command(&mut self, message: &str) -> Option<Out> {
        self.prompt
            .take()
            .map(|id| out::reply(id, Err(out::failure(message.to_owned()))))
    }
}
