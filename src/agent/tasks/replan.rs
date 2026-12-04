//! Agent feature: when the path changes, explain what changed and why it
//! matters, in a few sentences instead of a diff.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt::Write as _;

use super::{clip, system};
use crate::agent::gateway::AgentTask;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplanNote {
    pub message: String,
}

pub struct ExplainReplan {
    pub cause: String,
    pub added: Vec<String>,
    pub dropped: Vec<String>,
    pub done_but_dropped: Vec<String>,
    pub minutes_before: u32,
    pub minutes_after: u32,
    pub finish_before: String,
    pub finish_after: String,
}

fn hours(minutes: u32) -> String {
    format!("{:.1} h", f64::from(minutes) / 60.0)
}

fn list(items: &[String]) -> String {
    match items {
        [] => "nothing".into(),
        [one] => one.clone(),
        many if many.len() > 4 => format!("{} and {} more", many[..3].join(", "), many.len() - 3),
        many => many.join(", "),
    }
}

impl AgentTask for ExplainReplan {
    type Output = ReplanNote;
    const NAME: &'static str = "explain_replan";

    fn system_prompt(&self) -> String {
        system(
            "The learner's path just changed. In 2 or 3 sentences, tell them what changed and \
             what it means for them: the bigger additions or removals, the new finish date, and \
             that finished work still counts. Plain words, no lists, no headings.",
        )
    }

    fn user_prompt(&self) -> String {
        format!(
            "Cause: {}\nAdded steps: {}\nDropped steps: {}\nFinished steps no longer needed: {}\n\
             Total time: {} before, {} after.\nFinish date: {} before, {} after.",
            self.cause,
            list(&self.added),
            list(&self.dropped),
            list(&self.done_but_dropped),
            hours(self.minutes_before),
            hours(self.minutes_after),
            self.finish_before,
            self.finish_after,
        )
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"message": {"type": "string"}},
            "required": ["message"],
            "additionalProperties": false
        })
    }

    fn validate(&self, note: ReplanNote) -> Result<ReplanNote, String> {
        let message = clip(&note.message, 600);
        if message.is_empty() {
            return Err("message must not be empty".into());
        }
        Ok(ReplanNote { message })
    }

    fn fallback(&self) -> ReplanNote {
        let mut message = format!(
            "{}: {} step{} added, {} dropped. Total time went from {} to {}, and your finish \
             date moved from {} to {}.",
            self.cause,
            self.added.len(),
            if self.added.len() == 1 { "" } else { "s" },
            self.dropped.len(),
            hours(self.minutes_before),
            hours(self.minutes_after),
            self.finish_before,
            self.finish_after,
        );
        if !self.done_but_dropped.is_empty() {
            // Writing to a String can't fail.
            let _ = write!(
                message,
                " You'd already finished {}; that still counts towards your level.",
                list(&self.done_but_dropped)
            );
        }
        ReplanNote { message }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_mentions_kept_work() {
        let task = ExplainReplan {
            cause: "Goal changed".into(),
            added: vec!["Docker 1".into()],
            dropped: vec!["Java 2".into()],
            done_but_dropped: vec!["Java 1".into()],
            minutes_before: 600,
            minutes_after: 300,
            finish_before: "1 Feb".into(),
            finish_after: "15 Jan".into(),
        };
        let message = task.fallback().message;
        assert!(message.contains("1 step added"));
        assert!(message.contains("Java 1"));
        assert!(message.contains("10.0 h to 5.0 h"));
    }

    #[test]
    fn long_lists_are_summarised() {
        let items: Vec<String> = (1..=6).map(|i| format!("S{i}")).collect();
        assert_eq!(list(&items), "S1, S2, S3 and 3 more");
    }
}
