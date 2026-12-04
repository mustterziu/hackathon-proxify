//! Turns gaps into an ordered list of steps, each with a time estimate.
//!
//! One step means "take this skill up one level". Steps follow the skill
//! graph: a parent skill's basics come before its children, and level 2 comes
//! before level 3. Inside those rules the learner can reorder steps.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::catalog::Catalog;
use super::gap::{GapAnalysis, GapReason, PREREQUISITE_LEVEL};
use super::graph::{SkillGraph, SkillId};
use super::level::Level;
use super::profile::CustomSkill;

/// Identifies a step: reach `level` in `skill`. Stable across replans, so
/// progress survives a change of goal. Written as `"<skill>-<level>"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StepKey {
    pub skill: SkillId,
    pub level: Level,
}

impl fmt::Display for StepKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}", self.skill, self.level.get())
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
#[error("not a step key: {0:?}")]
pub struct InvalidStepKey(String);

impl FromStr for StepKey {
    type Err = InvalidStepKey;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidStepKey(s.to_owned());
        let (skill, level) = s.split_once('-').ok_or_else(invalid)?;
        let skill = skill.parse().map_err(|_| invalid())?;
        let level = level
            .parse::<u8>()
            .ok()
            .and_then(|l| Level::new(l).ok())
            .ok_or_else(invalid)?;
        Ok(StepKey {
            skill: SkillId(skill),
            level,
        })
    }
}

impl Serialize for StepKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for StepKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// Knowledge the learner brings from a related skill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transfer {
    pub from: SkillId,
    pub from_level: Level,
    pub group: String,
    pub carries_over: String,
}

impl Transfer {
    /// Share of the normal effort still needed when the related skill is at
    /// `from_level`. Knowledge only transfers up to the level you hold.
    fn effort_factor(&self, step_level: Level) -> f64 {
        if step_level > self.from_level {
            return 1.0;
        }
        match self.from_level.get() {
            5 | 4 => 0.5,
            3 => 0.65,
            2 => 0.85,
            _ => 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    pub key: StepKey,
    /// Estimated minutes, after transfer credit.
    pub minutes: u32,
    /// Estimated minutes for someone with no related experience.
    pub full_minutes: u32,
    pub transfer: Option<Transfer>,
    /// The learner probably knows this already and can prove it with a quick check.
    pub skippable: bool,
    /// Steps that must be done first.
    pub depends_on: Vec<StepKey>,
    /// The goal itself asks for this skill (not only as a prerequisite).
    pub for_goal: bool,
}

impl Step {
    pub fn minutes_saved(&self) -> u32 {
        self.full_minutes - self.minutes
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LearningPath {
    pub steps: Vec<Step>,
}

impl LearningPath {
    pub fn total_minutes(&self) -> u32 {
        self.steps.iter().map(|s| s.minutes).sum()
    }

    pub fn minutes_saved(&self) -> u32 {
        self.steps.iter().map(Step::minutes_saved).sum()
    }

    pub fn get(&self, key: StepKey) -> Option<&Step> {
        self.steps.iter().find(|s| s.key == key)
    }

    pub fn position(&self, key: StepKey) -> Option<usize> {
        self.steps.iter().position(|s| s.key == key)
    }

    pub fn keys(&self) -> Vec<StepKey> {
        self.steps.iter().map(|s| s.key).collect()
    }

    /// Steps that list `key` as a direct dependency.
    pub fn dependents(&self, key: StepKey) -> impl Iterator<Item = &Step> {
        self.steps
            .iter()
            .filter(move |s| s.depends_on.contains(&key))
    }
}

/// What moving one step in front of another would do.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MoveCheck {
    /// The move would put a step ahead of something it needs. Not negotiable.
    Blocked { because: Vec<StepKey> },
    Allowed {
        /// Steps that end up later than before.
        pushed_back: Vec<StepKey>,
        /// Minutes those steps wait, for an earlier move: the moved step's estimate.
        delay_minutes: u32,
        /// Later steps that need the moved one.
        unlocks: usize,
    },
}

impl LearningPath {
    fn all_dependencies(&self, key: StepKey) -> BTreeSet<StepKey> {
        let mut seen = BTreeSet::new();
        let mut stack = self
            .get(key)
            .map(|s| s.depends_on.clone())
            .unwrap_or_default();
        while let Some(dep) = stack.pop() {
            if seen.insert(dep) {
                stack.extend(
                    self.get(dep)
                        .into_iter()
                        .flat_map(|s| s.depends_on.iter().copied()),
                );
            }
        }
        seen
    }

    /// Checks moving `step` to sit just before `before`, against the graph's
    /// hard rules. Whether it's a good idea is for the agent to argue.
    pub fn check_move(&self, step: StepKey, before: StepKey) -> Option<MoveCheck> {
        let from = self.position(step)?;
        let to = self.position(before)?;
        if from == to {
            return Some(MoveCheck::Allowed {
                pushed_back: Vec::new(),
                delay_minutes: 0,
                unlocks: 0,
            });
        }
        let unlocks = self
            .steps
            .iter()
            .filter(|s| self.all_dependencies(s.key).contains(&step))
            .count();

        if to < from {
            // Earlier: everything in between must not be something it needs.
            let needs = self.all_dependencies(step);
            let because: Vec<_> = self.steps[to..from]
                .iter()
                .map(|s| s.key)
                .filter(|k| needs.contains(k))
                .collect();
            if !because.is_empty() {
                return Some(MoveCheck::Blocked { because });
            }
            Some(MoveCheck::Allowed {
                pushed_back: self.steps[to..from].iter().map(|s| s.key).collect(),
                delay_minutes: self.steps[from].minutes,
                unlocks,
            })
        } else {
            // Later: nothing it jumps over may depend on it.
            let because: Vec<_> = self.steps[from + 1..to]
                .iter()
                .filter(|s| self.all_dependencies(s.key).contains(&step))
                .map(|s| s.key)
                .collect();
            if !because.is_empty() {
                return Some(MoveCheck::Blocked { because });
            }
            Some(MoveCheck::Allowed {
                pushed_back: vec![step],
                delay_minutes: self.steps[from + 1..to].iter().map(|s| s.minutes).sum(),
                unlocks,
            })
        }
    }
}

/// Hours to go from the level below to this level, for a root skill.
const HOURS_TO_REACH: [f64; 5] = [2.0, 6.0, 15.0, 30.0, 60.0];

/// Child skills build on their parent, so they take less time on their own.
fn depth_factor(depth: usize) -> f64 {
    match depth {
        0 => 1.0,
        1 => 0.8,
        _ => 0.6,
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "estimates are positive and a few thousand minutes at most"
)]
fn round_minutes(minutes: f64) -> u32 {
    let rounded = ((minutes / 5.0).round() * 5.0) as u32;
    rounded.max(15)
}

/// Everything the planner reads. Borrowed, so planning never mutates state.
pub struct PlanInput<'a, K: Fn(SkillId) -> Option<Level>> {
    pub graph: &'a SkillGraph,
    pub catalog: &'a Catalog,
    pub custom_skills: &'a [CustomSkill],
    pub gaps: &'a GapAnalysis,
    pub known: K,
    /// The learner's preferred order. Followed wherever prerequisites allow.
    pub preferred_order: &'a [StepKey],
}

/// Finds the related skill the learner knows best, if any.
pub fn best_transfer(
    skill: SkillId,
    catalog: &Catalog,
    custom_skills: &[CustomSkill],
    known: impl Fn(SkillId) -> Option<Level>,
) -> Option<Transfer> {
    let from_groups = catalog.groups_of(skill).flat_map(|group| {
        group
            .skills
            .iter()
            .filter(move |s| **s != skill)
            .map(move |s| (*s, group.name.clone(), group.carries_over.clone()))
    });

    let custom_link = |from: SkillId| {
        (
            from,
            "Related skills".to_owned(),
            "Core concepts and habits from a related skill.".to_owned(),
        )
    };
    let from_custom = custom_skills.iter().flat_map(|c| {
        let outgoing: Vec<_> = if c.id == skill {
            c.related.iter().copied().map(custom_link).collect()
        } else if c.related.contains(&skill) {
            vec![custom_link(c.id)]
        } else {
            Vec::new()
        };
        outgoing
    });

    from_groups
        .chain(from_custom)
        .filter_map(|(from, group, carries_over)| {
            let from_level = known(from)?;
            (from_level >= Level::BEGINNER).then_some(Transfer {
                from,
                from_level,
                group,
                carries_over,
            })
        })
        .max_by_key(|t| (t.from_level, std::cmp::Reverse(t.from)))
}

/// Ordering used when the learner hasn't said otherwise: get working-level
/// foundations across the goal first, then deepen, one goal skill at a time.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Priority {
    Preferred(usize),
    Default {
        deepening: bool,
        rank: usize,
        level: Level,
        depth: usize,
        name: String,
    },
}

pub fn plan<K: Fn(SkillId) -> Option<Level>>(input: PlanInput<'_, K>) -> LearningPath {
    let PlanInput {
        graph,
        catalog,
        custom_skills,
        gaps,
        known,
        preferred_order,
    } = input;

    // Rank of each goal skill, in the order the goal lists them.
    let goal_rank: HashMap<SkillId, usize> = gaps
        .goal_order
        .iter()
        .enumerate()
        .map(|(i, skill)| (*skill, i))
        .collect();
    let rank_of = |gap_skill: SkillId, reasons: &[GapReason]| {
        reasons
            .iter()
            .map(|r| match r {
                GapReason::AddedByYou => usize::MAX,
                GapReason::Goal => goal_rank.get(&gap_skill).copied().unwrap_or(usize::MAX),
                GapReason::PrerequisiteOf(target) => {
                    goal_rank.get(target).copied().unwrap_or(usize::MAX)
                }
            })
            .min()
            .unwrap_or(usize::MAX)
    };

    let mut steps: BTreeMap<StepKey, Step> = BTreeMap::new();
    let mut priority: HashMap<StepKey, Priority> = HashMap::new();

    for gap in &gaps.gaps {
        let depth = graph.depth(gap.skill);
        let transfer = best_transfer(gap.skill, catalog, custom_skills, &known);
        let rank = rank_of(gap.skill, &gap.reasons);

        for level in gap.required.steps_from(gap.current) {
            let key = StepKey {
                skill: gap.skill,
                level,
            };
            let full = HOURS_TO_REACH[usize::from(level.get() - 1)] * 60.0 * depth_factor(depth);
            let factor = transfer.as_ref().map_or(1.0, |t| t.effort_factor(level));
            let first_level = gap
                .current
                .map_or(Level::AWARE, |c| Level::saturating(i64::from(c.get()) + 1));
            let mut depends_on = Vec::new();
            if level > first_level {
                depends_on.push(StepKey {
                    skill: gap.skill,
                    level: Level::saturating(i64::from(level.get()) - 1),
                });
            } else {
                // The first step of a skill waits for its parents' basics.
                for ancestor in graph.ancestors(gap.skill) {
                    if let Some(parent_gap) = gaps.gap(ancestor) {
                        let needed = PREREQUISITE_LEVEL.min(parent_gap.required);
                        if parent_gap.current.is_none_or(|c| c < needed) {
                            depends_on.push(StepKey {
                                skill: ancestor,
                                level: needed,
                            });
                        }
                    }
                }
            }

            let full_minutes = round_minutes(full);
            let minutes = round_minutes(full * factor).min(full_minutes);
            steps.insert(
                key,
                Step {
                    key,
                    minutes,
                    full_minutes,
                    skippable: transfer.as_ref().is_some_and(|t| {
                        t.from_level >= Level::PROFICIENT && level <= Level::BEGINNER
                    }),
                    transfer: transfer.clone().filter(|_| factor < 1.0),
                    depends_on,
                    for_goal: gap.reasons.contains(&GapReason::Goal),
                },
            );
            let default = Priority::Default {
                deepening: level > Level::WORKING,
                rank,
                level,
                depth,
                name: graph.name(gap.skill).to_lowercase(),
            };
            let preferred = preferred_order.iter().position(|k| *k == key);
            priority.insert(key, preferred.map_or(default, Priority::Preferred));
        }
    }

    // Dependencies on steps that aren't in the path (already known) are met.
    let keys: BTreeSet<StepKey> = steps.keys().copied().collect();
    for step in steps.values_mut() {
        step.depends_on.retain(|d| keys.contains(d));
    }

    pull_prerequisites_forward(&steps, &mut priority);
    LearningPath {
        steps: topological_order(steps, &priority),
    }
}

/// A prerequisite is needed as early as anything that depends on it, so it
/// takes the best priority among its dependents. Moving Next.js to the front
/// moves Node.js and JavaScript with it.
fn pull_prerequisites_forward(
    steps: &BTreeMap<StepKey, Step>,
    priority: &mut HashMap<StepKey, Priority>,
) {
    for step in steps.values() {
        let own = priority[&step.key].clone();
        let mut stack = step.depends_on.clone();
        while let Some(dep) = stack.pop() {
            let current = priority.get_mut(&dep).expect("dependencies are steps");
            if own < *current {
                *current = own.clone();
            }
            stack.extend(steps[&dep].depends_on.iter().copied());
        }
    }
}

/// Kahn's algorithm, always taking the ready step with the best priority.
fn topological_order(
    mut steps: BTreeMap<StepKey, Step>,
    priority: &HashMap<StepKey, Priority>,
) -> Vec<Step> {
    let mut waiting_on: HashMap<StepKey, usize> = steps
        .values()
        .map(|s| (s.key, s.depends_on.len()))
        .collect();
    let mut unlocks: HashMap<StepKey, Vec<StepKey>> = HashMap::new();
    for step in steps.values() {
        for dep in &step.depends_on {
            unlocks.entry(*dep).or_default().push(step.key);
        }
    }

    let mut ready: BTreeSet<(Priority, StepKey)> = waiting_on
        .iter()
        .filter(|(_, n)| **n == 0)
        .map(|(k, _)| (priority[k].clone(), *k))
        .collect();

    let mut ordered = Vec::with_capacity(steps.len());
    while let Some((_, key)) = ready.pop_first() {
        for next in unlocks.get(&key).into_iter().flatten() {
            let count = waiting_on.get_mut(next).expect("every step is counted");
            *count -= 1;
            if *count == 0 {
                ready.insert((priority[next].clone(), *next));
            }
        }
        ordered.push(steps.remove(&key).expect("each step is ordered once"));
    }
    debug_assert!(
        steps.is_empty(),
        "skill graph is acyclic, so every step is ordered"
    );
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::Requirement;
    use crate::domain::gap::{GapOverrides, analyze};

    fn plan_for(
        catalog: &Catalog,
        targets: &[(&str, u8)],
        known: &[(&str, u8)],
        preferred: &[StepKey],
    ) -> LearningPath {
        let g = catalog.graph();
        let targets: Vec<_> = targets
            .iter()
            .map(|(n, l)| Requirement {
                skill: g.find(n).unwrap(),
                level: Level::new(*l).unwrap(),
            })
            .collect();
        let known: HashMap<SkillId, Level> = known
            .iter()
            .map(|(n, l)| (g.find(n).unwrap(), Level::new(*l).unwrap()))
            .collect();
        let lookup = |id: SkillId| known.get(&id).copied();
        let gaps = analyze(g, &targets, &GapOverrides::default(), lookup);
        plan(PlanInput {
            graph: g,
            catalog,
            custom_skills: &[],
            gaps: &gaps,
            known: lookup,
            preferred_order: preferred,
        })
    }

    fn names(catalog: &Catalog, path: &LearningPath) -> Vec<String> {
        path.steps
            .iter()
            .map(|s| {
                format!(
                    "{} {}",
                    catalog.graph().name(s.key.skill),
                    s.key.level.get()
                )
            })
            .collect()
    }

    #[test]
    fn step_key_round_trips() {
        let key: StepKey = "113-3".parse().unwrap();
        assert_eq!(key.to_string(), "113-3");
        assert!("113".parse::<StepKey>().is_err());
        assert!("113-9".parse::<StepKey>().is_err());
        assert_eq!(serde_json::to_string(&key).unwrap(), "\"113-3\"");
    }

    #[test]
    fn prerequisites_come_first() {
        let catalog = Catalog::builtin().unwrap();
        let path = plan_for(&catalog, &[("Next.js", 2)], &[], &[]);
        assert_eq!(
            names(&catalog, &path),
            [
                "JavaScript 1",
                "JavaScript 2",
                "Node.js 1",
                "Node.js 2",
                "Next.js 1",
                "Next.js 2"
            ]
        );
    }

    #[test]
    fn known_levels_are_not_repeated() {
        let catalog = Catalog::builtin().unwrap();
        let path = plan_for(&catalog, &[("Golang", 3)], &[("Golang", 1)], &[]);
        assert_eq!(names(&catalog, &path), ["Golang 2", "Golang 3"]);
        assert!(path.steps[0].depends_on.is_empty());
        assert_eq!(path.steps[1].depends_on, [path.steps[0].key]);
    }

    #[test]
    fn related_skills_cut_the_estimate() {
        let catalog = Catalog::builtin().unwrap();
        let cold = plan_for(&catalog, &[("React.js", 3)], &[("JavaScript", 3)], &[]);
        let warm = plan_for(
            &catalog,
            &[("React.js", 3)],
            &[("JavaScript", 3), ("Vue.js", 4)],
            &[],
        );
        assert!(warm.total_minutes() < cold.total_minutes());
        let first = &warm.steps[0];
        assert!(first.skippable);
        assert_eq!(
            catalog.graph().name(first.transfer.as_ref().unwrap().from),
            "Vue.js"
        );
        assert_eq!(
            warm.minutes_saved(),
            cold.total_minutes() - warm.total_minutes()
        );
    }

    #[test]
    fn transfer_stops_at_the_level_you_hold() {
        let catalog = Catalog::builtin().unwrap();
        let path = plan_for(
            &catalog,
            &[("MySQL", 4)],
            &[("PostgreSQL", 2), ("SQL", 3)],
            &[],
        );
        let level_4 = path.steps.iter().find(|s| s.key.level.get() == 4).unwrap();
        assert!(level_4.transfer.is_none());
        assert_eq!(level_4.minutes, level_4.full_minutes);
    }

    #[test]
    fn foundations_before_deepening() {
        let catalog = Catalog::builtin().unwrap();
        let path = plan_for(&catalog, &[("Golang", 4), ("Docker", 3)], &[], &[]);
        let order = names(&catalog, &path);
        let docker_3 = order.iter().position(|n| n == "Docker 3").unwrap();
        let go_4 = order.iter().position(|n| n == "Golang 4").unwrap();
        assert!(docker_3 < go_4, "{order:?}");
    }

    #[test]
    fn preferred_order_is_followed_where_allowed() {
        let catalog = Catalog::builtin().unwrap();
        let g = catalog.graph();
        let docker_1 = StepKey {
            skill: g.find("Docker").unwrap(),
            level: Level::AWARE,
        };
        let next_1 = StepKey {
            skill: g.find("Next.js").unwrap(),
            level: Level::AWARE,
        };
        let targets = [("Docker", 1), ("Next.js", 1)];
        let default = plan_for(&catalog, &targets, &[], &[]);
        // Docker is listed first, so it comes first by default.
        assert_eq!(default.steps[0].key, docker_1);

        // The learner asks for Next.js before everything else.
        let mut journey = crate::domain::progress::Journey::default();
        journey.prefer_before(&default, next_1, default.steps[0].key);
        let path = plan_for(&catalog, &targets, &[], &journey.preferred_order);
        let order = names(&catalog, &path);
        // Its prerequisites still come first, but it now beats Docker.
        assert_eq!(order[..3], ["JavaScript 1", "Node.js 1", "Next.js 1"]);
        assert!(path.position(next_1) < path.position(docker_1));
    }

    #[test]
    fn moves_that_break_prerequisites_are_blocked() {
        let catalog = Catalog::builtin().unwrap();
        let path = plan_for(&catalog, &[("Docker", 1), ("Next.js", 1)], &[], &[]);
        let key = |name: &str| StepKey {
            skill: catalog.graph().find(name).unwrap(),
            level: Level::AWARE,
        };
        // Next.js 1 can't go before Node.js 1.
        assert!(matches!(
            path.check_move(key("Next.js"), key("Node.js")),
            Some(MoveCheck::Blocked { .. })
        ));
        // JavaScript 1 can't go after Next.js 1, which needs it.
        let last = path.steps.last().unwrap().key;
        assert!(matches!(
            path.check_move(key("JavaScript"), last),
            Some(MoveCheck::Blocked { .. })
        ));
        // JavaScript 1 can go before Docker 1: nothing needed is skipped.
        match path.check_move(key("JavaScript"), key("Docker")) {
            Some(MoveCheck::Allowed {
                pushed_back,
                unlocks,
                ..
            }) => {
                assert_eq!(pushed_back, [key("Docker")]);
                assert_eq!(unlocks, 2);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn every_dependency_comes_before_its_step() {
        let catalog = Catalog::builtin().unwrap();
        for role in catalog.roles() {
            let targets: Vec<_> = role
                .requires
                .iter()
                .map(|r| (catalog.graph().name(r.skill), r.level.get()))
                .collect();
            let path = plan_for(&catalog, &targets, &[], &[]);
            for (i, step) in path.steps.iter().enumerate() {
                for dep in &step.depends_on {
                    assert!(
                        path.position(*dep).unwrap() < i,
                        "{} in {}",
                        step.key,
                        role.id
                    );
                }
            }
        }
    }
}
