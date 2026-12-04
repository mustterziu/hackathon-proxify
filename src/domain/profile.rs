//! A learner: what they know, what they want, and how much time they have.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use super::catalog::{Catalog, Requirement};
use super::gap::GapOverrides;
use super::graph::{GraphError, Skill, SkillGraph, SkillId, normalise};
use super::level::Level;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProfileId(Uuid);

impl ProfileId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for ProfileId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for ProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for ProfileId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(s).map(Self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Experience {
    pub level: Level,
    /// Years of hands-on use. Informational: levels drive the plan.
    pub years: f32,
}

/// A skill the learner needs that isn't in the starter graph, such as Rust.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomSkill {
    pub id: SkillId,
    pub name: String,
    pub parent: Option<SkillId>,
    /// Skills whose knowledge transfers to this one.
    #[serde(default)]
    pub related: Vec<SkillId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Goal {
    /// One of the role templates in `data/roles.json`.
    Role { role_id: String },
    /// A single stack or technology to reach a level in.
    Stack { skill: SkillId, level: Level },
    /// Free text, turned into target skills when the goal is set.
    Project {
        description: String,
        targets: Vec<Requirement>,
    },
}

impl Goal {
    pub fn targets(&self, catalog: &Catalog) -> Vec<Requirement> {
        match self {
            Goal::Role { role_id } => catalog
                .role(role_id)
                .map(|r| r.requires.clone())
                .unwrap_or_default(),
            Goal::Stack { skill, level } => vec![Requirement {
                skill: *skill,
                level: *level,
            }],
            Goal::Project { targets, .. } => targets.clone(),
        }
    }

    pub fn title(&self, catalog: &Catalog, graph: &SkillGraph) -> String {
        match self {
            Goal::Role { role_id } => catalog
                .role(role_id)
                .map_or_else(|| format!("Unknown role {role_id}"), |r| r.title.clone()),
            Goal::Stack { skill, level } => {
                format!("{} at {}", graph.name(*skill), level)
            }
            Goal::Project { description, .. } => format!("Project: {description}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: ProfileId,
    pub name: String,
    /// A line or two about the learner, often from the bio they pasted.
    #[serde(default)]
    pub summary: String,
    pub skills: BTreeMap<SkillId, Experience>,
    pub goal: Goal,
    #[serde(default)]
    pub custom_skills: Vec<CustomSkill>,
    #[serde(default)]
    pub overrides: GapOverrides,
    pub minutes_per_day: u16,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl Profile {
    pub const DEFAULT_MINUTES_PER_DAY: u16 = 20;

    pub fn new(name: impl Into<String>, goal: Goal) -> Self {
        Self {
            id: ProfileId::new(),
            name: name.into(),
            summary: String::new(),
            skills: BTreeMap::new(),
            goal,
            custom_skills: Vec::new(),
            overrides: GapOverrides::default(),
            minutes_per_day: Self::DEFAULT_MINUTES_PER_DAY,
            created_at: OffsetDateTime::now_utc(),
        }
    }

    /// The starter graph plus this learner's custom skills.
    pub fn graph(&self, catalog: &Catalog) -> Result<SkillGraph, GraphError> {
        if self.custom_skills.is_empty() {
            return Ok(catalog.graph().clone());
        }
        catalog
            .graph()
            .with_extra(self.custom_skills.iter().map(|c| Skill {
                id: c.id,
                name: c.name.clone(),
                parent: c.parent,
            }))
    }

    pub fn level_of(&self, skill: SkillId) -> Option<Level> {
        self.skills.get(&skill).map(|e| e.level)
    }

    pub fn set_skill(&mut self, skill: SkillId, level: Level, years: f32) {
        self.skills.insert(
            skill,
            Experience {
                level,
                years: years.max(0.0),
            },
        );
    }

    /// Adds a custom skill, or returns the existing one with the same name.
    pub fn add_custom_skill(
        &mut self,
        name: &str,
        parent: Option<SkillId>,
        related: Vec<SkillId>,
    ) -> SkillId {
        let key = normalise(name);
        if let Some(existing) = self
            .custom_skills
            .iter()
            .find(|c| normalise(&c.name) == key)
        {
            return existing.id;
        }
        let next = self
            .custom_skills
            .iter()
            .map(|c| c.id.0 + 1)
            .max()
            .unwrap_or(SkillId::FIRST_CUSTOM);
        let id = SkillId(next);
        self.custom_skills.push(CustomSkill {
            id,
            name: name.trim().to_owned(),
            parent,
            related,
        });
        id
    }

    pub fn custom_skill(&self, id: SkillId) -> Option<&CustomSkill> {
        self.custom_skills.iter().find(|c| c.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_round_trips_through_json() {
        let catalog = Catalog::builtin().unwrap();
        let go = catalog.graph().find("Golang").unwrap();
        let mut profile = Profile::new(
            "Ada",
            Goal::Role {
                role_id: "backend-go".into(),
            },
        );
        profile.set_skill(go, Level::WORKING, 2.0);
        let json = serde_json::to_string(&profile).unwrap();
        let back: Profile = serde_json::from_str(&json).unwrap();
        assert_eq!(back, profile);
    }

    #[test]
    fn custom_skills_get_fresh_ids_and_dedupe_by_name() {
        let mut profile = Profile::new(
            "Ada",
            Goal::Role {
                role_id: "backend-go".into(),
            },
        );
        let rust = profile.add_custom_skill("Rust", None, vec![]);
        let elixir = profile.add_custom_skill("Elixir", None, vec![]);
        assert_eq!(rust, SkillId(SkillId::FIRST_CUSTOM));
        assert_eq!(elixir, SkillId(SkillId::FIRST_CUSTOM + 1));
        assert_eq!(profile.add_custom_skill(" rust ", None, vec![]), rust);

        let catalog = Catalog::builtin().unwrap();
        let graph = profile.graph(&catalog).unwrap();
        assert_eq!(graph.find("Rust"), Some(rust));
    }

    #[test]
    fn role_goal_targets_come_from_the_catalog() {
        let catalog = Catalog::builtin().unwrap();
        let goal = Goal::Role {
            role_id: "backend-go".into(),
        };
        assert!(!goal.targets(&catalog).is_empty());
        let unknown = Goal::Role {
            role_id: "nope".into(),
        };
        assert!(unknown.targets(&catalog).is_empty());
    }
}
