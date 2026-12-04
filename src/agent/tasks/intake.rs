//! Agent feature: read a pasted bio or CV summary and draft a skill profile.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::scan::{mentions, wish_sentence};
use super::{clip, learner, system};
use crate::agent::gateway::AgentTask;
use crate::domain::graph::SkillGraph;
use crate::domain::level::Level;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DraftSkill {
    /// Exact skill name from the graph.
    pub name: String,
    pub level: u8,
    pub years: f32,
    /// The words in the bio this is based on.
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileDraft {
    pub name: String,
    pub summary: String,
    pub skills: Vec<DraftSkill>,
    /// What the learner seems to want, in their words, if they said.
    pub goal_hint: String,
}

pub struct Intake<'a> {
    pub bio: &'a str,
    pub graph: &'a SkillGraph,
}

const MAX_SKILLS: usize = 15;

impl AgentTask for Intake<'_> {
    type Output = ProfileDraft;
    const NAME: &'static str = "intake";

    fn system_prompt(&self) -> String {
        system(
            "Read the learner's bio and draft their skill profile. Use only skill names from \
             the list you are given, spelled exactly as listed. Levels: 1 aware, 2 beginner \
             (follows tutorials), 3 working (builds features alone), 4 proficient (designs and \
             debugs hard cases), 5 expert (sets team conventions). Be conservative: a skill \
             mentioned once in passing is level 2 at most. Years are 0 when not stated. Keep \
             the summary to one sentence in third person. goal_hint is empty unless the bio \
             says what they want to learn or become.",
        )
    }

    fn user_prompt(&self) -> String {
        let names: Vec<&str> = self.graph.iter().map(|s| s.name.as_str()).collect();
        format!(
            "Skill names you may use:\n{}\n\nBio:\n{}",
            names.join(", "),
            learner(self.bio)
        )
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "First name if given, else empty"},
                "summary": {"type": "string"},
                "skills": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string"},
                            "level": {"type": "integer", "enum": [1, 2, 3, 4, 5]},
                            "years": {"type": "number"},
                            "evidence": {"type": "string"}
                        },
                        "required": ["name", "level", "years", "evidence"],
                        "additionalProperties": false
                    }
                },
                "goal_hint": {"type": "string"}
            },
            "required": ["name", "summary", "skills", "goal_hint"],
            "additionalProperties": false
        })
    }

    fn validate(&self, draft: ProfileDraft) -> Result<ProfileDraft, String> {
        let mut skills: Vec<DraftSkill> = Vec::new();
        let mut unknown = Vec::new();
        for skill in draft.skills {
            match self.graph.find(&skill.name) {
                Some(id) => {
                    let name = self.graph.name(id).to_owned();
                    if skills.iter().any(|s| s.name == name) {
                        continue;
                    }
                    skills.push(DraftSkill {
                        name,
                        level: Level::saturating(i64::from(skill.level)).get(),
                        years: skill.years.clamp(0.0, 50.0),
                        evidence: clip(&skill.evidence, 160),
                    });
                }
                None => unknown.push(skill.name),
            }
        }
        if skills.is_empty() {
            return Err(if unknown.is_empty() {
                "no skills were listed; list the skills the bio mentions".into()
            } else {
                format!(
                    "none of these are in the skill list: {}. Use names from the list",
                    unknown.join(", ")
                )
            });
        }
        skills.truncate(MAX_SKILLS);
        Ok(ProfileDraft {
            name: clip(&draft.name, 60),
            summary: clip(&draft.summary, 240),
            skills,
            goal_hint: clip(&draft.goal_hint, 200),
        })
    }

    fn fallback(&self) -> ProfileDraft {
        let skills = mentions(self.bio, self.graph)
            .into_iter()
            .filter(|m| !m.wish)
            .take(MAX_SKILLS)
            .map(|m| DraftSkill {
                name: self.graph.name(m.skill).to_owned(),
                level: m.level_guess().get(),
                years: m.years.unwrap_or(0.0),
                evidence: match (m.years, m.light) {
                    (_, true) => "mentioned as light experience".into(),
                    (Some(y), _) => format!("{y} years mentioned"),
                    (None, false) => "mentioned in your bio".into(),
                },
            })
            .collect();
        let goal_hint = wish_sentence(self.bio).unwrap_or("");
        let summary = self
            .bio
            .split_terminator(['\n', '.'])
            .map(str::trim)
            .find(|s| !s.is_empty() && *s != goal_hint && first_name(s).is_none())
            .unwrap_or("");
        ProfileDraft {
            name: first_name(self.bio).unwrap_or_default(),
            summary: clip(summary, 240),
            skills,
            goal_hint: clip(goal_hint, 200),
        }
    }
}

/// "I am Ana", "I'm Ana", "My name is Ana": the capitalised word after it.
fn first_name(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    ["my name is ", "i am ", "i'm ", "i’m "]
        .iter()
        .find_map(|cue| {
            let at = lower.find(cue)? + cue.len();
            let word: String = text
                .get(at..)?
                .chars()
                .take_while(|c| c.is_alphabetic() || *c == '-')
                .collect();
            let looks_like_name = word.len() > 1
                && word.starts_with(char::is_uppercase)
                && !matches!(word.as_str(), "A" | "An" | "The" | "Currently");
            looks_like_name.then_some(word)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(graph: &SkillGraph) -> Intake<'_> {
        Intake {
            bio: "Six years of TypeScript. I have 3 years of React.",
            graph,
        }
    }

    #[test]
    fn validate_maps_names_and_clamps_values() {
        let graph = SkillGraph::builtin().unwrap();
        let draft = ProfileDraft {
            name: "Ada".into(),
            summary: "A developer.".into(),
            skills: vec![
                DraftSkill {
                    name: "react".into(),
                    level: 9,
                    years: -2.0,
                    evidence: "React".into(),
                },
                DraftSkill {
                    name: "React.js".into(),
                    level: 3,
                    years: 3.0,
                    evidence: "dup".into(),
                },
                DraftSkill {
                    name: "COBOL".into(),
                    level: 3,
                    years: 1.0,
                    evidence: String::new(),
                },
            ],
            goal_hint: String::new(),
        };
        let clean = task(&graph).validate(draft).unwrap();
        assert_eq!(clean.skills.len(), 1);
        assert_eq!(clean.skills[0].name, "React.js");
        assert_eq!(clean.skills[0].level, 5);
        assert!(clean.skills[0].years.abs() < f32::EPSILON);
    }

    #[test]
    fn validate_rejects_drafts_with_no_known_skills() {
        let graph = SkillGraph::builtin().unwrap();
        let draft = ProfileDraft {
            name: String::new(),
            summary: String::new(),
            skills: vec![DraftSkill {
                name: "COBOL".into(),
                level: 3,
                years: 1.0,
                evidence: String::new(),
            }],
            goal_hint: String::new(),
        };
        let err = task(&graph).validate(draft).unwrap_err();
        assert!(err.contains("COBOL"));
    }

    #[test]
    fn fallback_finds_skills_by_keyword() {
        let graph = SkillGraph::builtin().unwrap();
        let draft = task(&graph).fallback();
        let names: Vec<_> = draft.skills.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["TypeScript", "React.js"]);
        assert!((draft.skills[1].years - 3.0).abs() < f32::EPSILON);
    }

    #[test]
    fn fallback_reads_name_goal_and_hedges() {
        let graph = SkillGraph::builtin().unwrap();
        let task = Intake {
            bio: "I am Ana. Eight years of Java and Spring Boot, some Kotlin. I want to learn Go.",
            graph: &graph,
        };
        let draft = task.fallback();
        assert_eq!(draft.name, "Ana");
        assert_eq!(draft.goal_hint, "I want to learn Go");
        let skills: Vec<_> = draft
            .skills
            .iter()
            .map(|s| (s.name.as_str(), s.level))
            .collect();
        assert_eq!(skills, [("Java", 5), ("Spring Boot", 5), ("Kotlin", 2)]);
        assert!(draft.summary.starts_with("Eight years"));
    }
}
