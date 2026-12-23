//! Signs that the code's structure is getting worse, counted and held to the counts last accepted.
//!
//! A run fails on a count that somebody's choice moves: a check switched off, a link against the rest, a copy. What can
//! rise for good reasons, such as a long file, is only shown. There are no thresholds: a count may stay or fall.

use crate::copies::{self, Copies};
use crate::files::{Repo, SETTINGS, folder_of, git, is_test, left_out, output, parallel};
use crate::history::{unfiltered, without_filters};
use crate::imports::{Project, Use};
use crate::json::{self, Json, quote};
use crate::{layers, reuse};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// The accepted counts, at the top of the repository.
pub const BASELINE: &str = "untangle-baseline.json";

/// The counts that fail a run when they rise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    /// Lines outside tests that switch a check off.
    pub off: usize,
    /// Files behind the links `layers` calls backwards.
    pub backwards: usize,
    /// Lines that would go if each function had one copy. Only counted when asked for, since it takes jscpd.
    pub copied: Option<usize>,
}

impl Counts {
    /// Each count's name in the baseline and in JSON, what it counts, and the count.
    pub fn named(&self) -> [(&'static str, &'static str, Option<usize>); 3] {
        [
            (
                "suppressions",
                "checks switched off in the code",
                Some(self.off),
            ),
            (
                "backwardsLinks",
                "files whose imports run against the rest (loops)",
                Some(self.backwards),
            ),
            (
                "copiedLines",
                "lines that would go if each function had one copy",
                self.copied,
            ),
        ]
    }

    /// The names of the counts that are higher than the accepted ones.
    pub fn rose(&self, accepted: Option<&Counts>) -> Vec<&'static str> {
        let Some(accepted) = accepted else {
            return Vec::new();
        };
        self.named()
            .into_iter()
            .zip(accepted.named())
            .filter(|((.., now), (.., was))| now.zip(*was).is_some_and(|(now, was)| now > was))
            .map(|((name, ..), _)| name)
            .collect()
    }
}

/// A link `layers` calls backwards.
#[derive(Debug)]
pub struct Link {
    /// Importing files.
    pub files: usize,
    /// The map it is on.
    pub level: String,
    pub from: String,
    pub to: String,
    pub example: Use,
}

#[derive(Debug)]
pub struct History {
    pub parts_per_commit: f64,
    /// Two folders, and the commits that touched both, most first.
    pub together: Vec<(usize, [String; 2])>,
}

/// Every list is whole, largest first.
#[derive(Debug)]
pub struct Drift {
    pub counts: Counts,
    pub off_in_tests: usize,
    /// Files outside tests that switch a check off, and on which lines.
    pub off: Vec<(String, Vec<usize>)>,
    pub links: Vec<Link>,
    /// Copied functions, without those that are often fine. `None` when not counted.
    pub copied: Option<Vec<Copies>>,
    /// Lines in each file of code outside tests.
    pub longest: Vec<(usize, String)>,
    /// Files of code in each folder.
    pub widest: Vec<(usize, String)>,
    /// `None` without the history to tell.
    pub history: Option<History>,
}

/// The accepted counts, or `None` before the first `--accept`. A baseline that cannot be read is an error, not a first
/// run.
pub fn accepted(repo: &Repo) -> Result<Option<Counts>, String> {
    let there = repo.root.join(BASELINE).symlink_metadata();
    if there.is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) {
        return Ok(None);
    }
    // There is no text behind a link, so `--accept` never writes through one.
    let read = repo.text(BASELINE).and_then(|text| json::parse(&text));
    read_counts(read.as_ref()).map(Some)
}

fn read_counts(baseline: Option<&Json>) -> Result<Counts, String> {
    let damaged = || format!("{BASELINE} is damaged. Restore it from Git");
    let Some(Json::Map(found)) = baseline.and_then(|baseline| baseline.get("counts")) else {
        return Err(damaged());
    };
    let count = |name: &str| match found.get(name) {
        None => Ok(None),
        Some(Json::Count(count)) => Ok(Some(*count)),
        Some(_) => Err(damaged()),
    };
    let counts = Counts {
        off: count("suppressions")?.ok_or_else(damaged)?,
        backwards: count("backwardsLinks")?.ok_or_else(damaged)?,
        copied: count("copiedLines")?,
    };
    let known = counts.named().map(|(name, ..)| name);
    match found.keys().find(|name| !known.contains(&name.as_str())) {
        Some(name) => Err(format!(
            "{BASELINE} has a count that this version of untangle cannot make: {name}. Update untangle, or restore the file from Git"
        )),
        None => Ok(counts),
    }
}

pub fn save(repo: &Repo, counts: &Counts) -> Result<(), String> {
    // One count a line, so that a change to one reads as that in Git.
    let lines: Vec<String> = counts
        .named()
        .iter()
        .filter_map(|(name, _, count)| Some(format!("  {}: {}", quote(name), (*count)?)))
        .collect();
    let text = format!("{{\n \"counts\": {{\n{}\n }}\n}}\n", lines.join(",\n"));
    std::fs::write(repo.root.join(BASELINE), text).map_err(|error| format!("{BASELINE}: {error}"))
}

/// Narrow the walk to what is committed, or say why the counts cannot be saved: a baseline has to match a commit, or
/// nobody can count the same code again. Returns how many files of code are not in Git, and so were left out.
pub fn as_committed(repo: &mut Repo) -> Result<usize, String> {
    let refuse = |first: &str| {
        Err(format!(
            "not accepted: {first}, so that the baseline matches a commit"
        ))
    };
    if git(&repo.root, &["rev-parse", "--verify", "-q", "HEAD"], None).is_err() {
        return refuse("make a first commit");
    }
    let filters = without_filters(&repo.root);
    let mut status = unfiltered(&repo.root, &filters);
    status.args([
        "--no-optional-locks",
        "status",
        "--porcelain",
        "--untracked-files=no",
        "--ignore-submodules=all",
        "--",
        ".",
        &format!(":(exclude){BASELINE}"),
    ]);
    if !output(&mut status, None)?.is_empty() {
        return refuse("commit your changes first");
    }
    let settings = ["ls-files", "--error-unmatch", "--", SETTINGS];
    if !repo.settings.skip.is_empty() && git(&repo.root, &settings, None).is_err() {
        return refuse(&format!("commit {SETTINGS} first"));
    }
    let left = repo.only_tracked()?;
    Ok(left
        .iter()
        .filter(|file| switch(file).is_some() && repo.path(file).is_some())
        .count())
}

/// Count everything. `copies` also counts copied functions, with `jscpd` or the pinned one.
pub fn measure(repo: &Repo, copies: bool, jscpd: Option<&str>) -> Result<Drift, String> {
    let code: Vec<&str> = repo
        .files
        .iter()
        .map(String::as_str)
        .filter(|file| switch(file).is_some())
        .collect();
    let (mut off, mut off_in_tests, mut longest) = (Vec::new(), 0, Vec::new());
    let mut folders: BTreeMap<&str, usize> = BTreeMap::new();
    for (file, read) in code.iter().zip(parallel(&code, |file| read(repo, file))) {
        let Some((lines, marked)) = read? else {
            continue;
        };
        *folders.entry(folder_of(file)).or_default() += 1;
        if is_test(file) {
            off_in_tests += marked.len();
            continue;
        }
        longest.push((lines, (*file).to_string()));
        if !marked.is_empty() {
            off.push(((*file).to_string(), marked));
        }
    }
    // Files come in the order of their paths, and these sorts keep it where the sizes tie.
    off.sort_by_key(|(_, lines)| Reverse(lines.len()));
    longest.sort_by_key(|(lines, _)| Reverse(*lines));
    let mut widest: Vec<(usize, String)> = folders
        .into_iter()
        .map(|(folder, files)| (files, shown_folder(folder).to_string()))
        .collect();
    widest.sort_by_key(|(files, _)| Reverse(*files));
    let links = links(repo);
    let copied = if copies {
        let mut found = copies::find(repo, jscpd, reuse::FLOOR)
            .map_err(|error| format!("copied functions could not be counted: {error}"))?;
        found.retain(|family| family.apart.is_none());
        Some(found)
    } else {
        None
    };
    Ok(Drift {
        counts: Counts {
            off: off.iter().map(|(_, lines)| lines.len()).sum(),
            backwards: links.iter().map(|link| link.files).sum(),
            copied: copied
                .as_ref()
                .map(|found| found.iter().map(|family| family.removable).sum()),
        },
        off_in_tests,
        off,
        links,
        copied,
        longest,
        widest,
        history: history(repo),
    })
}

/// How long a file of code is, and which of its lines switch a check off. `None` for a file that is gone, or a link:
/// what it points at is counted where it lives.
fn read(repo: &Repo, file: &str) -> Result<Option<(usize, Vec<usize>)>, String> {
    let (Some(path), Some(off)) = (repo.path(file), switch(file)) else {
        return Ok(None);
    };
    // A count that passed over what it could not read would let through what it should not.
    let bytes = std::fs::read(path).map_err(|error| format!("{file}: {error}"))?;
    let text = String::from_utf8_lossy(&bytes);
    let marked = text
        .lines()
        .enumerate()
        .filter(|(_, line)| off(line))
        .map(|(at, _)| at + 1)
        .collect();
    Ok(Some((text.lines().count(), marked)))
}

fn links(repo: &Repo) -> Vec<Link> {
    let project = Project::read(repo);
    let maps = layers::maps(repo, &project.packages, &project.uses());
    let mut links: Vec<Link> = maps
        .iter()
        .flat_map(|map| {
            let backwards = map.edges.iter().filter(|edge| edge.backwards);
            backwards.map(|edge| Link {
                files: edge.files,
                level: map.level.clone(),
                from: map.short(edge.from).to_string(),
                to: map.short(edge.to).to_string(),
                example: edge.example.clone(),
            })
        })
        .collect();
    links.sort_by_key(|link| Reverse(link.files));
    links
}

fn shown_folder(folder: &str) -> &str {
    if folder.is_empty() { "." } else { folder }
}

/// The folder a file is in, two levels deep at most: near enough to a module in most layouts.
fn part_of(path: &str) -> &str {
    let folder = folder_of(path);
    let end = folder.match_indices('/').nth(1).map(|(at, _)| at);
    shown_folder(&folder[..end.unwrap_or(folder.len())])
}

/// Which folders each commit touched, over the whole history. `None` before the first commit and in a shallow or
/// partial clone, where the history is not all there.
fn history(repo: &Repo) -> Option<History> {
    let shallow = git(&repo.root, &["rev-parse", "--is-shallow-repository"], None).ok()?;
    if shallow.trim() != "false" {
        return None;
    }
    let log = [
        "log",
        "--no-merges",
        "--no-renames",
        // Checking a signature starts a program that the repository's settings can name.
        "--no-show-signature",
        "--name-only",
        "-z",
        "--format=%x01",
    ];
    let log = git(&repo.root, &log, None).ok()?;
    // A file that is here today counts as the walk has it. One that is gone is judged by its path.
    let gone = |path: &str| {
        repo.listed
            .binary_search_by(|listed| listed.as_str().cmp(path))
            .is_err()
    };
    let counted = |path: &&str| {
        switch(path).is_some()
            && !is_test(path)
            && (repo.known.contains(*path) || gone(path) && !left_out(path, &repo.settings.skip))
    };
    let (mut commits, mut touched) = (0_usize, 0_usize);
    let mut pairs: BTreeMap<[&str; 2], usize> = BTreeMap::new();
    for commit in log.split("\x01\0") {
        let parts: BTreeSet<&str> = commit
            .trim_start_matches('\n')
            .split('\0')
            .filter(counted)
            .map(part_of)
            .collect();
        if parts.is_empty() {
            continue;
        }
        commits += 1;
        touched += parts.len();
        for (at, a) in parts.iter().enumerate() {
            for b in parts.iter().skip(at + 1) {
                *pairs.entry([a, b]).or_default() += 1;
            }
        }
    }
    let mut together: Vec<(usize, [String; 2])> = pairs
        .into_iter()
        .map(|(pair, commits)| (commits, pair.map(str::to_string)))
        .collect();
    together.sort_by_key(|(commits, _)| Reverse(*commits));
    Some(History {
        parts_per_commit: touched as f64 / commits.max(1) as f64,
        together,
    })
}

/// Whether the line holds these words in turn. A space in `pattern` stands for blanks or none, and `+` for at least one.
fn says(line: &str, pattern: &str) -> bool {
    let gap = |c| c == ' ' || c == '+';
    let first = &pattern[..pattern.find(gap).unwrap_or(pattern.len())];
    line.char_indices().any(|(at, _)| {
        let Some(mut text) = line[at..].strip_prefix(first) else {
            return false;
        };
        let mut pattern = &pattern[first.len()..];
        while let Some(rest) = pattern.strip_prefix(gap) {
            let word = &rest[..rest.find(gap).unwrap_or(rest.len())];
            let trimmed = text.trim_start();
            if pattern.starts_with('+') && trimmed.len() == text.len() {
                return false;
            }
            let Some(after) = trimmed.strip_prefix(word) else {
                return false;
            };
            (text, pattern) = (after, &rest[word.len()..]);
        }
        true
    })
}

fn any(line: &str, marks: &[&str]) -> bool {
    marks.iter().any(|mark| line.contains(mark))
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// What switches a check off for a line or a file, in the languages this counts: the names of real switches, not a guess
/// at style. `None` for a file in no such language, which is not counted as code.
fn switch(path: &str) -> Option<fn(&str) -> bool> {
    let off: fn(&str) -> bool = match path.rsplit_once('.')?.1 {
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" | "vue" | "svelte" => |line| {
            let linter = |name: &str| {
                line.match_indices(name).any(|(at, _)| {
                    let rest = line[at + name.len()..].strip_prefix(['-', ':']);
                    rest.is_some_and(|rest| {
                        rest.starts_with("disable") || rest.starts_with("ignore")
                    })
                })
            };
            any(line, &["@ts-ignore", "@ts-expect-error", "@ts-nocheck"])
                || ["eslint", "oxlint", "biome", "tslint"]
                    .into_iter()
                    .any(linter)
        },
        "py" | "pyi" => |line| {
            [
                "# noqa",
                "# type: ignore",
                "# pyright: ignore",
                "# pylint: disable",
                "# mypy: ignore",
            ]
            .iter()
            .any(|pattern| says(line, pattern))
        },
        "rs" => |line| any(line, &["#[allow(", "#![allow(", "#[expect(", "#![expect("]),
        "go" => |line| says(line, "// nolint"),
        // `@SuppressWarnings` and `@Suppress`, not a longer name that starts the same way.
        "java" | "kt" | "kts" => |line| {
            line.match_indices("@Suppress").any(|(at, found)| {
                let rest = &line[at + found.len()..];
                !rest
                    .strip_prefix("Warnings")
                    .unwrap_or(rest)
                    .starts_with(is_word)
            })
        },
        "c" | "cc" | "cpp" | "h" | "hpp" => |line| {
            line.match_indices("NOLINT")
                .any(|(at, _)| !line[..at].ends_with(is_word))
                || says(line, "#pragma+GCC+diagnostic+ignored")
                || says(line, "#pragma+clang+diagnostic+ignored")
        },
        "cs" => |line| says(line, "#pragma+warning+disable") || line.contains("[SuppressMessage"),
        "rb" => |line| says(line, "# rubocop: disable"),
        "php" => |line| {
            any(
                line,
                &["@phpstan-ignore", "@psalm-suppress", "phpcs:ignore"],
            )
        },
        "swift" => |line| line.contains("swiftlint:disable"),
        "sh" | "bash" => |line| says(line, "# shellcheck+disable"),
        _ => return None,
    };
    Some(off)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_language_has_its_own_switches() {
        for (file, line, expected) in [
            ("a.ts", "// @ts-expect-error: not typed", true),
            ("a.tsx", "/* eslint-disable */", true),
            ("a.js", "// oxlint:ignore", true),
            ("a.vue", "// biome-ignore lint: x", true),
            (
                "a.ts",
                "// the eslint config, which can disable rules",
                false,
            ),
            ("a.py", "import os  #noqa", true),
            ("a.pyi", "x: int  #  type:ignore[assignment]", true),
            ("a.py", "# about noqa", false),
            ("a.py", "// @ts-ignore", false),
            ("a.rs", "#![allow(dead_code)]", true),
            ("a.rs", "#[expect(clippy::all)]", true),
            ("a.go", "x() ///nolint", true),
            ("a.go", "// no lint here", false),
            ("a.java", "@SuppressWarnings(\"unchecked\")", true),
            ("a.kt", "@file:Suppress(\"x\") @Suppress", true),
            ("a.kt", "@SuppressLint(\"x\")", false),
            ("a.c", "int x; // NOLINTNEXTLINE", true),
            ("a.h", "#pragma  GCC diagnostic ignored \"-Wx\"", true),
            ("a.cpp", "#define MY_NOLINT", false),
            ("a.c", "#pragmaGCC diagnostic ignored", false),
            ("a.cs", "#pragma warning disable CS1591", true),
            ("a.cs", "[SuppressMessage(\"x\", \"y\")]", true),
            ("a.rb", "# rubocop:disable Style/X", true),
            ("a.php", "/** @phpstan-ignore-line */", true),
            ("a.swift", "// swiftlint:disable force_cast", true),
            ("a.sh", "# shellcheck  disable=SC2086", true),
            ("a.bash", "#shellcheckdisable=SC2086", false),
        ] {
            assert_eq!(switch(file).unwrap()(line), expected, "{file}: {line}");
        }
        assert!(switch("README.md").is_none() && switch("a.b/c").is_none());
    }

    #[test]
    fn a_part_is_two_folders_deep_at_most() {
        assert_eq!(part_of("a.rs"), ".");
        assert_eq!(part_of("src/a.rs"), "src");
        assert_eq!(part_of("app/src/deep/er/a.rs"), "app/src");
    }
}
