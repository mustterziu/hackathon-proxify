//! The way in: the home page, a new learner from a bio or a form, and the demo learner.

use axum::extract::State;

use crate::agent::tasks::intake::Intake;
use crate::app::{App, AppError};
use crate::domain::level::Level;
use crate::domain::profile::{Goal, Profile};
use crate::web::views::{
    Badge, Chrome, DraftPage, DraftRow, HomePage, LearnerCard, initials, level_choices,
    role_choices, skill_names,
};

use super::{Fields, FormFields, MAX_NAME, MAX_SUMMARY, PageResult, clip, fields, render, to};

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
pub(super) async fn read_goal(
    app: &App,
    profile: &mut Profile,
    form: &Fields,
) -> Result<(), AppError> {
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
