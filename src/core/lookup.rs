//! Literal exercise references and folded names are derived from Wiki metadata
//! only. Neither query evaluation nor indexing opens the PDF library.
use regex::Regex;
use rusqlite::{Connection, Result};
use std::{collections::HashSet, sync::LazyLock};

static POSSESSIVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)([a-z])['’‘ʼ]s\b").unwrap());
pub fn fold(text: &str) -> String {
    POSSESSIVE
        .replace_all(&text.to_lowercase(), "$1")
        .replace(['’', '‘', 'ʼ'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[0-9]+(?:\.[0-9]+)+\b").unwrap());
static CITE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)(?:习题|练习题?|例题|问题|\b(?:exercise|problem|ex\.?))\s*(?:第\s*)?([0-9]+(?:\.[0-9]+)+)|第\s*([0-9]+(?:\.[0-9]+)+)\s*题").unwrap()
});
static EDITION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)第\s*([0-9]+)\s*版|\b([0-9]+)(?:st|nd|rd|th)\s*(?:ed\.?|edition)\b").unwrap()
});

fn edition(text: &str) -> Option<&str> {
    let m = EDITION.captures(text)?;
    Some(m.get(1).or(m.get(2))?.as_str())
}
pub fn exercises(citation: &str) -> impl Iterator<Item = &str> {
    CITE.captures_iter(citation)
        .filter_map(|m| m.get(1).or(m.get(2)).map(|x| x.as_str()))
}

pub struct Exercise {
    pub number: String,
    words: Vec<String>,
    edition: Option<String>,
}
impl Exercise {
    pub fn query(q: &str) -> Option<Self> {
        let explicit = exercises(q).next();
        let number = explicit.or_else(|| NUMBER.find(q).map(|m| m.as_str()))?;
        let title = q
            .split_once('《')
            .and_then(|(_, t)| t.split_once('》'))
            .map(|(title, _)| title);
        let (prefix, suffix) = q.split_once(number)?;
        if explicit.is_none() {
            // Bare "Griffiths 2.11" is shorthand. A chapter reference, a
            // decimal with units or a Chinese phrase on its own is not.
            if !suffix.trim().is_empty()
                || prefix.trim().ends_with(['§', '第'])
                || (title.is_none()
                    && (!prefix.ends_with(char::is_whitespace)
                        || !prefix.chars().any(|c| c.is_ascii_alphabetic())))
            {
                return None;
            }
        }
        let normalized = EDITION.replace_all(title.unwrap_or(prefix), "");
        let words = fold(&normalized)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| {
                w.len() > 1
                    && w.is_ascii()
                    && w.chars().any(|c| c.is_alphabetic())
                    && !matches!(
                        *w,
                        "exercise"
                            | "problem"
                            | "ex"
                            | "the"
                            | "of"
                            | "in"
                            | "find"
                            | "show"
                            | "no"
                    )
            })
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let mut words = words;
        if let Some(title) = title.filter(|s| !s.is_ascii()) {
            words.push(fold(title))
        }
        Some(Self {
            number: number.into(),
            edition: edition(q).map(String::from),
            words,
        })
    }
    pub fn matches(&self, citation: &str) -> bool {
        if self
            .edition
            .as_deref()
            .is_some_and(|e| edition(citation) != Some(e))
        {
            return false;
        }
        let text = fold(citation);
        self.words.iter().all(|word| {
            if word.is_ascii() {
                text.split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|w| w == word)
            } else {
                text.contains(word)
            }
        })
    }
}

#[derive(Default)]
pub struct Filter<'a> {
    pub source: Option<&'a str>,
    pub exclude_tags: &'a [String],
}

impl Filter<'_> {
    pub fn allowed(&self, conn: &Connection) -> Result<Option<HashSet<String>>> {
        if self.source.is_none() && self.exclude_tags.is_empty() {
            return Ok(None);
        }
        let mut names=conn.prepare_cached("SELECT slug FROM wiki_nodes WHERE ?1 IS NULL OR
            EXISTS(SELECT 1 FROM wiki_sources s WHERE s.slug=wiki_nodes.slug AND instr(s.raw_path,?1)=1)")?;
        let mut allowed = names
            .query_map([self.source], |r| r.get(0))?
            .collect::<Result<HashSet<String>>>()?;
        let mut banned = conn.prepare_cached("SELECT slug FROM wiki_tags WHERE tag_lower=?1")?;
        for t in self.exclude_tags {
            for row in banned.query_map([fold(t)], |r| r.get::<_, String>(0))? {
                allowed.remove(&row?);
            }
        }
        Ok(Some(allowed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguish_numbers_from_problem_references() {
        assert_eq!(
            exercises("index 2.11, Ex. 3.5, 第 4.2 题").collect::<Vec<_>>(),
            ["3.5", "4.2"]
        );
        for text in [
            "《电磁学》§2.11",
            "电势 1.25 V",
            "1.25",
            "例 1.25",
            "section 2.3.4 text",
        ] {
            assert!(Exercise::query(text).is_none(), "{text}");
        }
        let q = Exercise::query("Griffiths 2.11").unwrap();
        assert!(q.matches("《Griffiths》第 4 版 Problem 2.11"));
        assert!(!q.matches("《NotGriffiths》第 4 版 Problem 2.11"));
    }
}
