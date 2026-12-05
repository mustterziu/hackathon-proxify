//! Moving a step: the hard rules from the planner, then the agent's argument.

use axum::extract::{Path, State};

use crate::agent::tasks::debate::{ArgueOrder, MoveFacts, Verdict};
use crate::app::{App, AppError, format_minutes};
use crate::domain::level::Level;
use crate::domain::path::{MoveCheck, StepKey};
use crate::domain::profile::ProfileId;
use crate::domain::schedule::days_for;
use crate::web::views::{ArguePage, Badge, Choice, Chrome, MovePage};

use super::steps::step_context;
use super::{FormFields, PageResult, back, fields, render};

pub async fn move_form(
    State(app): State<App>,
    Path((id, key)): Path<(ProfileId, StepKey)>,
) -> PageResult {
    let ctx = step_context(&app, id, key).await?;
    let path = &ctx.snapshot.path;
    // Only earlier, unfinished steps: moving later is never what people ask.
    let (mut allowed, mut blocked) = (Vec::new(), Vec::new());
    for s in path
        .steps
        .iter()
        .take_while(|s| s.key != key)
        .filter(|s| !ctx.learner.journey.is_done(s.key))
    {
        let choice = Choice {
            value: s.key.to_string(),
            label: ctx.snapshot.step_label(s.key),
            selected: false,
        };
        match path.check_move(key, s.key) {
            Some(MoveCheck::Allowed { .. }) => allowed.push(choice),
            _ => blocked.push(choice),
        }
    }
    render(MovePage {
        chrome: Chrome::new(&app, format!("/learners/{id}/steps/{key}/move")),
        learner_id: id.to_string(),
        key: key.to_string(),
        title: ctx.title,
        allowed,
        blocked,
    })
}

/// Agent feature: argue about the order. Hard rules first, then opinion.
/// "Pushes back 3 steps by 2 h. 4 later steps need it."
fn facts_line(facts: &MoveFacts) -> String {
    let s = |n: usize| if n == 1 { "" } else { "s" };
    format!(
        "Pushes back {} step{} by {}. {} later step{} need{} it.",
        facts.pushed_back.len(),
        s(facts.pushed_back.len()),
        format_minutes(facts.delay_minutes),
        facts.unlocks,
        s(facts.unlocks),
        if facts.unlocks == 1 { "s" } else { "" },
    )
}

pub async fn argue(
    State(app): State<App>,
    Path((id, key)): Path<(ProfileId, StepKey)>,
    form: FormFields,
) -> PageResult {
    let form = fields(form);
    let before: StepKey = form
        .get("before")
        .parse()
        .map_err(|_| AppError::BadRequest("Pick the step to move in front of.".into()))?;
    let reason = form.get("reason").to_owned();
    let ctx = step_context(&app, id, key).await?;
    let snapshot = &ctx.snapshot;
    let check = snapshot
        .path
        .check_move(key, before)
        .ok_or(AppError::NotFound)?;

    let base = ArguePage {
        chrome: Chrome::new(&app, format!("/learners/{id}/steps/{key}/move")),
        learner_id: id.to_string(),
        key: key.to_string(),
        before: before.to_string(),
        title: snapshot.step_label(key),
        before_title: snapshot.step_label(before),
        reason: reason.clone(),
        blocked: Vec::new(),
        verdict: String::new(),
        verdict_class: "",
        argument: String::new(),
        risk: String::new(),
        suggestion: String::new(),
        facts: String::new(),
        badge: None,
    };

    let (pushed_back, delay_minutes, unlocks) = match check {
        MoveCheck::Blocked { because } => {
            return render(ArguePage {
                blocked: because.iter().map(|k| snapshot.step_label(*k)).collect(),
                verdict: "Not possible".into(),
                verdict_class: "blocked",
                ..base
            });
        }
        MoveCheck::Allowed {
            pushed_back,
            delay_minutes,
            unlocks,
        } => (pushed_back, delay_minutes, unlocks),
    };

    let step = snapshot.path.get(key).ok_or(AppError::NotFound)?;
    let facts = MoveFacts {
        moving: snapshot.step_label(key),
        moving_is_goal_skill: step.for_goal,
        moving_is_deepening: key.level > Level::WORKING,
        before: snapshot.step_label(before),
        pushed_back: pushed_back
            .iter()
            .map(|k| snapshot.step_label(*k))
            .collect(),
        delay_minutes,
        delay_sessions: days_for(delay_minutes, ctx.learner.profile.minutes_per_day),
        unlocks,
    };
    let facts_line = facts_line(&facts);
    let order: Vec<String> = snapshot
        .path
        .steps
        .iter()
        .take(20)
        .map(|s| snapshot.step_label(s.key))
        .collect();
    let outcome = app
        .agent
        .run(&ArgueOrder {
            goal: &snapshot.goal_title,
            path: order,
            facts,
            reason: &reason,
        })
        .await;
    let arg = outcome.value;
    render(ArguePage {
        verdict: arg.verdict.label().into(),
        verdict_class: match arg.verdict {
            Verdict::Agree => "agree",
            Verdict::Disagree => "disagree",
            Verdict::Depends => "depends",
        },
        argument: arg.argument,
        risk: arg.risk,
        suggestion: arg.suggestion,
        facts: facts_line,
        badge: Some(Badge::from(&outcome.source)),
        ..base
    })
}

pub async fn apply_move(
    State(app): State<App>,
    Path((id, key)): Path<(ProfileId, StepKey)>,
    form: FormFields,
) -> PageResult {
    let before: StepKey = fields(form)
        .get("before")
        .parse()
        .map_err(|_| AppError::BadRequest("Pick the step to move in front of.".into()))?;
    let learner = app.learner(id).await?;
    let path = app.snapshot(&learner)?.path;
    app.update(id, "You reordered your path", |l| {
        l.journey.prefer_before(&path, key, before);
        Ok(())
    })
    .await?;
    back(id)
}
