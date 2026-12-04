//! Fits the path into a daily time budget, such as 20 minutes before standup.
//!
//! The schedule is always computed from today, so a missed day never breaks
//! anything: the finish date moves, and the learner can see by how much.

use serde::Serialize;
use time::{Date, Duration};

use super::path::{LearningPath, StepKey};
use super::progress::Journey;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionItem {
    pub step: StepKey,
    pub minutes: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Session {
    #[serde(with = "super::iso_date")]
    pub on: Date,
    pub items: Vec<SessionItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "days", rename_all = "snake_case")]
pub enum Pace {
    OnTrack,
    Ahead(u32),
    Behind(u32),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Schedule {
    pub minutes_per_day: u32,
    pub remaining_minutes: u32,
    /// The next few sessions, starting today.
    pub upcoming: Vec<Session>,
    #[serde(with = "super::iso_date")]
    pub finish: Date,
    pub pace: Pace,
    pub missed_days: u32,
    /// Extra minutes a day, for a week, that would win back the lost days.
    pub catch_up_minutes: Option<u32>,
}

const DAYS_SHOWN: usize = 5;

pub fn schedule(
    path: &LearningPath,
    journey: &Journey,
    minutes_per_day: u16,
    today: Date,
) -> Schedule {
    let per_day = u32::from(minutes_per_day.max(5));
    let mut queue: Vec<SessionItem> = path
        .steps
        .iter()
        .map(|s| SessionItem {
            step: s.key,
            minutes: journey.remaining_minutes(s),
        })
        .filter(|item| item.minutes > 0)
        .collect();
    queue.reverse();
    let remaining_minutes: u32 = queue.iter().map(|i| i.minutes).sum();

    let mut upcoming = Vec::new();
    let mut day = today;
    // What's already been done today counts against today's budget.
    let mut capacity = per_day.saturating_sub(journey.logged_on(today));
    let mut finish = today;
    while let Some(mut item) = queue.pop() {
        if capacity == 0 {
            day = day.next_day().unwrap_or(day);
            capacity = per_day;
        }
        let used = item.minutes.min(capacity);
        capacity -= used;
        finish = day;
        if upcoming.len() < DAYS_SHOWN || upcoming.last().is_some_and(|s: &Session| s.on == day) {
            match upcoming.last_mut() {
                Some(session) if session.on == day => session.items.push(SessionItem {
                    step: item.step,
                    minutes: used,
                }),
                _ => upcoming.push(Session {
                    on: day,
                    items: vec![SessionItem {
                        step: item.step,
                        minutes: used,
                    }],
                }),
            }
        }
        item.minutes -= used;
        if item.minutes > 0 {
            queue.push(item);
        }
    }

    let pace = match journey.baseline_finish {
        Some(baseline) if finish > baseline => Pace::Behind(whole_days(finish - baseline)),
        Some(baseline) if finish < baseline => Pace::Ahead(whole_days(baseline - finish)),
        _ => Pace::OnTrack,
    };
    let catch_up_minutes = match pace {
        Pace::Behind(days) => Some((days * per_day).div_ceil(7)),
        _ => None,
    };

    Schedule {
        minutes_per_day: per_day,
        remaining_minutes,
        upcoming,
        finish,
        pace,
        missed_days: journey.missed_days(today),
        catch_up_minutes,
    }
}

/// The finish date a schedule would give, used as the baseline after a replan.
pub fn finish_date(
    path: &LearningPath,
    journey: &Journey,
    minutes_per_day: u16,
    today: Date,
) -> Date {
    schedule(path, journey, minutes_per_day, today).finish
}

/// Days a number of minutes takes at a daily budget, rounded up.
pub fn days_for(minutes: u32, minutes_per_day: u16) -> u32 {
    minutes.div_ceil(u32::from(minutes_per_day.max(5)))
}

pub fn add_days(date: Date, days: u32) -> Date {
    date.checked_add(Duration::days(i64::from(days)))
        .unwrap_or(date)
}

/// Days in a positive span, saturating rather than wrapping.
fn whole_days(span: time::Duration) -> u32 {
    u32::try_from(span.whole_days()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph::SkillId;
    use crate::domain::level::Level;
    use crate::domain::path::Step;
    use crate::domain::progress::Evidence;
    use time::macros::date;

    fn path(minutes: &[u32]) -> LearningPath {
        LearningPath {
            steps: minutes
                .iter()
                .enumerate()
                .map(|(i, m)| Step {
                    key: StepKey {
                        skill: SkillId(u32::try_from(i).unwrap() + 1),
                        level: Level::AWARE,
                    },
                    minutes: *m,
                    full_minutes: *m,
                    transfer: None,
                    skippable: false,
                    depends_on: vec![],
                    for_goal: true,
                })
                .collect(),
        }
    }

    #[test]
    fn splits_steps_across_days() {
        let today = date!(2026 - 12 - 04);
        let s = schedule(&path(&[30, 15]), &Journey::default(), 20, today);
        assert_eq!(s.remaining_minutes, 45);
        assert_eq!(s.finish, date!(2026 - 12 - 06));
        assert_eq!(s.upcoming[0].items[0].minutes, 20);
        assert_eq!(s.upcoming[1].items.len(), 2);
        assert_eq!(s.pace, Pace::OnTrack);
    }

    #[test]
    fn minutes_logged_today_use_up_todays_budget() {
        let p = path(&[40]);
        let today = date!(2026 - 12 - 04);
        let mut journey = Journey::default();
        journey.log_session(p.steps[0].key, 20, today);
        let s = schedule(&p, &journey, 20, today);
        assert_eq!(s.remaining_minutes, 20);
        assert_eq!(s.finish, date!(2026 - 12 - 05));
    }

    #[test]
    fn a_missed_day_moves_the_finish_and_offers_a_catch_up() {
        let p = path(&[100]);
        let monday = date!(2026 - 12 - 07);
        let mut journey = Journey {
            baseline_finish: Some(finish_date(&p, &Journey::default(), 20, monday)),
            ..Journey::default()
        };
        journey.log_session(p.steps[0].key, 20, monday);

        // Nothing on Tuesday. On Wednesday the plan simply starts from today.
        let wednesday = date!(2026 - 12 - 09);
        let s = schedule(&p, &journey, 20, wednesday);
        assert_eq!(s.missed_days, 1);
        assert_eq!(s.pace, Pace::Behind(1));
        assert_eq!(s.catch_up_minutes, Some(3));
        assert_eq!(s.upcoming[0].on, wednesday);
    }

    #[test]
    fn finished_path_has_nothing_left() {
        let p = path(&[30]);
        let mut journey = Journey::default();
        journey.complete(p.steps[0].key, Evidence::SelfReport, date!(2026 - 12 - 04));
        let s = schedule(&p, &journey, 20, date!(2026 - 12 - 04));
        assert_eq!(s.remaining_minutes, 0);
        assert!(s.upcoming.is_empty());
    }

    #[test]
    fn days_for_rounds_up() {
        assert_eq!(days_for(41, 20), 3);
        assert_eq!(days_for(0, 20), 0);
    }
}
