//! Agent feature: the learner wants a different order, and the agent argues
//! back. Hard prerequisites are checked by code before the agent is asked;
//! the agent only weighs moves that are allowed.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{clip, learner, system};
use crate::agent::client::Effort;
use crate::agent::gateway::AgentTask;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Agree,
    Disagree,
    Depends,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Agree => "Good call",
            Verdict::Disagree => "I'd push back",
            Verdict::Depends => "It depends",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderArgument {
    pub verdict: Verdict,
    pub argument: String,
    pub risk: String,
    pub suggestion: String,
}

/// Facts the planner worked out about the move, so the agent (and the
/// fallback) argue from the same numbers.
#[derive(Debug, Clone)]
pub struct MoveFacts {
    pub moving: String,
    pub moving_is_goal_skill: bool,
    pub moving_is_deepening: bool,
    pub before: String,
    pub pushed_back: Vec<String>,
    pub delay_minutes: u32,
    pub delay_sessions: u32,
    pub unlocks: usize,
}

pub struct ArgueOrder<'a> {
    pub goal: &'a str,
    pub path: Vec<String>,
    pub facts: MoveFacts,
    pub reason: &'a str,
}

impl AgentTask for ArgueOrder<'_> {
    type Output = OrderArgument;
    const NAME: &'static str = "argue_order";

    fn system_prompt(&self) -> String {
        system(
            "The learner wants to change the order of their learning path. The move is allowed \
             by the prerequisites; your job is to say whether it is a good idea for their goal, \
             like a senior colleague would: agree when their reason is good, push back when it \
             isn't, and don't be a pushover. Weigh their stated reason seriously. Use the facts \
             given; don't invent estimates. argument: 2 or 3 sentences. risk: one sentence. \
             suggestion: one concrete alternative or tweak, one sentence.",
        )
    }

    fn user_prompt(&self) -> String {
        let f = &self.facts;
        format!(
            "Goal: {}\nCurrent order: {}\n\nProposed move: do \"{}\" before \"{}\".\n\
             Facts: {} is {}{}. The move pushes back {} by {} minutes (about {} sessions). {} \
             later steps need {}.\n\nTheir reason:\n{}",
            self.goal,
            self.path.join(" → "),
            f.moving,
            f.before,
            f.moving,
            if f.moving_is_goal_skill {
                "a goal skill"
            } else {
                "a prerequisite, not a goal skill itself"
            },
            if f.moving_is_deepening {
                ", at an advanced level"
            } else {
                ""
            },
            f.pushed_back.join(", "),
            f.delay_minutes,
            f.delay_sessions,
            f.unlocks,
            f.moving,
            if self.reason.trim().is_empty() {
                "(no reason given)".to_owned()
            } else {
                learner(self.reason)
            }
        )
    }

    fn effort(&self) -> Effort {
        Effort::Medium
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "verdict": {"type": "string", "enum": ["agree", "disagree", "depends"]},
                "argument": {"type": "string"},
                "risk": {"type": "string"},
                "suggestion": {"type": "string"}
            },
            "required": ["verdict", "argument", "risk", "suggestion"],
            "additionalProperties": false
        })
    }

    fn validate(&self, arg: OrderArgument) -> Result<OrderArgument, String> {
        if arg.argument.trim().is_empty() {
            return Err("argument must not be empty".into());
        }
        Ok(OrderArgument {
            verdict: arg.verdict,
            argument: clip(&arg.argument, 500),
            risk: clip(&arg.risk, 240),
            suggestion: clip(&arg.suggestion, 240),
        })
    }

    /// A rule-based opinion from the same facts.
    fn fallback(&self) -> OrderArgument {
        let f = &self.facts;
        let delay = format!(
            "It pushes {} back by about {} session{}.",
            f.before,
            f.delay_sessions,
            if f.delay_sessions == 1 { "" } else { "s" }
        );
        let (verdict, argument, risk) = if f.moving_is_deepening {
            (
                Verdict::Disagree,
                format!(
                    "{} is an advanced step. Going deep in one skill before the rest of the \
                     stack works leaves you unable to build anything end to end. {delay}",
                    f.moving
                ),
                "You may polish a skill you then can't use in a real project yet.".to_owned(),
            )
        } else if f.unlocks >= 2 {
            (
                Verdict::Agree,
                format!(
                    "{} unlocks {} later steps, so doing it early opens up more of the path. {delay}",
                    f.moving, f.unlocks
                ),
                format!("{} waits a little longer.", f.before),
            )
        } else {
            (
                Verdict::Depends,
                format!(
                    "Nothing breaks: {} doesn't need {}. {delay} Worth it if you have a concrete \
                     reason, like a deadline or a project that needs it now.",
                    f.moving, f.before
                ),
                "Switching topics often makes each one take a bit longer.".to_owned(),
            )
        };
        OrderArgument {
            verdict,
            argument,
            risk,
            suggestion: "If your reason is a deadline, move it and keep the rest of the order."
                .into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(deepening: bool, unlocks: usize) -> MoveFacts {
        MoveFacts {
            moving: "Docker 1".into(),
            moving_is_goal_skill: true,
            moving_is_deepening: deepening,
            before: "Golang 2".into(),
            pushed_back: vec!["Golang 2".into()],
            delay_minutes: 120,
            delay_sessions: 6,
            unlocks,
        }
    }

    fn task(facts: MoveFacts) -> ArgueOrder<'static> {
        ArgueOrder {
            goal: "Backend Engineer (Go)",
            path: vec!["Golang 1".into(), "Golang 2".into(), "Docker 1".into()],
            facts,
            reason: "My team ships containers next week",
        }
    }

    #[test]
    fn fallback_pushes_back_on_deepening_first() {
        assert_eq!(task(facts(true, 0)).fallback().verdict, Verdict::Disagree);
        assert_eq!(task(facts(false, 3)).fallback().verdict, Verdict::Agree);
        assert_eq!(task(facts(false, 0)).fallback().verdict, Verdict::Depends);
    }

    #[test]
    fn prompt_includes_the_reason_as_learner_text() {
        let prompt = task(facts(false, 0)).user_prompt();
        assert!(prompt.contains("<learner>\nMy team ships containers next week\n</learner>"));
        assert!(prompt.contains("about 6 sessions"));
    }
}
