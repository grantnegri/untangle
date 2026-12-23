//! Every function and component at the top of a file, as it is written: name, signature, place and doc comment, and
//! whether other files can use it. One that they cannot is often why the same thing was written again.
//!
//! Nothing here is compared or judged. Two functions that do the same job with different code look different to every
//! rule in this tool, so finding them is left to a reader, and this is the list to read.

use crate::files::{Lines, Repo, folder_of, is_generated, is_product, parallel};
use crate::imports::{raw_string, script_parts, skip_quoted, stem_of};
use crate::parts::clause;
use crate::script;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub component: bool,
    /// Other files can use it.
    pub exported: bool,
    /// From the name to where the body starts, on one line.
    pub signature: String,
    pub file: String,
    pub line: usize,
    pub end_line: usize,
    pub doc: Option<String>,
}

#[derive(Debug, Default)]
pub struct Inventory {
    /// Files read, with or without a function in them.
    pub files: usize,
    /// By file and line.
    pub entries: Vec<Entry>,
}

/// What a language's reader finds. `at` is where the statement starts, and `end` is behind its last character.
#[derive(Debug, PartialEq, Eq)]
struct Found {
    name: String,
    component: bool,
    exported: bool,
    signature: String,
    at: usize,
    end: usize,
    doc: Option<String>,
}

pub fn read(repo: &Repo) -> Inventory {
    let files: Vec<&str> = repo
        .files
        .iter()
        .map(String::as_str)
        .filter(|file| {
            is_product(file)
                && ![".d.ts", ".d.mts", ".d.cts"]
                    .iter()
                    .any(|end| file.ends_with(end))
        })
        .collect();
    let read = parallel(&files, |file| {
        let text = repo.text(file).filter(|text| !is_generated(file, text))?;
        let mut found = if file.ends_with(".rs") {
            rust(&text)
        } else if file.ends_with(".py") {
            python(&text)
        } else {
            scripts(file, &text)
        };
        found.sort_by_key(|found| found.at);
        let lines = Lines::new(&text);
        let entries = found.into_iter().map(|found| Entry {
            name: found.name,
            component: found.component,
            exported: found.exported,
            signature: found.signature,
            file: (*file).to_string(),
            line: lines.at(found.at),
            end_line: lines.at(found.end.max(found.at + 1) - 1),
            doc: found.doc,
        });
        Some(entries.collect::<Vec<_>>())
    });
    let read: Vec<Vec<Entry>> = read.into_iter().flatten().collect();
    Inventory {
        files: read.len(),
        entries: read.into_iter().flatten().collect(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Script,
    Rust,
    Python,
}

/// Text on one line, without its comments. A `//` or `#` inside a string stays, and so does the string.
fn one_line(text: &str, lang: Lang) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let comment = if lang == Lang::Python {
            rest.starts_with('#')
        } else {
            rest.starts_with("//") || rest.starts_with("/*")
        };
        let next = past(text, at, lang);
        if comment {
            kept.push(' ');
        } else {
            kept.push_str(&text[at..next]);
        }
        at = next;
    }
    let mut line = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    for (wide, narrow) in [
        ("( ", "("),
        (" )", ")"),
        (",)", ")"),
        ("[ ", "["),
        (" ]", "]"),
        (",]", "]"),
    ] {
        line = line.replace(wide, narrow);
    }
    line.trim().to_string()
}

/// Past one character, or past a whole string or comment that starts here.
pub fn past(text: &str, at: usize, lang: Lang) -> usize {
    let rest = &text[at..];
    let first = rest.chars().next().map_or(1, char::len_utf8);
    if lang == Lang::Python {
        if rest.starts_with('#') {
            return at + rest.find('\n').unwrap_or(rest.len());
        }
        for mark in ["\"\"\"", "'''", "\"", "'"] {
            if let Some(inside) = rest.strip_prefix(mark) {
                return at + mark.len() + python_string_end(inside, mark);
            }
        }
        return at + first;
    }
    match rest.as_bytes()[0] {
        // In Rust, a single quote starts a character or a lifetime.
        quote @ (b'`' | b'\'') if lang == Lang::Script => {
            let bytes = rest.as_bytes();
            let mut end = 1;
            while end < bytes.len() && bytes[end] != quote && (quote == b'`' || bytes[end] != b'\n')
            {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            (at + end + 1).min(text.len())
        }
        _ if lang == Lang::Rust => rust_quoted(text, at).unwrap_or(at + first),
        _ => skip_quoted(text, at).unwrap_or(at + first),
    }
}

/// Past the comment, string or character that starts at `at` in Rust, `r"…"`, `br#"…"#` and `cr"…"` included.
fn rust_quoted(text: &str, at: usize) -> Option<usize> {
    let inside_a_word = text[..at].chars().next_back().is_some_and(is_name);
    let mark = ["br", "cr", "r"]
        .into_iter()
        .find(|mark| !inside_a_word && text[at..].starts_with(mark));
    mark.and_then(|mark| raw_string(text, at + mark.len()))
        .or_else(|| skip_quoted(text, at))
}

/// How far a Python string runs, its closing mark included.
fn python_string_end(inside: &str, mark: &str) -> usize {
    let bytes = inside.as_bytes();
    let mut end = 0;
    while end < bytes.len() {
        if inside.is_char_boundary(end) && inside[end..].starts_with(mark) {
            return end + mark.len();
        }
        if mark.len() == 1 && bytes[end] == b'\n' {
            return end;
        }
        end += if bytes[end] == b'\\' { 2 } else { 1 };
    }
    inside.len()
}

pub fn blank(text: &str, mut at: usize) -> usize {
    loop {
        at += text[at..].len() - text[at..].trim_start().len();
        if text[at..].starts_with("//") || text[at..].starts_with("/*") {
            at = past(text, at, Lang::Script);
        } else {
            return at;
        }
    }
}

pub fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

/// The word at `at`, and where it ends.
pub fn word(text: &str, at: usize) -> (&str, usize) {
    let end = text[at..]
        .find(|c| !is_name(c))
        .map_or(text.len(), |end| at + end);
    (&text[at..end], end)
}

/// Past `word` and the blanks after it, when that is the word here.
fn after(text: &str, at: usize, wanted: &str) -> Option<usize> {
    let (found, end) = word(text, at);
    (found == wanted).then(|| blank(text, end))
}

/// Past the bracket that closes the one at `at`. `<` counts as one when `at` is on it.
pub fn closed(text: &str, at: usize, lang: Lang) -> Option<usize> {
    let angles = text[at..].starts_with('<');
    let mut depth = 0_usize;
    let mut here = at;
    while here < text.len() {
        let byte = text.as_bytes()[here];
        let arrow = byte == b'>' && here > 0 && matches!(text.as_bytes()[here - 1], b'=' | b'-');
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b'<' if angles => depth += 1,
            b')' | b']' | b'}' => depth = depth.checked_sub(1)?,
            b'>' if angles && !arrow => depth = depth.checked_sub(1)?,
            _ => {}
        }
        here = if matches!(byte, b'(' | b'[' | b'{' | b')' | b']' | b'}') {
            here + 1
        } else {
            past(text, here, lang)
        };
        if depth == 0 {
            return Some(here);
        }
    }
    None
}

/// Where a type that starts at `at` ends: at `=>`, at the `{` of a body, at a `=`, or at the end of the statement.
pub fn type_end(text: &str, at: usize) -> usize {
    let mut here = at;
    // Whether a type is still to come, so `{` opens one and is not the body.
    let mut open = true;
    while here < text.len() {
        let next = blank(text, here);
        let new_line = text[here..next].contains('\n');
        if new_line && !open && !text[next..].starts_with(['|', '&', '{', '=', '.', '?', ':', '['])
        {
            let (follows, _) = word(text, next);
            if !matches!(follows, "extends" | "is") {
                return here;
            }
        }
        here = next;
        let rest = &text[here..];
        let Some(first) = rest.chars().next() else {
            break;
        };
        match first {
            '=' if rest.starts_with("=>") => {
                // `(a: A) => B` as a type goes on; the arrow of the function itself ends it.
                return here;
            }
            '=' | ';' | ',' | ')' | '}' => return here,
            '{' if !open => return here,
            '(' => {
                let Some(end) = closed(text, here, Lang::Script) else {
                    return here;
                };
                let arrow = blank(text, end);
                if open && text[arrow..].starts_with("=>") {
                    here = arrow + 2;
                } else {
                    here = end;
                    open = false;
                }
            }
            '{' | '[' | '<' => {
                let Some(end) = closed(text, here, Lang::Script) else {
                    return here;
                };
                here = end;
                open = false;
            }
            '|' | '&' | '?' | ':' | '.' => {
                here += 1;
                open = true;
            }
            c if is_name(c) => {
                let (name, end) = word(text, here);
                here = end;
                open = matches!(
                    name,
                    "extends"
                        | "is"
                        | "keyof"
                        | "typeof"
                        | "readonly"
                        | "infer"
                        | "asserts"
                        | "unique"
                        | "new"
                );
            }
            _ => {
                here = past(text, here, Lang::Script);
                open = false;
            }
        }
    }
    text.len()
}

/// Past `<T>(…): R`, for a function whose type arguments or parameters start at `at`.
fn head_end(text: &str, at: usize) -> Option<usize> {
    let mut at = at;
    if text[at..].starts_with('<') {
        at = blank(text, closed(text, at, Lang::Script)?);
    }
    if !text[at..].starts_with('(') {
        return None;
    }
    let end = closed(text, at, Lang::Script)?;
    let next = blank(text, end);
    if text[next..].starts_with(':') {
        return Some(type_end(text, next + 1));
    }
    Some(end)
}

/// The end of an arrow function's head, before its `=>`, or of a `function` expression's. `None` when it is neither.
fn function_value(text: &str, at: usize) -> Option<usize> {
    let mut at = at;
    if let Some(next) = after(text, at, "async") {
        // `async => 1` takes a parameter called `async`.
        if !text[next..].starts_with("=>") {
            at = next;
        }
    }
    if let Some(next) = after(text, at, "function") {
        let next = if text[next..].starts_with('*') {
            blank(text, next + 1)
        } else {
            next
        };
        return head_end(text, blank(text, word(text, next).1));
    }
    let (name, end) = word(text, at);
    let end = if name.is_empty() {
        head_end(text, at)?
    } else {
        end
    };
    text[blank(text, end)..].starts_with("=>").then_some(end)
}

/// Calls that take a function or component and give one back.
const WRAPPERS: &[&str] = &[
    "memo",
    "forwardRef",
    "lazy",
    "observer",
    "cache",
    "memoize",
    "memoizeOne",
    "once",
    "debounce",
    "throttle",
    "createSelector",
    "createServerFn",
    "defineComponent",
    "styled",
    "cva",
    "tv",
];

/// The end of `value`'s head when it is a function or something a wrapper makes one of, and whether it draws for sure.
fn value(text: &str, name: &str, at: usize) -> Option<(usize, bool)> {
    if let Some(end) = function_value(text, at) {
        return Some((end, false));
    }
    // `memo(…)`, `React.memo<Props>(…)`, `styled.div`, `styled(Button)`.
    let (first, mut end) = word(text, at);
    let mut last = first;
    while text[end..].starts_with('.') {
        (last, end) = word(text, end + 1);
        if last.is_empty() {
            return None;
        }
    }
    if first == "styled" {
        let end = if text[end..].starts_with('(') {
            closed(text, end, Lang::Script)?
        } else {
            end
        };
        return Some((end, true));
    }
    let mut open = blank(text, end);
    if text[open..].starts_with('<') {
        open = blank(text, closed(text, open, Lang::Script)?);
    }
    if first.is_empty() || !text[open..].starts_with('(') {
        return None;
    }
    let argument = blank(text, open + 1);
    let inner = function_value(text, argument);
    let capital = name.starts_with(char::is_uppercase);
    let hook = name
        .strip_prefix("use")
        .is_some_and(|rest| rest.starts_with(char::is_uppercase));
    let makes = WRAPPERS.contains(&last) || last.starts_with("with") && last.len() > 4;
    // `const useCart = create((set) => …)`. A call on something, as in `Items.map(…)`, gives back a value.
    let named = first == last && inner.is_some() && (capital || hook);
    if !makes && !named {
        return None;
    }
    let draws = capital
        && matches!(
            last,
            "memo" | "forwardRef" | "lazy" | "observer" | "defineComponent"
        );
    Some((inner.or_else(|| closed(text, open, Lang::Script))?, draws))
}

/// The comment that ends right above `at`, without its marks. Notes to a tool say nothing about the code.
fn comment_above(text: &str, at: usize) -> Option<String> {
    let above = text[..at].trim_end_matches([' ', '\t']);
    let above = above
        .strip_suffix('\n')
        .unwrap_or(above)
        .trim_end_matches([' ', '\t', '\r']);
    let clean = |lines: Vec<&str>| {
        let text = lines.join("\n").trim().to_string();
        (!text.is_empty()).then_some(text)
    };
    if let Some(inside) = above.strip_suffix("*/") {
        let inside = &inside[inside.rfind("/*")? + 2..];
        let lines = inside
            .trim_start_matches(['*', '!'])
            .trim_end_matches('*')
            .lines();
        return clean(
            lines
                .map(|line| line.trim().trim_start_matches('*').trim())
                .collect(),
        );
    }
    let mut lines: Vec<&str> = above
        .rsplit('\n')
        .map_while(|line| line.trim().strip_prefix("//"))
        .map(|line| line.trim_start_matches(['/', '!']).trim())
        .collect();
    lines.reverse();
    lines.retain(|line| {
        ![
            "eslint",
            "@ts-",
            "prettier",
            "biome",
            "istanbul",
            "oxlint",
            "#region",
            "#endregion",
        ]
        .iter()
        .any(|tool| line.starts_with(tool))
            && (line.is_empty() || line.chars().any(char::is_alphanumeric))
    });
    clean(lines)
}

/// One top-level statement of a script that declares a name.
struct Declared {
    name: String,
    /// Head of the function, or `None` for any other value.
    signature: Option<String>,
    draws: bool,
    at: usize,
    /// Where the signature ends.
    head: usize,
    /// It ends with the `}` of its body, whatever comes after.
    braced: bool,
    /// Behind the last version of it, when it has several signatures.
    end: usize,
}

/// `function f(…)`, `class C`, or `const f = …`, with `at` on the first word.
fn declaration(text: &str, start: usize, at: usize) -> Option<Declared> {
    let at = after(text, at, "declare").unwrap_or(at);
    let function = after(text, at, "async").and_then(|next| after(text, next, "function"));
    if let Some(next) = function.or_else(|| after(text, at, "function")) {
        let next = if text[next..].starts_with('*') {
            blank(text, next + 1)
        } else {
            next
        };
        let (name, end) = word(text, next);
        let end = head_end(text, blank(text, end))?;
        let signature = one_line(&text[next..end], Lang::Script);
        let signature = if function.is_some() {
            format!("async {signature}")
        } else {
            signature
        };
        return Some(Declared {
            name: name.to_string(),
            signature: Some(signature),
            draws: false,
            at: start,
            head: end,
            braced: true,
            end,
        });
    }
    let class = after(text, at, "abstract").unwrap_or(at);
    if let Some(next) = after(text, class, "class") {
        let (name, end) = word(text, next);
        let head = &text[end..end + text[end..].find('{')?];
        let draws = head
            .split(|c: char| !is_name(c))
            .any(|part| matches!(part, "Component" | "PureComponent"));
        let signature = draws.then(|| one_line(&text[next..end + head.len()], Lang::Script));
        return Some(Declared {
            name: name.to_string(),
            signature,
            draws,
            at: start,
            head: end + head.len(),
            braced: true,
            end,
        });
    }
    let next = ["const", "let", "var"]
        .iter()
        .find_map(|kind| after(text, at, kind))?;
    let (name, end) = word(text, next);
    if name.is_empty() {
        return None; // `const { a, b } = …`
    }
    let mut equals = blank(text, end);
    if text[equals..].starts_with(':') {
        // `const f: (a: A) => B = …`
        equals += 1;
        loop {
            equals = type_end(text, equals);
            if !text[equals..].starts_with("=>") {
                break;
            }
            equals += 2;
        }
    }
    let assigned = text[equals..]
        .strip_prefix('=')
        .is_some_and(|rest| !rest.starts_with(['=', '>']));
    let found = assigned
        .then(|| value(text, name, blank(text, equals + 1)))
        .flatten();
    let annotated = one_line(&text[blank(text, end)..equals], Lang::Script);
    let signature = found.map(|(end, _)| {
        let head = one_line(&text[blank(text, equals + 1)..end], Lang::Script);
        if annotated.is_empty() && head.starts_with(['(', '<']) {
            format!("{name}{head}")
        } else if annotated.is_empty() && head.starts_with("async (") {
            format!("async {name}{}", &head[6..])
        } else {
            format!("{name}{annotated} = {head}")
        }
    });
    let typed = [
        ": FC",
        ": React.FC",
        ": FunctionComponent",
        ": React.FunctionComponent",
    ]
    .iter()
    .any(|start| annotated.starts_with(start));
    Some(Declared {
        name: name.to_string(),
        signature,
        draws: typed || found.is_some_and(|(_, draws)| draws),
        at: start,
        head: found.map_or(equals, |(end, _)| end),
        braced: false,
        end: equals,
    })
}

/// `const Popover = PopoverPrimitive.Root`: a component of the project that is another one under a name of its own.
fn alias(text: &str, imports: &[script::Import], found: &mut Declared) {
    let capital = |name: &str| name.starts_with(char::is_uppercase);
    let Some(rest) = text[found.head..].strip_prefix('=') else {
        return;
    };
    let start = blank(text, text.len() - rest.len());
    let (first, end) = word(text, start);
    if !text[end..].starts_with('.') {
        return;
    }
    let (last, end) = word(text, end + 1);
    let over = text[end..].trim_start_matches([' ', '\t', '\r']);
    if capital(&found.name)
        && capital(first)
        && capital(last)
        && (over.is_empty() || over.starts_with([';', '\n']))
        && imports.iter().any(|import| {
            let names = clause(text, import.at);
            names.iter().any(|(_, local)| local == first)
        })
    {
        found.signature = Some(format!("{} = {first}.{last}", found.name));
        found.draws = true;
    }
}

/// `{ a, b as c }` or `{ a, b: c }` from `at`: the name inside this file, and the name others use.
pub fn names_in_braces(text: &str, at: usize) -> Vec<(String, String)> {
    let Some(end) = text[at..]
        .starts_with('{')
        .then(|| closed(text, at, Lang::Script))
        .flatten()
    else {
        return Vec::new();
    };
    let inside = one_line(&text[at + 1..end - 1], Lang::Script);
    let pair = |item: &str| {
        let item = item.trim();
        let (inner, outer) = if let Some((inner, outer)) = item.split_once(" as ") {
            (inner, outer)
        } else if let Some((outer, inner)) = item.split_once(':') {
            (inner, outer)
        } else {
            (item, item)
        };
        let (inner, outer) = (inner.trim(), outer.trim());
        let plain = |name: &str| !name.is_empty() && name.chars().all(is_name);
        (plain(inner) && plain(outer)).then(|| (inner.to_string(), outer.to_string()))
    };
    inside.split(',').filter_map(pair).collect()
}

fn scripts(file: &str, text: &str) -> Vec<Found> {
    let own_name = || {
        let name = file.rsplit('/').next().unwrap_or(file);
        let stem = stem_of(name);
        if stem == "index" {
            folder_of(file).rsplit('/').next().unwrap_or(stem)
        } else {
            stem
        }
        .to_string()
    };
    let mut found = Vec::new();
    let single = [".vue", ".svelte"].iter().any(|end| file.ends_with(end));
    if single {
        let props = ["defineProps", "$props()"].iter().find_map(|call| {
            let at = text.find(call)?;
            let line = text[..at].rfind('\n').map_or(0, |start| start + 1);
            let mut end = at + call.len();
            while text[end..].starts_with(['<', '(']) {
                end = closed(text, end, Lang::Script)?;
            }
            Some(one_line(&text[line..end], Lang::Script))
        });
        let name = own_name();
        found.push(Found {
            signature: props.map_or(name.clone(), |props| format!("{name}: {props}")),
            name,
            component: true,
            exported: true,
            at: 0,
            end: text.trim_end().len(),
            doc: None,
        });
    }
    let jsx = ![".ts", ".mts", ".cts"]
        .iter()
        .any(|end| file.ends_with(end));
    for (offset, part) in script_parts(file, text) {
        found.extend(
            script_functions(part, jsx && !single, &own_name)
                .into_iter()
                .map(|mut found| {
                    found.at += offset;
                    found.end += offset;
                    found
                }),
        );
    }
    found
}

fn script_functions(text: &str, jsx: bool, own_name: &dyn Fn() -> String) -> Vec<Found> {
    let read = script::read(text, jsx);
    let mut starts = read.starts;
    starts.sort_unstable();
    starts.dedup();
    let drawn: Vec<usize> = read.trees.iter().map(|tree| tree.root.start).collect();
    // `export const a` is noted at both words. The second belongs to the statement the first one starts.
    let mut statements: Vec<usize> = Vec::new();
    for &(start, before) in &starts {
        // `const f = async function g() {}` declares `f`.
        let head = text[..before].trim_end();
        let head = head.strip_suffix("async").unwrap_or(head).trim_end();
        let value = head.ends_with(['=', '(', ',', '?', ':', '&', '|']) || head.ends_with("=>");
        let inside = value
            || statements.last().is_some_and(|&last: &usize| {
                let between = text[last..start].trim();
                let prefix = |word: &str| {
                    matches!(
                        word,
                        "export" | "default" | "declare" | "abstract" | "async"
                    )
                };
                !between.is_empty() && between.split_whitespace().all(prefix)
            });
        if !inside {
            statements.push(start);
        }
    }
    let ends_at = |found: &Declared| {
        let from = found.head;
        // Both lists are in order.
        let first = |ends: &[usize], from: usize| {
            ends.get(ends.partition_point(|end| *end < from)).copied()
        };
        let statement = first(&read.ends, from).unwrap_or(from);
        first(&read.closes, from + 1)
            .filter(|end| found.braced && *end <= statement)
            .unwrap_or(statement)
    };
    let mut declared: HashMap<String, Declared> = HashMap::new();
    // The name inside, the name outside, and the statement.
    let mut exported: Vec<(String, String)> = Vec::new();
    for &start in &statements {
        let mut at = start;
        let mut outside = None;
        if let Some(next) = after(text, at, "export") {
            at = next;
            outside = Some(false);
            if let Some(next) = after(text, at, "default") {
                at = next;
                outside = Some(true);
            } else if text[at..].starts_with('{') {
                let end = closed(text, at, Lang::Script).map_or(text.len(), |end| blank(text, end));
                if after(text, end, "from").is_none() {
                    exported.extend(names_in_braces(text, at));
                }
                continue;
            } else if let Some(value) = text[at..].strip_prefix('=') {
                // `export = f`
                at = blank(text, text.len() - value.len());
                outside = Some(true);
            }
        } else if let Some(rest) = ["module.exports", "exports"]
            .iter()
            .find_map(|start| text[at..].strip_prefix(start))
        {
            let mut here = text.len() - rest.len();
            let mut name = None;
            if let Some(rest) = rest.strip_prefix('.') {
                let (found, end) = word(text, text.len() - rest.len());
                name = Some(found.to_string());
                here = end;
            }
            here = blank(text, here);
            if !text[here..].starts_with('=') || text[here..].starts_with("==") {
                continue;
            }
            here = blank(text, here + 1);
            if name.is_none() && text[here..].starts_with('{') {
                exported.extend(names_in_braces(text, here));
                continue;
            }
            let name = name.unwrap_or_else(own_name);
            if let Some((end, draws)) = value(text, &name, here) {
                let signature = format!("{name} = {}", one_line(&text[here..end], Lang::Script));
                exported.push((name.clone(), name.clone()));
                declared.insert(
                    name.clone(),
                    Declared {
                        name,
                        signature: Some(signature),
                        draws,
                        at: start,
                        head: end,
                        braced: false,
                        end,
                    },
                );
            } else {
                let (inner, end) = word(text, here);
                if !inner.is_empty() && !text[end..].starts_with(['.', '(', '[']) {
                    exported.push((
                        inner.to_string(),
                        if inner == name {
                            name
                        } else {
                            inner.to_string()
                        },
                    ));
                }
            }
            continue;
        }
        if let Some(mut found) = declaration(text, start, at) {
            if jsx && found.signature.is_none() && !found.braced {
                alias(text, &read.imports, &mut found);
            }
            if found.name.is_empty() {
                found.name = own_name();
                found.signature = found.signature.map(|head| {
                    let (first, rest) = head
                        .strip_prefix("async ")
                        .map_or(("", head.as_str()), |rest| ("async ", rest));
                    format!("{first}{}{rest}", found.name)
                });
            }
            if outside.is_some() {
                exported.push((found.name.clone(), found.name.clone()));
            }
            // Overloads come before the function they describe, with the doc comment on the first.
            found.end = ends_at(&found);
            let end = found.end;
            let first = declared.entry(found.name.clone()).or_insert(found);
            first.end = first.end.max(end);
        } else if outside == Some(true) {
            let name = own_name();
            if let Some((end, draws)) = value(text, &name, at) {
                // `export default memo(Card)` names a component that is here already.
                let head = one_line(&text[at..end], Lang::Script);
                let wrapped = head
                    .split(['(', ')'])
                    .nth(1)
                    .filter(|name| declared.contains_key(*name));
                if let Some(wrapped) = wrapped.map(str::to_string) {
                    exported.push((wrapped.clone(), wrapped));
                } else {
                    exported.push((name.clone(), name.clone()));
                    declared.insert(
                        name.clone(),
                        Declared {
                            signature: Some(format!("{name} = {head}")),
                            name,
                            draws,
                            at: start,
                            head: end,
                            braced: false,
                            end,
                        },
                    );
                }
            } else {
                let (inner, _) = word(text, at);
                exported.push((inner.to_string(), inner.to_string()));
            }
        }
    }
    let mut listed = HashSet::new();
    let mut found = Vec::new();
    let mut others: Vec<String> = declared.keys().cloned().collect();
    others.sort_unstable();
    let others = others.into_iter().map(|name| (name.clone(), name, false));
    let exported = exported
        .into_iter()
        .map(|(inside, name)| (inside, name, true));
    for (inside, name, exported) in exported.chain(others) {
        let Some(known) = declared.get(&inside) else {
            continue;
        };
        let Some(signature) = &known.signature else {
            continue;
        };
        if !listed.insert(inside.clone()) {
            continue;
        }
        let end = statements
            .iter()
            .copied()
            .find(|start| *start > known.at)
            .unwrap_or(text.len());
        let draws = known.draws || drawn.iter().any(|tree| (known.at..end).contains(tree));
        let signature = if name == "default" || name == inside {
            signature.clone()
        } else {
            format!("{name} = {signature}")
        };
        let name = if name == "default" { inside } else { name };
        found.push(Found {
            component: draws && name.starts_with(char::is_uppercase),
            exported,
            name,
            signature,
            at: known.at,
            end: ends_at(known).max(known.end),
            doc: comment_above(text, known.at),
        });
    }
    found
}

/// `fn` at the top of a file or of a `mod name { … }` in it. `pub` and `pub(crate)` ones are for other files. Methods
/// belong to their type, and tests are left out.
fn rust(text: &str) -> Vec<Found> {
    let mut found = Vec::new();
    let mut at = 0;
    // For each open brace, whether it is a module's, and the function whose body it opens.
    let mut open: Vec<(bool, Option<usize>)> = Vec::new();
    let mut module = false;
    let mut body = None;
    let mut test = false;
    // Where the item being read starts.
    let mut item = None;
    let mut public = false;
    while at < text.len() {
        if let Some(end) = rust_quoted(text, at) {
            at = end;
            continue;
        }
        let first = text[at..].chars().next().expect("not at the end");
        let top = open.iter().all(|(module, _)| *module);
        if is_name(first) {
            let (name, end) = word(text, at);
            at = end;
            if !top {
                continue;
            }
            match name {
                "pub" => {
                    item = Some(end - 3);
                    public = true;
                    let next = blank(text, end);
                    if text[next..].starts_with('(') {
                        at = closed(text, next, Lang::Rust).unwrap_or(text.len());
                        // `pub(self)` and `pub(super)` stay close by; `pub(crate)` is for the whole crate.
                        public = text[next..at].contains("crate");
                    }
                }
                "mod" => module = true,
                "async" | "const" | "unsafe" | "extern" => {
                    item.get_or_insert(end - name.len());
                }
                "fn" => {
                    let item = item.unwrap_or(end - name.len());
                    let start = blank(text, end);
                    let (name, mut end) = word(text, start);
                    while end < text.len() && !text[end..].starts_with(['{', ';']) {
                        end = if text[end..].starts_with(['(', '[']) {
                            closed(text, end, Lang::Rust).unwrap_or(text.len())
                        } else {
                            past(text, end, Lang::Rust)
                        };
                    }
                    if !test && !name.is_empty() {
                        body = Some(found.len());
                        found.push(Found {
                            name: name.to_string(),
                            component: false,
                            exported: public,
                            signature: one_line(&text[start..end], Lang::Rust),
                            at: item,
                            end,
                            doc: rust_doc(text, item),
                        });
                    }
                    (public, module, test) = (false, false, false);
                    at = end;
                }
                _ if module => {}
                _ => (item, public) = (None, false),
            }
            continue;
        }
        match first {
            '{' => {
                open.push((std::mem::take(&mut module) && !test, body.take()));
                (item, public, test) = (None, false, false);
            }
            '}' => {
                if let Some((_, Some(function))) = open.pop() {
                    found[function].end = at + 1;
                }
            }
            ';' => {
                (item, module, public, test) = (None, false, false, false);
                body = None;
            }
            '#' if top && text[at + 1..].starts_with('[') => {
                let end = closed(text, at + 1, Lang::Rust).unwrap_or(text.len());
                test |= is_test_mark(&one_line(&text[at + 1..end], Lang::Rust));
                at = end;
                continue;
            }
            _ => {}
        }
        at += first.len_utf8();
    }
    found
}

/// `#[test]`, `#[tokio::test]`, `#[cfg(test)]`: compiled for tests only.
fn is_test_mark(attribute: &str) -> bool {
    let inside = attribute.trim_matches(['[', ']']);
    let name = inside.split('(').next().unwrap_or(inside).trim();
    matches!(name, "test" | "rstest" | "bench")
        || name.ends_with("::test")
        || ["cfg(test)", "cfg(all(test,"]
            .iter()
            .any(|start| inside.starts_with(start))
}

/// The `///` lines or `/** … */` above, past the attributes between.
fn rust_doc(text: &str, at: usize) -> Option<String> {
    let mut above = text[..at].trim_end_matches([' ', '\t']);
    loop {
        let line = above.trim_end().rsplit('\n').next().unwrap_or("").trim();
        if !line.starts_with("#[") && !line.ends_with(")]") {
            break;
        }
        above = &above[..above.rfind("#[")?];
        above = above.trim_end_matches([' ', '\t']);
    }
    let last = above.trim_end().rsplit('\n').next().unwrap_or("").trim();
    (last.starts_with("///") || last.ends_with("*/")).then(|| comment_above(above, above.len()))?
}

/// `def` at the top of a module. `__all__` says which are for others; without it, a leading `_` says which are not.
fn python(text: &str) -> Vec<Found> {
    let listed = python_all(text);
    let mut found: Vec<Found> = Vec::new();
    let mut at = 0;
    let mut line_start = true;
    let mut depth = 0_usize;
    // The function being read, and where the code read so far ends.
    let mut current: Option<usize> = None;
    let mut last = 0;
    while at < text.len() {
        let rest = &text[at..];
        if line_start
            && depth == 0
            && !rest.starts_with([' ', '\t', '\r', '\n', '#'])
            && let Some(current) = current.take()
        {
            found[current].end = last;
        }
        let head = rest
            .strip_prefix("async def ")
            .or_else(|| rest.strip_prefix("def "));
        if let Some(head) = head.filter(|_| line_start && depth == 0) {
            let name_at = text.len() - head.trim_start().len();
            let (name, mut end) = word(text, name_at);
            let mut depth = 0_usize;
            while end < text.len() {
                match text.as_bytes()[end] {
                    b'(' | b'[' | b'{' => depth += 1,
                    b')' | b']' | b'}' => depth = depth.saturating_sub(1),
                    b':' if depth == 0 => break,
                    _ => {}
                }
                end = past(text, end, Lang::Python);
            }
            let public = listed
                .as_ref()
                .map_or(!name.starts_with('_'), |listed| listed.contains(name));
            if !name.is_empty() {
                // An `@overload`, or a version for another platform, gives way to the last one.
                found.retain(|other| other.name != name);
                let kind = if rest.starts_with("async") {
                    "async "
                } else {
                    ""
                };
                current = Some(found.len());
                found.push(Found {
                    name: name.to_string(),
                    component: false,
                    exported: public,
                    signature: format!("{kind}{}", one_line(&text[name_at..end], Lang::Python)),
                    at,
                    end,
                    doc: docstring(&text[(end + 1).min(text.len())..]),
                });
            }
            at = end;
            last = end;
            line_start = false;
            continue;
        }
        match text.as_bytes()[at] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        line_start = rest.starts_with('\n');
        let blank = rest.starts_with(char::is_whitespace) || rest.starts_with('#');
        at = past(text, at, Lang::Python);
        if !blank {
            last = at;
        }
    }
    if let Some(current) = current {
        found[current].end = last;
    }
    found
}

/// The names in `__all__`, or `None` when it is not there or is put together from parts, which cannot be read here.
fn python_all(text: &str) -> Option<HashSet<String>> {
    let start = if text.starts_with("__all__") {
        0
    } else {
        text.find("\n__all__")? + 1
    };
    let rest = text[start + "__all__".len()..].trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    if !rest.starts_with(['[', '(']) || rest.contains("\n__all__") {
        return None;
    }
    let end = closed(rest, 0, Lang::Python)?;
    if rest[end..].trim_start_matches([' ', '\t']).starts_with('+') {
        return None;
    }
    let inside = one_line(&rest[1..end - 1], Lang::Python);
    let names = inside
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty());
    names
        .map(|name| {
            let quoted =
                name.len() > 1 && name.starts_with(['"', '\'']) && name.ends_with(['"', '\'']);
            quoted.then(|| name[1..name.len() - 1].to_string())
        })
        .collect()
}

fn docstring(body: &str) -> Option<String> {
    let mut rest = body.trim_start();
    while rest.starts_with('#') {
        rest = rest.split_once('\n')?.1.trim_start();
    }
    let rest = rest.strip_prefix(['r', 'R']).unwrap_or(rest);
    let mark = ["\"\"\"", "'''", "\"", "'"]
        .into_iter()
        .find(|mark| rest.starts_with(mark))?;
    let inside = &rest[mark.len()..];
    let inside = inside[..python_string_end(inside, mark).min(inside.len())].trim_end_matches(mark);
    let text = inside.lines().map(str::trim).collect::<Vec<_>>().join("\n");
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heads(mut found: Vec<Found>) -> Vec<String> {
        found.sort_by_key(|found| found.at);
        found
            .into_iter()
            .map(|found| {
                let kind = match (found.exported, found.component) {
                    (true, true) => "<>",
                    (true, false) => "",
                    (false, true) => "own <>",
                    (false, false) => "own ",
                };
                let doc = found.doc.map_or(String::new(), |doc| {
                    format!(" -- {}", doc.replace('\n', "/"))
                });
                format!("{kind}{}{doc}", found.signature)
            })
            .collect()
    }

    #[test]
    fn scripts_list_functions_in_every_form() {
        for (text, expected) in [
            (
                "/** Adds tax.\n * Rounds up. */\nexport function tax(a: number, { b }: { b: string } = { b: '(' }): { c: number } {\n  return 1\n}\n",
                &[
                    "tax(a: number, { b }: { b: string } = { b: '(' }): { c: number } -- Adds tax./Rounds up.",
                ][..],
            ),
            (
                "export async function* go<T extends { a: 1 }>(\n  a: T, // why\n  b = 2,\n) {}\n",
                &["async go<T extends { a: 1 }>(a: T, b = 2)"],
            ),
            (
                "// Joins.\nexport const join = (a: string[]): string => a.join()\n",
                &["join(a: string[]): string -- Joins."],
            ),
            (
                "export const one = a => a, two = 2\nexport const get = async (id) => id\n",
                &["one = a", "async get(id)"],
            ),
            (
                "export const f: (a: A) => B = (a) => b(a)\nexport const g: Handler<{ a: 1 }> = async function (x) {}\n",
                &[
                    "f: (a: A) => B = (a)",
                    "g: Handler<{ a: 1 }> = async function (x)",
                ],
            ),
            (
                "export const sum = (a + b) * 2\nexport const n = items.map((x) => x)\nexport const Ctx = createContext(null)\nexport const k = 1\n",
                &[],
            ),
            (
                "const a = () => 1\nfunction b() {}\nfunction hidden() {}\nexport { a, b as c }\nexport { d } from './d'\nexport * from './e'\n",
                &["a()", "c = b()", "own hidden()"],
            ),
            (
                "export function over(a: string): string\nexport function over(a: number): number\nexport function over(a: any) { return a }\n",
                &["over(a: string): string"],
            ),
            (
                "export const useCart = create((set) => ({}))\nexport const load = cache(async (id: string) => id)\n",
                &["useCart = create((set)", "load = cache(async (id: string)"],
            ),
            ("export default function (a) {}\n", &["file(a)"]),
            (
                "const own = (a) => a\nconst named = function inner() {}\nconst n = 1\nconst Box = memo(() => 1)\n",
                &[
                    "own own(a)",
                    "own named = function inner()",
                    "own <>Box = memo(()",
                ],
            ),
            (
                "const x = () => 1\nmodule.exports = { x, y: x, z: 1 }\nexports.w = function (a) {}\n",
                &["x()", "w = function (a)"],
            ),
            (
                "if (a) {\n  const inner = () => 1\n}\nexport type T = () => void\nexport class Store { get() {} }\n",
                &[],
            ),
        ] {
            assert_eq!(
                heads(script_functions(text, true, &|| "file".to_string())),
                expected,
                "{text}"
            );
        }
    }

    #[test]
    fn components_are_told_from_functions_by_what_they_draw() {
        for (text, expected) in [
            (
                "export function Card({ a }: Props) {\n  return <div />\n}\n",
                &["<>Card({ a }: Props)"][..],
            ),
            (
                "export const render = () => <div />\nexport const Parse = (a) => a\n",
                &["render()", "Parse(a)"],
            ),
            (
                "const Card = (p) => <div />\nexport default memo(Card)\n",
                &["<>Card(p)"],
            ),
            (
                "export const Row = React.forwardRef<HTMLDivElement, Props>((props, ref) => <div />)\n",
                &["<>Row = React.forwardRef<HTMLDivElement, Props>((props, ref)"],
            ),
            (
                "export const Box = styled.div`a`\nexport const A: React.FC<P> = ({ b }) => null\n",
                &["<>Box = styled.div", "<>A: React.FC<P> = ({ b })"],
            ),
            (
                "export class Old extends React.Component<P> {\n  render() { return <a /> }\n}\n",
                &["<>Old extends React.Component<P>"],
            ),
        ] {
            assert_eq!(
                heads(script_functions(text, true, &|| "file".to_string())),
                expected,
                "{text}"
            );
        }
        let vue = "<script setup lang=\"ts\">\nconst props = defineProps<{ a: string }>()\n</script>\n<template><p /></template>\n";
        assert_eq!(
            heads(scripts("ui/Row.vue", vue)),
            ["<>Row: const props = defineProps<{ a: string }>()"]
        );
    }

    #[test]
    fn rust_lists_functions_but_no_methods_or_tests() {
        let text = "/// Adds.\n///\n/// Twice.\n#[must_use]\n#[cfg(\n  unix)]\npub async fn add<'a, T: Into<u8>>(\n    a: &'a T, // why\n    b: [u8; 2],\n) -> Result<u8, ()>\nwhere\n    T: Copy,\n{ let c = '{'; }\npub(crate) const fn near() {}\npub(super) fn close() {}\nfn own() {}\npub struct A { pub b: u8 }\nimpl A { pub fn method(&self) {} }\npub mod deep { pub fn inside() {} }\npub use x::fn_like;\n// Not a doc.\npub fn plain() {}\nextern \"C\" { fn there(); }\n#[cfg(test)]\nmod tests { fn helper() {} }\n#[test]\nfn checks() {}\n#[cfg(not(test))]\nunsafe fn last() {}\n";
        assert_eq!(
            heads(rust(text)),
            [
                "add<'a, T: Into<u8>>(a: &'a T, b: [u8; 2]) -> Result<u8, ()> where T: Copy, -- Adds.//Twice.",
                "near()",
                "own close()",
                "own own()",
                "inside()",
                "plain()",
                "own last()"
            ]
        );
    }

    #[test]
    fn python_lists_functions_at_the_top_of_a_module() {
        let text = "\"\"\"\ndef no(): pass\n\"\"\"\n@cached\nasync def get(\n    a: dict[str, int] = {'x': 1},  # why: b\n    *rest,\n) -> str:\n    '''Gets it.\n\n    Slowly.\n    '''\n\ndef _own(): pass\nclass A:\n    def method(self): pass\ndef short(a): return a\n";
        assert_eq!(
            heads(python(text)),
            [
                "async get(a: dict[str, int] = {'x': 1}, *rest) -> str -- Gets it.//Slowly.",
                "own _own()",
                "short(a)"
            ]
        );
        assert_eq!(
            heads(python(
                "__all__ = [\n  # (these)\n  '_a',\n]\ndef _a(): pass\ndef b(): pass\n"
            )),
            ["_a()", "own b()"]
        );
        assert_eq!(
            heads(python(
                "__all__ = ['a'] + more\ndef _a(): pass\ndef b(): pass\n"
            )),
            ["own _a()", "b()"]
        );
    }

    #[test]
    fn a_function_ends_where_its_code_does() {
        let script = "function a() {\n  return /}/\n}\n;[1].map(f)\nconst b = () =>\n  1 // one\n\n// About c.\nfunction c(x: 1): 1\nfunction c(x: any) {\n  return <p>it's {x}</p>\n}\nrun()\nexport const d = memo(() => {\n  go()\n})";
        let python_text = "def a(\n    x,\n):\n    y = '''\nz\n'''\n    return (\ny)\n\n    # Done.\n# About b.\n@cached\ndef b(): pass\nx = 1\n";
        let rust_text =
            "fn a()\nwhere\n    A: B,\n{\n    if x { '}' }\n}\n\nmod m {\n    fn b() {\n    }\n}\n";
        let mut scripts = script_functions(script, true, &String::new);
        scripts.sort_by_key(|found| found.at);
        for (text, found, expected) in [
            (
                script,
                scripts,
                &[("a", 1, 3), ("b", 5, 6), ("c", 9, 12), ("d", 14, 16)][..],
            ),
            (
                python_text,
                python(python_text),
                &[("a", 1, 8), ("b", 13, 13)],
            ),
            (rust_text, rust(rust_text), &[("a", 1, 6), ("b", 9, 10)]),
        ] {
            let lines = Lines::new(text);
            let places: Vec<(&str, usize, usize)> = found
                .iter()
                .map(|found| {
                    (
                        found.name.as_str(),
                        lines.at(found.at),
                        lines.at(found.end - 1),
                    )
                })
                .collect();
            assert_eq!(places, expected, "{text}");
        }
    }

    #[test]
    fn a_rust_raw_string_does_not_hide_what_follows() {
        let text = "fn a() { r#\"a \" // {\"#; }\nfn b(c: u8) { br\"\\\"; cr##\"\"#\"##; r#type(); }\nfn d() {}\n";
        let names: Vec<String> = rust(text).into_iter().map(|found| found.name).collect();
        assert_eq!(names, ["a", "b", "d"]);
    }

    #[test]
    fn a_file_cut_off_anywhere_is_still_read() {
        let script = "/** é */\nexport const f = async <T,>(a: 'é' | { b: `é` }): Promise<T> => <A b={1}>é</A>\nexport { f as g }\nmodule.exports = { a }\nexport default memo(function X() {})\n";
        let rust_text = "/// é\n#[a(b)]\npub fn f<'a>(a: &'a str, b: [u8; 'é' as usize]) -> r#\"é\"# { \"é\\\"\" }\npub mod m { pub(crate) fn g() {} }\n";
        let python_text =
            "__all__ = ['é']\nasync def é(a='é', b=\"\\é\") -> 'é':\n    \"\"\"é\\\"\"\"\"\n";
        for (end, _) in script.char_indices() {
            script_functions(&script[..end], true, &String::new);
        }
        for (end, _) in rust_text.char_indices() {
            rust(&rust_text[..end]);
        }
        for (end, _) in python_text.char_indices() {
            python(&python_text[..end]);
        }
    }
}
