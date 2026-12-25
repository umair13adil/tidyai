//! Talks to the local llama-server (llama.cpp).
//!
//! The model never plans file operations itself. For a typed request, or to say
//! what a folder needs, it only picks built-in skills, through a JSON schema that
//! llama.cpp enforces while decoding, so the reply is always valid. The skill then builds the plan,
//! the policy checks it, and the user previews it before anything runs.

pub mod prompts;
pub mod server;

use crate::{
    naming::{self, Form},
    skills::Skill,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    /// None when no built-in skill fits the request.
    pub skill: Option<Skill>,
    /// One sentence from the model, shown when nothing fits.
    pub reply: String,
}

#[derive(Deserialize)]
struct RawRoute {
    skill: String,
    #[serde(default)]
    reply: String,
}

pub fn route_schema() -> serde_json::Value {
    let mut skills: Vec<&str> = Skill::ALL.iter().map(|s| s.id()).collect();
    skills.push("none");
    json!({
        "type": "object",
        "properties": {
            "skill": {
                "type": "string",
                "enum": skills
            },
            "reply": { "type": "string", "maxLength": 200 }
        },
        "required": ["skill", "reply"]
    })
}

pub fn parse_route(content: &str) -> Result<Route, String> {
    let raw: RawRoute = serde_json::from_str(content.trim())
        .map_err(|e| format!("the model's reply wasn't valid: {e}"))?;
    Ok(Route {
        skill: Skill::from_id(&raw.skill),
        reply: raw.reply,
    })
}

/// Ask the model which skill fits `request`. `context` describes the folder (see
/// [`crate::advice::describe`]), never file contents.
pub async fn route(
    server: &server::Endpoint,
    request: &str,
    context: &str,
) -> Result<(Route, String), String> {
    let user = format!("{context}\n\nRequest: {request}");
    let content = complete(server, prompts::ROUTER_PROMPT, &user, route_schema()).await?;
    Ok((parse_route(&content)?, content))
}

/// What the model says about a folder, before [`crate::advice::apply`] checks it.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Advice {
    pub overview: String,
    pub actions: Vec<AdvisedAction>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AdvisedAction {
    pub action: String,
    pub reason: String,
}

/// Only the skills in `choices` can be named.
fn advice_schema(choices: &[Skill]) -> serde_json::Value {
    let ids: Vec<&str> = choices.iter().map(|s| s.id()).collect();
    json!({
        "type": "object",
        "properties": {
            "overview": { "type": "string", "maxLength": 240 },
            "actions": {
                "type": "array",
                "minItems": 1,
                "maxItems": ids.len().min(3),
                "items": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ids },
                        "reason": { "type": "string", "maxLength": 180 }
                    },
                    "required": ["action", "reason"]
                }
            }
        },
        "required": ["overview", "actions"]
    })
}

/// Ask the model what a folder needs most. `facts` comes from
/// [`crate::advice::describe`].
pub async fn advise(
    server: &server::Endpoint,
    facts: &str,
    choices: &[Skill],
) -> Result<Advice, String> {
    let content = complete(
        server,
        prompts::ADVISOR_PROMPT,
        facts,
        advice_schema(choices),
    )
    .await?;
    serde_json::from_str(content.trim()).map_err(|e| format!("the model's reply wasn't valid: {e}"))
}

pub fn form_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": naming::KINDS },
            "from": { "type": "string", "maxLength": 50 },
            "date": { "type": "string", "pattern": "^([0-9]{4}-[0-9]{2}-[0-9]{2})?$" },
            "subject": { "type": "string", "maxLength": 60 }
        },
        "required": ["kind", "from", "date", "subject"]
    })
}

/// Ask the model what a document is. The answer still has to be checked against
/// the text with [`naming::verify`].
pub async fn fill_form(server: &server::Endpoint, text: &str) -> Result<Form, String> {
    let user = format!("Document:\n<<<\n{text}\n>>>");
    let content = complete(server, prompts::FORM_PROMPT, &user, form_schema()).await?;
    // A cut-off answer only means that this document keeps its name.
    Ok(serde_json::from_str(content.trim()).unwrap_or_default())
}

/// A question that may include a picture, as a JPG in base64. With a `schema`, the
/// answer is JSON that follows it.
pub async fn look(
    server: &server::Endpoint,
    system: &str,
    picture: Option<&str>,
    user: &str,
    schema: Option<serde_json::Value>,
    max_tokens: u32,
) -> Result<String, String> {
    let mut content = Vec::new();
    if let Some(p) = picture {
        let url = format!("data:image/jpeg;base64,{p}");
        content.push(json!({ "type": "image_url", "image_url": { "url": url } }));
    }
    content.push(json!({ "type": "text", "text": user }));
    send(server, system, json!(content), schema, max_tokens).await
}

/// One question, one JSON answer that follows `schema`.
async fn complete(
    server: &server::Endpoint,
    system: &str,
    user: &str,
    schema: serde_json::Value,
) -> Result<String, String> {
    send(server, system, json!(user), Some(schema), 400).await
}

async fn send(
    server: &server::Endpoint,
    system: &str,
    user: serde_json::Value,
    schema: Option<serde_json::Value>,
    max_tokens: u32,
) -> Result<String, String> {
    let mut body = json!({
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user }
        ],
        "temperature": 0.1,
        "max_tokens": max_tokens,
        "chat_template_kwargs": { "enable_thinking": false }
    });
    if let Some(schema) = schema {
        body["response_format"] = json!({
            "type": "json_schema",
            "json_schema": { "name": "answer", "schema": schema }
        });
    }
    let resp = reqwest::Client::new()
        .post(format!("{}/v1/chat/completions", server.url))
        .bearer_auth(&server.key)
        .json(&body)
        .timeout(Duration::from_secs(180))
        .send()
        .await
        .map_err(|e| format!("couldn't reach the AI model: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "the AI model returned an error ({})",
            resp.status()
        ));
    }
    let value: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("the AI model's reply wasn't readable: {e}"))?;
    Ok(value["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default()
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_routes() {
        let r = parse_route(r#"{"skill":"oldest_files","reply":"Here are the oldest files."}"#)
            .unwrap();
        assert_eq!(r.skill, Some(Skill::OldestFiles));
        let none = parse_route(r#"{"skill":"none","reply":"I can't email files."}"#).unwrap();
        assert_eq!(none.skill, None);
        assert!(parse_route("not json").is_err());
    }
}
