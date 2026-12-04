//! Claude over the Messages API. There is no official Rust SDK, so this is a
//! small typed client over `reqwest`.

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::json;

use super::client::{LlmClient, LlmError, LlmRequest, LlmResponse};

pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
const API_VERSION: &str = "2026-10-21";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

pub struct AnthropicClient {
    http: reqwest::Client,
    api_key: String,
    model: String,
    base_url: String,
    refusal_fallback: bool,
}

// Hand-written so the key can never end up in a log line.
impl fmt::Debug for AnthropicClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnthropicClient")
            .field("model", &self.model)
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl AnthropicClient {
    pub fn new(api_key: String, model: String) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            // A hard ceiling. The agent gateway applies its own, shorter budget.
            .timeout(Duration::from_mins(2))
            .connect_timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            http,
            api_key,
            model,
            base_url: DEFAULT_BASE_URL.into(),
            refusal_fallback: true,
        })
    }

    #[must_use]
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// Server-side fallback to another model when this one declines. On by
    /// default; turn it off if the account doesn't have the beta.
    #[must_use]
    pub fn with_refusal_fallback(mut self, enabled: bool) -> Self {
        self.refusal_fallback = enabled;
        self
    }
}

#[derive(Deserialize)]
struct MessagesResponse {
    model: String,
    stop_reason: Option<String>,
    content: Vec<ContentBlock>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ContentBlock {
    Text {
        text: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    #[serde(rename = "type")]
    kind: String,
}

#[async_trait]
impl LlmClient for AnthropicClient {
    fn label(&self) -> String {
        format!("Anthropic {}", self.model)
    }

    async fn complete(&self, request: &LlmRequest) -> Result<LlmResponse, LlmError> {
        let mut body = json!({
            "model": self.model,
            "max_tokens": request.max_tokens,
            "system": request.system,
            "messages": [{ "role": "user", "content": request.user }],
            "output_config": {
                "effort": request.effort,
                "format": { "type": "json_schema", "schema": request.schema },
            },
        });
        let mut call = self
            .http
            .post(format!("{}/v1/messages", self.base_url))
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", API_VERSION);
        if self.refusal_fallback {
            body["fallbacks"] = json!("default");
            call = call.header("anthropic-beta", FALLBACK_BETA);
        }

        let response = call.json(&body).send().await.map_err(|e| {
            if e.is_timeout() {
                LlmError::Timeout
            } else {
                LlmError::Transport(e.without_url().to_string())
            }
        })?;

        let status = response.status();
        if !status.is_success() {
            return Err(match status {
                StatusCode::TOO_MANY_REQUESTS => LlmError::RateLimited,
                s if s.as_u16() == 529 => LlmError::Overloaded,
                s => {
                    let kind = response
                        .json::<ErrorBody>()
                        .await
                        .map_or_else(|_| "unknown".into(), |b| b.error.kind);
                    LlmError::Http {
                        status: s.as_u16(),
                        kind,
                    }
                }
            });
        }

        let message: MessagesResponse = response
            .json()
            .await
            .map_err(|e| LlmError::Transport(e.without_url().to_string()))?;
        match message.stop_reason.as_deref() {
            Some("refusal") => return Err(LlmError::Refused),
            Some("max_tokens") => return Err(LlmError::Truncated),
            _ => {}
        }
        let text: String = message
            .content
            .into_iter()
            .filter_map(|block| match block {
                ContentBlock::Text { text } => Some(text),
                ContentBlock::Other => None,
            })
            .collect();
        if text.trim().is_empty() {
            return Err(LlmError::Empty);
        }
        Ok(LlmResponse {
            text,
            model: message.model,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_hides_the_key() {
        let client = AnthropicClient::new("sk-secret".into(), DEFAULT_MODEL.into()).unwrap();
        let debug = format!("{client:?}");
        assert!(!debug.contains("sk-secret"));
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn response_parsing_skips_thinking_blocks() {
        let raw = r#"{"model":"m","stop_reason":"end_turn","content":[
            {"type":"thinking","thinking":""},{"type":"text","text":"{\"a\":1}"}]}"#;
        let parsed: MessagesResponse = serde_json::from_str(raw).unwrap();
        assert!(matches!(parsed.content[0], ContentBlock::Other));
        assert!(matches!(&parsed.content[1], ContentBlock::Text { text } if text == "{\"a\":1}"));
    }
}
