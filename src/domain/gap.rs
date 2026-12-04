//! Gap analysis: which skills, at which level, stand between the learner and
//! their goal.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::catalog::Requirement;
use super::graph::{SkillGraph, SkillId};
use super::level::Level;

/// The level a parent skill must reach before its children make sense.
/// You don't need to master JavaScript to start Node.js, but you need the basics.
pub const PREREQUISITE_LEVEL: Level = Level::BEGINNER;

/// The learner's own edits to the gap list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GapOverrides {
    /// Skills the learner wants on the path even though the goal doesn't need them.
    pub added: BTreeMap<SkillId, Level>,
    /// Skills the learner doesn't want to work on, whatever the goal says.
    pub removed: BTreeSet<SkillId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "kind", content = "skill", rename_all = "snake_case")]
pub enum GapReason {
    /// The goal asks for this skill directly.
    Goal,
    /// A skill the goal asks for builds on this one.
    PrerequisiteOf(SkillId),
    /// The learner added it.
    AddedByYou,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Gap {
    pub skill: SkillId,
    pub current: Option<Level>,
    pub required: Level,
    pub reasons: Vec<GapReason>,
}

impl Gap {
    pub fn levels_missing(&self) -> u8 {
        self.required.get() - self.current.map_or(0, Level::get)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GapAnalysis {
    /// Skills below the required level, roots first.
    pub gaps: Vec<Gap>,
    /// Requirements the learner already meets.
    pub met: Vec<(Requirement, Level)>,
    /// Requirements the learner removed by hand.
    pub removed: Vec<Requirement>,
    /// Goal skills in the order the goal lists them, most important first.
    pub goal_order: Vec<SkillId>,
}

impl GapAnalysis {
    pub fn gap(&self, skill: SkillId) -> Option<&Gap> {
        self.gaps.iter().find(|g| g.skill == skill)
    }
}

/// Works out the gaps between what the learner knows and what the goal needs.
///
/// Every target pulls in its ancestors at [`PREREQUISITE_LEVEL`]. When a skill
/// is needed for several reasons the highest required level wins.
pub fn analyze(
    graph: &SkillGraph,
    targets: &[Requirement],
    overrides: &GapOverrides,
    known: impl Fn(SkillId) -> Option<Level>,
) -> GapAnalysis {
    let mut required: BTreeMap<SkillId, (Level, BTreeSet<GapReason>)> = BTreeMap::new();
    let mut require = |skill: SkillId, level: Level, reason: GapReason| {
        let entry = required.entry(skill).or_insert((level, BTreeSet::new()));
        entry.0 = entry.0.max(level);
        entry.1.insert(reason);
    };

    let added = overrides
        .added
        .iter()
        .map(|(skill, level)| (*skill, *level, GapReason::AddedByYou));
    let from_goal = targets.iter().map(|t| (t.skill, t.level, GapReason::Goal));

    for (skill, level, reason) in from_goal.chain(added) {
        if !graph.contains(skill) {
            continue;
        }
        require(skill, level, reason);
        for ancestor in graph.ancestors(skill) {
            require(
                ancestor,
                PREREQUISITE_LEVEL.min(level),
                GapReason::PrerequisiteOf(skill),
            );
        }
    }

    let mut analysis = GapAnalysis {
        goal_order: targets.iter().map(|t| t.skill).collect(),
        ..GapAnalysis::default()
    };
    for (skill, (level, reasons)) in required {
        let requirement = Requirement { skill, level };
        if overrides.removed.contains(&skill) {
            analysis.removed.push(requirement);
            continue;
        }
        match known(skill) {
            Some(current) if current >= level => analysis.met.push((requirement, current)),
            current => analysis.gaps.push(Gap {
                skill,
                current,
                required: level,
                reasons: reasons.into_iter().collect(),
            }),
        }
    }

    analysis
        .gaps
        .sort_by_key(|g| (graph.depth(g.skill), graph.name(g.skill).to_lowercase()));
    analysis
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::Catalog;

    fn req(graph: &SkillGraph, name: &str, level: u8) -> Requirement {
        Requirement {
            skill: graph.find(name).unwrap(),
            level: Level::new(level).unwrap(),
        }
    }

    #[test]
    fn targets_pull_in_ancestors_at_prerequisite_level() {
        let catalog = Catalog::builtin().unwrap();
        let g = catalog.graph();
        let analysis = analyze(g, &[req(g, "Next.js", 4)], &GapOverrides::default(), |_| {
            None
        });

        let names: Vec<_> = analysis.gaps.iter().map(|gap| g.name(gap.skill)).collect();
        assert_eq!(names, ["JavaScript", "Node.js", "Next.js"]);
        let js = analysis.gap(g.find("JavaScript").unwrap()).unwrap();
        assert_eq!(js.required, PREREQUISITE_LEVEL);
        assert!(matches!(js.reasons[0], GapReason::PrerequisiteOf(_)));
    }

    #[test]
    fn known_skills_close_gaps() {
        let catalog = Catalog::builtin().unwrap();
        let g = catalog.graph();
        let js = g.find("JavaScript").unwrap();
        let node = g.find("Node.js").unwrap();
        let analysis = analyze(g, &[req(g, "Node.js", 3)], &GapOverrides::default(), |id| {
            (id == js).then_some(Level::EXPERT)
        });
        assert_eq!(analysis.gaps.len(), 1);
        assert_eq!(analysis.gaps[0].skill, node);
        assert_eq!(analysis.met.len(), 1);
    }

    #[test]
    fn highest_required_level_wins() {
        let catalog = Catalog::builtin().unwrap();
        let g = catalog.graph();
        let targets = [req(g, "JavaScript", 4), req(g, "Node.js", 3)];
        let analysis = analyze(g, &targets, &GapOverrides::default(), |_| None);
        let js = analysis.gap(g.find("JavaScript").unwrap()).unwrap();
        assert_eq!(js.required, Level::PROFICIENT);
        assert_eq!(js.reasons.len(), 2);
    }

    #[test]
    fn overrides_add_and_remove_skills() {
        let catalog = Catalog::builtin().unwrap();
        let g = catalog.graph();
        let docker = g.find("Docker").unwrap();
        let node = g.find("Node.js").unwrap();
        let mut overrides = GapOverrides::default();
        overrides.added.insert(docker, Level::WORKING);
        overrides.removed.insert(node);

        let analysis = analyze(g, &[req(g, "Node.js", 3)], &overrides, |_| None);
        assert!(analysis.gap(node).is_none());
        assert_eq!(analysis.removed[0].skill, node);
        let added = analysis.gap(docker).unwrap();
        assert_eq!(added.reasons, [GapReason::AddedByYou]);
    }

    #[test]
    fn unknown_target_skills_are_ignored() {
        let catalog = Catalog::builtin().unwrap();
        let target = Requirement {
            skill: SkillId(999_999),
            level: Level::WORKING,
        };
        let analysis = analyze(catalog.graph(), &[target], &GapOverrides::default(), |_| {
            None
        });
        assert!(analysis.gaps.is_empty());
    }
}
