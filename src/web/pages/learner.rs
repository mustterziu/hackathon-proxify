//! One learner: the plan, the profile tab, and edits to skills, goal, gaps and minutes.

use axum::extract::{Path, Query, State};

use crate::app::App;
use crate::domain::graph::SkillId;
use crate::domain::path::StepKey;
use crate::domain::profile::ProfileId;
use crate::web::views::{Tab, learner_page};

use super::onboarding::read_goal;
use super::{
    FormFields, MAX_NAME, MAX_SUMMARY, PageResult, back, clip, fields, next_up, render, to,
};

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
        return back_to_gaps(id);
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
    back_to_gaps(id)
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
    back_to_gaps(id)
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
    back_to_gaps(id)
}

/// After a gap edit, back to the gap table rather than the top of the plan.
fn back_to_gaps(id: ProfileId) -> PageResult {
    to(format!("/learners/{id}#gaps"))
}
