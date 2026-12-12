//! Only structured text crosses this boundary. Never pass these messages
//! through an ACP session or evaluate model output as a Sheprd directive.
use super::{Error, Profile, Result, Turn};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

#[derive(Deserialize)]
struct Reply {
    message: Message,
    done: bool,
}
#[derive(Deserialize)]
struct Message {
    content: String,
}

pub(super) fn answer(p: &Profile, turns: &[Turn], question: &str) -> Result<String> {
    let mut messages = vec![json!({"role":"system","content":format!(
        "You are {}. {}\n{}\n{}",p.name,p.instructions,p.skill,p.memory
    )})];
    for turn in turns.iter().skip(turns.len().saturating_sub(6)) {
        messages.push(json!({"role":"user","content":turn.question}));
        messages.push(json!({"role":"assistant","content":turn.answer}));
    }
    messages.push(json!({"role":"user","content":question}));
    let body = json!({"model":p.model,"messages":messages,"stream":false,
        "options":{"num_predict":768,"num_ctx":8192}});
    let client: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(55)))
        .build()
        .into();
    let bytes = client
        .post("http://127.0.0.1:11434/api/chat")
        .header("Content-Type", "application/json")
        .send(body.to_string().as_bytes())
        .map_err(|_| Error::Model)?
        .body_mut()
        .with_config()
        .limit(128 * 1024)
        .read_to_vec()
        .map_err(|_| Error::Model)?;
    let reply: Reply = serde_json::from_slice(&bytes).map_err(|_| Error::Model)?;
    if !reply.done {
        return Err(Error::Model);
    }
    Ok(reply.message.content)
}
