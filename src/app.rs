//! Application services: what the web layer calls. Loads a learner, runs the
//! domain functions over it, asks the agent where it helps, and saves.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use time::{Date, Duration, OffsetDateTime};

use crate::agent::Agent;
use crate::agent::chaos::ChaosSwitch;
use crate::agent::gateway::{AgentTask, Outcome};
use crate::agent::tasks::goal::{GoalDraft, ParseGoal};
use crate::agent::tasks::replan::ExplainReplan;
use crate::agent::tasks::step_note::{ExplainStep, StepNote, TransferContext};
use crate::domain::catalog::{Catalog, Requirement};
use crate::domain::gap::{self, GapAnalysis};
use crate::domain::graph::{GraphError, SkillGraph, SkillId};
use crate::domain::level::Level;
use crate::domain::path::{self, LearningPath, PlanInput, StepKey};
use crate::domain::profile::{Goal, Profile, ProfileId};
use crate::domain::progress::{Journey, PathChange, Stats, diff_paths};
use crate::domain::schedule::{self, Schedule};
use crate::store::{Learner, Store, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("not found")]
    NotFound,
    #[error("{0}")]
    BadRequest(String),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Graph(#[from] GraphError),
}

/// Today's date, with an offset the demo can move forward to show what a
/// missed day does.
#[derive(Debug, Clone, Default)]
pub struct Clock {
    offset_days: Arc<AtomicI64>,
}

impl Clock {
    pub fn today(&self) -> Date {
        let offset = Duration::days(self.offset_days());
        (OffsetDateTime::now_utc() + offset).date()
    }

    pub fn offset_days(&self) -> i64 {
        self.offset_days.load(Ordering::Relaxed)
    }

    pub fn advance(&self, days: i64) {
        self.offset_days.fetch_add(days, Ordering::Relaxed);
    }

    pub fn reset(&self) {
        self.offset_days.store(0, Ordering::Relaxed);
    }
}

/// Everything derived from a learner at one moment.
pub struct Snapshot {
    pub graph: SkillGraph,
    pub goal_title: String,
    pub targets: Vec<Requirement>,
    pub gaps: GapAnalysis,
    pub path: LearningPath,
    pub schedule: Schedule,
    pub stats: Stats,
}

impl Snapshot {
    /// "Golang L2" style label for a step.
    pub fn step_label(&self, key: StepKey) -> String {
        format!("{} L{}", self.graph.name(key.skill), key.level.get())
    }
}

#[derive(Clone)]
pub struct App {
    pub catalog: Arc<Catalog>,
    pub store: Store,
    pub agent: Arc<Agent>,
    pub chaos: ChaosSwitch,
    pub clock: Clock,
}

impl App {
    pub fn snapshot(&self, learner: &Learner) -> Result<Snapshot, AppError> {
        let profile = &learner.profile;
        let graph = profile.graph(&self.catalog)?;
        let targets = profile.goal.targets(&self.catalog);
        let known = |id: SkillId| profile.level_of(id);
        let gaps = gap::analyze(&graph, &targets, &profile.overrides, known);
        let path = path::plan(PlanInput {
            graph: &graph,
            catalog: &self.catalog,
            custom_skills: &profile.custom_skills,
            gaps: &gaps,
            known,
            preferred_order: &learner.journey.preferred_order,
        });
        let today = self.clock.today();
        let schedule = schedule::schedule(&path, &learner.journey, profile.minutes_per_day, today);
        let stats = learner.journey.stats(&path);
        Ok(Snapshot {
            goal_title: profile.goal.title(&self.catalog, &graph),
            graph,
            targets,
            gaps,
            path,
            schedule,
            stats,
        })
    }

    pub async fn learner(&self, id: ProfileId) -> Result<Learner, AppError> {
        self.store.get(id).await?.ok_or(AppError::NotFound)
    }

    /// Saves a new learner and fixes the finish date they start from.
    pub async fn create(&self, profile: Profile) -> Result<Learner, AppError> {
        let mut learner = Learner {
            profile,
            journey: Journey::default(),
        };
        let snapshot = self.snapshot(&learner)?;
        learner.journey.baseline_finish = Some(snapshot.schedule.finish);
        self.store.save(&learner).await?;
        Ok(learner)
    }

    /// Applies a change, and if the path changes, records what changed with
    /// an explanation from the agent (or a template when it's unavailable).
    pub async fn update(
        &self,
        id: ProfileId,
        cause: &str,
        change: impl FnOnce(&mut Learner) -> Result<(), AppError>,
    ) -> Result<Learner, AppError> {
        let mut learner = self.learner(id).await?;
        let before = self.snapshot(&learner)?;
        change(&mut learner)?;
        let after = self.snapshot(&learner)?;

        let diff = diff_paths(&before.path, &after.path, &learner.journey);
        if !diff.is_empty() {
            let label_before = |k: &StepKey| before.step_label(*k);
            let label_after = |k: &StepKey| after.step_label(*k);
            let task = ExplainReplan {
                cause: cause.to_owned(),
                added: diff.added.iter().map(label_after).collect(),
                dropped: diff.dropped.iter().map(label_before).collect(),
                done_but_dropped: diff.done_but_dropped.iter().map(label_before).collect(),
                minutes_before: diff.minutes_before,
                minutes_after: diff.minutes_after,
                finish_before: format_date(before.schedule.finish),
                finish_after: format_date(after.schedule.finish),
            };
            let outcome = self.agent.run(&task).await;
            learner.journey.last_change = Some(PathChange {
                on: self.clock.today(),
                cause: cause.to_owned(),
                diff,
                note: outcome.value.message,
                note_by_agent: outcome.source.is_agent(),
                note_source: outcome.source.explain(),
            });
        }
        learner.journey.baseline_finish = Some(after.schedule.finish);
        self.store.save(&learner).await?;
        Ok(learner)
    }

    /// Saves journey-only changes (progress, sessions) without replanning.
    pub async fn save_progress(
        &self,
        id: ProfileId,
        change: impl FnOnce(&mut Learner) -> Result<(), AppError>,
    ) -> Result<Learner, AppError> {
        let mut learner = self.learner(id).await?;
        change(&mut learner)?;
        self.store.save(&learner).await?;
        Ok(learner)
    }

    /// Starts the learner over: no completions or sessions, and a fresh
    /// finish date to measure pace against. Skills and goal stay.
    pub async fn reset_progress(&self, id: ProfileId) -> Result<Learner, AppError> {
        let mut learner = self.learner(id).await?;
        learner.journey.reset_progress();
        let snapshot = self.snapshot(&learner)?;
        learner.journey.baseline_finish = Some(snapshot.schedule.finish);
        self.store.save(&learner).await?;
        Ok(learner)
    }

    /// The agent's note for a step. Agent answers are cached; fallbacks are
    /// not, so the next visit tries the agent again.
    pub async fn step_note(
        &self,
        learner: &Learner,
        snapshot: &Snapshot,
        key: StepKey,
    ) -> Result<Outcome<StepNote>, AppError> {
        let cache_key = format!("{}/{}", learner.profile.id, key);
        if let Some(cached) = self
            .store
            .note::<Outcome<StepNote>>(cache_key.clone())
            .await?
        {
            return Ok(cached);
        }
        let task = explain_task(learner, snapshot, key)?;
        let outcome = self.agent.run(&task).await;
        if outcome.source.is_agent() {
            self.store.put_note(cache_key, &outcome).await?;
        }
        Ok(outcome)
    }

    /// Turns goal text into a goal, adding skills the graph doesn't have.
    pub async fn goal_from_text(
        &self,
        profile: &mut Profile,
        text: &str,
    ) -> Result<Outcome<GoalDraft>, AppError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AppError::BadRequest(
                "Describe the goal in a few words.".into(),
            ));
        }
        let graph = profile.graph(&self.catalog)?;
        let task = ParseGoal {
            text,
            graph: &graph,
            known: strongest_skills(profile, &graph, 10),
        };
        let outcome = self.agent.run(&task).await;

        let mut targets = Vec::new();
        for target in &outcome.value.targets {
            let level = Level::saturating(i64::from(target.level));
            let skill = graph.find(&target.name).unwrap_or_else(|| {
                let parent = graph.find(&target.parent);
                let related = target
                    .related
                    .iter()
                    .filter_map(|r| graph.find(r))
                    .collect();
                profile.add_custom_skill(&target.name, parent, related)
            });
            targets.push(Requirement { skill, level });
        }
        profile.goal = match targets.as_slice() {
            [single] if outcome.value.targets.len() == 1 => Goal::Stack {
                skill: single.skill,
                level: single.level,
            },
            _ => Goal::Project {
                description: outcome.value.title.clone(),
                targets,
            },
        };
        Ok(outcome)
    }
}

/// "Name (level)" for the learner's best skills, strongest first.
pub fn strongest_skills(profile: &Profile, graph: &SkillGraph, n: usize) -> Vec<String> {
    let mut skills: Vec<_> = profile.skills.iter().collect();
    skills.sort_by(|a, b| {
        b.1.level
            .cmp(&a.1.level)
            .then(b.1.years.total_cmp(&a.1.years))
    });
    skills
        .into_iter()
        .take(n)
        .map(|(id, e)| format!("{} ({})", graph.name(*id), e.level.get()))
        .collect()
}

/// "Mon 7 Dec", with the year added when it isn't this year.
pub fn format_date(date: Date) -> String {
    format_date_in(date, OffsetDateTime::now_utc().year())
}

fn format_date_in(date: Date, this_year: i32) -> String {
    let short = format!(
        "{} {} {}",
        &date.weekday().to_string()[..3],
        date.day(),
        &date.month().to_string()[..3]
    );
    if date.year() == this_year {
        short
    } else {
        format!("{short} {}", date.year())
    }
}

/// "45 min", "2 h", "2 h 30 min".
pub fn format_minutes(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

fn explain_task(
    learner: &Learner,
    snapshot: &Snapshot,
    key: StepKey,
) -> Result<ExplainStep, AppError> {
    let step = snapshot.path.get(key).ok_or(AppError::NotFound)?;
    let graph = &snapshot.graph;
    Ok(ExplainStep {
        skill: graph.name(key.skill).to_owned(),
        level: key.level,
        minutes: step.minutes,
        session_minutes: learner.profile.minutes_per_day,
        transfer: step.transfer.as_ref().map(|t| TransferContext {
            from: graph.name(t.from).to_owned(),
            from_level: t.from_level,
            group: t.group.clone(),
            carries_over: t.carries_over.clone(),
        }),
        known: strongest_skills(&learner.profile, graph, 6),
    })
}

/// What the step page says with no model: the same inputs, through the
/// task's own fallback. Shown next to the AI note for comparison.
pub fn built_in_note(
    learner: &Learner,
    snapshot: &Snapshot,
    key: StepKey,
) -> Result<StepNote, AppError> {
    Ok(explain_task(learner, snapshot, key)?.fallback())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Policy;
    use crate::agent::client::Offline;
    use time::macros::date;

    fn app() -> App {
        App {
            catalog: Arc::new(Catalog::builtin().unwrap()),
            store: Store::in_memory().unwrap(),
            agent: Arc::new(Agent::new(Arc::new(Offline), Policy::default())),
            chaos: ChaosSwitch::default(),
            clock: Clock::default(),
        }
    }

    #[test]
    fn formats_minutes_and_dates() {
        assert_eq!(format_minutes(45), "45 min");
        assert_eq!(format_minutes(120), "2 h");
        assert_eq!(format_minutes(150), "2 h 30 min");
        assert_eq!(format_date_in(date!(2026 - 12 - 07), 2026), "Mon 7 Dec");
        assert_eq!(
            format_date_in(date!(2027 - 09 - 16), 2026),
            "Thu 16 Sep 2027"
        );
    }

    #[test]
    fn clock_moves_forward_and_back() {
        let clock = Clock::default();
        let today = clock.today();
        clock.advance(2);
        assert_eq!(clock.today(), today + Duration::days(2));
        clock.reset();
        assert_eq!(clock.today(), today);
    }

    #[tokio::test]
    async fn changing_the_goal_records_a_replan_even_offline() {
        let app = app();
        let catalog = Catalog::builtin().unwrap();
        let mut profile = Profile::new(
            "Ada",
            Goal::Role {
                role_id: "backend-go".into(),
            },
        );
        let ts = catalog.graph().find("TypeScript").unwrap();
        profile.set_skill(ts, Level::PROFICIENT, 5.0);
        let learner = app.create(profile).await.unwrap();

        let updated = app
            .update(learner.profile.id, "Goal changed", |l| {
                l.profile.goal = Goal::Role {
                    role_id: "devops".into(),
                };
                Ok(())
            })
            .await
            .unwrap();
        let change = updated.journey.last_change.unwrap();
        assert!(!change.diff.added.is_empty());
        assert!(!change.note_by_agent);
        assert!(change.note.starts_with("Goal changed"));
    }

    #[tokio::test]
    async fn goal_text_outside_the_graph_adds_a_custom_skill() {
        let app = app();
        let mut profile = Profile::new(
            "Ada",
            Goal::Role {
                role_id: "backend-go".into(),
            },
        );
        let outcome = app.goal_from_text(&mut profile, "Rust").await.unwrap();
        assert!(!outcome.source.is_agent());
        assert_eq!(profile.custom_skills[0].name, "Rust");
        assert!(matches!(profile.goal, Goal::Stack { .. }));
        let learner = app.create(profile).await.unwrap();
        let snapshot = app.snapshot(&learner).unwrap();
        assert_eq!(snapshot.path.steps.len(), 3);
    }
}
