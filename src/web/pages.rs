//! HTML pages. Handlers stay thin: parse the form, call the app layer,
//! build a view, render.

use askama::Template;
use axum::Form;
use axum::extract::{Path, Query, State};
use axum::response::{Html, IntoResponse, Redirect, Response};

use super::error::WebError;
use super::views::{
    AgentPage, ArguePage, Badge, CallRow, Choice, Chrome, DraftPage, DraftRow, GradedPage,
    HomePage, LearnerCard, MarkRow, ModeRow, MovePage, QuizPage, StepPage, Tab, initials,
    learner_page, level_choices, role_choices, skill_names, step_row,
};
use crate::agent::chaos::ChaosMode;
use crate::agent::gateway::BreakerState;
use crate::agent::tasks::debate::{ArgueOrder, MoveFacts, Verdict};
use crate::agent::tasks::intake::Intake;
use crate::agent::tasks::quiz::{GradeAnswers, MakeQuiz};
use crate::app::{App, AppError, Snapshot, format_minutes};
use crate::domain::graph::SkillId;
use crate::domain::level::Level;
use crate::domain::path::{MoveCheck, StepKey};
use crate::domain::profile::{Goal, Profile, ProfileId};
use crate::domain::progress::Evidence;
use crate::domain::schedule::days_for;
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

// ---------------------------------------------------------------- home

pub async fn home(State(app): State<App>) -> PageResult {
    let mut learners = Vec::new();
    for learner in app.store.list().await? {
        let snapshot = app.snapshot(&learner)?;
        let next = learner.journey.next_step(&snapshot.path);
        learners.push(LearnerCard {
            id: learner.profile.id.to_string(),
            initials: initials(&learner.profile.name),
            name: learner.profile.name.clone(),
            goal: snapshot.goal_title.clone(),
            percent: snapshot.stats.percent(),
            next: next.map_or_else(
                || "Path complete".to_owned(),
                |s| snapshot.step_label(s.key),
            ),
            finish: crate::app::format_date(snapshot.schedule.finish),
        });
    }
    render(HomePage {
        chrome: Chrome::new(&app, "/"),
        learners,
    })
}

// ---------------------------------------------------------------- new learner

fn draft_page(app: &App) -> DraftPage {
    DraftPage {
        chrome: Chrome::new(app, "/new"),
        name: String::new(),
        summary: String::new(),
        minutes: Profile::DEFAULT_MINUTES_PER_DAY,
        rows: (0..6).map(|_| DraftRow::blank()).collect(),
        goal_hint: String::new(),
        badge: None,
        roles: role_choices(app, "backend-go"),
        levels: level_choices(3),
        skills: skill_names(app),
    }
}

pub async fn new_learner(State(app): State<App>) -> PageResult {
    render(draft_page(&app))
}

/// Agent feature: a pasted bio becomes a draft profile the learner reviews.
pub async fn intake(State(app): State<App>, form: FormFields) -> PageResult {
    let form = fields(form);
    let bio = form.get("bio");
    if bio.is_empty() {
        return to("/new");
    }
    let outcome = app
        .agent
        .run(&Intake {
            bio,
            graph: app.catalog.graph(),
        })
        .await;
    let draft = outcome.value;
    let mut rows: Vec<DraftRow> = draft
        .skills
        .iter()
        .map(|s| DraftRow {
            skill: s.name.clone(),
            levels: level_choices(s.level),
            years: if s.years > 0.0 {
                s.years.to_string()
            } else {
                String::new()
            },
            evidence: s.evidence.clone(),
        })
        .collect();
    rows.extend((0..3).map(|_| DraftRow::blank()));
    render(DraftPage {
        name: draft.name,
        summary: draft.summary,
        rows,
        goal_hint: draft.goal_hint,
        badge: Some(Badge::from(&outcome.source)),
        ..draft_page(&app)
    })
}

/// Reads the goal fields shared by the new-learner and change-goal forms.
async fn read_goal(app: &App, profile: &mut Profile, form: &Fields) -> Result<(), AppError> {
    match form.get("goal_kind") {
        "role" => {
            let role_id = form.get("role_id");
            if app.catalog.role(role_id).is_none() {
                return Err(AppError::BadRequest("Pick a role from the list.".into()));
            }
            profile.goal = Goal::Role {
                role_id: role_id.to_owned(),
            };
        }
        "stack" => {
            let name = form.get("stack_skill");
            if name.is_empty() {
                return Err(AppError::BadRequest(
                    "Name the stack you want to learn.".into(),
                ));
            }
            let graph = profile.graph(&app.catalog)?;
            let skill = match graph.find(name) {
                Some(id) => id,
                None => profile.add_custom_skill(name, None, Vec::new()),
            };
            profile.goal = Goal::Stack {
                skill,
                level: form.level("stack_level"),
            };
        }
        _ => {
            app.goal_from_text(profile, form.get("goal_text")).await?;
        }
    }
    Ok(())
}

pub async fn create_learner(State(app): State<App>, form: FormFields) -> PageResult {
    let form = fields(form);
    let name = match clip(form.get("name"), MAX_NAME) {
        "" => "Learner",
        name => name,
    };
    let mut profile = Profile::new(
        name,
        Goal::Role {
            role_id: String::new(),
        },
    );
    profile.summary = clip(form.get("summary"), MAX_SUMMARY).to_owned();
    profile.minutes_per_day = form.get("minutes").parse().unwrap_or(20).clamp(5, 240);

    let (names, levels, years) = (form.all("skill"), form.all("level"), form.all("years"));
    for (i, name) in names.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
        let graph = profile.graph(&app.catalog)?;
        let skill = graph
            .find(name)
            .unwrap_or_else(|| profile.add_custom_skill(name, None, Vec::new()));
        let level = Level::saturating(levels.get(i).and_then(|l| l.parse().ok()).unwrap_or(3));
        let years = years.get(i).and_then(|y| y.parse().ok()).unwrap_or(0.0);
        profile.set_skill(skill, level, years);
    }
    read_goal(&app, &mut profile, &form).await?;
    let learner = app.create(profile).await?;
    to(format!("/learners/{}", learner.profile.id))
}

/// A ready-made learner, so the app can be explored without typing.
pub async fn demo(State(app): State<App>) -> PageResult {
    let graph = app.catalog.graph();
    let mut profile = Profile::new(
        "Sam",
        Goal::Role {
            role_id: "backend-go".into(),
        },
    );
    profile.summary =
        "Full-stack TypeScript developer, six years of React and Node.js, moving to Go backends."
            .into();
    for (name, level, years) in [
        ("JavaScript", 5, 8.0),
        ("TypeScript", 4, 6.0),
        ("React.js", 4, 6.0),
        ("Node.js", 4, 5.0),
        ("PostgreSQL", 3, 4.0),
        ("Docker", 2, 2.0),
        ("Git", 4, 8.0),
    ] {
        let skill = graph.find(name).expect("demo skills are in the graph");
        profile.set_skill(skill, Level::saturating(level), years);
    }
    let learner = app.create(profile).await?;
    to(format!("/learners/{}", learner.profile.id))
}

// ---------------------------------------------------------------- dashboard

#[derive(serde::Deserialize, Default)]
pub struct PlanQuery {
    /// The step that was just finished, to confirm it and name the next one.
    done: Option<String>,
}

pub async fn learner(
    State(app): State<App>,
    Path(id): Path<ProfileId>,
    Query(query): Query<PlanQuery>,
) -> PageResult {
    let learner = app.learner(id).await?;
    let snapshot = app.snapshot(&learner)?;
    let mut page = learner_page(&app, &learner, &snapshot, Tab::Plan, false);
    let finished = query
        .done
        .and_then(|k| k.parse::<StepKey>().ok())
        .filter(|k| learner.journey.is_done(*k) && snapshot.path.get(*k).is_some());
    if let Some(key) = finished {
        page.done_notice = match next_up(&learner, &snapshot) {
            Some((_, next)) => format!("{} is done. Next up: {next}.", snapshot.step_label(key)),
            None => format!(
                "{} is done. That was the last step.",
                snapshot.step_label(key)
            ),
        };
    }
    render(page)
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

#[derive(serde::Deserialize, Default)]
pub struct Notice {
    saved: Option<String>,
}

/// The second tab: who the learner is and what they're aiming for.
pub async fn profile(
    State(app): State<App>,
    Path(id): Path<ProfileId>,
    Query(notice): Query<Notice>,
) -> PageResult {
    let learner = app.learner(id).await?;
    let snapshot = app.snapshot(&learner)?;
    let saved = notice.saved.is_some();
    render(learner_page(&app, &learner, &snapshot, Tab::Profile, saved))
}

fn to_profile(id: ProfileId) -> PageResult {
    to(format!("/learners/{id}/profile?saved=1"))
}

pub async fn edit_details(
    State(app): State<App>,
    Path(id): Path<ProfileId>,
    form: FormFields,
) -> PageResult {
    let form = fields(form);
    let name = clip(form.get("name"), MAX_NAME).to_owned();
    let summary = clip(form.get("summary"), MAX_SUMMARY).to_owned();
    let minutes = form.get("minutes").parse().unwrap_or(20).clamp(5, 240);
    app.update(id, "You edited your details", |l| {
        if !name.is_empty() {
            l.profile.name = name;
        }
        l.profile.summary = summary;
        l.profile.minutes_per_day = minutes;
        Ok(())
    })
    .await?;
    to_profile(id)
}

pub async fn reset_progress(State(app): State<App>, Path(id): Path<ProfileId>) -> PageResult {
    app.reset_progress(id).await?;
    back(id)
}

pub async fn delete_learner(State(app): State<App>, Path(id): Path<ProfileId>) -> PageResult {
    app.store.delete(id).await?;
    to("/")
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

pub async fn set_skill(
    State(app): State<App>,
    Path(id): Path<ProfileId>,
    form: FormFields,
) -> PageResult {
    let form = fields(form);
    let name = form.get("skill").to_owned();
    if name.is_empty() {
        return to_profile(id);
    }
    let level = form.level("level");
    let years = form.get("years").parse().unwrap_or(0.0);
    let catalog = app.catalog.clone();
    app.update(id, &format!("You set {name} to L{}", level.get()), |l| {
        let graph = l.profile.graph(&catalog)?;
        let skill = graph
            .find(&name)
            .unwrap_or_else(|| l.profile.add_custom_skill(&name, None, Vec::new()));
        l.profile.set_skill(skill, level, years);
        Ok(())
    })
    .await?;
    to_profile(id)
}

pub async fn remove_skill(
    State(app): State<App>,
    Path((id, skill)): Path<(ProfileId, u32)>,
) -> PageResult {
    let learner = app.learner(id).await?;
    let name = learner
        .profile
        .graph(&app.catalog)?
        .name(SkillId(skill))
        .to_owned();
    app.update(id, &format!("You removed {name} from your skills"), |l| {
        l.profile.skills.remove(&SkillId(skill));
        Ok(())
    })
    .await?;
    to_profile(id)
}

pub async fn set_goal(
    State(app): State<App>,
    Path(id): Path<ProfileId>,
    form: FormFields,
) -> PageResult {
    let form = fields(form);
    // The agent may be slow, so work out the new goal before taking the update.
    let mut profile = app.learner(id).await?.profile;
    read_goal(&app, &mut profile, &form).await?;
    let title = profile
        .goal
        .title(&app.catalog, &profile.graph(&app.catalog)?);
    app.update(id, &format!("Goal changed to {title}"), |l| {
        l.profile.goal = profile.goal;
        l.profile.custom_skills = profile.custom_skills;
        Ok(())
    })
    .await?;
    back(id)
}

pub async fn set_minutes(
    State(app): State<App>,
    Path(id): Path<ProfileId>,
    form: FormFields,
) -> PageResult {
    let minutes = fields(form)
        .get("minutes")
        .parse()
        .unwrap_or(20)
        .clamp(5, 240);
    app.update(id, "Daily time changed", |l| {
        l.profile.minutes_per_day = minutes;
        Ok(())
    })
    .await?;
    back(id)
}

pub async fn add_gap(
    State(app): State<App>,
    Path(id): Path<ProfileId>,
    form: FormFields,
) -> PageResult {
    let form = fields(form);
    let name = form.get("skill").to_owned();
    if name.is_empty() {
        return back(id);
    }
    let level = form.level("level");
    let catalog = app.catalog.clone();
    app.update(id, &format!("You added {name} to your path"), |l| {
        let graph = l.profile.graph(&catalog)?;
        let skill = graph
            .find(&name)
            .unwrap_or_else(|| l.profile.add_custom_skill(&name, None, Vec::new()));
        l.profile.overrides.removed.remove(&skill);
        l.profile.overrides.added.insert(skill, level);
        Ok(())
    })
    .await?;
    back(id)
}

pub async fn remove_gap(
    State(app): State<App>,
    Path((id, skill)): Path<(ProfileId, u32)>,
) -> PageResult {
    let skill = SkillId(skill);
    let learner = app.learner(id).await?;
    let name = learner.profile.graph(&app.catalog)?.name(skill).to_owned();
    app.update(id, &format!("You took {name} off your path"), |l| {
        if l.profile.overrides.added.remove(&skill).is_none() {
            l.profile.overrides.removed.insert(skill);
        }
        Ok(())
    })
    .await?;
    back(id)
}

pub async fn restore_gap(
    State(app): State<App>,
    Path((id, skill)): Path<(ProfileId, u32)>,
) -> PageResult {
    let skill = SkillId(skill);
    let learner = app.learner(id).await?;
    let name = learner.profile.graph(&app.catalog)?.name(skill).to_owned();
    app.update(id, &format!("You put {name} back on your path"), |l| {
        l.profile.overrides.removed.remove(&skill);
        Ok(())
    })
    .await?;
    back(id)
}

// ---------------------------------------------------------------- steps

struct StepContext {
    learner: Learner,
    snapshot: crate::app::Snapshot,
    title: String,
}

async fn step_context(app: &App, id: ProfileId, key: StepKey) -> Result<StepContext, AppError> {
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
        transfer: step
            .transfer
            .as_ref()
            .map(|t| format!("{} ({}): {}", graph.name(t.from), t.group, t.carries_over))
            .unwrap_or_default(),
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

// ---------------------------------------------------------------- reorder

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

// ---------------------------------------------------------------- agent status and demo tools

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
