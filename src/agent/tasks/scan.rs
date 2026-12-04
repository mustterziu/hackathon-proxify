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
    /// Written as light experience: "some Kotlin", "a bit of Docker".
    pub light: bool,
    /// Only mentioned as something to learn: "I want to learn Go".
    pub wish: bool,
}

impl Mention {
    /// A level guess from years of use. Without years, assume working level.
    pub fn level_guess(&self) -> Level {
        if self.light {
            return Level::BEGINNER;
        }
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

const NUMBER_WORDS: &[&str] = &[
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
    "twelve", "thirteen", "fourteen", "fifteen",
];

fn number(word: &str) -> Option<f32> {
    let word = word.trim_end_matches('+').to_lowercase();
    word.parse::<f32>().ok().or_else(|| {
        NUMBER_WORDS
            .iter()
            .position(|w| *w == word)
            .and_then(|i| u8::try_from(i + 1).ok())
            .map(f32::from)
    })
}

fn years_in(tokens: &[&str]) -> Option<f32> {
    tokens.windows(2).find_map(|pair| {
        let unit = pair[1].to_lowercase();
        if unit.starts_with("year") || unit == "yrs" || unit == "yr" {
            number(pair[0])
        } else {
            None
        }
    })
}

/// Words just before a skill that mean "not much of it".
const LIGHT: &[&str] = &[
    "some", "basic", "basics", "bit", "little", "familiar", "exposure", "dabbled", "touched",
];

/// Phrases that make a sentence about the future, not the past.
const WISH: &[&str] = &[
    "want to",
    "wanna",
    "would like",
    "i'd like",
    "hope to",
    "plan to",
    "planning to",
    "learn",
    "learning",
    "goal",
    "move to",
    "moving to",
    "switch to",
    "switching to",
    "transition",
    "become",
    "get into",
];

/// The first sentence that says what the writer wants to learn or become.
pub fn wish_sentence(text: &str) -> Option<&str> {
    sentences(text)
        .into_iter()
        .map(str::trim)
        .find(|s| is_wish(s))
}

fn is_wish(sentence: &str) -> bool {
    let lower = sentence.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .collect();
    // Whole words only, so "learned" (the past) doesn't count as "learn".
    WISH.iter().any(|w| {
        if w.contains(' ') {
            lower.contains(w)
        } else {
            words.contains(w)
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
    let mut found: BTreeMap<SkillId, Found> = BTreeMap::new();
    let mut order = 0;
    for sentence in sentences(text) {
        let words = tokens(sentence);
        let years = years_in(&words);
        let wish = is_wish(sentence);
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
                    // Three words back, so "some Kotlin and Docker" covers both.
                    let before = &words[i.saturating_sub(3)..i];
                    let light = before
                        .iter()
                        .any(|w| LIGHT.contains(&w.to_lowercase().as_str()));
                    let entry = found.entry(skill).or_insert_with(|| {
                        order += 1;
                        Found {
                            order,
                            years: None,
                            light,
                            wish,
                        }
                    });
                    if !light && !wish {
                        // Experience stated anywhere outweighs a wish or a hedge.
                        entry.years = entry.years.or(years);
                        entry.light = false;
                        entry.wish = false;
                    }
                    i += len;
                }
                None => i += 1,
            }
        }
    }
    let mut mentions: Vec<_> = found.into_iter().collect();
    mentions.sort_by_key(|(_, f)| f.order);
    mentions
        .into_iter()
        .map(|(skill, f)| Mention {
            skill,
            years: f.years,
            light: f.light,
            wish: f.wish,
        })
        .collect()
}

struct Found {
    order: usize,
    years: Option<f32>,
    light: bool,
    wish: bool,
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
            light: false,
            wish: false,
        };
        assert_eq!(m(None).level_guess(), Level::WORKING);
        assert_eq!(m(Some(0.5)).level_guess(), Level::BEGINNER);
        assert_eq!(m(Some(8.0)).level_guess(), Level::EXPERT);
    }

    #[test]
    fn hedges_wishes_and_number_words() {
        let graph = SkillGraph::builtin().unwrap();
        let text =
            "Eight years of Java and Spring Boot, some Kotlin and Docker. I want to learn Go.";
        let found: Vec<_> = mentions(text, &graph)
            .into_iter()
            .map(|m| {
                (
                    graph.name(m.skill).to_owned(),
                    m.years,
                    m.level_guess(),
                    m.wish,
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("Java".into(), Some(8.0), Level::EXPERT, false),
                ("Spring Boot".into(), Some(8.0), Level::EXPERT, false),
                ("Kotlin".into(), None, Level::BEGINNER, false),
                ("Docker".into(), None, Level::BEGINNER, false),
                ("Golang".into(), None, Level::WORKING, true),
            ]
        );
        assert_eq!(wish_sentence(text), Some("I want to learn Go"));
    }

    #[test]
    fn stated_experience_beats_an_earlier_wish() {
        let graph = SkillGraph::builtin().unwrap();
        let found = mentions(
            "I'd like to get better at Docker. I've used Docker for 2 years.",
            &graph,
        );
        assert!(!found[0].wish);
        assert_eq!(found[0].years, Some(2.0));
        assert!(!is_wish("I learned Python at university"));
    }
}
