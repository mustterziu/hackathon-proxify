//! HTML pages. Handlers stay thin: parse the form, call the app layer,
//! build a view, render. One module per area of the UI.

mod learner;
mod onboarding;
mod reorder;
mod steps;
mod tools;

pub use learner::{
    add_gap, delete_learner, edit_details, learner, profile, remove_gap, remove_skill,
    reset_progress, restore_gap, set_goal, set_minutes, set_skill,
};
pub use onboarding::{create_learner, demo, home, intake, new_learner};
pub use reorder::{apply_move, argue, move_form};
pub use steps::{answers, complete, log_minutes, quiz, reopen, step};
pub use tools::{agent_status, clock, reset_agent, set_chaos};

use askama::Template;
use axum::Form;
use axum::response::{Html, IntoResponse, Redirect, Response};

use super::error::WebError;
use crate::app::Snapshot;
use crate::domain::level::Level;
use crate::domain::path::StepKey;
use crate::domain::profile::ProfileId;
use crate::store::Learner;

type PageResult = Result<Response, WebError>;

fn render(page: impl Template) -> PageResult {
    Ok(Html(page.render()?).into_response())
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "handlers end with `return to(..)`, so it returns what they return"
)]
fn to(path: impl AsRef<str>) -> PageResult {
    Ok(Redirect::to(path.as_ref()).into_response())
}

/// A urlencoded form, keeping repeated fields (several `skill=` rows).
pub struct Fields(Vec<(String, String)>);

impl Fields {
    fn get(&self, name: &str) -> &str {
        self.0
            .iter()
            .find(|(k, _)| k == name)
            .map_or("", |(_, v)| v.trim())
    }

    fn all(&self, name: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter(|(k, _)| k == name)
            .map(|(_, v)| v.trim())
            .collect()
    }

    fn level(&self, name: &str) -> Level {
        Level::saturating(self.get(name).parse().unwrap_or(3))
    }
}

type FormFields = Form<Vec<(String, String)>>;

fn fields(Form(pairs): FormFields) -> Fields {
    Fields(pairs)
}

/// The next open step on the path, as (key, label).
fn next_up(learner: &Learner, snapshot: &Snapshot) -> Option<(String, String)> {
    learner
        .journey
        .next_step(&snapshot.path)
        .map(|s| (s.key.to_string(), snapshot.step_label(s.key)))
}

fn to_done(id: ProfileId, key: StepKey) -> PageResult {
    to(format!("/learners/{id}?done={key}"))
}

const MAX_NAME: usize = 80;
const MAX_SUMMARY: usize = 400;

/// Trims and cuts free text to at most `max` characters.
fn clip(text: &str, max: usize) -> &str {
    let text = text.trim();
    text.char_indices()
        .nth(max)
        .map_or(text, |(i, _)| &text[..i])
}

fn back(id: ProfileId) -> PageResult {
    to(format!("/learners/{id}"))
}
