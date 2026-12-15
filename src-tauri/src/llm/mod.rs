//! Client for the local llama-server sidecar (llama.cpp).
//!
//! The server is started by the Tauri shell plugin on 127.0.0.1 and a random port.
//! Requests use the OpenAI-compatible `/v1/chat/completions` endpoint with a JSON
//! schema so the model can only return a valid [`crate::agent::Plan`].

pub mod prompts;

#[derive(Debug, Clone)]
pub struct LlmConfig {
    pub base_url: String,
    pub model: String,
    pub temperature: f32,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            base_url: "http://127.0.0.1:8080".into(),
            model: "qwen3-4b-q4_k_m".into(),
            temperature: 0.2,
        }
    }
}

// TODO(v0.1): start the sidecar, wait for /health, and implement `request_plan`
// with an HTTP client (e.g. reqwest) using `prompts::SYSTEM_PROMPT`.
