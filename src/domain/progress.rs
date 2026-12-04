//! What the learner has done, and what changes when the path changes.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use time::Date;

use super::graph::SkillId;
use super::level::Level;
use super::path::{LearningPath, Step, StepKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Evidence {
    /// Passed a check: questions written and graded by the agent.
    Quiz { correct: u8, total: u8 },
    /// The learner said so. Used when the agent can't check.
    SelfReport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Completion {
    #[serde(with = "super::iso_date")]
    pub on: Date,
    pub evidence: Evidence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionLog {
    #[serde(with = "super::iso_date")]
    pub on: Date,
    pub step: StepKey,
    pub minutes: u32,
}

/// How a path changed after an edit to the profile, the goal or the gaps.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PathDiff {
    pub kept: Vec<StepKey>,
    pub added: Vec<StepKey>,
    pub dropped: Vec<StepKey>,
    /// Finished steps the new path no longer needs. The work isn't lost: it
    /// still counts towards the learner's level.
    pub done_but_dropped: Vec<StepKey>,
    pub minutes_before: u32,
    pub minutes_after: u32,
}

impl PathDiff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.dropped.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PathChange {
    #[serde(with = "super::iso_date")]
    pub on: Date,
    pub cause: String,
    pub diff: PathDiff,
    /// A short explanation for the learner, written by the agent or by a template.
    pub note: String,
    pub note_by_agent: bool,
    /// Where the note came from, in words (model and latency, or why not).
    pub note_source: String,
}

/// Everything that happens after the path is made.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Journey {
    pub completed: BTreeMap<StepKey, Completion>,
    pub sessions: Vec<SessionLog>,
    /// Order the learner asked for. The planner follows it where it can.
    pub preferred_order: Vec<StepKey>,
    /// Finish date the learner saw when the path last changed. Used to tell
    /// whether they are on track.
    #[serde(with = "super::iso_date::option", default)]
    pub baseline_finish: Option<Date>,
    pub last_change: Option<PathChange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Stats {
    pub done_steps: usize,
    pub total_steps: usize,
    pub done_minutes: u32,
    pub total_minutes: u32,
}

impl Stats {
    /// Share of the estimated time already done. Never shows 0% once a step
    /// is done, nor 100% while one is left.
    pub fn percent(&self) -> u32 {
        let raw = (self.done_minutes * 100)
            .checked_div(self.total_minutes)
            .unwrap_or(100);
        match (self.done_steps, self.total_steps) {
            (0, _) => raw,
            (done, total) if done < total => raw.clamp(1, 99),
            _ => 100,
        }
    }
}

impl Journey {
    /// Forgets completions, sessions and the last change. The learner's
    /// preferred order stays: it is a choice, not progress.
    pub fn reset_progress(&mut self) {
        self.completed.clear();
        self.sessions.clear();
        self.last_change = None;
        self.baseline_finish = None;
    }

    pub fn is_done(&self, key: StepKey) -> bool {
        self.completed.contains_key(&key)
    }

    pub fn logged_minutes(&self, key: StepKey) -> u32 {
        self.sessions
            .iter()
            .filter(|s| s.step == key)
            .map(|s| s.minutes)
            .sum()
    }

    pub fn logged_on(&self, day: Date) -> u32 {
        self.sessions
            .iter()
            .filter(|s| s.on == day)
            .map(|s| s.minutes)
            .sum()
    }

    /// Minutes still needed for a step, given what was logged against it.
    pub fn remaining_minutes(&self, step: &Step) -> u32 {
        if self.is_done(step.key) {
            0
        } else {
            step.minutes.saturating_sub(self.logged_minutes(step.key))
        }
    }

    /// Steps the learner can start now: not done, every dependency done.
    pub fn available<'p>(&self, path: &'p LearningPath) -> impl Iterator<Item = &'p Step> {
        path.steps
            .iter()
            .filter(|s| !self.is_done(s.key) && s.depends_on.iter().all(|d| self.is_done(*d)))
    }

    /// The step to work on next: the first available one in path order.
    pub fn next_step<'p>(&self, path: &'p LearningPath) -> Option<&'p Step> {
        self.available(path).next()
    }

    pub fn complete(&mut self, key: StepKey, evidence: Evidence, on: Date) {
        self.completed.insert(key, Completion { on, evidence });
    }

    pub fn reopen(&mut self, key: StepKey) {
        self.completed.remove(&key);
    }

    pub fn log_session(&mut self, step: StepKey, minutes: u32, on: Date) {
        if minutes > 0 {
            self.sessions.push(SessionLog { on, step, minutes });
        }
    }

    pub fn last_active(&self) -> Option<Date> {
        let sessions = self.sessions.iter().map(|s| s.on);
        let completions = self.completed.values().map(|c| c.on);
        sessions.chain(completions).max()
    }

    /// Whole days between the last activity and `today`, not counting either.
    pub fn missed_days(&self, today: Date) -> u32 {
        self.last_active().map_or(0, |last| {
            u32::try_from((today - last).whole_days().saturating_sub(1)).unwrap_or(0)
        })
    }

    /// The level the learner has now: declared, raised by finished steps.
    pub fn effective_level(&self, skill: SkillId, declared: Option<Level>) -> Option<Level> {
        let mut level = declared;
        loop {
            let next = level.map_or(Some(Level::AWARE), |l| Level::new(l.get() + 1).ok());
            match next {
                Some(next) if self.is_done(StepKey { skill, level: next }) => level = Some(next),
                _ => return level,
            }
        }
    }

    pub fn stats(&self, path: &LearningPath) -> Stats {
        let done = path.steps.iter().filter(|s| self.is_done(s.key));
        Stats {
            done_steps: done.clone().count(),
            total_steps: path.steps.len(),
            done_minutes: done.map(|s| s.minutes).sum(),
            total_minutes: path.total_minutes(),
        }
    }

    /// Moves `step` to sit just before `before` in the learner's preferred order.
    pub fn prefer_before(&mut self, path: &LearningPath, step: StepKey, before: StepKey) {
        let mut order = path.keys();
        order.retain(|k| *k != step);
        let at = order
            .iter()
            .position(|k| *k == before)
            .unwrap_or(order.len());
        order.insert(at, step);
        self.preferred_order = order;
    }
}

pub fn diff_paths(old: &LearningPath, new: &LearningPath, journey: &Journey) -> PathDiff {
    let old_keys: BTreeSet<_> = old.keys().into_iter().collect();
    let new_keys: BTreeSet<_> = new.keys().into_iter().collect();
    let dropped: Vec<_> = old
        .keys()
        .into_iter()
        .filter(|k| !new_keys.contains(k))
        .collect();
    PathDiff {
        kept: new
            .keys()
            .into_iter()
            .filter(|k| old_keys.contains(k))
            .collect(),
        added: new
            .keys()
            .into_iter()
            .filter(|k| !old_keys.contains(k))
            .collect(),
        done_but_dropped: dropped
            .iter()
            .copied()
            .filter(|k| journey.is_done(*k))
            .collect(),
        dropped,
        minutes_before: old.total_minutes(),
        minutes_after: new.total_minutes(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn key(skill: u32, level: u8) -> StepKey {
        StepKey {
            skill: SkillId(skill),
            level: Level::new(level).unwrap(),
        }
    }

    fn step(k: StepKey, minutes: u32, deps: &[StepKey]) -> Step {
        Step {
            key: k,
            minutes,
            full_minutes: minutes,
            transfer: None,
            skippable: false,
            depends_on: deps.to_vec(),
            for_goal: true,
        }
    }

    fn path() -> LearningPath {
        LearningPath {
            steps: vec![
                step(key(1, 1), 60, &[]),
                step(key(1, 2), 120, &[key(1, 1)]),
                step(key(2, 1), 30, &[key(1, 2)]),
            ],
        }
    }

    #[test]
    fn next_step_waits_for_dependencies() {
        let path = path();
        let mut journey = Journey::default();
        assert_eq!(journey.next_step(&path).unwrap().key, key(1, 1));
        journey.complete(key(1, 1), Evidence::SelfReport, date!(2026 - 12 - 04));
        assert_eq!(journey.next_step(&path).unwrap().key, key(1, 2));
        journey.complete(key(1, 2), Evidence::SelfReport, date!(2026 - 12 - 04));
        journey.complete(key(2, 1), Evidence::SelfReport, date!(2026 - 12 - 04));
        assert!(journey.next_step(&path).is_none());
        assert_eq!(journey.stats(&path).percent(), 100);
    }

    #[test]
    fn logged_minutes_reduce_what_is_left() {
        let path = path();
        let mut journey = Journey::default();
        journey.log_session(key(1, 2), 50, date!(2026 - 12 - 04));
        assert_eq!(journey.remaining_minutes(&path.steps[1]), 70);
        journey.log_session(key(1, 2), 500, date!(2026 - 12 - 05));
        assert_eq!(journey.remaining_minutes(&path.steps[1]), 0);
    }

    #[test]
    fn missed_days_count_the_gap() {
        let mut journey = Journey::default();
        assert_eq!(journey.missed_days(date!(2026 - 12 - 10)), 0);
        journey.log_session(key(1, 1), 20, date!(2026 - 12 - 04));
        assert_eq!(journey.missed_days(date!(2026 - 12 - 05)), 0);
        assert_eq!(journey.missed_days(date!(2026 - 12 - 07)), 2);
    }

    #[test]
    fn effective_level_climbs_with_finished_steps() {
        let mut journey = Journey::default();
        journey.complete(key(1, 3), Evidence::SelfReport, date!(2026 - 12 - 04));
        assert_eq!(
            journey.effective_level(SkillId(1), Some(Level::BEGINNER)),
            Some(Level::WORKING)
        );
        // A gap in the chain stops the climb.
        assert_eq!(journey.effective_level(SkillId(1), None), None);
    }

    #[test]
    fn diff_keeps_progress_and_reports_dropped_work() {
        let old = path();
        let new = LearningPath {
            steps: vec![step(key(1, 1), 60, &[]), step(key(3, 1), 45, &[])],
        };
        let mut journey = Journey::default();
        journey.complete(key(2, 1), Evidence::SelfReport, date!(2026 - 12 - 04));
        let diff = diff_paths(&old, &new, &journey);
        assert_eq!(diff.kept, [key(1, 1)]);
        assert_eq!(diff.added, [key(3, 1)]);
        assert_eq!(diff.dropped, [key(1, 2), key(2, 1)]);
        assert_eq!(diff.done_but_dropped, [key(2, 1)]);
        assert_eq!((diff.minutes_before, diff.minutes_after), (210, 105));
    }

    #[test]
    fn prefer_before_moves_a_step() {
        let path = path();
        let mut journey = Journey::default();
        journey.prefer_before(&path, key(2, 1), key(1, 1));
        assert_eq!(journey.preferred_order, [key(2, 1), key(1, 1), key(1, 2)]);
    }

    #[test]
    fn dates_are_stored_as_iso_strings() {
        let mut journey = Journey::default();
        journey.log_session(key(1, 1), 20, date!(2026 - 12 - 04));
        journey.baseline_finish = Some(date!(2027 - 02 - 01));
        let json = serde_json::to_value(&journey).unwrap();
        assert_eq!(json["sessions"][0]["on"], "2026-12-04");
        assert_eq!(json["baseline_finish"], "2027-02-01");
        let back: Journey = serde_json::from_value(json).unwrap();
        assert_eq!(back, journey);
    }

    #[test]
    fn percent_never_hides_progress() {
        let stats = |done_steps, done_minutes| Stats {
            done_steps,
            total_steps: 20,
            done_minutes,
            total_minutes: 7000,
        };
        assert_eq!(stats(0, 0).percent(), 0);
        assert_eq!(stats(1, 30).percent(), 1);
        assert_eq!(stats(19, 6990).percent(), 99);
        assert_eq!(stats(10, 3500).percent(), 50);
    }

    #[test]
    fn reset_clears_progress_but_keeps_nothing_stale() {
        let mut journey = Journey::default();
        journey.log_session(key(1, 1), 20, date!(2026 - 12 - 04));
        journey.complete(key(1, 1), Evidence::SelfReport, date!(2026 - 12 - 04));
        journey.reset_progress();
        assert!(journey.completed.is_empty() && journey.sessions.is_empty());
        assert!(journey.last_change.is_none());
    }
}
