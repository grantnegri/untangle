//! Reads JavaScript and TypeScript in one pass: the JSX trees a file draws and the modules it imports.
//!
//! This is a scanner, not a parser. It knows strings, templates, comments, regular expressions and JSX, which is what it
//! takes to find markup and import specifiers. A `<` that turns out not to open an element is put back and skipped.

use std::collections::HashSet;

/// One JSX element, with what the reuse rules compare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// The tag as written. Empty for a fragment.
    pub tag: String,
    /// Attribute names, sorted. A spread is `...`.
    pub attributes: Vec<String>,
    /// The values of `VALUES` that are written as plain strings.
    pub values: Vec<(&'static str, String)>,
    /// Words in the string parts of `class` or `className`, sorted, each once.
    pub classes: Vec<String>,
    pub children: Vec<Element>,
    pub start: usize,
    pub end: usize,
    /// It hands its own children or props on: `{children}`, `{props.children}` or a spread.
    pub wraps: bool,
}

/// Attributes whose value says what an element is: where a link goes, what an input takes, what a path draws.
const VALUES: &[&str] = &["d", "href", "points", "type"];

/// An outermost JSX tree and the top-level name it sits under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    pub owner: String,
    pub root: Element,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub specifier: String,
    /// `import type` or `export type`: gone at run time.
    pub types_only: bool,
    pub at: usize,
}

#[derive(Debug, Default)]
pub struct Script {
    pub trees: Vec<Tree>,
    pub imports: Vec<Import>,
    /// Where each top-level statement starts, and each name declared in one, with the end of the token before it.
    pub starts: Vec<(usize, usize)>,
    /// Every place where a top-level statement may end: behind its last token, before a `;` or the next statement.
    pub ends: Vec<usize>,
    /// Behind each `}` that leads back to the top level.
    pub closes: Vec<usize>,
}

/// Read one file. `jsx` is false for `.ts`, `.mts` and `.cts`, where `<Type>value` is a cast.
pub fn read(source: &str, jsx: bool) -> Script {
    // A byte-order mark or a `#!` line would otherwise read as code.
    let mark = if source.starts_with('\u{feff}') { 3 } else { 0 };
    let start = if source[mark..].starts_with("#!") {
        source.find('\n').unwrap_or(source.len())
    } else {
        mark
    };
    let mut scan = Scan {
        source,
        bytes: source.as_bytes(),
        at: start,
        jsx,
        words: None,
        imports: Vec::new(),
        owners: Vec::new(),
        starts: Vec::new(),
        ends: Vec::new(),
        closes: Vec::new(),
        last: start,
        failed: HashSet::new(),
        depth: 0,
    };
    let mut trees = Vec::new();
    // An unmatched `}` ends `code`; step over it and go on, so one odd file still yields the rest of its markup.
    while scan.at < scan.bytes.len() {
        scan.code(&mut trees, true);
        scan.at += 1;
    }
    scan.ends.push(scan.last);
    let owners = scan.owners;
    let trees = trees
        .into_iter()
        .map(|root| {
            let owner = owners
                .iter()
                .rev()
                .find(|(at, _)| *at <= root.start)
                .map(|(_, name)| name.clone())
                .unwrap_or_default();
            Tree { owner, root }
        })
        .collect();
    Script {
        trees,
        imports: scan.imports,
        starts: scan.starts,
        ends: scan.ends,
        closes: scan.closes,
    }
}

struct Scan<'a> {
    source: &'a str,
    bytes: &'a [u8],
    at: usize,
    jsx: bool,
    /// Set while inside a class attribute: string parts are collected here.
    words: Option<Vec<String>>,
    imports: Vec<Import>,
    /// Where each top-level declaration starts, and its name.
    owners: Vec<(usize, String)>,
    starts: Vec<(usize, usize)>,
    ends: Vec<usize>,
    closes: Vec<usize>,
    /// Behind the last token at the top level, blanks and comments left out.
    last: usize,
    /// `<`s that turned out not to open an element. Without this, each unclosed one would be read again by every one
    /// around it.
    failed: HashSet<usize>,
    /// How many elements and braced parts are open.
    depth: usize,
}

/// Twice what changes nothing in the five codebases of EVALUATION.md (30), and shallow enough for a worker's stack.
const DEEPEST: usize = 60;

/// What the previous token was, which decides whether `/` divides and whether `<` compares.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    Value,
    Operator,
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80
}

/// Words after which an expression starts, so `/` opens a regular expression and `<` may open an element.
const EXPRESSION_FOLLOWS: &[&str] = &[
    "return",
    "typeof",
    "case",
    "in",
    "of",
    "delete",
    "void",
    "throw",
    "new",
    "else",
    "do",
    "await",
    "yield",
    "default",
    "instanceof",
];

/// Words that carry an expression on from the line above.
const CONTINUES: &[&str] = &[
    "as",
    "satisfies",
    "in",
    "of",
    "instanceof",
    "extends",
    "implements",
    "from",
];

impl<'a> Scan<'a> {
    fn peek(&self, ahead: usize) -> u8 {
        self.bytes.get(self.at + ahead).copied().unwrap_or(0)
    }

    fn step(&mut self, bytes: usize) {
        self.at = (self.at + bytes).min(self.bytes.len());
    }

    /// Whitespace and comments.
    fn skip_blank(&mut self) {
        loop {
            match self.peek(0) {
                b' ' | b'\t' | b'\r' | b'\n' => self.step(1),
                b'/' if self.peek(1) == b'/' => {
                    while self.at < self.bytes.len() && self.peek(0) != b'\n' {
                        self.step(1);
                    }
                }
                b'/' if self.peek(1) == b'*' => self.skip_block_comment(),
                _ => return,
            }
        }
    }

    fn skip_block_comment(&mut self) {
        self.at = self.source[self.at + 2..]
            .find("*/")
            .map_or(self.bytes.len(), |end| self.at + 2 + end + 2);
    }

    fn word(&mut self) -> &'a str {
        let start = self.at;
        while is_word(self.peek(0)) {
            self.step(1);
        }
        &self.source[start..self.at]
    }

    fn keep_words(&mut self, start: usize, end: usize) {
        if let Some(words) = &mut self.words {
            words.extend(
                self.source[start..end]
                    .split_whitespace()
                    .map(str::to_string),
            );
        }
    }

    /// A quoted string. Leaves `at` after the closing quote and returns what was between the quotes.
    fn string(&mut self) -> &'a str {
        let quote = self.peek(0);
        self.step(1);
        let start = self.at;
        while self.at < self.bytes.len() && self.peek(0) != quote && self.peek(0) != b'\n' {
            self.step(if self.peek(0) == b'\\' { 2 } else { 1 });
        }
        let end = self.at.min(self.bytes.len());
        self.at = end;
        self.step(1);
        self.keep_words(start, end);
        self.source.get(start..end).unwrap_or("")
    }

    fn template(&mut self, trees: &mut Vec<Element>) {
        self.step(1);
        let mut start = self.at;
        while self.at < self.bytes.len() {
            match self.peek(0) {
                b'\\' => self.step(2),
                b'`' => {
                    self.keep_words(start, self.at);
                    self.step(1);
                    return;
                }
                b'$' if self.peek(1) == b'{' => {
                    self.keep_words(start, self.at);
                    self.step(2);
                    self.code(trees, false);
                    self.step(1);
                    start = self.at;
                }
                _ => self.step(1),
            }
        }
    }

    fn regular_expression(&mut self) {
        self.step(1);
        let mut in_class = false;
        while self.at < self.bytes.len() {
            match self.peek(0) {
                b'\\' => self.step(1),
                b'[' => in_class = true,
                b']' => in_class = false,
                b'/' if !in_class => break,
                b'\n' => return,
                _ => {}
            }
            self.step(1);
        }
        self.step(1);
        self.word();
    }

    /// Scan code up to an unmatched `}` or the end, and add the JSX found to `trees`.
    /// `top` is true for the file itself, where declarations name what follows.
    fn code(&mut self, trees: &mut Vec<Element>, top: bool) {
        self.depth += 1;
        if self.depth > DEEPEST {
            self.at = self.bytes.len();
        }
        self.code_inside(trees, top);
        self.depth -= 1;
    }

    fn code_inside(&mut self, trees: &mut Vec<Element>, top: bool) {
        let mut depth = 0_usize;
        let mut before = Before::Operator;
        let mut after_dot = false;
        let mut new_line = true;
        while self.at < self.bytes.len() {
            let byte = self.peek(0);
            let mut dot = false;
            match byte {
                b' ' | b'\t' | b'\r' | b'\n' => {
                    new_line |= byte == b'\n';
                    self.step(1);
                    continue;
                }
                b'/' if matches!(self.peek(1), b'/' | b'*') => {
                    self.skip_blank();
                    continue;
                }
                b'/' if before == Before::Operator => {
                    self.regular_expression();
                    before = Before::Value;
                }
                b'"' | b'\'' => {
                    self.string();
                    before = Before::Value;
                }
                b'`' => {
                    self.template(trees);
                    before = Before::Value;
                }
                b'<' if self.jsx
                    && before == Before::Operator
                    && !self.failed.contains(&self.at) =>
                {
                    let (at, kept, imports) = (self.at, self.words.take(), self.imports.len());
                    let element = self.element();
                    self.words = kept;
                    if let Some(element) = element {
                        trees.push(element);
                        before = Before::Value;
                    } else {
                        self.imports.truncate(imports);
                        self.at = at + 1;
                    }
                }
                b'{' | b'(' | b'[' => {
                    depth += 1;
                    self.step(1);
                    before = Before::Operator;
                }
                b'}' | b')' | b']' => {
                    if depth == 0 && byte == b'}' {
                        return;
                    }
                    depth = depth.saturating_sub(1);
                    self.step(1);
                    before = Before::Value;
                    if top && depth == 0 && byte == b'}' {
                        self.closes.push(self.at);
                    }
                }
                _ if is_word(byte) => {
                    let start = self.at;
                    let word = self.word();
                    // A name on a new line after a finished value starts a statement, which belongs to no declaration.
                    if top
                        && depth == 0
                        && new_line
                        && !CONTINUES.contains(&word)
                        && self.finished(before, start)
                    {
                        self.owns(start, String::new());
                    }
                    before = if !after_dot && EXPRESSION_FOLLOWS.contains(&word) {
                        Before::Operator
                    } else {
                        Before::Value
                    };
                    if !after_dot {
                        self.statement(word, start, top && depth == 0);
                    }
                }
                _ => {
                    if top && depth == 0 && byte == b';' {
                        self.ends.push(self.last);
                    }
                    // `x++ < y` and `x! < y`: the operator belongs to the value before it.
                    let postfix = before == Before::Value
                        && (byte == b'!' && self.peek(1) != b'='
                            || matches!(byte, b'+' | b'-') && self.peek(1) == byte);
                    dot = byte == b'.'
                        && self.peek(1) != b'.'
                        && self.bytes.get(self.at.wrapping_sub(1)) != Some(&b'.');
                    self.step(if postfix && byte != b'!' { 2 } else { 1 });
                    if !postfix {
                        before = Before::Operator;
                    }
                }
            }
            if top {
                self.last = self.at;
            }
            after_dot = dot;
            new_line = false;
        }
    }

    fn owns(&mut self, start: usize, name: String) {
        self.owners.push((start, name));
        self.starts.push((start, self.last));
        self.ends.push(self.last);
    }

    /// Whether the statement before `start` is over: it ended in a value or a semicolon.
    fn finished(&self, before: Before, start: usize) -> bool {
        before == Before::Value || self.source[..start].trim_end().ends_with(';')
    }

    /// Note a top-level declaration, or read an import that starts at `word`.
    fn statement(&mut self, word: &str, start: usize, top: bool) {
        match word {
            "function" | "class" | "const" | "let" | "var" if top => {
                let resume = self.at;
                self.skip_blank();
                if self.peek(0) == b'*' {
                    self.step(1);
                    self.skip_blank();
                }
                let name = self.word().to_string();
                self.owns(start, name);
                self.at = resume;
            }
            "export" | "import" => {
                if top {
                    self.owns(start, String::new());
                }
                self.import(word, start);
            }
            "require" => {
                let resume = self.at;
                self.skip_blank();
                if self.peek(0) == b'(' {
                    self.step(1);
                    self.argument(start);
                }
                self.at = resume;
            }
            _ => {}
        }
    }

    /// A string that is the first argument of `import(` or `require(`.
    fn argument(&mut self, start: usize) {
        self.skip_blank();
        let quote = self.peek(0);
        if matches!(quote, b'"' | b'\'' | b'`') {
            let from = self.at + 1;
            if let Some(length) = self.bytes[from..].iter().position(|byte| *byte == quote) {
                let specifier = &self.source[from..from + length];
                if !specifier.contains("${") && !specifier.contains('\n') {
                    self.imports.push(Import {
                        specifier: specifier.to_string(),
                        types_only: false,
                        at: start,
                    });
                }
            }
        }
    }

    /// `import … from 'x'`, `import 'x'`, `import('x')`, `export … from 'x'`. Reads ahead, then returns to where it was, so
    /// the main loop still sees every token.
    fn import(&mut self, word: &str, start: usize) {
        let resume = self.at;
        self.skip_blank();
        if word == "import" && self.peek(0) == b'(' {
            self.step(1);
            self.argument(start);
            self.at = resume;
            return;
        }
        let mut types_only = false;
        let mut first = true;
        loop {
            self.skip_blank();
            match self.peek(0) {
                b'"' | b'\'' => {
                    // `export const x = 'y'` never gets here: `const` stops the clause below.
                    let kept = self.words.take();
                    let specifier = self.string().to_string();
                    self.words = kept;
                    self.imports.push(Import {
                        specifier,
                        types_only,
                        at: start,
                    });
                    break;
                }
                b'{' => {
                    // No second `{` belongs in here. Reading on past one costs the rest of the file for every import that
                    // is cut off.
                    self.step(1);
                    self.skip_blank();
                    while self.at < self.bytes.len() && !matches!(self.peek(0), b'{' | b'}') {
                        self.step(1);
                        self.skip_blank();
                    }
                    if self.peek(0) != b'}' {
                        break;
                    }
                    self.step(1);
                    if word == "export" {
                        self.skip_blank();
                        if !self.source[self.at.min(self.source.len())..].starts_with("from") {
                            break;
                        }
                    }
                }
                b'*' | b',' => self.step(1),
                byte if is_word(byte) => {
                    let name = self.word();
                    if matches!(name, "import" | "export") {
                        break;
                    }
                    if first && name == "type" {
                        self.skip_blank();
                        // `import type from 'x'` imports a value called `type`.
                        types_only = !self.source[self.at..].starts_with("from") || {
                            let rest = self.source[self.at + 4..].trim_start();
                            rest.starts_with("from") || rest.starts_with(',')
                        };
                    } else if word == "export" && !matches!(name, "as" | "from") {
                        // `export * as name from 'x'` is the only plain name a re-export has.
                        if !self.source[..self.at - name.len()]
                            .trim_end()
                            .ends_with("as")
                        {
                            break;
                        }
                    }
                }
                _ => break,
            }
            first = false;
        }
        self.at = resume;
    }

    /// An element, with `at` on its `<`. Returns `None`, with `at` anywhere, when this is not JSX after all.
    fn element(&mut self) -> Option<Element> {
        if self.depth >= DEEPEST {
            self.failed.insert(self.at);
        }
        if self.failed.contains(&self.at) {
            return None;
        }
        let at = self.at;
        self.depth += 1;
        let element = self.element_inside();
        self.depth -= 1;
        if element.is_none() {
            self.failed.insert(at);
        }
        element
    }

    fn element_inside(&mut self) -> Option<Element> {
        let start = self.at;
        self.step(1);
        self.skip_blank();
        let tag = self.tag_name();
        if tag.is_empty() && self.peek(0) != b'>' {
            return None;
        }
        if self.peek(0) == b'<' {
            self.skip_type_arguments()?;
        }
        let mut element = Element {
            tag,
            attributes: Vec::new(),
            values: Vec::new(),
            classes: Vec::new(),
            children: Vec::new(),
            start,
            end: start,
            wraps: false,
        };
        loop {
            self.skip_blank();
            match self.peek(0) {
                b'/' if self.peek(1) == b'>' => {
                    self.step(2);
                    return Some(self.finish(element));
                }
                b'>' => {
                    self.step(1);
                    break;
                }
                b'{' => {
                    self.step(1);
                    self.skip_blank();
                    if !self.source[self.at..].starts_with("...") {
                        return None;
                    }
                    self.code(&mut element.children, false);
                    self.step(1);
                    element.attributes.push("...".to_string());
                    element.wraps = true;
                }
                byte if is_word(byte) => self.attribute(&mut element)?,
                _ => return None,
            }
        }
        loop {
            match self.peek(0) {
                b'<' => {
                    let at = self.at;
                    self.step(1);
                    self.skip_blank();
                    if self.peek(0) == b'/' {
                        self.step(1);
                        self.skip_blank();
                        let closes = self.tag_name() == element.tag;
                        self.skip_blank();
                        if !closes || self.peek(0) != b'>' {
                            return None;
                        }
                        self.step(1);
                        return Some(self.finish(element));
                    }
                    self.at = at;
                    let child = self.element()?;
                    element.children.push(child);
                }
                b'{' => {
                    self.step(1);
                    let from = self.at;
                    self.code(&mut element.children, false);
                    let inside = self.source[from..self.at.min(self.source.len())].trim();
                    element.wraps |= inside == "children" || inside.ends_with(".children");
                    self.step(1);
                }
                _ if self.at >= self.bytes.len() => return None,
                _ => self.step(1),
            }
        }
    }

    fn finish(&self, mut element: Element) -> Element {
        element.attributes.sort();
        element.classes.sort();
        element.classes.dedup();
        element.end = self.at;
        element
    }

    fn tag_name(&mut self) -> String {
        let start = self.at;
        while is_word(self.peek(0)) || matches!(self.peek(0), b'.' | b':' | b'-') {
            self.step(1);
        }
        self.source[start..self.at].to_string()
    }

    fn attribute(&mut self, element: &mut Element) -> Option<()> {
        let start = self.at;
        while is_word(self.peek(0)) || matches!(self.peek(0), b':' | b'-') {
            self.step(1);
        }
        let name = &self.source[start..self.at];
        // `<T extends Shape>(value: T) => …` is a generic function.
        if name == "extends" {
            return None;
        }
        element.attributes.push(name.to_string());
        self.skip_blank();
        if self.peek(0) != b'=' {
            return Some(());
        }
        self.step(1);
        self.skip_blank();
        let outer = self.words.take();
        if matches!(name, "className" | "class") {
            self.words = Some(Vec::new());
        }
        match self.peek(0) {
            quote @ (b'"' | b'\'') => {
                // A JSX string has no escapes and may span lines.
                let from = self.at + 1;
                let length = self.bytes[from..].iter().position(|byte| *byte == quote)?;
                self.keep_words(from, from + length);
                if let Some(known) = VALUES.iter().find(|known| **known == name) {
                    let value = self.source[from..from + length].to_string();
                    element.values.push((known, value));
                }
                self.at = from + length + 1;
            }
            b'{' => {
                self.step(1);
                self.code(&mut element.children, false);
                self.step(1);
            }
            b'<' => {
                let child = self.element()?;
                element.children.push(child);
            }
            _ => return None,
        }
        if let Some(words) = std::mem::replace(&mut self.words, outer) {
            element.classes.extend(words);
        }
        Some(())
    }

    fn skip_type_arguments(&mut self) -> Option<()> {
        let mut depth = 0_usize;
        while self.at < self.bytes.len() {
            match self.peek(0) {
                b'<' => depth += 1,
                b'=' if self.peek(1) == b'>' => self.step(1),
                b'>' => {
                    depth -= 1;
                    if depth == 0 {
                        self.step(1);
                        return Some(());
                    }
                }
                b'"' | b'\'' => {
                    self.string();
                    continue;
                }
                _ => {}
            }
            self.step(1);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_cut_off_anywhere_is_still_read() {
        let text = "import { a } from 'x'\nconst r = /[/]\\é/g, t = `é${<b k=\"é\">{y}</b>}\\é`\nexport const P = () => <A {...p} d='1'>é {/* é */ x && <C<T> />}<></></A>\n";
        assert_eq!(read(text, true).trees.len(), 2);
        for (end, _) in text.char_indices() {
            read(&text[..end], true);
            read(&text[..end], false);
        }
    }

    #[test]
    fn markup_that_never_closes_ends_quickly() {
        for part in ["<a>", "<a>{x && ", "<a b={", "`${", "<a {..."] {
            read(&part.repeat(50_000), true);
        }
    }

    fn trees(source: &str) -> Vec<Tree> {
        read(source, true).trees
    }

    fn specifiers(source: &str) -> Vec<(String, bool)> {
        read(source, true)
            .imports
            .into_iter()
            .map(|import| (import.specifier, import.types_only))
            .collect()
    }

    #[test]
    fn reads_nested_markup_with_its_owner_and_static_classes() {
        let found = trees(
            "export function Card({ children, big }) {\n  return <div className={cx('card', big ? 'card-big' : `card-${x} tight`)}>\n    {items.map(i => <Item key={i} icon={<Star />} />)}\n    {children}\n  </div>\n}\n",
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].owner, "Card");
        let root = &found[0].root;
        assert_eq!((root.tag.as_str(), root.wraps), ("div", true));
        assert_eq!(root.classes, ["card", "card-", "card-big", "tight"]);
        assert_eq!(root.children[0].tag, "Item");
        assert_eq!(root.children[0].children[0].tag, "Star");
    }

    #[test]
    fn does_not_take_comparisons_generics_or_casts_for_markup() {
        for source in [
            "const f = <T,>(x: T) => x",
            "const f = <T extends Shape>(x: T) => x",
            "if (a < b && c > d) e()",
            "for (let i = 0; i++ < n;) {}",
            "const m = new Map<string, Array<number>>()",
            "type F = <T>(x: T) => void",
            "const s = '<div></div>'; const r = /<b>/; // <i></i>",
            "const half = total / 2; const other = '<p>' / 3",
        ] {
            assert_eq!(trees(source), [], "{source}");
        }
        assert_eq!(
            read("const x = <Shape>value; const y = '</Shape>'", false).trees,
            []
        );
    }

    #[test]
    fn reads_the_rest_of_a_file_after_text_that_looks_like_code() {
        let found = trees(
            "const A = () => <p>Don't {'}'} `quote` // this</p>\nconst B = () => <Box<Row> a=\"{\" />\n",
        );
        let names: Vec<_> = found
            .iter()
            .map(|t| (t.owner.as_str(), t.root.tag.as_str()))
            .collect();
        assert_eq!(names, [("A", "p"), ("B", "Box")]);
    }

    #[test]
    fn an_import_that_is_cut_off_does_not_take_the_next_one() {
        for text in [
            "import {a \nimport b from './b'",
            "import a \nimport b from './b'",
            "export {a \nexport {b} from './b'",
        ] {
            assert_eq!(read(text, false).imports.len(), 1, "{text}");
        }
    }

    #[test]
    fn finds_every_form_of_import() {
        assert_eq!(
            specifiers(
                "#!/usr/bin/env -S node --import tsx\nimport a, { type B } from './a'\nimport type { C } from './c'\nimport './side.css'\nexport * as d from './d'\nexport { e } from './e'\nexport type { F } from './f'\nconst g = await import('./g')\nconst h = require('./h')\nexport const i = './no'\nexport { a }\nconst j = './no'\nimport type from './k'\nx.require('./no')\nimport.meta.url\n"
            ),
            [
                ("./a".to_string(), false),
                ("./c".to_string(), true),
                ("./side.css".to_string(), false),
                ("./d".to_string(), false),
                ("./e".to_string(), false),
                ("./f".to_string(), true),
                ("./g".to_string(), false),
                ("./h".to_string(), false),
                ("./k".to_string(), false),
            ]
        );
    }
}
