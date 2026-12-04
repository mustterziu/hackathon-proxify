//! OpenAI over the Chat Completions API, as an alternative to Claude. Same
//! trait, same gateway: retries, repair, breaker and fallbacks don't change.

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use super::client::{LlmClient, LlmError, LlmRequest, LlmResponse};

pub const DEFAULT_MODEL: &str = "gpt-5-mini";
const DEFAULT_BASE_URL: &str = "https://api.openai.com";

pub struct OpenAiClient {
    http: reqwest::Client,
    api_key: String,
    model: String,
    base_url: String,
}

// Hand-written so the key can never end up in a log line.
impl fmt::Debug for OpenAiClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiClient")
            .field("model", &self.model)
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl OpenAiClient {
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
        })
    }

    #[must_use]
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// Reasoning models (the o-series and GPT-5 family) take an effort
    /// setting; older chat models reject it.
    fn is_reasoning_model(&self) -> bool {
        let m = self.model.as_str();
        m.starts_with("gpt-5")
            || (m.starts_with('o') && m[1..].starts_with(|c: char| c.is_ascii_digit()))
    }

    fn body(&self, request: &LlmRequest) -> Value {
        let mut body = json!({
            "model": self.model,
            "max_completion_tokens": request.max_tokens,
            "messages": [
                { "role": "system", "content": request.system },
                { "role": "user", "content": request.user },
            ],
            "response_format": {
                "type": "json_schema",
                "json_schema": {
                    "name": request.task,
                    "schema": request.schema,
                    "strict": is_strict(&request.schema),
                },
            },
        });
        if self.is_reasoning_model() {
            body["reasoning_effort"] = json!(request.effort);
        }
        body
    }
}

/// Strict structured output needs every object closed and every field
/// required. All our schemas are; if one ever isn't, ask without strict mode
/// rather than have every call fail. The local validator runs either way.
fn is_strict(schema: &Value) -> bool {
    match schema {
        Value::Object(map) => {
            let closed = match map.get("properties") {
                Some(Value::Object(props)) => {
                    let required: Vec<&str> = map
                        .get("required")
                        .and_then(Value::as_array)
                        .map(|r| r.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    map.get("additionalProperties") == Some(&Value::Bool(false))
                        && props.keys().all(|k| required.contains(&k.as_str()))
                }
                _ => true,
            };
            closed && map.values().all(is_strict)
        }
        Value::Array(items) => items.iter().all(is_strict),
        _ => true,
    }
}

#[derive(Deserialize)]
struct CompletionResponse {
    model: String,
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    finish_reason: Option<String>,
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    content: Option<String>,
    refusal: Option<String>,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    #[serde(rename = "type")]
    kind: Option<String>,
    code: Option<String>,
}

/// Maps an error status and body to an [`LlmError`]. A 429 for an empty
/// quota is not a rate limit: retrying won't help, so it isn't retryable.
fn error_for(status: StatusCode, body: &str) -> LlmError {
    let detail = serde_json::from_str::<ErrorBody>(body)
        .ok()
        .map(|b| b.error);
    let kind = detail
        .as_ref()
        .and_then(|d| d.code.clone().or_else(|| d.kind.clone()))
        .unwrap_or_else(|| "unknown".into());
    match status {
        StatusCode::TOO_MANY_REQUESTS if kind == "insufficient_quota" => {
            LlmError::Http { status: 429, kind }
        }
        StatusCode::TOO_MANY_REQUESTS => LlmError::RateLimited,
        StatusCode::SERVICE_UNAVAILABLE => LlmError::Overloaded,
        s => LlmError::Http {
            status: s.as_u16(),
            kind,
        },
    }
}

fn read_completion(completion: CompletionResponse) -> Result<LlmResponse, LlmError> {
    let choice = completion
        .choices
        .into_iter()
        .next()
        .ok_or(LlmError::Empty)?;
    if choice.message.refusal.is_some() {
        return Err(LlmError::Refused);
    }
    match choice.finish_reason.as_deref() {
        Some("length") => return Err(LlmError::Truncated),
        Some("content_filter") => return Err(LlmError::Refused),
        _ => {}
    }
    let text = choice.message.content.unwrap_or_default();
    if text.trim().is_empty() {
        return Err(LlmError::Empty);
    }
    Ok(LlmResponse {
        text,
        model: completion.model,
    })
}

#[async_trait]
impl LlmClient for OpenAiClient {
    fn label(&self) -> String {
        format!("OpenAI {}", self.model)
    }

    async fn complete(&self, request: &LlmRequest) -> Result<LlmResponse, LlmError> {
        let response = self
            .http
            .post(format!("{}/v1/chat/completions", self.base_url))
            .bearer_auth(&self.api_key)
            .json(&self.body(request))
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    LlmError::Timeout
                } else {
                    LlmError::Transport(e.without_url().to_string())
                }
            })?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(error_for(status, &body));
        }
        let completion: CompletionResponse = response
            .json()
            .await
            .map_err(|e| LlmError::Transport(e.without_url().to_string()))?;
        read_completion(completion)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::client::Effort;

    fn request() -> LlmRequest {
        LlmRequest {
            task: "make_quiz",
            system: "sys".into(),
            user: "user".into(),
            schema: json!({
                "type": "object",
                "properties": {"questions": {"type": "array", "items": {"type": "string"}}},
                "required": ["questions"],
                "additionalProperties": false
            }),
            max_tokens: 100,
            effort: Effort::Low,
        }
    }

    fn client(model: &str) -> OpenAiClient {
        OpenAiClient::new("sk-secret".into(), model.into()).unwrap()
    }

    #[test]
    fn debug_output_hides_the_key() {
        let debug = format!("{:?}", client(DEFAULT_MODEL));
        assert!(!debug.contains("sk-secret"));
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn body_asks_for_strict_json_and_effort_only_where_supported() {
        let body = client("gpt-5-mini").body(&request());
        assert_eq!(body["response_format"]["json_schema"]["strict"], true);
        assert_eq!(body["response_format"]["json_schema"]["name"], "make_quiz");
        assert_eq!(body["reasoning_effort"], "low");
        assert!(
            client("gpt-4.1")
                .body(&request())
                .get("reasoning_effort")
                .is_none()
        );
        assert!(client("o4-mini").is_reasoning_model());
    }

    #[test]
    fn open_schemas_are_sent_without_strict_mode() {
        let mut req = request();
        req.schema = json!({
            "type": "object",
            "properties": {"a": {"type": "string"}, "b": {"type": "string"}},
            "required": ["a"],
            "additionalProperties": false
        });
        assert!(!is_strict(&req.schema));
        assert_eq!(
            client(DEFAULT_MODEL).body(&req)["response_format"]["json_schema"]["strict"],
            false
        );
    }

    #[test]
    fn errors_map_to_the_right_variants() {
        let quota = r#"{"error":{"type":"insufficient_quota","code":"insufficient_quota"}}"#;
        let err = error_for(StatusCode::TOO_MANY_REQUESTS, quota);
        assert!(!err.is_retryable(), "an empty quota is not worth retrying");
        assert_eq!(
            error_for(StatusCode::TOO_MANY_REQUESTS, "{}"),
            LlmError::RateLimited
        );
        assert_eq!(
            error_for(StatusCode::SERVICE_UNAVAILABLE, ""),
            LlmError::Overloaded
        );
        let auth = r#"{"error":{"type":"invalid_request_error","code":"invalid_api_key"}}"#;
        assert_eq!(
            error_for(StatusCode::UNAUTHORIZED, auth),
            LlmError::Http {
                status: 401,
                kind: "invalid_api_key".into()
            }
        );
    }

    #[test]
    fn refusals_and_cut_off_answers_are_errors() {
        let parse = |raw: &str| read_completion(serde_json::from_str(raw).unwrap());
        let ok = parse(
            r#"{"model":"m","choices":[{"finish_reason":"stop","message":{"content":"{}","refusal":null}}]}"#,
        );
        assert_eq!(ok.unwrap().text, "{}");
        let refused = parse(
            r#"{"model":"m","choices":[{"finish_reason":"stop","message":{"content":null,"refusal":"no"}}]}"#,
        );
        assert_eq!(refused.unwrap_err(), LlmError::Refused);
        let cut = parse(
            r#"{"model":"m","choices":[{"finish_reason":"length","message":{"content":"{\"a\"","refusal":null}}]}"#,
        );
        assert_eq!(cut.unwrap_err(), LlmError::Truncated);
    }

    /// The whole HTTP round trip against a local stand-in for the API.
    #[tokio::test]
    async fn talks_to_a_compatible_server() {
        use axum::{Json, Router, http::HeaderMap, routing::post};

        let app = Router::new().route(
            "/v1/chat/completions",
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], "Bearer sk-secret");
                assert_eq!(body["model"], "gpt-5-mini");
                Json(json!({
                    "model": "gpt-5-mini-2025-08-07",
                    "choices": [{"finish_reason": "stop", "message": {"content": "{\"questions\":[]}", "refusal": null}}]
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = client("gpt-5-mini").with_base_url(format!("http://{addr}"));
        let reply = client.complete(&request()).await.unwrap();
        assert_eq!(reply.text, "{\"questions\":[]}");
        assert_eq!(reply.model, "gpt-5-mini-2025-08-07");
    }
}
