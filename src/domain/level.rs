use std::fmt;

use serde::{Deserialize, Serialize};

/// How well someone knows a skill, from 1 (aware) to 5 (expert).
/// "Not at all" is `Option<Level>::None`, so a `Level` is always meaningful.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Level(u8);

#[derive(Debug, thiserror::Error, PartialEq)]
#[error("level must be between 1 and 5, got {0}")]
pub struct InvalidLevel(pub u8);

impl Level {
    pub const AWARE: Level = Level(1);
    pub const BEGINNER: Level = Level(2);
    pub const WORKING: Level = Level(3);
    pub const PROFICIENT: Level = Level(4);
    pub const EXPERT: Level = Level(5);

    pub const ALL: [Level; 5] = [
        Self::AWARE,
        Self::BEGINNER,
        Self::WORKING,
        Self::PROFICIENT,
        Self::EXPERT,
    ];

    pub fn new(value: u8) -> Result<Self, InvalidLevel> {
        if (1..=5).contains(&value) {
            Ok(Level(value))
        } else {
            Err(InvalidLevel(value))
        }
    }

    /// Clamps any number into the valid range. Used for untrusted input such
    /// as LLM output, where a 7 should become a 5 rather than an error.
    #[expect(clippy::cast_sign_loss, reason = "clamped to 1..=5 first")]
    pub fn saturating(value: i64) -> Self {
        Level(value.clamp(1, 5) as u8)
    }

    pub fn get(self) -> u8 {
        self.0
    }

    pub fn label(self) -> &'static str {
        match self.0 {
            1 => "Aware",
            2 => "Beginner",
            3 => "Working",
            4 => "Proficient",
            _ => "Expert",
        }
    }

    /// What someone at this level can do, used in path steps and self-checks.
    pub fn can_do(self) -> &'static str {
        match self.0 {
            1 => "explain what it is and when you'd reach for it",
            2 => "follow a tutorial and change a small example on your own",
            3 => "build a small feature without help and review someone else's code",
            4 => "design a component, debug the hard cases and explain the trade-offs",
            _ => "set the conventions a team follows and teach them",
        }
    }

    /// Levels above `current` up to and including `self`.
    pub fn steps_from(self, current: Option<Level>) -> impl Iterator<Item = Level> {
        let start = current.map_or(1, |l| l.0 + 1);
        (start..=self.0).map(Level)
    }
}

impl TryFrom<u8> for Level {
    type Error = InvalidLevel;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Level::new(value)
    }
}

impl From<Level> for u8 {
    fn from(level: Level) -> Self {
        level.0
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "L{} {}", self.0, self.label())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_out_of_range() {
        assert_eq!(Level::new(0), Err(InvalidLevel(0)));
        assert_eq!(Level::new(6), Err(InvalidLevel(6)));
        assert!(serde_json::from_str::<Level>("9").is_err());
    }

    #[test]
    fn saturating_clamps() {
        assert_eq!(Level::saturating(-3), Level::AWARE);
        assert_eq!(Level::saturating(42), Level::EXPERT);
    }

    #[test]
    fn steps_from_current_level() {
        let steps: Vec<u8> = Level::PROFICIENT
            .steps_from(Some(Level::BEGINNER))
            .map(Level::get)
            .collect();
        assert_eq!(steps, [3, 4]);
        assert_eq!(Level::BEGINNER.steps_from(None).count(), 2);
        assert_eq!(Level::BEGINNER.steps_from(Some(Level::WORKING)).count(), 0);
    }
}
