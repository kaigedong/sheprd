//! Dispatches text-only bot turns to direct model providers (Ollama, OpenAI,
//! Anthropic, Google Gemini, OpenRouter, or any OpenAI-compatible endpoint) or
//! to an isolated ACP agent. Never evaluate model output as a Sheprd directive.

use super::{Backend, Error, Result, Runtime, Turn, acp, credentials::Credentials};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(55);
const MAX_BODY_BYTES: u64 = 256 * 1024;
const MAX_OUTPUT_TOKENS: u32 = 1024;
const OLLAMA_DEFAULT_BASE: &str = "http://127.0.0.1:11434";
const OPENAI_URL: &str = "https://api.openai.com/v1/chat/completions";
const OPENROUTER_URL: &str = "https://openrouter.ai/api/v1/chat/completions";
const ANTHROPIC_URL: &str = "https://api.anthropic.com/v1/messages";
const GEMINI_BASE: &str = "https://generativelanguage.googleapis.com/v1beta/models";

pub(super) fn answer(
    runtime: &Runtime,
    turns: &[Turn],
    question: &str,
    creds: &Credentials,
) -> Result<String> {
    let system = system_prompt(runtime);
    match runtime.backend {
        Backend::Ollama => {
            let base = if runtime.endpoint.is_empty() {
                OLLAMA_DEFAULT_BASE
            } else {
                runtime.endpoint.as_str()
            };
            let url = ollama_chat_url(base);
            let key = creds.resolve(Backend::Ollama);
            answer_ollama(&url, &runtime.model, &system, turns, question, key.as_ref())
        }
        Backend::Openai => {
            let key = creds.resolve(Backend::Openai).ok_or(Error::Credentials)?;
            answer_openai_style(
                OPENAI_URL,
                &runtime.model,
                &system,
                turns,
                question,
                Some(&key),
                true,
                false,
            )
        }
        Backend::Openrouter => {
            let key = creds
                .resolve(Backend::Openrouter)
                .ok_or(Error::Credentials)?;
            answer_openai_style(
                OPENROUTER_URL,
                &runtime.model,
                &system,
                turns,
                question,
                Some(&key),
                false,
                false,
            )
        }
        Backend::OpenaiCompatible => {
            if runtime.endpoint.is_empty() {
                return Err(Error::Model);
            }
            let url = openai_chat_url(&runtime.endpoint);
            let key = creds.resolve(Backend::OpenaiCompatible);
            let loopback = super::is_local_url(&url);
            answer_openai_style(
                &url,
                &runtime.model,
                &system,
                turns,
                question,
                key.as_ref(),
                false,
                loopback,
            )
        }
        Backend::Anthropic => {
            let key = creds
                .resolve(Backend::Anthropic)
                .ok_or(Error::Credentials)?;
            answer_anthropic(
                ANTHROPIC_URL,
                &runtime.model,
                &system,
                turns,
                question,
                &key,
            )
        }
        Backend::Gemini => {
            let key = creds.resolve(Backend::Gemini).ok_or(Error::Credentials)?;
            let url = format!("{GEMINI_BASE}/{}:generateContent", runtime.model);
            answer_gemini(&url, &system, turns, question, &key)
        }
        Backend::Acp => acp::answer(runtime, &system, turns, question, creds),
    }
}

fn system_prompt(runtime: &Runtime) -> String {
    let mut parts = vec![format!("You are {}.", runtime.name)];
    for section in [&runtime.instructions, &runtime.skill, &runtime.memory] {
        let trimmed = section.trim();
        if !trimmed.is_empty() {
            parts.push(trimmed.to_owned());
        }
    }
    parts.join("\n")
}

fn recent_turns(turns: &[Turn]) -> &[Turn] {
    &turns[turns.len().saturating_sub(6)..]
}

fn http_client(disable_proxy: bool) -> ureq::Agent {
    let mut builder = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(TIMEOUT));
    if disable_proxy {
        builder = builder.proxy(None);
    }
    builder.build().into()
}

fn ollama_chat_url(base: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/');
    if trimmed.ends_with("/api/chat") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/api/chat")
    }
}

fn openai_chat_url(base: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/');
    if trimmed.ends_with("/chat/completions") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/chat/completions")
    }
}

#[derive(Deserialize)]
struct OllamaReply {
    message: OllamaMessage,
    done: bool,
}

#[derive(Deserialize)]
struct OllamaMessage {
    content: String,
}

pub(super) fn answer_ollama(
    url: &str,
    model: &str,
    system: &str,
    turns: &[Turn],
    question: &str,
    key: Option<&SecretString>,
) -> Result<String> {
    let mut messages = vec![json!({"role": "system", "content": system})];
    for turn in recent_turns(turns) {
        messages.push(json!({"role": "user", "content": turn.question}));
        messages.push(json!({"role": "assistant", "content": turn.answer}));
    }
    messages.push(json!({"role": "user", "content": question}));
    let body = json!({
        "model": model,
        "messages": messages,
        "stream": false,
        "options": {"num_predict": MAX_OUTPUT_TOKENS, "num_ctx": 8192}
    });
    let client = http_client(super::is_local_url(url));
    let mut req = client.post(url).header("Content-Type", "application/json");
    if let Some(secret) = key {
        req = req.header(
            "Authorization",
            &format!("Bearer {}", secret.expose_secret()),
        );
    }
    let bytes = req
        .send(body.to_string().as_bytes())
        .map_err(|_| Error::Model)?
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_vec()
        .map_err(|_| Error::Model)?;
    let reply: OllamaReply = serde_json::from_slice(&bytes).map_err(|_| Error::Model)?;
    if !reply.done {
        return Err(Error::Model);
    }
    Ok(reply.message.content)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn answer_openai_style(
    url: &str,
    model: &str,
    system: &str,
    turns: &[Turn],
    question: &str,
    key: Option<&SecretString>,
    use_max_completion_tokens: bool,
    disable_proxy: bool,
) -> Result<String> {
    let mut messages = vec![json!({"role": "system", "content": system})];
    for turn in recent_turns(turns) {
        messages.push(json!({"role": "user", "content": turn.question}));
        messages.push(json!({"role": "assistant", "content": turn.answer}));
    }
    messages.push(json!({"role": "user", "content": question}));
    let body = if use_max_completion_tokens {
        json!({
            "model": model,
            "messages": messages,
            "max_completion_tokens": MAX_OUTPUT_TOKENS
        })
    } else {
        json!({
            "model": model,
            "messages": messages,
            "max_tokens": MAX_OUTPUT_TOKENS
        })
    };
    let client = http_client(disable_proxy);
    let mut req = client.post(url).header("Content-Type", "application/json");
    if let Some(secret) = key {
        req = req.header(
            "Authorization",
            &format!("Bearer {}", secret.expose_secret()),
        );
    }
    let bytes = req
        .send(body.to_string().as_bytes())
        .map_err(|_| Error::Model)?
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_vec()
        .map_err(|_| Error::Model)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Model)?;
    extract_openai_text(&value).ok_or(Error::Model)
}

fn extract_openai_text(value: &Value) -> Option<String> {
    let content = value
        .get("choices")?
        .get(0)?
        .get("message")?
        .get("content")?;
    if let Some(text) = content.as_str() {
        return Some(text.to_owned());
    }
    let parts = content.as_array()?;
    let mut out = String::new();
    for part in parts {
        if part.get("type").and_then(Value::as_str) == Some("text")
            && let Some(text) = part.get("text").and_then(Value::as_str)
        {
            out.push_str(text);
        }
    }
    (!out.is_empty()).then_some(out)
}

pub(super) fn answer_anthropic(
    url: &str,
    model: &str,
    system: &str,
    turns: &[Turn],
    question: &str,
    key: &SecretString,
) -> Result<String> {
    let mut messages = Vec::new();
    for turn in recent_turns(turns) {
        messages.push(json!({"role": "user", "content": turn.question}));
        messages.push(json!({"role": "assistant", "content": turn.answer}));
    }
    messages.push(json!({"role": "user", "content": question}));
    let body = json!({
        "model": model,
        "max_tokens": MAX_OUTPUT_TOKENS,
        "system": system,
        "messages": messages
    });
    let client = http_client(super::is_local_url(url));
    let bytes = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("x-api-key", key.expose_secret())
        .header("anthropic-version", "2023-06-01")
        .send(body.to_string().as_bytes())
        .map_err(|_| Error::Model)?
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_vec()
        .map_err(|_| Error::Model)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Model)?;
    let blocks = value
        .get("content")
        .and_then(Value::as_array)
        .ok_or(Error::Model)?;
    let mut out = String::new();
    for block in blocks {
        if block.get("type").and_then(Value::as_str) == Some("text")
            && let Some(text) = block.get("text").and_then(Value::as_str)
        {
            out.push_str(text);
        }
    }
    if out.is_empty() {
        return Err(Error::Model);
    }
    Ok(out)
}

pub(super) fn answer_gemini(
    url: &str,
    system: &str,
    turns: &[Turn],
    question: &str,
    key: &SecretString,
) -> Result<String> {
    let mut contents = Vec::new();
    for turn in recent_turns(turns) {
        contents.push(json!({"role": "user", "parts": [{"text": turn.question}]}));
        contents.push(json!({"role": "model", "parts": [{"text": turn.answer}]}));
    }
    contents.push(json!({"role": "user", "parts": [{"text": question}]}));
    let body = json!({
        "systemInstruction": {"parts": [{"text": system}]},
        "contents": contents,
        "generationConfig": {"maxOutputTokens": MAX_OUTPUT_TOKENS}
    });
    let client = http_client(super::is_local_url(url));
    let bytes = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("x-goog-api-key", key.expose_secret())
        .send(body.to_string().as_bytes())
        .map_err(|_| Error::Model)?
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_vec()
        .map_err(|_| Error::Model)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Model)?;
    let parts = value
        .get("candidates")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
        .ok_or(Error::Model)?;
    let mut out = String::new();
    for part in parts {
        if let Some(text) = part.get("text").and_then(Value::as_str) {
            out.push_str(text);
        }
    }
    if out.is_empty() {
        return Err(Error::Model);
    }
    Ok(out)
}
