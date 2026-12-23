//! Talks to the local llama-server (llama.cpp).
//!
//! The model never plans file operations itself. For a typed request it only
//! picks which built-in skill fits, through a JSON schema that llama.cpp enforces
//! while decoding, so the reply is always valid. The skill then builds the plan,
//! the policy checks it, and the user previews it before anything runs.

pub mod prompts;
pub mod server;

use crate::skills::Skill;
use serde::Deserialize;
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
    json!({
        "type": "object",
        "properties": {
            "skill": {
                "type": "string",
                "enum": ["sort_by_type", "group_by_month", "rename_screenshots", "largest_files", "oldest_files", "none"]
            },
            "reply": { "type": "string", "maxLength": 200 }
        },
        "required": ["skill", "reply"]
    })
}

pub fn parse_route(content: &str) -> Result<Route, String> {
    let raw: RawRoute = serde_json::from_str(content.trim())
        .map_err(|e| format!("the model's reply wasn't valid: {e}"))?;
    let skill = match raw.skill.as_str() {
        "sort_by_type" => Some(Skill::SortByType),
        "group_by_month" => Some(Skill::GroupByMonth),
        "rename_screenshots" => Some(Skill::RenameScreenshots),
        "largest_files" => Some(Skill::LargestFiles),
        "oldest_files" => Some(Skill::OldestFiles),
        _ => None,
    };
    Ok(Route {
        skill,
        reply: raw.reply,
    })
}

/// Ask the model which skill fits `request`. `context` is a short description of
/// the folder (counts by type and a few names), never file contents.
pub async fn route(
    server: &server::Endpoint,
    request: &str,
    context: &str,
) -> Result<(Route, String), String> {
    let body = json!({
        "messages": [
            { "role": "system", "content": prompts::ROUTER_PROMPT },
            { "role": "user", "content": format!("Folder: {context}\n\nRequest: {request}") }
        ],
        "temperature": 0.1,
        "max_tokens": 200,
        "chat_template_kwargs": { "enable_thinking": false },
        "response_format": {
            "type": "json_schema",
            "json_schema": { "name": "route", "schema": route_schema() }
        }
    });
    let resp = reqwest::Client::new()
        .post(format!("{}/v1/chat/completions", server.url))
        .bearer_auth(&server.key)
        .json(&body)
        .timeout(Duration::from_secs(90))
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
    let content = value["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    Ok((parse_route(&content)?, content))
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
