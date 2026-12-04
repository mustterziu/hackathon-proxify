//! Agent feature: turn a goal written in plain words ("move our API from
//! Express to Rust", "Elixir") into target skills, adding skills the starter
//! graph doesn't have.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::scan::mentions;
use super::{clip, learner, system};
use crate::agent::gateway::AgentTask;
use crate::domain::graph::SkillGraph;
use crate::domain::level::Level;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoalTarget {
    pub name: String,
    pub level: u8,
    pub why: String,
    /// For a skill not in the graph: the graph skill it builds on, or "".
    pub parent: String,
    /// For a skill not in the graph: graph skills whose knowledge transfers.
    pub related: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoalDraft {
    pub title: String,
    pub targets: Vec<GoalTarget>,
}

pub struct ParseGoal<'a> {
    pub text: &'a str,
    pub graph: &'a SkillGraph,
    /// Skills the learner already has, as context for sensible levels.
    pub known: Vec<String>,
}

const MAX_TARGETS: usize = 8;
const MAX_NEW_SKILLS: usize = 3;

impl AgentTask for ParseGoal<'_> {
    type Output = GoalDraft;
    const NAME: &'static str = "parse_goal";

    fn system_prompt(&self) -> String {
        system(
            "Turn the learner's goal into 1 to 8 target skills with the level they need. Prefer \
             names from the skill list, spelled exactly. If the goal needs a technology that is \
             not on the list (for example Rust or Elixir), you may add at most 3 new skills: \
             give their usual name, the listed skill they build on as parent (or an empty \
             string), and listed skills whose knowledge transfers as related. For listed skills \
             parent is empty and related is empty. Levels: 2 beginner, 3 working, 4 proficient. \
             Only include what the goal really needs; don't pad. title is a short name for the \
             goal, under 60 characters.",
        )
    }

    fn user_prompt(&self) -> String {
        let names: Vec<&str> = self.graph.iter().map(|s| s.name.as_str()).collect();
        format!(
            "Skill list:\n{}\n\nSkills the learner already has: {}\n\nGoal:\n{}",
            names.join(", "),
            if self.known.is_empty() {
                "none listed".into()
            } else {
                self.known.join(", ")
            },
            learner(self.text)
        )
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "title": {"type": "string"},
                "targets": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string"},
                            "level": {"type": "integer", "enum": [1, 2, 3, 4, 5]},
                            "why": {"type": "string"},
                            "parent": {"type": "string"},
                            "related": {"type": "array", "items": {"type": "string"}}
                        },
                        "required": ["name", "level", "why", "parent", "related"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["title", "targets"],
            "additionalProperties": false
        })
    }

    fn validate(&self, draft: GoalDraft) -> Result<GoalDraft, String> {
        let mut targets: Vec<GoalTarget> = Vec::new();
        let mut new_skills = 0;
        for target in draft.targets {
            let name = target.name.trim();
            if name.is_empty() || targets.iter().any(|t| t.name.eq_ignore_ascii_case(name)) {
                continue;
            }
            let level = Level::saturating(i64::from(target.level)).get();
            let why = clip(&target.why, 160);
            match self.graph.find(name) {
                Some(id) => targets.push(GoalTarget {
                    name: self.graph.name(id).to_owned(),
                    level,
                    why,
                    parent: String::new(),
                    related: Vec::new(),
                }),
                None => {
                    if new_skills == MAX_NEW_SKILLS {
                        return Err(format!(
                            "too many skills outside the list (at most {MAX_NEW_SKILLS})"
                        ));
                    }
                    new_skills += 1;
                    let known =
                        |n: &String| self.graph.find(n).map(|id| self.graph.name(id).to_owned());
                    targets.push(GoalTarget {
                        name: clip(name, 40),
                        level,
                        why,
                        parent: known(&target.parent).unwrap_or_default(),
                        related: target.related.iter().filter_map(known).take(4).collect(),
                    });
                }
            }
        }
        if targets.is_empty() {
            return Err("the goal needs at least one target skill".into());
        }
        targets.truncate(MAX_TARGETS);
        Ok(GoalDraft {
            title: clip(&draft.title, 60),
            targets,
        })
    }

    fn fallback(&self) -> GoalDraft {
        let targets: Vec<GoalTarget> = mentions(self.text, self.graph)
            .into_iter()
            .take(MAX_TARGETS)
            .map(|m| GoalTarget {
                name: self.graph.name(m.skill).to_owned(),
                level: Level::WORKING.get(),
                why: "named in your goal".into(),
                parent: String::new(),
                related: Vec::new(),
            })
            .collect();
        let targets = if targets.is_empty() {
            // Nothing we recognise: treat a short goal as the name of a new stack.
            vec![GoalTarget {
                name: clip(self.text, 40),
                level: Level::WORKING.get(),
                why: "the stack you named".into(),
                parent: String::new(),
                related: Vec::new(),
            }]
        } else {
            targets
        };
        GoalDraft {
            title: clip(self.text, 60),
            targets,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(name: &str, parent: &str, related: &[&str]) -> GoalTarget {
        GoalTarget {
            name: name.into(),
            level: 4,
            why: "because".into(),
            parent: parent.into(),
            related: related.iter().map(|s| (*s).into()).collect(),
        }
    }

    #[test]
    fn new_skills_keep_only_known_links() {
        let graph = SkillGraph::builtin().unwrap();
        let task = ParseGoal {
            text: "Rust",
            graph: &graph,
            known: vec![],
        };
        let draft = GoalDraft {
            title: "Rust".into(),
            targets: vec![
                target("Rust", "Nonsense", &["C++", "Golang", "Haskell"]),
                target("docker", "", &[]),
            ],
        };
        let clean = task.validate(draft).unwrap();
        assert_eq!(clean.targets[0].parent, "");
        assert_eq!(clean.targets[0].related, ["C++", "Golang"]);
        assert_eq!(clean.targets[1].name, "Docker");
    }

    #[test]
    fn too_many_new_skills_is_rejected() {
        let graph = SkillGraph::builtin().unwrap();
        let task = ParseGoal {
            text: "",
            graph: &graph,
            known: vec![],
        };
        let draft = GoalDraft {
            title: "x".into(),
            targets: ["A1", "B2", "C3", "D4"]
                .iter()
                .map(|n| target(n, "", &[]))
                .collect(),
        };
        assert!(task.validate(draft).is_err());
    }

    #[test]
    fn fallback_uses_keywords_or_the_text_itself() {
        let graph = SkillGraph::builtin().unwrap();
        let task = ParseGoal {
            text: "Ship a Next.js app on AWS",
            graph: &graph,
            known: vec![],
        };
        let names: Vec<_> = task
            .fallback()
            .targets
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(names, ["Next.js", "AWS"]);

        let task = ParseGoal {
            text: "Elixir",
            graph: &graph,
            known: vec![],
        };
        assert_eq!(task.fallback().targets[0].name, "Elixir");
    }
}
