//! JSON API. Same app layer as the pages, so both stay in step.

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};

use super::error::ApiError;
use crate::agent::chaos::ChaosMode;
use crate::agent::gateway::{AgentStatus, CallRecord, Outcome};
use crate::agent::tasks::intake::{Intake, ProfileDraft};
use crate::app::{App, AppError};
use crate::domain::catalog::Role;
use crate::domain::gap::GapAnalysis;
use crate::domain::level::Level;
use crate::domain::path::{LearningPath, StepKey};
use crate::domain::profile::{Goal, Profile, ProfileId};
use crate::domain::progress::{Evidence, Stats};
use crate::domain::schedule::Schedule;
use crate::store::Learner;

type ApiResult<T> = Result<Json<T>, ApiError>;

#[derive(Serialize)]
pub struct SkillEntry {
    id: u32,
    name: String,
    parent: Option<u32>,
}

pub async fn skills(State(app): State<App>) -> Json<Vec<SkillEntry>> {
    Json(
        app.catalog
            .graph()
            .iter()
            .map(|s| SkillEntry {
                id: s.id.0,
                name: s.name.clone(),
                parent: s.parent.map(|p| p.0),
            })
            .collect(),
    )
}

pub async fn roles(State(app): State<App>) -> Json<Vec<Role>> {
    Json(app.catalog.roles().to_vec())
}

#[derive(Serialize)]
pub struct LearnerSummary {
    id: ProfileId,
    name: String,
    goal: String,
}

pub async fn learners(State(app): State<App>) -> ApiResult<Vec<LearnerSummary>> {
    let mut out = Vec::new();
    for learner in app.store.list().await? {
        let graph = learner.profile.graph(&app.catalog)?;
        out.push(LearnerSummary {
            id: learner.profile.id,
            name: learner.profile.name.clone(),
            goal: learner.profile.goal.title(&app.catalog, &graph),
        });
    }
    Ok(Json(out))
}

/// The full picture for one learner: profile, gaps, path, schedule, progress.
#[derive(Serialize)]
pub struct LearnerView {
    profile: Profile,
    goal: String,
    gaps: GapAnalysis,
    path: LearningPath,
    schedule: Schedule,
    stats: Stats,
    completed: Vec<StepKey>,
}

fn view(app: &App, learner: Learner) -> Result<LearnerView, AppError> {
    let snapshot = app.snapshot(&learner)?;
    Ok(LearnerView {
        goal: snapshot.goal_title,
        gaps: snapshot.gaps,
        path: snapshot.path,
        schedule: snapshot.schedule,
        stats: snapshot.stats,
        completed: learner.journey.completed.keys().copied().collect(),
        profile: learner.profile,
    })
}

pub async fn learner(State(app): State<App>, Path(id): Path<ProfileId>) -> ApiResult<LearnerView> {
    let learner = app.learner(id).await?;
    Ok(Json(view(&app, learner)?))
}

#[derive(Deserialize)]
pub struct NewSkill {
    name: String,
    level: u8,
    #[serde(default)]
    years: f32,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NewGoal {
    Role { role_id: String },
    Stack { skill: String, level: u8 },
    Text { text: String },
}

#[derive(Deserialize)]
pub struct NewLearner {
    name: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    minutes_per_day: Option<u16>,
    skills: Vec<NewSkill>,
    goal: NewGoal,
}

pub async fn create_learner(
    State(app): State<App>,
    Json(input): Json<NewLearner>,
) -> ApiResult<LearnerView> {
    let mut profile = Profile::new(
        input.name.trim(),
        Goal::Role {
            role_id: String::new(),
        },
    );
    profile.summary = input.summary;
    profile.minutes_per_day = input
        .minutes_per_day
        .unwrap_or(Profile::DEFAULT_MINUTES_PER_DAY)
        .clamp(5, 240);
    for skill in &input.skills {
        let graph = profile.graph(&app.catalog)?;
        let id = graph
            .find(&skill.name)
            .unwrap_or_else(|| profile.add_custom_skill(&skill.name, None, Vec::new()));
        profile.set_skill(id, Level::saturating(i64::from(skill.level)), skill.years);
    }
    match input.goal {
        NewGoal::Role { role_id } => {
            if app.catalog.role(&role_id).is_none() {
                return Err(AppError::BadRequest(format!("unknown role {role_id:?}")).into());
            }
            profile.goal = Goal::Role { role_id };
        }
        NewGoal::Stack { skill, level } => {
            let graph = profile.graph(&app.catalog)?;
            let id = graph
                .find(&skill)
                .unwrap_or_else(|| profile.add_custom_skill(&skill, None, Vec::new()));
            profile.goal = Goal::Stack {
                skill: id,
                level: Level::saturating(i64::from(level)),
            };
        }
        NewGoal::Text { text } => {
            app.goal_from_text(&mut profile, &text).await?;
        }
    }
    let learner = app.create(profile).await?;
    Ok(Json(view(&app, learner)?))
}

#[derive(Deserialize, Default)]
pub struct Completion {
    /// Quiz score, if the step was checked by a quiz.
    correct: Option<u8>,
    total: Option<u8>,
}

pub async fn complete_step(
    State(app): State<App>,
    Path((id, key)): Path<(ProfileId, StepKey)>,
    body: Option<Json<Completion>>,
) -> ApiResult<LearnerView> {
    let Json(body) = body.unwrap_or_default();
    let evidence = match (body.correct, body.total) {
        (Some(correct), Some(total)) if correct <= total && total > 0 => {
            Evidence::Quiz { correct, total }
        }
        _ => Evidence::SelfReport,
    };
    let learner = app.learner(id).await?;
    if app.snapshot(&learner)?.path.get(key).is_none() {
        return Err(AppError::NotFound.into());
    }
    let today = app.clock.today();
    let learner = app
        .save_progress(id, |l| {
            l.journey.complete(key, evidence, today);
            Ok(())
        })
        .await?;
    Ok(Json(view(&app, learner)?))
}

#[derive(Deserialize)]
pub struct Bio {
    bio: String,
}

/// Agent feature over the API: bio in, draft profile out, with its source.
pub async fn intake(
    State(app): State<App>,
    Json(input): Json<Bio>,
) -> ApiResult<Outcome<ProfileDraft>> {
    if input.bio.trim().is_empty() {
        return Err(AppError::BadRequest("bio is empty".into()).into());
    }
    let outcome = app
        .agent
        .run(&Intake {
            bio: &input.bio,
            graph: app.catalog.graph(),
        })
        .await;
    Ok(Json(outcome))
}

#[derive(Serialize)]
pub struct AgentView {
    #[serde(flatten)]
    status: AgentStatus,
    chaos: ChaosMode,
    calls: Vec<CallRecord>,
}

pub async fn agent(State(app): State<App>) -> Json<AgentView> {
    Json(AgentView {
        status: app.agent.status(),
        chaos: app.chaos.get(),
        calls: app.agent.journal(),
    })
}

#[derive(Deserialize)]
pub struct ChaosInput {
    mode: String,
}

pub async fn set_chaos(
    State(app): State<App>,
    Json(input): Json<ChaosInput>,
) -> ApiResult<AgentView> {
    let mode: ChaosMode = input
        .mode
        .parse()
        .map_err(|e: crate::agent::chaos::UnknownChaosMode| AppError::BadRequest(e.to_string()))?;
    app.chaos.set(mode);
    tracing::info!(%mode, "chaos mode changed over the API");
    Ok(agent(State(app)).await)
}
