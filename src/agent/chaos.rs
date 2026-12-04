//! A switch that makes the model misbehave on purpose, so failure handling
//! can be shown live instead of described.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use super::client::{LlmClient, LlmError, LlmRequest, LlmResponse};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChaosMode {
    #[default]
    Off,
    /// The call hangs until the gateway's time budget runs out.
    Timeout,
    /// The API answers 529 Overloaded.
    Overloaded,
    /// The model answers with broken JSON.
    Garbage,
    /// The model answers with valid JSON in the wrong shape.
    WrongShape,
}

impl ChaosMode {
    pub const ALL: [ChaosMode; 5] = [
        ChaosMode::Off,
        ChaosMode::Timeout,
        ChaosMode::Overloaded,
        ChaosMode::Garbage,
        ChaosMode::WrongShape,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ChaosMode::Off => "off",
            ChaosMode::Timeout => "timeout",
            ChaosMode::Overloaded => "overloaded",
            ChaosMode::Garbage => "garbage",
            ChaosMode::WrongShape => "wrong_shape",
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            ChaosMode::Off => "Calls go to the model as normal",
            ChaosMode::Timeout => "Calls hang until the time budget runs out",
            ChaosMode::Overloaded => "The API answers 529 Overloaded",
            ChaosMode::Garbage => "The model answers with broken JSON",
            ChaosMode::WrongShape => "The model answers JSON in the wrong shape",
        }
    }
}

impl fmt::Display for ChaosMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, thiserror::Error)]
#[error("unknown chaos mode {0:?}")]
pub struct UnknownChaosMode(String);

impl FromStr for ChaosMode {
    type Err = UnknownChaosMode;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|m| m.as_str() == s)
            .ok_or_else(|| UnknownChaosMode(s.to_owned()))
    }
}

/// Shared, cheap to clone, readable without a lock.
#[derive(Debug, Clone, Default)]
pub struct ChaosSwitch(Arc<AtomicU8>);

impl ChaosSwitch {
    pub fn get(&self) -> ChaosMode {
        ChaosMode::ALL[usize::from(self.0.load(Ordering::Relaxed))]
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "ALL has a handful of modes, far below u8::MAX"
    )]
    pub fn set(&self, mode: ChaosMode) {
        let index = ChaosMode::ALL
            .iter()
            .position(|m| *m == mode)
            .expect("every mode is in ALL");
        self.0.store(index as u8, Ordering::Relaxed);
    }
}

pub struct Chaos {
    inner: Arc<dyn LlmClient>,
    switch: ChaosSwitch,
}

impl Chaos {
    pub fn new(inner: Arc<dyn LlmClient>, switch: ChaosSwitch) -> Self {
        Self { inner, switch }
    }
}

#[async_trait]
impl LlmClient for Chaos {
    fn label(&self) -> String {
        match self.switch.get() {
            ChaosMode::Off => self.inner.label(),
            mode => format!("{} (chaos: {mode})", self.inner.label()),
        }
    }

    fn is_configured(&self) -> bool {
        self.inner.is_configured()
    }

    async fn complete(&self, request: &LlmRequest) -> Result<LlmResponse, LlmError> {
        let broken = |text: &str| {
            Ok(LlmResponse {
                text: text.into(),
                model: "chaos".into(),
            })
        };
        match self.switch.get() {
            ChaosMode::Off => self.inner.complete(request).await,
            ChaosMode::Timeout => std::future::pending().await,
            ChaosMode::Overloaded => Err(LlmError::Overloaded),
            ChaosMode::Garbage => broken(r#"{"skills": [{"name": "Rust", "lev"#),
            ChaosMode::WrongShape => broken(r#"{"answer": "I think you should learn Rust!"}"#),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_round_trips_every_mode() {
        let switch = ChaosSwitch::default();
        assert_eq!(switch.get(), ChaosMode::Off);
        for mode in ChaosMode::ALL {
            switch.set(mode);
            assert_eq!(switch.get(), mode);
            assert_eq!(mode.as_str().parse::<ChaosMode>().unwrap(), mode);
        }
    }
}
