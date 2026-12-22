//! Code names that instructions and guides still use and the code no longer has.
//!
//! A name counts as code when it stands alone in backticks and looks like an identifier someone chose: `parse_config`,
//! `parseConfig()`. It is missing when no other tracked file contains it as a whole word.
//!
//! Most missing names were never here: they belong to another tool, or stand for something the reader fills in. A name is
//! gone when the code had it at the commit that last changed the guide's line.

use crate::files::{Repo, is_source, matches, parallel};
use crate::history::{self, Line};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Files people and agents act on. Change logs, plans and records may name what is gone.
const GUIDES: &[&str] = &[
    "AGENTS.md",
    "CLAUDE.md",
    "GEMINI.md",
    "README.md",
    "CONTRIBUTING.md",
    "SKILL.md",
    "ARCHITECTURE.md",
];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Missing {
    pub name: String,
    pub file: String,
    pub line: usize,
    /// The code had it when this line, or another that names it, was written.
    pub gone: bool,
    /// Names the code does have that contain this one, or that it contains: often what it was renamed to.
    pub near: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Names {
    pub guides: usize,
    pub checked: usize,
    /// Those that are gone first.
    pub missing: Vec<Missing>,
    /// There was a history to look in.
    pub history: bool,
}

pub fn find(repo: &Repo, extra: &[String]) -> Names {
    let is_guide = |file: &str| {
        let name = file.rsplit('/').next().unwrap_or(file);
        GUIDES.contains(&name)
            || file.contains(".cursor/rules/")
            || extra.iter().any(|pattern| matches(pattern, file))
    };
    let guides: Vec<&str> = repo
        .files
        .iter()
        .map(String::as_str)
        .filter(|file| is_guide(file))
        .collect();
    let mut wanted: BTreeMap<String, Vec<(String, usize)>> = BTreeMap::new();
    for guide in &guides {
        for (line, name) in code_names(&repo.text(guide).unwrap_or_default()) {
            wanted
                .entry(name)
                .or_default()
                .push(((*guide).to_string(), line));
        }
    }
    // Vendored and generated files are searched too: a name that lives there is not gone.
    let is_code = |file: &str| !is_guide(file) && !file.ends_with(".md") && !file.ends_with(".mdx");
    let code: Vec<&str> = repo
        .listed
        .iter()
        .map(String::as_str)
        .filter(|file| is_code(file))
        .collect();
    let asked: HashSet<&str> = wanted.keys().map(String::as_str).collect();
    let found = parallel(&code, |file| {
        let text = repo.any_text(file).unwrap_or_default();
        // A file can also be named after what it holds.
        let all = || words(file).chain(words(&text));
        let known: HashSet<String> = all()
            .filter(|word| asked.contains(word))
            .map(str::to_string)
            .collect();
        // Hints come from code. Data files hold millions of words and name nothing.
        let hints: HashSet<String> = if is_source(file) && repo.known.contains(*file) {
            all()
                .filter(|word| is_code_name(word))
                .map(str::to_string)
                .collect()
        } else {
            HashSet::new()
        };
        (known, hints)
    });
    let (mut known, mut hints) = (HashSet::new(), HashSet::new());
    for (words, names) in found {
        known.extend(words);
        hints.extend(names);
    }
    let hints: Vec<(String, String)> = hints.into_iter().map(|name| (plain(&name), name)).collect();
    let checked = wanted.len();
    let mut missing: Vec<Missing> = wanted
        .into_iter()
        .filter(|(name, _)| !known.contains(name))
        .flat_map(|(name, places)| {
            let near = near(&name, &hints);
            places.into_iter().map(move |(file, line)| Missing {
                name: name.clone(),
                file,
                line,
                gone: false,
                near: near.clone(),
            })
        })
        .collect();
    let lines: Vec<Line> = missing
        .iter()
        .map(|missing| Line {
            name: &missing.name,
            file: &missing.file,
            line: missing.line,
        })
        .collect();
    let gone = history::once_had(&repo.root, &lines, is_code, |text| words(text).collect());
    let history = gone.is_some();
    // A line may have been touched after the code dropped the name. One line written before that settles it for all.
    let gone: HashSet<String> = missing
        .iter()
        .zip(gone.unwrap_or_default())
        .filter(|(_, gone)| *gone)
        .map(|(missing, _)| missing.name.clone())
        .collect();
    for missing in &mut missing {
        missing.gone = gone.contains(&missing.name);
    }
    missing.sort_by(|a, b| {
        (!a.gone, &a.file, a.line, &a.name).cmp(&(!b.gone, &b.file, b.line, &b.name))
    });
    Names {
        guides: guides.len(),
        checked,
        missing,
        history,
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '$')
        .filter(|word| !word.is_empty())
}

/// An underscore inside, or a capital after a small letter. `config`, `README` and `HTTP` are ordinary words too often.
fn is_code_name(word: &str) -> bool {
    let bytes = word.as_bytes();
    let starts = bytes
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'_' | b'$'));
    starts
        && word.len() > 3
        && (word.trim_matches('_').contains('_')
            || bytes
                .windows(2)
                .any(|pair| pair[0].is_ascii_lowercase() && pair[1].is_ascii_uppercase()))
}

/// Names in backticks, outside fenced blocks: an example block may show anything.
fn code_names(text: &str) -> BTreeSet<(usize, String)> {
    let mut found = BTreeSet::new();
    let mut fence: Option<&str> = None;
    for (index, line) in text.lines().enumerate() {
        let start = line.trim_start();
        if let Some(mark) = ["```", "~~~"]
            .into_iter()
            .find(|mark| start.starts_with(mark))
        {
            match fence {
                Some(open) if open == mark => fence = None,
                None => fence = Some(mark),
                Some(_) => {}
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        for part in line.split('`').skip(1).step_by(2) {
            let name = part.trim().trim_end_matches("()");
            if is_code_name(name) && words(name).next() == Some(name) {
                found.insert((index + 1, name.to_string()));
            }
        }
    }
    found
}

/// `parse_config` and `parseConfig` are one name in two styles.
fn plain(word: &str) -> String {
    word.replace('_', "").to_lowercase()
}

/// `hints` pairs each name's plain form with the name.
fn near(name: &str, hints: &[(String, String)]) -> Vec<String> {
    let wanted = plain(name);
    let mut near: Vec<&String> = hints
        .iter()
        .filter(|(other, _)| {
            // A short name is inside too many others to be a hint.
            other.contains(&wanted)
                || (other.len() * 3 > wanted.len() * 2 && wanted.contains(other.as_str()))
        })
        .map(|(_, name)| name)
        .collect();
    near.sort_by_key(|other| (other.len().abs_diff(name.len()), (*other).clone()));
    near.into_iter().take(3).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lone_identifiers_in_backticks_count() {
        let found: Vec<String> = code_names(
            "Call `parse_config()` or `readFile`, not `config`, `npm run build_all`, `a.b_c`, `HTTP` or parse_other.\n```\n`in_fence`\n```\n`MAX_SIZE` `__init__`\n",
        )
        .into_iter()
        .map(|(_, name)| name)
        .collect();
        assert_eq!(found, ["parse_config", "readFile", "MAX_SIZE"]);
    }

    #[test]
    fn a_renamed_function_is_offered_as_a_hint() {
        let hints = ["is_always_forbidden_async", "unrelated_name", "forbidden"]
            .map(|name| (plain(name), name.to_string()));
        assert_eq!(
            near("is_always_forbidden", &hints),
            ["is_always_forbidden_async"]
        );
    }
}
