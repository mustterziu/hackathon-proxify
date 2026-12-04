//! View models: everything a template shows, already formatted. Templates
//! only loop and print.

use askama::Template;
use time::Date;

use crate::agent::chaos::ChaosMode;
use crate::agent::gateway::{BreakerState, CallRecord, Source};
use crate::agent::tasks::step_note::StepNote;
use crate::app::{App, Snapshot, format_date, format_minutes};
use crate::domain::gap::GapReason;
use crate::domain::graph::SkillGraph;
use crate::domain::level::Level;
use crate::domain::path::StepKey;
use crate::domain::profile::Profile;
use crate::domain::progress::{Evidence, Journey};
use crate::domain::schedule::Pace;
use crate::store::Learner;

/// The frame around every page.
pub struct Chrome {
    pub path: String,
    pub today: String,
    pub clock_offset: i64,
    pub chaos: String,
    pub chaos_on: bool,
    pub agent_label: String,
    pub agent_on: bool,
    /// A provider key is set. `agent_on` can still be false while the
    /// circuit breaker is open.
    pub ai_configured: bool,
}

impl Chrome {
    pub fn new(app: &App, path: impl Into<String>) -> Self {
        let status = app.agent.status();
        let chaos = app.chaos.get();
        let healthy = status.configured && !matches!(status.breaker, BreakerState::Open { .. });
        Self {
            path: path.into(),
            today: format_date(app.clock.today()),
            clock_offset: app.clock.offset_days(),
            chaos: chaos.as_str().into(),
            chaos_on: chaos != ChaosMode::Off,
            agent_label: status.client,
            agent_on: healthy,
            ai_configured: status.configured,
        }
    }
}

/// Shows where an answer came from: the model, or the built-in fallback.
pub struct Badge {
    pub class: &'static str,
    pub label: &'static str,
    pub detail: String,
}

impl From<&Source> for Badge {
    fn from(source: &Source) -> Self {
        match source {
            Source::Agent { .. } => Badge {
                class: "ai",
                label: "AI",
                detail: source.explain(),
            },
            Source::Fallback { .. } => Badge {
                class: "fallback",
                label: "Built-in",
                detail: source.explain(),
            },
        }
    }
}

pub struct Choice {
    pub value: String,
    pub label: String,
    pub selected: bool,
}

pub fn level_choices(selected: u8) -> Vec<Choice> {
    Level::ALL
        .iter()
        .map(|l| Choice {
            value: l.get().to_string(),
            label: l.to_string(),
            selected: l.get() == selected,
        })
        .collect()
}

pub fn role_choices(app: &App, selected: &str) -> Vec<Choice> {
    app.catalog
        .roles()
        .iter()
        .map(|r| Choice {
            value: r.id.clone(),
            label: r.title.clone(),
            selected: r.id == selected,
        })
        .collect()
}

pub fn skill_names(app: &App) -> Vec<String> {
    let mut names: Vec<String> = app.catalog.graph().iter().map(|s| s.name.clone()).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

// ---------------------------------------------------------------- home

pub struct LearnerCard {
    pub id: String,
    pub initials: String,
    pub name: String,
    pub goal: String,
    pub percent: u32,
    pub next: String,
    pub finish: String,
}

#[derive(Template)]
#[template(path = "home.html")]
pub struct HomePage {
    pub chrome: Chrome,
    pub learners: Vec<LearnerCard>,
}

// ---------------------------------------------------------------- new learner

pub struct DraftRow {
    pub skill: String,
    pub levels: Vec<Choice>,
    pub years: String,
    pub evidence: String,
}

impl DraftRow {
    pub fn blank() -> Self {
        Self {
            skill: String::new(),
            levels: level_choices(3),
            years: String::new(),
            evidence: String::new(),
        }
    }
}

#[derive(Template)]
#[template(path = "draft.html")]
pub struct DraftPage {
    pub chrome: Chrome,
    pub name: String,
    pub summary: String,
    pub minutes: u16,
    pub rows: Vec<DraftRow>,
    pub goal_hint: String,
    pub badge: Option<Badge>,
    pub roles: Vec<Choice>,
    pub levels: Vec<Choice>,
    pub skills: Vec<String>,
}

// ---------------------------------------------------------------- dashboard

pub struct SkillRow {
    pub id: u32,
    pub name: String,
    pub level: String,
    pub years: String,
    pub raised: String,
}

pub struct GapRow {
    pub id: u32,
    pub name: String,
    pub from: String,
    pub to: String,
    pub why: String,
    pub progress: String,
    pub added: bool,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "a view model: each flag picks one CSS class or tag in the template"
)]
pub struct StepRow {
    pub key: String,
    pub skill: String,
    pub level: String,
    pub minutes: String,
    pub saved: String,
    pub skippable: bool,
    pub done: String,
    pub is_done: bool,
    pub is_next: bool,
    pub locked: bool,
    pub logged: String,
}

pub struct SessionRow {
    pub day: String,
    pub items: Vec<String>,
}

pub struct ChangeView {
    pub when: String,
    pub cause: String,
    pub note: String,
    pub badge: Badge,
    pub added: Vec<String>,
    pub dropped: Vec<String>,
    pub kept_done: Vec<String>,
    pub time: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Plan,
    Profile,
}

/// "45 min a day: finish Mon 3 May, 61 days sooner".
pub struct FinishOption {
    pub minutes: u16,
    pub finish: String,
    pub sooner: String,
}

#[derive(Template)]
#[template(path = "learner.html")]
pub struct LearnerPage {
    pub chrome: Chrome,
    pub tab: Tab,
    pub just_saved: bool,
    /// "Golang L1 is done. Next up: Golang L2." Set by the handler.
    pub done_notice: String,
    pub initials: String,
    pub created: String,
    pub faster: Vec<FinishOption>,
    pub done_list: Vec<StepRow>,
    pub upcoming: Vec<StepRow>,
    pub later: Vec<StepRow>,
    pub id: String,
    pub name: String,
    pub summary: String,
    pub goal: String,
    pub goal_kind: String,
    pub minutes_per_day: u16,
    pub skills: Vec<SkillRow>,
    pub gaps: Vec<GapRow>,
    pub met: Vec<String>,
    pub removed: Vec<(u32, String)>,
    pub total: String,
    pub saved: String,
    pub finish: String,
    pub pace: String,
    pub pace_class: &'static str,
    pub missed: String,
    pub catch_up: String,
    pub sessions: Vec<SessionRow>,
    pub percent: u32,
    pub done_steps: usize,
    pub total_steps: usize,
    pub next: Option<StepRow>,
    pub change: Option<ChangeView>,
    pub roles: Vec<Choice>,
    pub levels: Vec<Choice>,
    pub skill_names: Vec<String>,
}

fn evidence_label(evidence: Evidence) -> String {
    match evidence {
        Evidence::Quiz { correct, total } => format!("passed check {correct}/{total}"),
        Evidence::SelfReport => "done, on your word".into(),
    }
}

pub fn step_row(
    snapshot: &Snapshot,
    learner: &Learner,
    key: StepKey,
    next: Option<StepKey>,
) -> Option<StepRow> {
    let step = snapshot.path.get(key)?;
    let graph = &snapshot.graph;
    let journey = &learner.journey;
    let saved = step
        .transfer
        .as_ref()
        .filter(|_| step.minutes_saved() > 0)
        .map(|t| {
            format!(
                "−{} thanks to {} (L{})",
                format_minutes(step.minutes_saved()),
                graph.name(t.from),
                t.from_level.get()
            )
        })
        .unwrap_or_default();
    let logged = journey.logged_minutes(key);
    Some(StepRow {
        key: key.to_string(),
        skill: graph.name(key.skill).to_owned(),
        level: key.level.to_string(),
        minutes: format_minutes(step.minutes),
        saved,
        skippable: step.skippable,
        done: journey
            .completed
            .get(&key)
            .map(|c| evidence_label(c.evidence))
            .unwrap_or_default(),
        is_done: journey.is_done(key),
        is_next: Some(key) == next,
        locked: !step.depends_on.iter().all(|d| journey.is_done(*d)),
        logged: if logged > 0 && !journey.is_done(key) {
            format!("{} logged", format_minutes(logged))
        } else {
            String::new()
        },
    })
}

/// Upcoming steps shown before the rest folds away.
const UPCOMING_SHOWN: usize = 8;

pub fn initials(name: &str) -> String {
    let letters: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect();
    if letters.is_empty() {
        "?".into()
    } else {
        letters.to_uppercase()
    }
}

pub fn learner_page(
    app: &App,
    learner: &Learner,
    snapshot: &Snapshot,
    tab: Tab,
    just_saved: bool,
) -> LearnerPage {
    let profile = &learner.profile;
    let graph = &snapshot.graph;
    let journey = &learner.journey;
    let today = app.clock.today();
    let next = journey.next_step(&snapshot.path).map(|s| s.key);

    let skills = skill_rows(profile, journey, graph);

    let gaps = gap_rows(snapshot, journey);

    let met = met_rows(snapshot);

    let removed = snapshot
        .gaps
        .removed
        .iter()
        .map(|r| (r.skill.0, graph.name(r.skill).to_owned()))
        .collect();

    let (done_list, open): (Vec<StepRow>, Vec<StepRow>) = snapshot
        .path
        .steps
        .iter()
        .filter_map(|s| step_row(snapshot, learner, s.key, next))
        .partition(|row| row.is_done);
    let mut upcoming = open;
    let later = upcoming.split_off(UPCOMING_SHOWN.min(upcoming.len()));

    let schedule = &snapshot.schedule;
    let (pace, pace_class) = match schedule.pace {
        Pace::OnTrack => ("On track".to_owned(), "ok"),
        Pace::Ahead(d) => (format!("{d} day{} ahead of plan", plural(d)), "ok"),
        Pace::Behind(d) => (format!("{d} day{} behind plan", plural(d)), "warn"),
    };
    let missed = if schedule.missed_days > 0 {
        format!(
            "You missed {} day{}. Nothing to make up: the plan simply starts again from today.",
            schedule.missed_days,
            plural(schedule.missed_days)
        )
    } else {
        String::new()
    };
    let catch_up = schedule
        .catch_up_minutes
        .map(|m| format!("Add {m} min a day for a week to get back on track."))
        .unwrap_or_default();
    let sessions = session_rows(snapshot, today);

    let faster = finish_options(snapshot, journey, profile.minutes_per_day, today);

    let change = change_view(snapshot, journey);

    let (goal_kind, role_id) = match &profile.goal {
        crate::domain::profile::Goal::Role { role_id } => ("role", role_id.as_str()),
        crate::domain::profile::Goal::Stack { .. } => ("stack", ""),
        crate::domain::profile::Goal::Project { .. } => ("text", ""),
    };

    LearnerPage {
        chrome: Chrome::new(
            app,
            match tab {
                Tab::Plan => format!("/learners/{}", profile.id),
                Tab::Profile => format!("/learners/{}/profile", profile.id),
            },
        ),
        tab,
        just_saved,
        done_notice: String::new(),
        initials: initials(&profile.name),
        created: format_date(profile.created_at.date()),
        faster,
        done_list,
        upcoming,
        later,
        id: profile.id.to_string(),
        name: profile.name.clone(),
        summary: profile.summary.clone(),
        goal: snapshot.goal_title.clone(),
        goal_kind: goal_kind.into(),
        minutes_per_day: profile.minutes_per_day,
        skills,
        gaps,
        met,
        removed,
        next: next.and_then(|k| step_row(snapshot, learner, k, next)),
        total: format_minutes(schedule.remaining_minutes),
        saved: if snapshot.path.minutes_saved() > 0 {
            format_minutes(snapshot.path.minutes_saved())
        } else {
            String::new()
        },
        finish: format_date(schedule.finish),
        pace,
        pace_class,
        missed,
        catch_up,
        sessions,
        percent: snapshot.stats.percent(),
        done_steps: snapshot.stats.done_steps,
        total_steps: snapshot.stats.total_steps,
        change,
        roles: role_choices(app, role_id),
        levels: level_choices(3),
        skill_names: skill_names(app),
    }
}

fn skill_rows(profile: &Profile, journey: &Journey, graph: &SkillGraph) -> Vec<SkillRow> {
    let mut skills: Vec<_> = profile.skills.iter().collect();
    skills.sort_by(|a, b| {
        b.1.level
            .cmp(&a.1.level)
            .then_with(|| graph.name(*a.0).cmp(graph.name(*b.0)))
    });
    skills
        .into_iter()
        .map(|(id, exp)| {
            let effective = journey.effective_level(*id, Some(exp.level));
            SkillRow {
                id: id.0,
                name: graph.name(*id).to_owned(),
                level: exp.level.to_string(),
                years: if exp.years > 0.0 {
                    format!("{} y", exp.years)
                } else {
                    String::new()
                },
                raised: effective
                    .filter(|l| *l > exp.level)
                    .map(|l| format!("now L{} via Bridge", l.get()))
                    .unwrap_or_default(),
            }
        })
        .collect()
}

fn gap_rows(snapshot: &Snapshot, journey: &Journey) -> Vec<GapRow> {
    let graph = &snapshot.graph;
    snapshot
        .gaps
        .gaps
        .iter()
        .map(|g| {
            let why: Vec<String> = g
                .reasons
                .iter()
                .map(|r| match r {
                    GapReason::Goal => "goal".to_owned(),
                    GapReason::PrerequisiteOf(s) => format!("needed for {}", graph.name(*s)),
                    GapReason::AddedByYou => "added by you".to_owned(),
                })
                .collect();
            let reached = journey.effective_level(g.skill, g.current);
            GapRow {
                id: g.skill.0,
                name: graph.name(g.skill).to_owned(),
                from: g
                    .current
                    .map_or_else(|| "none".to_owned(), |l| format!("L{}", l.get())),
                to: format!("L{}", g.required.get()),
                why: why.join(", "),
                progress: reached
                    .filter(|l| Some(*l) > g.current)
                    .map(|l| format!("L{} reached", l.get()))
                    .unwrap_or_default(),
                added: g.reasons.contains(&GapReason::AddedByYou),
            }
        })
        .collect()
}

fn met_rows(snapshot: &Snapshot) -> Vec<String> {
    let graph = &snapshot.graph;
    snapshot
        .gaps
        .met
        .iter()
        .map(|(req, have)| {
            format!(
                "{} (you L{}, needs L{})",
                graph.name(req.skill),
                have.get(),
                req.level.get()
            )
        })
        .collect()
}

fn session_rows(snapshot: &Snapshot, today: Date) -> Vec<SessionRow> {
    let schedule = &snapshot.schedule;
    schedule
        .upcoming
        .iter()
        .map(|s| SessionRow {
            day: match (s.on - today).whole_days() {
                0 => "Today".to_owned(),
                1 => "Tomorrow".to_owned(),
                _ => format_date(s.on),
            },
            items: s
                .items
                .iter()
                .map(|i| {
                    format!(
                        "{} · {}",
                        snapshot.step_label(i.step),
                        format_minutes(i.minutes)
                    )
                })
                .collect(),
        })
        .collect()
}

fn finish_options(
    snapshot: &Snapshot,
    journey: &Journey,
    minutes_per_day: u16,
    today: Date,
) -> Vec<FinishOption> {
    let schedule = &snapshot.schedule;
    [30u16, 45, 60, 90]
        .into_iter()
        .filter(|m| *m > minutes_per_day)
        .take(2)
        .filter_map(|m| {
            let finish = crate::domain::schedule::finish_date(&snapshot.path, journey, m, today);
            let days = (schedule.finish - finish).whole_days();
            (days > 0).then(|| FinishOption {
                minutes: m,
                finish: format_date(finish),
                sooner: format!("{days} day{} sooner", if days == 1 { "" } else { "s" }),
            })
        })
        .collect()
}

fn change_view(snapshot: &Snapshot, journey: &Journey) -> Option<ChangeView> {
    journey.last_change.as_ref().map(|c| {
        let label = |k: &StepKey| snapshot.step_label(*k);
        ChangeView {
            when: format_date(c.on),
            cause: c.cause.clone(),
            note: c.note.clone(),
            badge: Badge {
                class: if c.note_by_agent { "ai" } else { "fallback" },
                label: if c.note_by_agent { "AI" } else { "Built-in" },
                detail: c.note_source.clone(),
            },
            added: c.diff.added.iter().map(label).collect(),
            dropped: c.diff.dropped.iter().map(label).collect(),
            kept_done: c.diff.done_but_dropped.iter().map(label).collect(),
            time: format!(
                "{} → {}",
                format_minutes(c.diff.minutes_before),
                format_minutes(c.diff.minutes_after)
            ),
        }
    })
}

fn plural(n: u32) -> &'static str {
    if n == 1 { "" } else { "s" }
}

// ---------------------------------------------------------------- step

#[derive(Template)]
#[template(path = "step.html")]
pub struct StepPage {
    pub chrome: Chrome,
    pub learner_id: String,
    pub learner_name: String,
    pub step: StepRow,
    pub can_do: String,
    pub full: String,
    pub transfer: String,
    pub needs: Vec<String>,
    pub remaining: String,
    pub note: StepNote,
    pub badge: Badge,
    pub session_minutes: u16,
    /// The neighbours on the path, as (key, label).
    pub prev: Option<(String, String)>,
    pub after: Option<(String, String)>,
    /// The self-check came back with statements unticked.
    pub unchecked: bool,
    /// The note came from the model, so there is something to compare.
    pub can_compare: bool,
    /// The built-in note for the same step, when comparing.
    pub built_in: Option<StepNote>,
}

#[derive(Template)]
#[template(path = "quiz.html")]
pub struct QuizPage {
    pub chrome: Chrome,
    pub learner_id: String,
    pub key: String,
    pub title: String,
    pub questions: Vec<String>,
    pub graded: bool,
    pub badge: Badge,
}

pub struct MarkRow {
    pub question: String,
    pub answer: String,
    pub correct: bool,
    pub feedback: String,
}

#[derive(Template)]
#[template(path = "graded.html")]
pub struct GradedPage {
    pub chrome: Chrome,
    /// After a pass, the next open step as (key, label).
    pub next: Option<(String, String)>,
    pub learner_id: String,
    pub key: String,
    pub title: String,
    pub graded: bool,
    pub passed: bool,
    pub score: String,
    pub summary: String,
    pub marks: Vec<MarkRow>,
    pub questions: Vec<String>,
    pub answers: Vec<String>,
    pub badge: Badge,
}

// ---------------------------------------------------------------- reorder

#[derive(Template)]
#[template(path = "move.html")]
pub struct MovePage {
    pub chrome: Chrome,
    pub learner_id: String,
    pub key: String,
    pub title: String,
    /// Earlier open steps it may go in front of.
    pub allowed: Vec<Choice>,
    /// Earlier open steps it can't pass: still offered, so Bridge can say why.
    pub blocked: Vec<Choice>,
}

#[derive(Template)]
#[template(path = "argue.html")]
pub struct ArguePage {
    pub chrome: Chrome,
    pub learner_id: String,
    pub key: String,
    pub before: String,
    pub title: String,
    pub before_title: String,
    pub reason: String,
    pub blocked: Vec<String>,
    pub verdict: String,
    pub verdict_class: &'static str,
    pub argument: String,
    pub risk: String,
    pub suggestion: String,
    pub facts: String,
    pub badge: Option<Badge>,
}

// ---------------------------------------------------------------- agent status

pub struct ModeRow {
    pub value: &'static str,
    pub description: &'static str,
    pub active: bool,
}

pub struct CallRow {
    pub at: String,
    pub task: &'static str,
    pub badge: Badge,
    pub detail: String,
    pub attempts: Vec<String>,
}

#[derive(Template)]
#[template(path = "agent.html")]
pub struct AgentPage {
    pub chrome: Chrome,
    pub client: String,
    pub configured: bool,
    pub breaker: String,
    pub breaker_open: bool,
    pub timeout_secs: u64,
    pub modes: Vec<ModeRow>,
    pub calls: Vec<CallRow>,
}

impl From<&CallRecord> for CallRow {
    fn from(call: &CallRecord) -> Self {
        let t = call.at.time();
        CallRow {
            at: format!("{:02}:{:02}:{:02}", t.hour(), t.minute(), t.second()),
            task: call.task,
            badge: Badge::from(&call.source),
            detail: call.source.explain(),
            attempts: call.attempts.clone(),
        }
    }
}

/// Escapes text for HTML and turns `backticks` into <code>. Models write
/// code in questions and notes; this keeps it readable without trusting
/// any markup they send.
pub fn rich(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for (i, part) in text.split('`').enumerate() {
        let odd = i % 2 == 1;
        if odd {
            out.push_str("<code>");
        }
        for c in part.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&#39;"),
                c => out.push(c),
            }
        }
        if odd {
            out.push_str("</code>");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_escapes_and_marks_code() {
        assert_eq!(
            rich("use `x < y` & go"),
            "use <code>x &lt; y</code> &amp; go"
        );
        assert_eq!(rich("<script>"), "&lt;script&gt;");
        assert_eq!(rich("odd `tick"), "odd <code>tick</code>");
    }

    #[test]
    fn initials_from_names() {
        assert_eq!(initials("Ana Silva"), "AS");
        assert_eq!(initials("bo"), "B");
        assert_eq!(initials("  "), "?");
    }
}
