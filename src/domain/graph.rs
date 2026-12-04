//! The skill graph: skills linked to their parent skill.
//!
//! A parent is treated as a prerequisite: to learn Next.js you need Node.js,
//! and to learn Node.js you need JavaScript.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

/// Identifier of a skill. IDs from the starter kit are below
/// [`SkillId::FIRST_CUSTOM`]; skills a learner adds get IDs from there on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SkillId(pub u32);

impl SkillId {
    pub const FIRST_CUSTOM: u32 = 100_000;

    pub fn is_custom(self) -> bool {
        self.0 >= Self::FIRST_CUSTOM
    }
}

impl fmt::Display for SkillId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skill {
    pub id: SkillId,
    pub name: String,
    #[serde(rename = "parent_id")]
    pub parent: Option<SkillId>,
}

#[derive(Debug, thiserror::Error)]
pub enum GraphError {
    #[error("skill graph is not valid JSON: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("skill id {0} appears more than once")]
    DuplicateId(SkillId),
    #[error("skill {skill} points to unknown parent {parent}")]
    UnknownParent { skill: SkillId, parent: SkillId },
    #[error("skill {0} is part of a parent cycle")]
    Cycle(SkillId),
}

#[derive(Debug, Clone)]
pub struct SkillGraph {
    skills: BTreeMap<SkillId, Skill>,
    children: HashMap<SkillId, Vec<SkillId>>,
    by_name: HashMap<String, SkillId>,
}

/// Short names people actually type, mapped to the normalised graph name.
const ALIASES: &[(&str, &str)] = &[
    ("go", "golang"),
    ("js", "javascript"),
    ("ts", "typescript"),
    ("node", "nodejs"),
    ("react", "reactjs"),
    ("vue", "vuejs"),
    ("next", "nextjs"),
    ("nest", "nestjs"),
    ("express", "expressjs"),
    ("postgres", "postgresql"),
    ("k8s", "kubernetes"),
    ("gcp", "googlecloud"),
    ("csharp", "c#"),
    ("dotnet", "net"),
    ("dotnetcore", "netcore"),
    ("powerbi", "microsoftpowerbi"),
    ("llm", "aiengineering"),
];

/// Lowercases and drops everything except letters, digits, `#` and `+`, so
/// "React.js", "react js" and "ReactJS" all compare equal.
pub fn normalise(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric() || *c == '#' || *c == '+')
        .flat_map(char::to_lowercase)
        .collect()
}

impl SkillGraph {
    pub fn new(skills: impl IntoIterator<Item = Skill>) -> Result<Self, GraphError> {
        let mut map = BTreeMap::new();
        for skill in skills {
            if map.contains_key(&skill.id) {
                return Err(GraphError::DuplicateId(skill.id));
            }
            map.insert(skill.id, skill);
        }

        let mut children: HashMap<SkillId, Vec<SkillId>> = HashMap::new();
        for skill in map.values() {
            if let Some(parent) = skill.parent {
                if !map.contains_key(&parent) {
                    return Err(GraphError::UnknownParent {
                        skill: skill.id,
                        parent,
                    });
                }
                children.entry(parent).or_default().push(skill.id);
            }
        }

        let by_name = map.values().map(|s| (normalise(&s.name), s.id)).collect();

        let graph = Self {
            skills: map,
            children,
            by_name,
        };
        graph.check_acyclic()?;
        Ok(graph)
    }

    pub fn from_json(json: &str) -> Result<Self, GraphError> {
        let skills: Vec<Skill> = serde_json::from_str(json)?;
        Self::new(skills)
    }

    /// The graph shipped with the starter kit.
    pub fn builtin() -> Result<Self, GraphError> {
        Self::from_json(include_str!("../../data/skills.json"))
    }

    /// A copy of this graph with extra skills added, for example skills a
    /// learner needs that the starter graph doesn't have (Rust, Elixir).
    pub fn with_extra(&self, extra: impl IntoIterator<Item = Skill>) -> Result<Self, GraphError> {
        Self::new(self.skills.values().cloned().chain(extra))
    }

    fn check_acyclic(&self) -> Result<(), GraphError> {
        for id in self.skills.keys() {
            let mut seen = HashSet::new();
            let mut current = Some(*id);
            while let Some(skill) = current {
                if !seen.insert(skill) {
                    return Err(GraphError::Cycle(*id));
                }
                current = self.skills[&skill].parent;
            }
        }
        Ok(())
    }

    pub fn get(&self, id: SkillId) -> Option<&Skill> {
        self.skills.get(&id)
    }

    pub fn contains(&self, id: SkillId) -> bool {
        self.skills.contains_key(&id)
    }

    /// Name of a skill, or a placeholder for an id the graph doesn't know.
    pub fn name(&self, id: SkillId) -> &str {
        self.get(id).map_or("Unknown skill", |s| s.name.as_str())
    }

    /// Finds a skill by name, ignoring case, punctuation and common aliases.
    pub fn find(&self, name: &str) -> Option<SkillId> {
        let key = normalise(name);
        if let Some(id) = self.by_name.get(&key) {
            return Some(*id);
        }
        ALIASES
            .iter()
            .find(|(alias, _)| *alias == key)
            .and_then(|(_, target)| self.by_name.get(*target).copied())
    }

    /// Parents of a skill, nearest first.
    pub fn ancestors(&self, id: SkillId) -> Vec<SkillId> {
        std::iter::successors(self.get(id).and_then(|s| s.parent), |p| {
            self.get(*p).and_then(|s| s.parent)
        })
        .collect()
    }

    pub fn children(&self, id: SkillId) -> &[SkillId] {
        self.children.get(&id).map_or(&[], Vec::as_slice)
    }

    /// Number of ancestors: 0 for a root skill such as JavaScript.
    pub fn depth(&self, id: SkillId) -> usize {
        self.ancestors(id).len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Skill> {
        self.skills.values()
    }

    pub fn len(&self) -> usize {
        self.skills.len()
    }

    pub fn is_empty(&self) -> bool {
        self.skills.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(id: u32, name: &str, parent: Option<u32>) -> Skill {
        Skill {
            id: SkillId(id),
            name: name.into(),
            parent: parent.map(SkillId),
        }
    }

    #[test]
    fn builtin_graph_loads() {
        let graph = SkillGraph::builtin().unwrap();
        assert_eq!(graph.len(), 100);
    }

    #[test]
    fn ancestors_are_nearest_first() {
        let graph = SkillGraph::builtin().unwrap();
        let next = graph.find("Next.js").unwrap();
        let names: Vec<_> = graph
            .ancestors(next)
            .into_iter()
            .map(|id| graph.name(id).to_owned())
            .collect();
        assert_eq!(names, ["Node.js", "JavaScript"]);
        assert_eq!(graph.depth(next), 2);
    }

    #[test]
    fn find_ignores_case_punctuation_and_aliases() {
        let graph = SkillGraph::builtin().unwrap();
        assert_eq!(graph.find("react js"), graph.find("React.js"));
        assert_eq!(graph.find("Go"), graph.find("Golang"));
        assert_eq!(graph.find("k8s"), graph.find("Kubernetes"));
        assert_eq!(graph.find("c#").map(|id| graph.name(id)), Some("C#"));
        assert_eq!(graph.find("COBOL"), None);
    }

    #[test]
    fn rejects_unknown_parent() {
        let err = SkillGraph::new([skill(1, "A", Some(2))]).unwrap_err();
        assert!(matches!(err, GraphError::UnknownParent { .. }));
    }

    #[test]
    fn rejects_cycles() {
        let err = SkillGraph::new([skill(1, "A", Some(2)), skill(2, "B", Some(1))]).unwrap_err();
        assert!(matches!(err, GraphError::Cycle(_)));
    }

    #[test]
    fn rejects_duplicates() {
        let err = SkillGraph::new([skill(1, "A", None), skill(1, "B", None)]).unwrap_err();
        assert!(matches!(err, GraphError::DuplicateId(SkillId(1))));
    }

    #[test]
    fn extra_skills_extend_the_graph() {
        let graph = SkillGraph::builtin().unwrap();
        let extended = graph
            .with_extra([skill(SkillId::FIRST_CUSTOM, "Rust", None)])
            .unwrap();
        assert_eq!(extended.find("rust"), Some(SkillId(SkillId::FIRST_CUSTOM)));
        assert!(graph.find("rust").is_none());
    }
}
