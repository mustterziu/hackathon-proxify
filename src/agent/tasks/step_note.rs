//! Agent feature: for one step, say what the learner can skip because of what
//! they already know, what is actually new, and what to do in the first
//! 20 minutes.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{clean_list, clip, system};
use crate::agent::gateway::AgentTask;
use crate::domain::level::Level;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepNote {
    /// What the learner already knows from elsewhere and can skim or skip.
    pub skip: Vec<String>,
    /// What is genuinely new, or different from what they're used to.
    pub focus: Vec<String>,
    /// A concrete exercise that fits in one short session.
    pub first_session: String,
    /// A mistake people with the learner's background often make here.
    pub pitfall: String,
}

/// What the planner knows about related experience for this step.
#[derive(Debug, Clone)]
pub struct TransferContext {
    pub from: String,
    pub from_level: Level,
    pub group: String,
    pub carries_over: String,
}

pub struct ExplainStep {
    pub skill: String,
    pub level: Level,
    pub minutes: u32,
    pub session_minutes: u16,
    pub transfer: Option<TransferContext>,
    /// The learner's strongest skills, "Name (level)".
    pub known: Vec<String>,
}

impl AgentTask for ExplainStep {
    type Output = StepNote;
    const NAME: &'static str = "explain_step";

    fn system_prompt(&self) -> String {
        system(
            "Write a short note for one step of a learning path. Be concrete and specific to the \
             learner's background: name the concepts they can skip because they already know \
             them from their own stack, and the ones that work differently. Each list has 1 to \
             4 items of at most 15 words. first_session is one exercise that fits the session \
             length, starting with a verb. pitfall is one sentence about a mistake people coming \
             from the learner's background make. No links, no course names.",
        )
    }

    fn user_prompt(&self) -> String {
        let transfer = self.transfer.as_ref().map_or_else(
            || "No closely related skill.".to_owned(),
            |t| {
                format!(
                    "They know {} at level {} ({}). What usually carries over: {}",
                    t.from,
                    t.from_level.get(),
                    t.group,
                    t.carries_over
                )
            },
        );
        format!(
            "Step: reach level {} ({}) in {}: they should be able to {}.\n\
             Estimated time: {} minutes. Session length: {} minutes.\n\
             Related experience: {transfer}\n\
             Their strongest skills: {}",
            self.level.get(),
            self.level.label(),
            self.skill,
            self.level.can_do(),
            self.minutes,
            self.session_minutes,
            self.known.join(", "),
        )
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "skip": {"type": "array", "items": {"type": "string"}},
                "focus": {"type": "array", "items": {"type": "string"}},
                "first_session": {"type": "string"},
                "pitfall": {"type": "string"}
            },
            "required": ["skip", "focus", "first_session", "pitfall"],
            "additionalProperties": false
        })
    }

    fn validate(&self, note: StepNote) -> Result<StepNote, String> {
        let focus = clean_list(note.focus, 4, 140);
        let first_session = clip(&note.first_session, 280);
        if focus.is_empty() || first_session.is_empty() {
            return Err("focus and first_session must not be empty".into());
        }
        Ok(StepNote {
            skip: clean_list(note.skip, 4, 140),
            focus,
            first_session,
            pitfall: clip(&note.pitfall, 200),
        })
    }

    fn fallback(&self) -> StepNote {
        let skip = match &self.transfer {
            Some(t) => vec![format!("From {}: {}", t.from, t.carries_over)],
            None => Vec::new(),
        };
        StepNote {
            skip,
            focus: vec![format!(
                "Get to where you can {} in {}.",
                self.level.can_do(),
                self.skill
            )],
            first_session: format!(
                "Set a {}-minute timer, open the official {} getting-started guide and build the \
                 smallest thing that runs.",
                self.session_minutes, self.skill
            ),
            pitfall: "Reading without writing code. Type every example yourself.".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(transfer: bool) -> ExplainStep {
        ExplainStep {
            skill: "React.js".into(),
            level: Level::BEGINNER,
            minutes: 120,
            session_minutes: 20,
            transfer: transfer.then(|| TransferContext {
                from: "Vue.js".into(),
                from_level: Level::PROFICIENT,
                group: "Component UI frameworks".into(),
                carries_over: "Components and props.".into(),
            }),
            known: vec!["Vue.js (4)".into()],
        }
    }

    #[test]
    fn fallback_mentions_the_transfer() {
        let note = task(true).fallback();
        assert!(note.skip[0].contains("Vue.js"));
        assert_eq!(task(false).fallback().skip, Vec::<String>::new());
        assert!(note.first_session.contains("20-minute"));
    }

    #[test]
    fn prompt_carries_the_background() {
        let prompt = task(true).user_prompt();
        assert!(prompt.contains("Vue.js at level 4"));
        assert!(prompt.contains("Session length: 20"));
    }

    #[test]
    fn empty_focus_is_rejected() {
        let note = StepNote {
            skip: vec![],
            focus: vec!["  ".into()],
            first_session: "Do it".into(),
            pitfall: String::new(),
        };
        assert!(task(false).validate(note).is_err());
    }
}
