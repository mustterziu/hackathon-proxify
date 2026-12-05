//! The one door every agent feature goes through.
//!
//! A call gets a time budget, a retry for transient errors, one repair round
//! when the answer doesn't parse or validate, and a circuit breaker that stops
//! hammering a failing API. Whatever happens, the caller gets a value back:
//! the agent's answer, or the task's deterministic fallback with the reason.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;

use super::client::{Effort, LlmClient, LlmError, LlmRequest};

/// A piece of work for the model, with everything needed to do without it.
pub trait AgentTask {
    type Output: DeserializeOwned;

    /// Short name for logs and the status page.
    const NAME: &'static str;

    fn system_prompt(&self) -> String;
    fn user_prompt(&self) -> String;
    /// JSON schema of [`Self::Output`], sent as the structured output format.
    fn schema(&self) -> Value;

    fn effort(&self) -> Effort {
        Effort::Low
    }

    fn max_tokens(&self) -> u32 {
        8_000
    }

    /// Checks and cleans the model's answer. LLM output is untrusted: unknown
    /// skills, out-of-range levels and empty text are caught here. The error
    /// text is sent back to the model in the repair round.
    fn validate(&self, output: Self::Output) -> Result<Self::Output, String>;

    /// The answer to give when the model can't: never empty, never an error.
    fn fallback(&self) -> Self::Output;
}

#[derive(Debug, Clone)]
pub struct Policy {
    pub timeout: Duration,
    pub max_attempts: u32,
    pub backoff: Duration,
    pub breaker_threshold: u32,
    pub breaker_cooldown: Duration,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            max_attempts: 2,
            backoff: Duration::from_millis(400),
            breaker_threshold: 3,
            breaker_cooldown: Duration::from_mins(1),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum FailureReason {
    #[error("the agent is off because no API key is set")]
    NotConfigured,
    #[error("the agent is paused after repeated failures, retrying in {0}s")]
    CircuitOpen(u64),
    #[error("{0}")]
    Llm(LlmError),
    #[error("the answer didn't pass validation: {0}")]
    Invalid(String),
}

/// Where a value came from. Shown next to every agent-backed result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    Agent {
        model: String,
        attempts: u32,
        latency_ms: u64,
    },
    Fallback {
        reason: FailureReason,
        attempts: u32,
        latency_ms: u64,
    },
}

impl Source {
    pub fn is_agent(&self) -> bool {
        matches!(self, Source::Agent { .. })
    }

    /// One line for the UI badge tooltip.
    pub fn explain(&self) -> String {
        match self {
            Source::Agent {
                model,
                attempts,
                latency_ms,
            } => {
                let retry = if *attempts > 1 {
                    format!(", after {attempts} attempts")
                } else {
                    String::new()
                };
                format!(
                    "Written by {model} in {:.1}s{retry}",
                    Duration::from_millis(*latency_ms).as_secs_f64()
                )
            }
            Source::Fallback { reason, .. } => format!("Built-in answer: {reason}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Outcome<T> {
    pub value: T,
    pub source: Source,
}

impl<T> Outcome<T> {
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Outcome<U> {
        Outcome {
            value: f(self.value),
            source: self.source,
        }
    }
}

/// One finished agent call, for the status page.
#[derive(Debug, Clone, Serialize)]
pub struct CallRecord {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub task: &'static str,
    pub source: Source,
    /// What happened on each attempt, in order.
    pub attempts: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BreakerState {
    Closed { failures: u32 },
    Open { retry_in_secs: u64 },
    HalfOpen,
}

#[derive(Debug, Clone, Copy)]
enum Breaker {
    Closed { failures: u32 },
    Open { until: Instant },
    HalfOpen,
}

impl Breaker {
    fn admit(&mut self, now: Instant) -> Result<(), FailureReason> {
        match *self {
            Breaker::Open { until } if now < until => Err(FailureReason::CircuitOpen(
                until.duration_since(now).as_secs().max(1),
            )),
            Breaker::Open { .. } => {
                *self = Breaker::HalfOpen;
                Ok(())
            }
            Breaker::Closed { .. } | Breaker::HalfOpen => Ok(()),
        }
    }

    fn succeed(&mut self) {
        *self = Breaker::Closed { failures: 0 };
    }

    fn fail(&mut self, now: Instant, policy: &Policy) {
        *self = match *self {
            Breaker::Closed { failures } if failures + 1 < policy.breaker_threshold => {
                Breaker::Closed {
                    failures: failures + 1,
                }
            }
            _ => Breaker::Open {
                until: now + policy.breaker_cooldown,
            },
        };
    }

    fn state(&self, now: Instant) -> BreakerState {
        match *self {
            Breaker::Closed { failures } => BreakerState::Closed { failures },
            Breaker::Open { until } if now < until => BreakerState::Open {
                retry_in_secs: until.duration_since(now).as_secs().max(1),
            },
            Breaker::Open { .. } | Breaker::HalfOpen => BreakerState::HalfOpen,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentStatus {
    pub client: String,
    pub configured: bool,
    pub breaker: BreakerState,
    pub timeout_secs: u64,
}

const JOURNAL_SIZE: usize = 50;

pub struct Agent {
    client: Arc<dyn LlmClient>,
    policy: Policy,
    breaker: Mutex<Breaker>,
    journal: Mutex<VecDeque<CallRecord>>,
}

/// Models sometimes wrap JSON in a code fence or a sentence even when asked
/// not to. Take the outermost object and let serde judge it.
fn extract_json(text: &str) -> &str {
    match (text.find('{'), text.rfind('}')) {
        (Some(start), Some(end)) if start < end => &text[start..=end],
        _ => text.trim(),
    }
}

impl Agent {
    pub fn new(client: Arc<dyn LlmClient>, policy: Policy) -> Self {
        Self {
            client,
            policy,
            breaker: Mutex::new(Breaker::Closed { failures: 0 }),
            journal: Mutex::new(VecDeque::with_capacity(JOURNAL_SIZE)),
        }
    }

    pub fn status(&self) -> AgentStatus {
        AgentStatus {
            client: self.client.label(),
            configured: self.client.is_configured(),
            breaker: self.lock_breaker().state(Instant::now()),
            timeout_secs: self.policy.timeout.as_secs(),
        }
    }

    /// Recent calls, newest first.
    pub fn journal(&self) -> Vec<CallRecord> {
        self.journal
            .lock()
            .expect("journal lock poisoned")
            .iter()
            .cloned()
            .collect()
    }

    /// Closes the breaker, for the status page's "try again now" button.
    pub fn reset(&self) {
        self.lock_breaker().succeed();
    }

    fn lock_breaker(&self) -> std::sync::MutexGuard<'_, Breaker> {
        self.breaker.lock().expect("breaker lock poisoned")
    }

    fn record(&self, task: &'static str, source: &Source, attempts: Vec<String>) {
        match source {
            Source::Agent { latency_ms, .. } => {
                tracing::info!(task, latency_ms, "agent call succeeded");
            }
            Source::Fallback { reason, .. } => {
                tracing::warn!(task, %reason, "agent call fell back");
            }
        }
        let mut journal = self.journal.lock().expect("journal lock poisoned");
        if journal.len() == JOURNAL_SIZE {
            journal.pop_back();
        }
        journal.push_front(CallRecord {
            at: OffsetDateTime::now_utc(),
            task,
            source: source.clone(),
            attempts,
        });
    }

    pub async fn run<T: AgentTask>(&self, task: &T) -> Outcome<T::Output> {
        let started = Instant::now();
        let mut notes = Vec::new();

        let admitted = if self.client.is_configured() {
            self.lock_breaker().admit(started)
        } else {
            Err(FailureReason::NotConfigured)
        };
        if let Err(reason) = admitted {
            notes.push(format!("not attempted: {reason}"));
            return self.fall_back(task, reason, 0, started, notes);
        }

        let base_prompt = task.user_prompt();
        let mut prompt = base_prompt.clone();
        let mut attempts = 0;
        let reason = loop {
            attempts += 1;
            let request = LlmRequest {
                task: T::NAME,
                system: task.system_prompt(),
                user: prompt.clone(),
                schema: task.schema(),
                max_tokens: task.max_tokens(),
                effort: task.effort(),
            };
            let answer = tokio::time::timeout(self.policy.timeout, self.client.complete(&request))
                .await
                .unwrap_or(Err(LlmError::Timeout));
            let can_retry = attempts < self.policy.max_attempts;

            match answer {
                Ok(response) => {
                    let parsed = serde_json::from_str::<T::Output>(extract_json(&response.text))
                        .map_err(|e| format!("the JSON didn't match the schema ({e})"))
                        .and_then(|output| task.validate(output));
                    match parsed {
                        Ok(value) => {
                            notes.push(format!("attempt {attempts}: ok"));
                            self.lock_breaker().succeed();
                            let source = Source::Agent {
                                model: response.model,
                                attempts,
                                latency_ms: elapsed_ms(started),
                            };
                            self.record(T::NAME, &source, notes);
                            return Outcome { value, source };
                        }
                        Err(problem) => {
                            notes.push(format!("attempt {attempts}: rejected, {problem}"));
                            if !can_retry {
                                break FailureReason::Invalid(problem);
                            }
                            prompt = format!(
                                "{base_prompt}\n\nYour previous answer was rejected: {problem}\n\
                                 Answer again with JSON that follows the schema exactly."
                            );
                        }
                    }
                }
                Err(error) => {
                    notes.push(format!("attempt {attempts}: {error}"));
                    if !(can_retry && error.is_retryable()) {
                        break FailureReason::Llm(error);
                    }
                    tokio::time::sleep(self.policy.backoff * attempts).await;
                }
            }
        };

        // The breaker guards against a dead API, not a bad answer. When the
        // API did answer, this task falls back alone and the others keep the model.
        let mut breaker = self.lock_breaker();
        if matches!(&reason, FailureReason::Llm(error) if error.is_outage()) {
            breaker.fail(Instant::now(), &self.policy);
        } else {
            breaker.succeed();
        }
        drop(breaker);
        self.fall_back(task, reason, attempts, started, notes)
    }

    fn fall_back<T: AgentTask>(
        &self,
        task: &T,
        reason: FailureReason,
        attempts: u32,
        started: Instant,
        notes: Vec<String>,
    ) -> Outcome<T::Output> {
        let source = Source::Fallback {
            reason,
            attempts,
            latency_ms: elapsed_ms(started),
        };
        self.record(T::NAME, &source, notes);
        Outcome {
            value: task.fallback(),
            source,
        }
    }
}

fn elapsed_ms(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::chaos::{Chaos, ChaosMode, ChaosSwitch};
    use crate::agent::client::Offline;
    use crate::agent::scripted::Scripted;
    use serde::Deserialize;
    use serde_json::json;

    #[derive(Debug, Deserialize, PartialEq)]
    struct Echo {
        word: String,
    }

    struct EchoTask;

    impl AgentTask for EchoTask {
        type Output = Echo;
        const NAME: &'static str = "echo";

        fn system_prompt(&self) -> String {
            "Echo.".into()
        }
        fn user_prompt(&self) -> String {
            "Say a word.".into()
        }
        fn schema(&self) -> Value {
            json!({"type": "object"})
        }
        fn validate(&self, output: Echo) -> Result<Echo, String> {
            if output.word.is_empty() {
                Err("word is empty".into())
            } else {
                Ok(output)
            }
        }
        fn fallback(&self) -> Echo {
            Echo {
                word: "fallback".into(),
            }
        }
    }

    fn fast_policy() -> Policy {
        Policy {
            timeout: Duration::from_millis(100),
            backoff: Duration::from_millis(1),
            breaker_cooldown: Duration::from_millis(200),
            ..Policy::default()
        }
    }

    fn agent(client: impl LlmClient + 'static) -> Agent {
        Agent::new(Arc::new(client), fast_policy())
    }

    #[tokio::test]
    async fn good_answer_comes_from_the_agent() {
        let agent = agent(Scripted::replies([Ok(r#"{"word":"hi"}"#.into())]));
        let outcome = agent.run(&EchoTask).await;
        assert_eq!(outcome.value.word, "hi");
        assert!(matches!(outcome.source, Source::Agent { attempts: 1, .. }));
        assert_eq!(agent.journal().len(), 1);
    }

    #[tokio::test]
    async fn json_wrapped_in_prose_is_accepted() {
        let agent = agent(Scripted::replies([Ok(
            "Sure! ```json\n{\"word\":\"hi\"}\n```".into(),
        )]));
        assert_eq!(agent.run(&EchoTask).await.value.word, "hi");
    }

    #[tokio::test]
    async fn transient_errors_are_retried() {
        let agent = agent(Scripted::replies([
            Err(LlmError::Overloaded),
            Ok(r#"{"word":"hi"}"#.into()),
        ]));
        let outcome = agent.run(&EchoTask).await;
        assert!(matches!(outcome.source, Source::Agent { attempts: 2, .. }));
    }

    #[tokio::test]
    async fn invalid_answers_get_one_repair_round_with_the_problem() {
        let client = Arc::new(Scripted::replies([
            Ok(r#"{"word":""}"#.into()),
            Ok(r#"{"word":"fixed"}"#.into()),
        ]));
        let agent = Agent::new(client.clone(), fast_policy());
        let outcome = agent.run(&EchoTask).await;
        assert_eq!(outcome.value.word, "fixed");
        let second = &client.seen()[1];
        assert!(second.user.contains("word is empty"), "{}", second.user);
    }

    #[tokio::test]
    async fn persistent_garbage_falls_back() {
        let agent = agent(Scripted::replies([Ok("{oops".into()), Ok("{oops".into())]));
        let outcome = agent.run(&EchoTask).await;
        assert_eq!(outcome.value.word, "fallback");
        assert!(matches!(
            outcome.source,
            Source::Fallback {
                reason: FailureReason::Invalid(_),
                attempts: 2,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn timeouts_fall_back_without_a_retry() {
        let switch = ChaosSwitch::default();
        switch.set(ChaosMode::Timeout);
        let agent = agent(Chaos::new(Arc::new(Scripted::replies([])), switch));
        let outcome = agent.run(&EchoTask).await;
        assert!(matches!(
            outcome.source,
            Source::Fallback {
                reason: FailureReason::Llm(LlmError::Timeout),
                attempts: 1,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn no_api_key_means_no_call_at_all() {
        let agent = agent(Offline);
        let outcome = agent.run(&EchoTask).await;
        assert!(matches!(
            outcome.source,
            Source::Fallback {
                reason: FailureReason::NotConfigured,
                attempts: 0,
                ..
            }
        ));
        // A missing key isn't an outage: the breaker stays closed.
        assert_eq!(agent.status().breaker, BreakerState::Closed { failures: 0 });
    }

    #[tokio::test]
    async fn breaker_opens_after_repeated_failures_and_recovers() {
        let switch = ChaosSwitch::default();
        switch.set(ChaosMode::Overloaded);
        let inner = Arc::new(Scripted::responder(|_| Ok(r#"{"word":"back"}"#.into())));
        let client = Arc::new(Chaos::new(inner.clone(), switch.clone()));
        let agent = Agent::new(client, fast_policy());

        for _ in 0..3 {
            agent.run(&EchoTask).await;
        }
        let calls_before = inner.seen().len();
        let outcome = agent.run(&EchoTask).await;
        assert!(matches!(
            outcome.source,
            Source::Fallback {
                reason: FailureReason::CircuitOpen(_),
                attempts: 0,
                ..
            }
        ));
        assert_eq!(
            inner.seen().len(),
            calls_before,
            "open breaker makes no call"
        );
        assert!(matches!(agent.status().breaker, BreakerState::Open { .. }));

        switch.set(ChaosMode::Off);
        tokio::time::sleep(Duration::from_millis(250)).await;
        let outcome = agent.run(&EchoTask).await;
        assert_eq!(outcome.value.word, "back");
        assert_eq!(agent.status().breaker, BreakerState::Closed { failures: 0 });
    }

    #[tokio::test]
    async fn bad_answers_do_not_open_the_breaker() {
        let client = Arc::new(Scripted::responder(|_| Ok("{oops".into())));
        let agent = Agent::new(client.clone(), fast_policy());

        for _ in 0..4 {
            let outcome = agent.run(&EchoTask).await;
            assert!(matches!(
                outcome.source,
                Source::Fallback {
                    reason: FailureReason::Invalid(_),
                    ..
                }
            ));
        }
        // Every call reached the model: two attempts each, none skipped.
        assert_eq!(client.seen().len(), 8);
        assert_eq!(agent.status().breaker, BreakerState::Closed { failures: 0 });
    }

    #[tokio::test]
    async fn refusals_are_not_retried() {
        let client = Arc::new(Scripted::replies([Err(LlmError::Refused)]));
        let agent = Agent::new(client.clone(), fast_policy());
        let outcome = agent.run(&EchoTask).await;
        assert_eq!(outcome.value.word, "fallback");
        assert_eq!(client.seen().len(), 1);
        // The API answered, so it isn't an outage.
        assert_eq!(agent.status().breaker, BreakerState::Closed { failures: 0 });
    }

    #[test]
    fn extract_json_finds_the_object() {
        assert_eq!(extract_json("x {\"a\":{}} y"), "{\"a\":{}}");
        assert_eq!(extract_json("  nope "), "nope");
    }
}
