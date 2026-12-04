//! Finds skill names in free text without a model. This is what intake and
//! goal parsing fall back to: cruder than the agent, but never empty-handed.

use std::collections::BTreeMap;

use crate::domain::graph::{SkillGraph, SkillId, normalise};
use crate::domain::level::Level;

#[derive(Debug, Clone, PartialEq)]
pub struct Mention {
    pub skill: SkillId,
    /// Years stated in the same sentence, if any.
    pub years: Option<f32>,
}

impl Mention {
    /// A level guess from years of use. Without years, assume working level.
    pub fn level_guess(&self) -> Level {
        match self.years {
            None => Level::WORKING,
            Some(y) if y < 1.0 => Level::BEGINNER,
            Some(y) if y < 3.0 => Level::WORKING,
            Some(y) if y < 6.0 => Level::PROFICIENT,
            Some(_) => Level::EXPERT,
        }
    }
}

/// Short names that are also everyday words. They only count when written
/// with a capital letter ("Go", not "go").
const AMBIGUOUS: &[&str] = &[
    "go", "next", "react", "express", "nest", "node", "dart", "api",
];

fn tokens(sentence: &str) -> Vec<&str> {
    sentence
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '#' | '+' | '.' | '-')))
        .map(|t| t.trim_matches(|c| matches!(c, '.' | '-')))
        .filter(|t| !t.is_empty())
        .collect()
}

fn years_in(tokens: &[&str]) -> Option<f32> {
    tokens.windows(2).find_map(|pair| {
        let unit = pair[1].to_lowercase();
        if unit.starts_with("year") || unit == "yrs" || unit == "yr" {
            pair[0].trim_end_matches('+').parse::<f32>().ok()
        } else {
            None
        }
    })
}

/// Splits on sentence ends, but not on the dot in "Node.js" or ".NET".
fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next_is_space = chars.peek().is_none_or(|(_, n)| n.is_whitespace());
        let ends = matches!(c, '!' | '?' | '\n' | ';') || (c == '.' && next_is_space);
        if ends {
            out.push(&text[start..i]);
            start = i + c.len_utf8();
        }
    }
    out.push(&text[start..]);
    out
}

/// Skills mentioned in `text`, in order of first mention.
pub fn mentions(text: &str, graph: &SkillGraph) -> Vec<Mention> {
    let mut found: BTreeMap<SkillId, (usize, Option<f32>)> = BTreeMap::new();
    let mut order = 0;
    for sentence in sentences(text) {
        let words = tokens(sentence);
        let years = years_in(&words);
        let mut i = 0;
        while i < words.len() {
            // Longest match first, so "Google Cloud" beats "Google".
            let hit = (1..=3).rev().find_map(|n| {
                let phrase = words.get(i..i + n)?.join(" ");
                let key = normalise(&phrase);
                if n == 1
                    && AMBIGUOUS.contains(&key.as_str())
                    && !phrase.starts_with(char::is_uppercase)
                {
                    return None;
                }
                graph.find(&phrase).map(|id| (id, n))
            });
            match hit {
                Some((skill, len)) => {
                    let entry = found.entry(skill).or_insert_with(|| {
                        order += 1;
                        (order, None)
                    });
                    entry.1 = entry.1.or(years);
                    i += len;
                }
                None => i += 1,
            }
        }
    }
    let mut mentions: Vec<_> = found.into_iter().collect();
    mentions.sort_by_key(|(_, (order, _))| *order);
    mentions
        .into_iter()
        .map(|(skill, (_, years))| Mention { skill, years })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str) -> Vec<(String, Option<f32>)> {
        let graph = SkillGraph::builtin().unwrap();
        mentions(text, &graph)
            .into_iter()
            .map(|m| (graph.name(m.skill).to_owned(), m.years))
            .collect()
    }

    #[test]
    fn finds_skills_and_years_per_sentence() {
        let found = names(
            "I have 6 years of TypeScript and React. Some Docker. \
             Last 2 years mostly Node.js on Google Cloud.",
        );
        assert_eq!(
            found,
            [
                ("TypeScript".into(), Some(6.0)),
                ("React.js".into(), Some(6.0)),
                ("Docker".into(), None),
                ("Node.js".into(), Some(2.0)),
                ("Google Cloud".into(), Some(2.0)),
            ]
        );
    }

    #[test]
    fn everyday_words_need_a_capital() {
        assert!(names("I like to go hiking and react quickly").is_empty());
        assert_eq!(names("I write Go")[0].0, "Golang");
    }

    #[test]
    fn level_guess_follows_years() {
        let m = |years| Mention {
            skill: SkillId(1),
            years,
        };
        assert_eq!(m(None).level_guess(), Level::WORKING);
        assert_eq!(m(Some(0.5)).level_guess(), Level::BEGINNER);
        assert_eq!(m(Some(8.0)).level_guess(), Level::EXPERT);
    }
}
