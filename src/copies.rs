//! Functions written more than once.
//!
//! jscpd compares every function's syntax tree with every other's, in 15 languages. This module runs it, turns its pairs
//! into families, and says how alike and how far apart the members are.

use crate::apart;
use crate::body;
use crate::family::{families, spread};
use crate::files::{Repo, is_built, is_generated, is_test, upwards, vendored_folders};
use crate::json::quote;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::process::Command;

/// The languages whose functions jscpd compares. Without this it also searches data files for copied text.
const LANGUAGES: &str = "javascript,jsx,typescript,tsx,vue,svelte,astro,python,java,kotlin,scala,csharp,go,rust,c,cpp,\
c-header,cpp-header,php,ruby,swift,clojure";

/// Pinned because the scoring changed after 5.4.0, and because npx runs what it downloads.
pub const JSCPD: &str = "jscpd@5.4.4";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The same text, leaving indentation aside.
    Identical,
    /// The same structure with other names or literals.
    SameShape,
    /// Changed in places. One copy may have a fix that the others lack.
    Edited,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Identical => "identical",
            Self::SameShape => "same shape",
            Self::Edited => "edited",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Function {
    pub file: String,
    pub line: usize,
    pub end_line: usize,
}

impl Function {
    pub fn lines(&self) -> usize {
        self.end_line + 1 - self.line
    }
}

#[derive(Debug)]
pub struct Copies {
    pub name: String,
    pub kind: Kind,
    /// Why this family is often fine as it is.
    pub apart: Option<&'static str>,
    pub least: f64,
    /// Lines that would go if every copy but the longest became a call.
    pub removable: usize,
    pub spread: usize,
    pub places: Vec<Function>,
}

impl Copies {
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.places.iter().map(|place| place.file.as_str())
    }
}

/// Two files that hold several of the same functions: often one file that was copied whole.
#[derive(Debug)]
pub struct Shared {
    pub files: [String; 2],
    pub functions: usize,
    /// Lines in both, counting the shorter copy of each function.
    pub lines: usize,
}

/// Pairs of files with two or more families in common, most lines first. What is often fine does not count.
pub fn shared(found: &[Copies]) -> Vec<Shared> {
    let mut pairs: BTreeMap<[&str; 2], (usize, usize)> = BTreeMap::new();
    for group in found.iter().filter(|group| group.apart.is_none()) {
        let mut longest: BTreeMap<&str, usize> = BTreeMap::new();
        for place in &group.places {
            let lines = longest.entry(&place.file).or_default();
            *lines = place.lines().max(*lines);
        }
        for (a, left) in &longest {
            for (b, right) in longest.range(*a..).skip(1) {
                let pair = pairs.entry([a, b]).or_default();
                pair.0 += 1;
                pair.1 += left.min(right);
            }
        }
    }
    let mut shared: Vec<Shared> = pairs
        .into_iter()
        .filter(|(_, (functions, _))| *functions > 1)
        .map(|(files, (functions, lines))| Shared {
            files: files.map(str::to_string),
            functions,
            lines,
        })
        .collect();
    shared.sort_by_key(|pair| std::cmp::Reverse((pair.lines, pair.functions)));
    shared
}

/// Run jscpd and group what it finds. `program` is a jscpd already on this machine; without it npx fetches the pinned one.
pub fn find(repo: &Repo, program: Option<&str>, alike: f64) -> Result<Vec<Copies>, String> {
    let folder = Scratch::new()?;
    let mut command = match program {
        // A path is meant from where the user stands, and jscpd starts in another folder.
        Some(program) if program.contains(['/', '\\']) => {
            Command::new(std::path::absolute(program).map_err(|error| error.to_string())?)
        }
        Some(program) => Command::new(program),
        None => {
            let mut npx = Command::new("npx");
            npx.args(["--yes", JSCPD]);
            npx
        }
    };
    // Given a folder, jscpd passes over what a `.gitignore` or `.ignore` in it names, though Git may track it. So it gets
    // the files one by one, in a settings file of ours, which also keeps the project's own `.jscpd.json` out.
    let files: Vec<String> = repo
        .files
        .iter()
        .filter_map(|file| Some(quote(repo.path(file)?.to_str()?)))
        .collect();
    let config = folder.0.join("config.json");
    std::fs::write(&config, format!("{{\"path\":[{}]}}", files.join(",")))
        .map_err(|error| error.to_string())?;
    // npx prefers a jscpd it finds in the folder it starts in or above, and follows the `.npmrc` there. Both could be the
    // repository's own, so it starts in a folder of ours, and a manifest there stops it from looking further up.
    std::fs::write(folder.0.join("package.json"), "{}").map_err(|error| error.to_string())?;
    let out = command
        .current_dir(&folder.0)
        .args(["--kind", "ast", "--reporters", "edn,silent"])
        .arg(format!("--similarity={alike}"))
        .args(["--format", LANGUAGES])
        // By default it leaves out files over 1 MB without saying so.
        .args(["--max-size", "1gb"])
        .arg("--config")
        .arg(&config)
        .arg("--output")
        .arg(&folder.0)
        .output()
        .map_err(|error| {
            format!("could not run jscpd ({error}). Install Node, or pass --jscpd PATH to a jscpd you have")
        })?;
    let report = std::fs::read_to_string(folder.0.join("jscpd-report.edn")).map_err(|_| {
        format!(
            "jscpd wrote no report: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )
    })?;
    Ok(group(repo, &parse_pairs(&report, &repo.root)?))
}

/// A folder of our own that goes when we do.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new() -> Result<Self, String> {
        let folder = std::env::temp_dir().join(format!("untangle-{}", std::process::id()));
        std::fs::create_dir(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
        Ok(Self(folder))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Pair = (Function, Function, f64);

/// jscpd's EDN report: `{:score 0.9 :language "rust" :left {:file "a.rs", :start-line 1, :end-line 9} :right {…}`.
fn parse_pairs(report: &str, root: &Path) -> Result<Vec<Pair>, String> {
    fn after<'a>(text: &'a str, key: &str) -> Option<&'a str> {
        text.split_once(key).map(|(_, rest)| rest.trim_start())
    }
    fn number(text: &str) -> &str {
        &text[..text
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(text.len())]
    }
    let function = |text: &str| -> Option<Function> {
        let mut quoted = after(text, ":file")?.strip_prefix('"')?.chars();
        let mut file = String::new();
        loop {
            file.push(match quoted.next()? {
                '"' => break,
                '\\' => match quoted.next()? {
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    other => other,
                },
                other => other,
            });
        }
        Some(Function {
            file: Path::new(&file)
                .strip_prefix(root)
                .map_or(file.trim_start_matches("./"), |inside| {
                    inside.to_str().unwrap_or("")
                })
                .to_string(),
            line: number(after(text, ":start-line")?).parse().ok()?,
            end_line: number(after(text, ":end-line")?).parse().ok()?,
        })
    };
    report
        .split("{:score")
        .skip(1)
        .map(|entry| {
            let score = number(entry.trim_start()).parse().ok()?;
            Some((
                function(after(entry, ":left")?)?,
                function(after(entry, ":right")?)?,
                score,
            ))
        })
        .collect::<Option<Vec<Pair>>>()
        .ok_or_else(|| format!("could not read jscpd's report. This version expects {JSCPD}"))
}

fn group(repo: &Repo, pairs: &[Pair]) -> Vec<Copies> {
    let vendored = vendored_folders(repo);
    let kept = |function: &Function| {
        repo.known.contains(&function.file)
            && !is_test(&function.file)
            && !upwards(&function.file).any(|folder| vendored.contains(folder))
    };
    let mut pairs: Vec<&Pair> = pairs
        .iter()
        .filter(|(a, b, _)| kept(a) && kept(b))
        .collect();
    let mut texts: HashMap<&str, String> = HashMap::new();
    for function in pairs.iter().flat_map(|(a, b, _)| [a, b]) {
        texts
            .entry(&function.file)
            .or_insert_with(|| repo.text(&function.file).unwrap_or_default());
    }
    let generated: HashSet<&str> = texts
        .iter()
        .filter(|(file, text)| is_generated(file, text) || is_built(text))
        .map(|(file, _)| *file)
        .collect();
    pairs.retain(|(a, b, _)| {
        !generated.contains(a.file.as_str()) && !generated.contains(b.file.as_str())
    });
    let lines = |function: &Function| -> Vec<&str> {
        texts[function.file.as_str()]
            .lines()
            .skip(function.line - 1)
            .take(function.lines())
            .map(str::trim)
            .collect()
    };
    let code: HashMap<&Function, Vec<String>> = pairs
        .iter()
        .flat_map(|(a, b, _)| [a, b])
        .map(|function| {
            let lines = lines(function);
            (function, body::code(&function.file, &lines))
        })
        .collect();
    // They would also tie families together that have nothing to do with each other.
    let empty: HashSet<&Function> = code
        .iter()
        .filter(|(_, code)| body::does_nothing(code))
        .map(|(function, _)| *function)
        .collect();
    pairs.retain(|(a, b, _)| !empty.contains(a) && !empty.contains(b));
    let functions: Vec<&Function> = pairs
        .iter()
        .flat_map(|(a, b, _)| [a, b])
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let number: HashMap<&Function, usize> = functions
        .iter()
        .enumerate()
        .map(|(at, f)| (*f, at))
        .collect();
    let mut found: Vec<Copies> = families(
        pairs
            .iter()
            .map(|(a, b, score)| (number[a], number[b], *score))
            .collect(),
    )
    .into_iter()
    .map(|family| {
        let places: Vec<Function> = family
            .members
            .iter()
            .map(|&at| functions[at].clone())
            .collect();
        let bodies: Vec<Vec<&str>> = places.iter().map(&lines).collect();
        let kind = if bodies.windows(2).all(|pair| pair[0] == pair[1]) {
            Kind::Identical
        } else if family.least >= 1.0 {
            Kind::SameShape
        } else {
            Kind::Edited
        };
        let total: usize = places.iter().map(Function::lines).sum();
        let longest = places.iter().map(Function::lines).max().unwrap_or(0);
        let files: Vec<&str> = places.iter().map(|place| place.file.as_str()).collect();
        let names: Vec<Option<String>> = places
            .iter()
            .zip(&bodies)
            .map(|(place, body)| {
                let lines: Vec<&str> = texts[place.file.as_str()]
                    .lines()
                    .take(place.line)
                    .collect();
                wrapped_name(&lines).or_else(|| name(body))
            })
            .collect();
        Copies {
            apart: apart::by_place(&files, &repo.known)
                .or_else(|| apart::by_example(&files))
                .or_else(|| {
                    // The same text is a copy, however short it is.
                    if kind == Kind::Identical {
                        return None;
                    }
                    let code: Vec<Vec<String>> =
                        places.iter().map(|place| code[place].clone()).collect();
                    let in_trait = |at: usize| {
                        files[at].ends_with(".rs")
                            && apart::in_trait_impl(&texts[files[at]], places[at].line)
                    };
                    apart::by_content(&code)
                        .or_else(|| apart::by_name(&names, total))
                        .or_else(|| apart::by_role(&files, &names, in_trait))
                        .or_else(|| apart::by_query(&files, &code))
                }),
            name: family_name(
                names
                    .into_iter()
                    .map(|name| name.unwrap_or_else(|| "(unnamed)".to_string())),
            ),
            kind,
            least: family.least,
            removable: total - longest,
            spread: spread(&files),
            places,
        }
    })
    .collect();
    found.sort_by(|a, b| {
        // What is worth reading, then what is often fine as it is.
        (a.apart.is_some().cmp(&b.apart.is_some()))
            .then_with(|| b.removable.cmp(&a.removable))
            .then_with(|| a.places.cmp(&b.places))
    });
    found
}

/// The names the copies go by, most common first. Two are shown, since copies are often renamed.
fn family_name(names: impl Iterator<Item = String>) -> String {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for name in names {
        match counts.iter_mut().find(|(known, _)| *known == name) {
            Some((_, count)) => *count += 1,
            None => counts.push((name, 1)),
        }
    }
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let shown: Vec<&str> = counts
        .iter()
        .take(2)
        .map(|(name, _)| name.as_str())
        .collect();
    match counts.len() - shown.len() {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

/// The name a function passed to another is stored under, as in `const Card = forwardRef<Props>(\n  (props, ref) => …`.
/// `lines` ends with the function's first line.
fn wrapped_name(lines: &[&str]) -> Option<String> {
    let (first, above) = lines.split_last()?;
    let indent = |line: &str| line.len() - line.trim_start().len();
    if !first.trim_start().starts_with(['(', '>']) {
        return None;
    }
    // Lines further in are arguments and types. The statement starts no further in than the function does.
    for line in above
        .iter()
        .rev()
        .filter(|line| indent(line) <= indent(first))
    {
        let start = line
            .trim_start()
            .trim_start_matches("export ")
            .trim_start_matches("default ");
        if let Some(rest) = start
            .strip_prefix("const ")
            .or_else(|| start.strip_prefix("let "))
        {
            let end = rest
                .find(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '$'))
                .unwrap_or(rest.len());
            return (end > 0).then(|| rest[..end].to_string());
        }
        // A blank line, or the end of the statement before.
        if start.is_empty() || (indent(line) == 0 && start.starts_with(['}', ')'])) {
            return None;
        }
    }
    None
}

/// A function's name from its first lines, in any of the languages jscpd compares. `None` when it has none, as a callback.
fn name(body: &[&str]) -> Option<String> {
    const KEYWORDS: &[&str] = &[
        "function",
        "fn",
        "def",
        "func",
        "fun",
        "const",
        "let",
        "var",
        "export",
        "default",
        "async",
        "public",
        "private",
        "protected",
        "static",
        "final",
        "override",
        "pub",
        "crate",
        "unsafe",
        "extern",
        "readonly",
        "get",
        "set",
        "return",
        "await",
        "if",
        "for",
        "while",
        "switch",
        "catch",
        "new",
        "super",
        "in",
        "template",
        "decltype",
        "noexcept",
    ];
    let full = body.iter().take(20).copied().collect::<Vec<_>>().join(" ");
    let is_word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '#');
    let mut previous = "";
    let mut at = 0;
    while let Some(c) = full[at..].chars().next() {
        let rest = &full[at..];
        if is_word(c) {
            let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
            let word = &rest[..end];
            // `fn name`, `def name` and `function name` say so, whatever the word: `fn new`, `def override`.
            // Otherwise it is the word before the first `(`, `=` or `:`.
            let said = matches!(previous, "function" | "fn" | "def" | "fun");
            let declared = matches!(previous, "const" | "let" | "var");
            let mut after = rest[end..].trim_start();
            if after.starts_with('<') {
                // `parse<T>(`, but not the type in `object_ptr<T> make(`.
                after = after[brackets(after)..].trim_start();
            }
            if after.starts_with('[') && previous == "func" {
                // Go's `clone[T any](`.
                after = after[brackets(after)..].trim_start();
            }
            let called = after.starts_with(['(', '=', ':']) && !after.starts_with("::");
            // `get(key)` is a method, and `get size()` is not one called `get`.
            let method = matches!(word, "get" | "set") || previous == "func";
            let named = !KEYWORDS.contains(&word) || method && after.starts_with('(');
            if said || named && (declared || called) {
                return Some(word.to_string());
            }
            previous = word;
            at += end;
        } else if c == '{' || rest.starts_with("=>") {
            return None;
        } else if matches!(c, '(' | '[' | '<') {
            // Parameters, a receiver, types or an attribute. The name stands outside.
            at += brackets(rest);
            // `function (a): B` has no name. In Go the receiver comes first: `func (s *S) name(`.
            if previous != "func" {
                previous = "";
            }
        } else if c == '@' {
            let path = |c: char| !is_word(c) && c != '.';
            at += 1 + rest[1..].find(path).unwrap_or(rest.len() - 1);
        } else {
            at += c.len_utf8();
        }
    }
    None
}

/// The length of the bracketed part that `text` starts with, or all of it when that never closes.
fn brackets(text: &str) -> usize {
    let angles = text.starts_with('<');
    let mut depth = 0_usize;
    let mut before = ' ';
    for (at, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            '<' if angles => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            '>' if angles && !matches!(before, '-' | '=') => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return at + c.len_utf8();
        }
        before = c;
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_pairs_jscpd_writes() {
        let pairs = parse_pairs(
            "{:candidates [\n {:score 0.93\n  :language \"rust\"\n  :left {:file \"./a.rs\", :start-line 3, :end-line 9}\n  :right {:file \"/repo/b \\\"x\\\".rs\", :start-line 1, :end-line 7}\n  :left-nodes 96\n  :right-nodes 90}]}",
            Path::new("/repo"),
        )
        .unwrap();
        assert_eq!(pairs[0].2, 0.93);
        assert_eq!((pairs[0].0.file.as_str(), pairs[0].0.lines()), ("a.rs", 7));
        assert_eq!(pairs[0].1.file, "b \"x\".rs");
        assert_eq!(
            parse_pairs("{:candidates []}", Path::new("/repo")).unwrap(),
            []
        );
        assert!(parse_pairs("{:candidates [{:score 1 :one {}}]}", Path::new("/repo")).is_err());
    }

    #[test]
    fn files_that_share_functions_are_counted_once_for_each_family() {
        let place = |file: &str, end_line| Function {
            file: file.to_string(),
            line: 1,
            end_line,
        };
        let family = |apart, places| Copies {
            name: String::new(),
            kind: Kind::Edited,
            apart,
            least: 1.0,
            removable: 0,
            spread: 0,
            places,
        };
        let found = shared(&[
            family(None, vec![place("a", 10), place("a", 4), place("b", 8)]),
            family(None, vec![place("b", 5), place("a", 6), place("c", 6)]),
            family(Some("a drawing"), vec![place("a", 9), place("c", 9)]),
        ]);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].files.clone(), found[0].functions, found[0].lines),
            (["a".to_string(), "b".to_string()], 2, 13)
        );
    }

    #[test]
    fn a_family_shows_its_names_most_common_first() {
        let names = |list: &[&str]| family_name(list.iter().map(ToString::to_string));
        assert_eq!(names(&["b", "a", "a"]), "a, b");
        assert_eq!(names(&["a", "b", "c", "d"]), "a, b and 2 more");
    }

    #[test]
    fn names_a_function_by_the_constant_that_holds_it() {
        let card = [
            "const Other = 1",
            "}",
            "const Card = forwardRef<",
            "  HTMLDivElement,",
            "  Props & {",
            "    inset?: boolean;",
            "  }",
            ">(({ inset }, ref) => (",
        ];
        assert_eq!(wrapped_name(&card), Some("Card".to_string()));
        assert_eq!(
            wrapped_name(&["const list = [];", "", "  (item) => item.id"]),
            None
        );
        assert_eq!(wrapped_name(&["function plain() {"]), None);
    }

    #[test]
    fn names_functions_in_several_languages() {
        for (line, expected) in [
            (
                "pub(crate) fn realpath_lexical(path: &Path) -> PathBuf {",
                "realpath_lexical",
            ),
            ("export async function parse<T>(input: unknown) {", "parse"),
            ("const smooth = (a, b) => {", "smooth"),
            ("private async loadReference(", "loadReference"),
            ("async def fetch_all(session):", "fetch_all"),
            ("func (s *Server) Close() error {", "Close"),
            ("static int read_all(FILE *f) {", "read_all"),
            ("object_ptr<W> S::make(int a) {", "make"),
            ("static std::map<int, std::vector<T>> read(File &f)", "read"),
            (
                "template <typename T, int N = 2> auto T::size() -> int {",
                "size",
            ),
            ("std::string join(", "join"),
            ("pub(super) const fn new() -> Self {", "new"),
            ("fn default() -> Self {", "default"),
            ("def override(self, *, a: B = c):", "override"),
            ("async def get(self, uri: str) -> bytes:", "get"),
            ("public func get(name: String) throws -> VM {", "get"),
            ("get size() {", "size"),
            ("func clonePtr[T any](value *T) *T {", "clonePtr"),
            ("func (s *Store[T]) set(a T) error {", "set"),
            ("def total", "total"),
            ("public Map<String, List<A>> byName(Key key) {", "byName"),
            ("private async Task<Result<A>> Load<B>(B b) {", "Load"),
            ("@app.post(\"/a\", b=c(1)) async def save(a):", "save"),
        ] {
            assert_eq!(name(&[line]).as_deref(), Some(expected), "{line}");
        }
        for line in [
            "(event) => {",
            "(event: Event) => { const a = go() }",
            "async ({ a, b = 1 }) => {",
            "<T,>(a: T) => a",
            "function (a): B {",
            "func(a int) error {",
            "if (a) {",
            "f<",
        ] {
            assert_eq!(name(&[line]), None, "{line}");
        }
    }
}
