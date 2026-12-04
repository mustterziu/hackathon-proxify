//! The LLM layer. Handlers call [`Agent::run`] with an [`AgentTask`] and
//! always get an [`Outcome`] back: the agent's answer, or the task's
//! deterministic fallback with the reason.

pub mod anthropic;
pub mod chaos;
pub mod client;
pub mod gateway;
pub mod openai;
pub mod scripted;
pub mod tasks;

pub use client::{Effort, LlmClient, LlmError};
pub use gateway::{Agent, AgentTask, FailureReason, Outcome, Policy, Source};
