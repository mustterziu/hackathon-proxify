//! The boundary to a language model. Everything above this trait is
//! provider-agnostic and testable with a scripted client.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub task: &'static str,
    pub system: String,
    pub user: String,
    /// JSON schema the answer must follow.
    pub schema: Value,
    pub max_tokens: u32,
    pub effort: Effort,
}

#[derive(Debug, Clone)]
pub struct LlmResponse {
    pub text: String,
    pub model: String,
}

/// Every way a model call can fail, as a value the caller must handle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum LlmError {
    #[error("no API key is configured")]
    NotConfigured,
    #[error("the model did not answer in time")]
    Timeout,
    #[error("could not reach the API: {0}")]
    Transport(String),
    #[error("rate limited by the API")]
    RateLimited,
    #[error("the API is overloaded")]
    Overloaded,
    #[error("the API returned HTTP {status} ({kind})")]
    Http { status: u16, kind: String },
    #[error("the model declined the request")]
    Refused,
    #[error("the answer was cut off before it finished")]
    Truncated,
    #[error("the response had no text in it")]
    Empty,
}

impl LlmError {
    /// Worth trying again straight away. Timeouts are not: the learner has
    /// already waited the full budget once.
    pub fn is_retryable(&self) -> bool {
        match self {
            // A cut-off or empty answer is often a one-off; a second try is cheap.
            LlmError::Transport(_)
            | LlmError::RateLimited
            | LlmError::Overloaded
            | LlmError::Truncated
            | LlmError::Empty => true,
            LlmError::Http { status, .. } => *status >= 500,
            LlmError::NotConfigured | LlmError::Timeout | LlmError::Refused => false,
        }
    }

    /// The API is down, slow or turning requests away. Only these count
    /// toward the circuit breaker: a refused, cut-off or empty answer means
    /// the API is up and this one request went wrong.
    pub fn is_outage(&self) -> bool {
        match self {
            LlmError::Timeout
            | LlmError::Transport(_)
            | LlmError::RateLimited
            | LlmError::Overloaded
            | LlmError::Http { .. } => true,
            LlmError::NotConfigured | LlmError::Refused | LlmError::Truncated | LlmError::Empty => {
                false
            }
        }
    }
}

#[async_trait]
pub trait LlmClient: Send + Sync {
    /// A short label for the status page, such as the model name.
    fn label(&self) -> String;

    /// Whether this client can ever succeed (false when no key is set).
    fn is_configured(&self) -> bool {
        true
    }

    async fn complete(&self, request: &LlmRequest) -> Result<LlmResponse, LlmError>;
}

/// The client used when no API key is set: every call fails fast with
/// [`LlmError::NotConfigured`], so the service runs on its fallbacks.
#[derive(Debug, Default)]
pub struct Offline;

#[async_trait]
impl LlmClient for Offline {
    fn label(&self) -> String {
        "offline (no API key)".into()
    }

    fn is_configured(&self) -> bool {
        false
    }

    async fn complete(&self, _request: &LlmRequest) -> Result<LlmResponse, LlmError> {
        Err(LlmError::NotConfigured)
    }
}
