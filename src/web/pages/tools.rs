//! The agent status page, the chaos switch and the demo clock.

use axum::extract::State;

use crate::agent::chaos::ChaosMode;
use crate::agent::gateway::BreakerState;
use crate::app::{App, AppError};
use crate::web::views::{AgentPage, CallRow, Chrome, ModeRow};

use super::{FormFields, PageResult, fields, render, to};

pub async fn agent_status(State(app): State<App>) -> PageResult {
    let status = app.agent.status();
    let (breaker, breaker_open) = match status.breaker {
        BreakerState::Closed { failures: 0 } => ("Closed: calls go through".to_owned(), false),
        BreakerState::Closed { failures } => (
            format!(
                "Closed, {failures} recent failure{}",
                if failures == 1 { "" } else { "s" }
            ),
            false,
        ),
        BreakerState::Open { retry_in_secs } => (
            format!("Open: using built-in answers, next try in {retry_in_secs}s"),
            true,
        ),
        BreakerState::HalfOpen => ("Half-open: the next call is a trial".to_owned(), false),
    };
    let chaos = app.chaos.get();
    render(AgentPage {
        chrome: Chrome::new(&app, "/agent"),
        client: status.client,
        configured: status.configured,
        breaker,
        breaker_open,
        timeout_secs: status.timeout_secs,
        modes: ChaosMode::ALL
            .iter()
            .map(|m| ModeRow {
                value: m.as_str(),
                description: m.describe(),
                active: *m == chaos,
            })
            .collect(),
        calls: app.agent.journal().iter().map(CallRow::from).collect(),
    })
}

pub async fn set_chaos(State(app): State<App>, form: FormFields) -> PageResult {
    let mode = fields(form)
        .get("mode")
        .parse::<ChaosMode>()
        .map_err(|e| AppError::BadRequest(e.to_string()))?;
    app.chaos.set(mode);
    tracing::info!(%mode, "chaos mode changed");
    to("/agent")
}

pub async fn reset_agent(State(app): State<App>) -> PageResult {
    app.agent.reset();
    to("/agent")
}

/// Only local paths, so the form can't be used as an open redirect.
fn safe_back(path: &str) -> &str {
    if path.starts_with('/') && !path.starts_with("//") {
        path
    } else {
        "/"
    }
}

pub async fn clock(State(app): State<App>, form: FormFields) -> PageResult {
    let form = fields(form);
    match form.get("action") {
        "advance" => app.clock.advance(1),
        _ => app.clock.reset(),
    }
    to(safe_back(form.get("back")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_links_stay_on_site() {
        assert_eq!(safe_back("/learners/1"), "/learners/1");
        assert_eq!(safe_back("//evil.example"), "/");
        assert_eq!(safe_back("https://evil.example"), "/");
    }
}
