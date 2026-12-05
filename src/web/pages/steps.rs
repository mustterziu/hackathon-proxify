//! A single step: its note, study time, and the check that finishes it.

use axum::extract::{Path, Query, State};

use crate::agent::tasks::quiz::{GradeAnswers, MakeQuiz};
use crate::app::{App, AppError, format_minutes};
use crate::domain::path::StepKey;
use crate::domain::profile::ProfileId;
use crate::domain::progress::Evidence;
use crate::store::Learner;
use crate::web::views::{Badge, Chrome, GradedPage, MarkRow, QuizPage, StepPage, step_row};

use super::{FormFields, PageResult, back, fields, next_up, render, to, to_done};

/// A learner, their plan and one step's title: what every step page starts from.
pub(super) struct StepContext {
    pub(super) learner: Learner,
    pub(super) snapshot: crate::app::Snapshot,
    pub(super) title: String,
}

pub(super) async fn step_context(
    app: &App,
    id: ProfileId,
    key: StepKey,
) -> Result<StepContext, AppError> {
    let learner = app.learner(id).await?;
    let snapshot = app.snapshot(&learner)?;
    if snapshot.path.get(key).is_none() {
        return Err(AppError::NotFound);
    }
    let title = format!("{} → {}", snapshot.graph.name(key.skill), key.level);
    Ok(StepContext {
        learner,
        snapshot,
        title,
    })
}

#[derive(serde::Deserialize, Default)]
pub struct StepQuery {
    unchecked: Option<String>,
    compare: Option<String>,
}

pub async fn step(
    State(app): State<App>,
    Path((id, key)): Path<(ProfileId, StepKey)>,
    Query(query): Query<StepQuery>,
) -> PageResult {
    let ctx = step_context(&app, id, key).await?;
    let (learner, snapshot) = (&ctx.learner, &ctx.snapshot);
    let step = snapshot.path.get(key).ok_or(AppError::NotFound)?;
    let next = learner.journey.next_step(&snapshot.path).map(|s| s.key);
    let note = app.step_note(learner, snapshot, key).await?;
    // Side by side with what the same step says without a model.
    let built_in = if query.compare.is_some() && note.source.is_agent() {
        Some(crate::app::built_in_note(learner, snapshot, key)?)
    } else {
        None
    };
    let graph = &snapshot.graph;
    let steps = &snapshot.path.steps;
    let at = steps.iter().position(|s| s.key == key).unwrap_or(0);
    let neighbour = |i: Option<usize>| {
        i.and_then(|i| steps.get(i))
            .map(|s| (s.key.to_string(), snapshot.step_label(s.key)))
    };
    render(StepPage {
        prev: neighbour(at.checked_sub(1)),
        after: neighbour(Some(at + 1)),
        unchecked: query.unchecked.is_some(),
        can_compare: note.source.is_agent(),
        built_in,
        chrome: Chrome::new(&app, format!("/learners/{id}/steps/{key}")),
        learner_id: id.to_string(),
        learner_name: learner.profile.name.clone(),
        step: step_row(snapshot, learner, key, next).ok_or(AppError::NotFound)?,
        can_do: key.level.can_do().to_owned(),
        full: format_minutes(step.full_minutes),
        transfer: step.transfer.as_ref().map_or_default(|t| {
            format!("{} ({}): {}", graph.name(t.from), t.group, t.carries_over)
        }),
        needs: step
            .depends_on
            .iter()
            .filter(|d| !learner.journey.is_done(**d))
            .map(|d| snapshot.step_label(*d))
            .collect(),
        remaining: format_minutes(learner.journey.remaining_minutes(step)),
        badge: Badge::from(&note.source),
        note: note.value,
        session_minutes: learner.profile.minutes_per_day,
    })
}

pub async fn log_minutes(
    State(app): State<App>,
    Path((id, key)): Path<(ProfileId, StepKey)>,
    form: FormFields,
) -> PageResult {
    let minutes: u32 = fields(form).get("minutes").parse().unwrap_or(0).min(600);
    let today = app.clock.today();
    app.save_progress(id, |l| {
        l.journey.log_session(key, minutes, today);
        Ok(())
    })
    .await?;
    to(format!("/learners/{id}/steps/{key}"))
}

pub async fn complete(
    State(app): State<App>,
    Path((id, key)): Path<(ProfileId, StepKey)>,
) -> PageResult {
    let today = app.clock.today();
    app.save_progress(id, |l| {
        l.journey.complete(key, Evidence::SelfReport, today);
        Ok(())
    })
    .await?;
    to_done(id, key)
}

pub async fn reopen(
    State(app): State<App>,
    Path((id, key)): Path<(ProfileId, StepKey)>,
) -> PageResult {
    app.save_progress(id, |l| {
        l.journey.reopen(key);
        Ok(())
    })
    .await?;
    back(id)
}

fn make_quiz(ctx: &StepContext, key: StepKey) -> MakeQuiz {
    let graph = &ctx.snapshot.graph;
    MakeQuiz {
        skill: graph.name(key.skill).to_owned(),
        level: key.level,
        related: ctx
            .snapshot
            .path
            .get(key)
            .and_then(|s| s.transfer.as_ref())
            .map(|t| graph.name(t.from).to_owned()),
    }
}

/// Agent feature: a short check written for this step.
pub async fn quiz(
    State(app): State<App>,
    Path((id, key)): Path<(ProfileId, StepKey)>,
) -> PageResult {
    let ctx = step_context(&app, id, key).await?;
    let outcome = app.agent.run(&make_quiz(&ctx, key)).await;
    render(QuizPage {
        chrome: Chrome::new(&app, format!("/learners/{id}/steps/{key}")),
        learner_id: id.to_string(),
        key: key.to_string(),
        title: ctx.title,
        questions: outcome.value.questions,
        graded: outcome.source.is_agent(),
        badge: Badge::from(&outcome.source),
    })
}

pub async fn answers(
    State(app): State<App>,
    Path((id, key)): Path<(ProfileId, StepKey)>,
    form: FormFields,
) -> PageResult {
    let form = fields(form);
    let ctx = step_context(&app, id, key).await?;
    let questions: Vec<String> = form
        .all("question")
        .into_iter()
        .map(str::to_owned)
        .collect();
    let answers: Vec<String> = form.all("answer").into_iter().map(str::to_owned).collect();
    let today = app.clock.today();

    if form.get("graded") != "true" {
        // Self-check: every statement ticked means done, on the learner's word.
        if !questions.is_empty() && form.all("check").len() == questions.len() {
            app.save_progress(id, |l| {
                l.journey.complete(key, Evidence::SelfReport, today);
                Ok(())
            })
            .await?;
            return to_done(id, key);
        }
        return to(format!("/learners/{id}/steps/{key}?unchecked=1"));
    }

    if questions.is_empty() || questions.len() != answers.len() {
        return Err(AppError::BadRequest("Answer every question first.".into()).into());
    }
    let outcome = app
        .agent
        .run(&GradeAnswers {
            skill: ctx.snapshot.graph.name(key.skill),
            level: key.level,
            questions: &questions,
            answers: &answers,
        })
        .await;
    let grading = outcome.value;
    let graded = outcome.source.is_agent();
    let passed = graded && grading.passed();
    let mut next = None;
    if passed {
        let evidence = Evidence::Quiz {
            correct: u8::try_from(grading.correct()).unwrap_or(u8::MAX),
            total: u8::try_from(grading.marks.len()).unwrap_or(u8::MAX),
        };
        let learner = app
            .save_progress(id, |l| {
                l.journey.complete(key, evidence, today);
                Ok(())
            })
            .await?;
        next = next_up(&learner, &app.snapshot(&learner)?);
    }
    render(GradedPage {
        next,
        chrome: Chrome::new(&app, format!("/learners/{id}/steps/{key}")),
        learner_id: id.to_string(),
        key: key.to_string(),
        title: ctx.title,
        graded,
        passed,
        score: format!("{}/{}", grading.correct(), grading.marks.len()),
        summary: grading.summary,
        marks: questions
            .iter()
            .zip(&answers)
            .zip(&grading.marks)
            .map(|((q, a), m)| MarkRow {
                question: q.clone(),
                answer: a.clone(),
                correct: m.correct,
                feedback: m.feedback.clone(),
            })
            .collect(),
        questions,
        answers,
        badge: Badge::from(&outcome.source),
    })
}
