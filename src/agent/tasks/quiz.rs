//! Agent feature: prove a step is done. The agent writes a short check and
//! grades the answers. Without the agent, the learner gets a self-check list
//! and their word counts, marked as such.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{clean_list, clip, learner, system};
use crate::agent::client::Effort;
use crate::agent::gateway::AgentTask;
use crate::domain::level::Level;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quiz {
    pub questions: Vec<String>,
}

pub struct MakeQuiz {
    pub skill: String,
    pub level: Level,
    /// The learner's strongest related skill, to ask about the differences.
    pub related: Option<String>,
}

impl MakeQuiz {
    /// Statements to tick when no graded check is available.
    pub fn self_check(&self) -> Vec<String> {
        let compare = self
            .related
            .as_deref()
            .map_or_else(|| "a stack I already know".to_owned(), str::to_owned);
        vec![
            format!("I can {} in {}.", self.level.can_do(), self.skill),
            format!(
                "I wrote {} code this week without copying a tutorial line by line.",
                self.skill
            ),
            format!(
                "I could explain one way {} works differently from {compare}.",
                self.skill
            ),
        ]
    }
}

impl AgentTask for MakeQuiz {
    type Output = Quiz;
    const NAME: &'static str = "make_quiz";

    fn system_prompt(&self) -> String {
        system(
            "Write exactly 3 short questions that check whether the learner has reached the \
             level for this step. Ask for understanding, not trivia: explain, predict what code \
             does, or spot the bug in two or three lines. Each question must be answerable in \
             two or three sentences without running anything. If a related skill is given, \
             make one question about how this skill differs from it.",
        )
    }

    fn user_prompt(&self) -> String {
        format!(
            "Skill: {}\nLevel {} ({}): they should be able to {}.\nRelated skill they know: {}",
            self.skill,
            self.level.get(),
            self.level.label(),
            self.level.can_do(),
            self.related.as_deref().unwrap_or("none"),
        )
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "questions": {"type": "array", "items": {"type": "string"}}
            },
            "required": ["questions"],
            "additionalProperties": false
        })
    }

    fn validate(&self, quiz: Quiz) -> Result<Quiz, String> {
        let questions = clean_list(quiz.questions, 3, 400);
        if questions.len() < 2 {
            return Err("write 3 questions".into());
        }
        Ok(Quiz { questions })
    }

    fn fallback(&self) -> Quiz {
        Quiz {
            questions: self.self_check(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub correct: bool,
    pub feedback: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Grading {
    pub marks: Vec<Mark>,
    pub summary: String,
}

impl Grading {
    pub fn correct(&self) -> usize {
        self.marks.iter().filter(|m| m.correct).count()
    }

    /// Two out of three is a pass.
    pub fn passed(&self) -> bool {
        !self.marks.is_empty() && self.correct() * 3 >= self.marks.len() * 2
    }
}

pub struct GradeAnswers<'a> {
    pub skill: &'a str,
    pub level: Level,
    pub questions: &'a [String],
    pub answers: &'a [String],
}

impl AgentTask for GradeAnswers<'_> {
    type Output = Grading;
    const NAME: &'static str = "grade_answers";

    fn system_prompt(&self) -> String {
        system(
            "Grade the learner's answers for the level stated. Mark an answer correct when it \
             shows the understanding the question asks for, even if it's informal or brief; \
             mark it wrong when it's missing, off-topic or has a real misconception. Give one \
             or two sentences of feedback per answer: what was right, and the one thing to fix. \
             Return one mark per question, in order. summary is one encouraging but honest \
             sentence.",
        )
    }

    fn user_prompt(&self) -> String {
        let pairs: Vec<String> = self
            .questions
            .iter()
            .zip(self.answers)
            .enumerate()
            .map(|(i, (q, a))| {
                format!("Question {}: {q}\nAnswer {}:\n{}", i + 1, i + 1, learner(a))
            })
            .collect();
        format!(
            "Skill: {}, level {} ({}).\n\n{}",
            self.skill,
            self.level.get(),
            self.level.label(),
            pairs.join("\n\n")
        )
    }

    fn effort(&self) -> Effort {
        Effort::Medium
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "marks": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "correct": {"type": "boolean"},
                            "feedback": {"type": "string"}
                        },
                        "required": ["correct", "feedback"],
                        "additionalProperties": false
                    }
                },
                "summary": {"type": "string"}
            },
            "required": ["marks", "summary"],
            "additionalProperties": false
        })
    }

    fn validate(&self, grading: Grading) -> Result<Grading, String> {
        if grading.marks.len() != self.questions.len() {
            return Err(format!(
                "give exactly {} marks, one per question",
                self.questions.len()
            ));
        }
        Ok(Grading {
            marks: grading
                .marks
                .into_iter()
                .map(|m| Mark {
                    correct: m.correct,
                    feedback: clip(&m.feedback, 400),
                })
                .collect(),
            summary: clip(&grading.summary, 240),
        })
    }

    /// No marks: the caller offers to mark the step done on the learner's word.
    fn fallback(&self) -> Grading {
        Grading {
            marks: Vec::new(),
            summary: "Your answers couldn't be graded right now. They are not lost: you can \
                      mark the step done on your own word, or try grading again later."
                .into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_of_three_passes() {
        let mark = |correct| Mark {
            correct,
            feedback: String::new(),
        };
        let grading = |marks| Grading {
            marks,
            summary: String::new(),
        };
        assert!(grading(vec![mark(true), mark(true), mark(false)]).passed());
        assert!(!grading(vec![mark(true), mark(false), mark(false)]).passed());
        assert!(!grading(vec![]).passed());
    }

    #[test]
    fn grading_must_cover_every_question() {
        let questions = vec!["a".to_owned(), "b".to_owned()];
        let answers = vec!["x".to_owned(), "y".to_owned()];
        let task = GradeAnswers {
            skill: "Rust",
            level: Level::AWARE,
            questions: &questions,
            answers: &answers,
        };
        let short = Grading {
            marks: vec![Mark {
                correct: true,
                feedback: "ok".into(),
            }],
            summary: String::new(),
        };
        assert!(task.validate(short).is_err());
        assert!(task.fallback().marks.is_empty());
    }

    #[test]
    fn self_check_names_the_related_skill() {
        let task = MakeQuiz {
            skill: "Rust".into(),
            level: Level::BEGINNER,
            related: Some("C++".into()),
        };
        assert!(task.fallback().questions[2].contains("C++"));
    }
}
