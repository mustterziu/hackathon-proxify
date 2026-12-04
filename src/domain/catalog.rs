//! Static reference data: the skill graph, role templates and transfer groups.

use serde::{Deserialize, Serialize};

use super::graph::{GraphError, SkillGraph, SkillId};
use super::level::Level;

/// A skill at a level: what a goal asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirement {
    pub skill: SkillId,
    pub level: Level,
}

#[derive(Debug, Clone, Serialize)]
pub struct Role {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub requires: Vec<Requirement>,
}

/// Skills where knowing one makes learning another faster.
#[derive(Debug, Clone, Serialize)]
pub struct TransferGroup {
    pub name: String,
    pub skills: Vec<SkillId>,
    pub carries_over: String,
}

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error(transparent)]
    Graph(#[from] GraphError),
    #[error("catalog file is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{context} names unknown skill {name:?}")]
    UnknownSkill { context: String, name: String },
}

#[derive(Deserialize)]
struct RawRequirement {
    skill: String,
    level: Level,
}

#[derive(Deserialize)]
struct RawRole {
    id: String,
    title: String,
    summary: String,
    requires: Vec<RawRequirement>,
}

#[derive(Deserialize)]
struct RawTransferGroup {
    name: String,
    skills: Vec<String>,
    carries_over: String,
}

#[derive(Debug, Clone)]
pub struct Catalog {
    graph: SkillGraph,
    roles: Vec<Role>,
    transfers: Vec<TransferGroup>,
}

impl Catalog {
    pub fn builtin() -> Result<Self, CatalogError> {
        Self::from_json(
            SkillGraph::builtin()?,
            include_str!("../../data/roles.json"),
            include_str!("../../data/transfers.json"),
        )
    }

    pub fn from_json(
        graph: SkillGraph,
        roles_json: &str,
        transfers_json: &str,
    ) -> Result<Self, CatalogError> {
        let resolve = |context: &str, name: &str| {
            graph.find(name).ok_or_else(|| CatalogError::UnknownSkill {
                context: context.to_owned(),
                name: name.to_owned(),
            })
        };

        let roles = serde_json::from_str::<Vec<RawRole>>(roles_json)?
            .into_iter()
            .map(|raw| {
                let requires = raw
                    .requires
                    .iter()
                    .map(|r| {
                        Ok(Requirement {
                            skill: resolve(&format!("role {}", raw.id), &r.skill)?,
                            level: r.level,
                        })
                    })
                    .collect::<Result<_, CatalogError>>()?;
                Ok(Role {
                    id: raw.id,
                    title: raw.title,
                    summary: raw.summary,
                    requires,
                })
            })
            .collect::<Result<_, CatalogError>>()?;

        let transfers = serde_json::from_str::<Vec<RawTransferGroup>>(transfers_json)?
            .into_iter()
            .map(|raw| {
                let skills = raw
                    .skills
                    .iter()
                    .map(|name| resolve(&format!("transfer group {}", raw.name), name))
                    .collect::<Result<_, _>>()?;
                Ok(TransferGroup {
                    name: raw.name,
                    skills,
                    carries_over: raw.carries_over,
                })
            })
            .collect::<Result<_, CatalogError>>()?;

        Ok(Self {
            graph,
            roles,
            transfers,
        })
    }

    pub fn graph(&self) -> &SkillGraph {
        &self.graph
    }

    pub fn roles(&self) -> &[Role] {
        &self.roles
    }

    pub fn role(&self, id: &str) -> Option<&Role> {
        self.roles.iter().find(|r| r.id == id)
    }

    pub fn transfers(&self) -> &[TransferGroup] {
        &self.transfers
    }

    /// Transfer groups that contain `skill`.
    pub fn groups_of(&self, skill: SkillId) -> impl Iterator<Item = &TransferGroup> {
        self.transfers
            .iter()
            .filter(move |g| g.skills.contains(&skill))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_catalog_resolves_every_skill_name() {
        let catalog = Catalog::builtin().unwrap();
        assert!(catalog.roles().len() >= 10);
        assert!(catalog.role("backend-go").is_some());
        assert!(!catalog.transfers().is_empty());
    }

    #[test]
    fn unknown_skill_in_role_is_an_error() {
        let roles =
            r#"[{"id":"x","title":"X","summary":"","requires":[{"skill":"COBOL","level":3}]}]"#;
        let err = Catalog::from_json(SkillGraph::builtin().unwrap(), roles, "[]").unwrap_err();
        assert!(matches!(err, CatalogError::UnknownSkill { .. }));
    }

    #[test]
    fn groups_of_finds_related_skills() {
        let catalog = Catalog::builtin().unwrap();
        let react = catalog.graph().find("React.js").unwrap();
        let vue = catalog.graph().find("Vue.js").unwrap();
        assert!(catalog.groups_of(react).any(|g| g.skills.contains(&vue)));
    }
}
