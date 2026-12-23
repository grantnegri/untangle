//! Copies that are often fine as they are. They are listed apart, with the reason, and left out of the counts.
//!
//! The rules come from reading a sample of findings by hand (EVALUATION.md): most findings that only looked alike to a
//! machine fitted one of them.

use crate::body::inside;
use std::collections::{BTreeMap, BTreeSet};

/// An author's choice: two elements alike are a label in a box, which is too little to share.
pub const MIN_ELEMENTS: usize = 3;

/// Files that mark a folder as a project of its own.
const MANIFESTS: &[&str] = &["package.json", "Cargo.toml", "pyproject.toml"];

/// Why copies in these files may have to stay copies, whatever they hold.
pub fn by_place(files: &[&str], known: &BTreeSet<String>) -> Option<&'static str> {
    let different: BTreeSet<&str> = files.iter().copied().collect();
    if different.len() < files.len() {
        return None;
    }
    let plain: BTreeSet<String> = files.iter().map(|file| without_versions(file)).collect();
    if plain.len() == 1 {
        return Some("versions of one file");
    }
    // Each template or example is a whole project that somebody copies out, so it cannot use a neighbour's code.
    let mut projects: BTreeMap<&str, usize> = BTreeMap::new();
    for file in files {
        *projects
            .entry(project_to_copy(file, known).unwrap_or(""))
            .or_default() += 1;
    }
    (projects.len() == files.len()).then_some("separate templates")
}

/// The template or example project a file is in: `templates/shop` for `templates/shop/src/a.ts`.
fn project_to_copy<'a>(file: &'a str, known: &BTreeSet<String>) -> Option<&'a str> {
    let mut start = 0;
    let mut inside = false;
    for (slash, _) in file.match_indices('/') {
        let folder = &file[..slash];
        if inside
            && MANIFESTS
                .iter()
                .any(|name| known.contains(&format!("{folder}/{name}")))
        {
            return Some(folder);
        }
        inside |= matches!(
            &file[start..slash],
            "template" | "templates" | "scaffold" | "scaffolds" | "example" | "examples"
        );
        start = slash + 1;
    }
    None
}

/// `api/v2/user_v2.py` as `api/user.py`, which is what the first version is often called.
fn without_versions(path: &str) -> String {
    let mut plain = String::new();
    let mut before = None;
    let mut rest = path;
    while let Some(c) = rest.chars().next() {
        plain.push(c);
        rest = &rest[c.len_utf8()..];
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        if c == 'v' && edge(before) {
            let after = rest.trim_start_matches(|c: char| c.is_ascii_digit());
            if after.len() < rest.len() && edge(after.chars().next()) {
                rest = after;
                plain.pop();
                plain.pop();
            }
        }
        before = Some(c);
    }
    plain
}

/// The longest function that counts as one short expression. An author's choice: those the readers turned down ran from
/// 5 to 9 lines, and longer ones hold whole screens and settings.
const SHORT: usize = 10;

/// Why functions that are not word for word the same may have nothing to share. `bodies` holds each one's lines of code.
pub fn by_content(bodies: &[Vec<String>]) -> Option<&'static str> {
    if bodies.iter().all(|body| is_drawing(&body.join("\n"))) {
        return Some("drawings");
    }
    let small = |body: &Vec<String>| {
        body.len() <= SHORT
            && tags(&body.join("\n")).count() < MIN_ELEMENTS
            && is_one_expression(body)
    };
    bodies.iter().all(small).then_some("one short expression")
}

/// The longest function, on average, that is too little to go by when the copies have different names. An author's
/// choice, after readers turned most of these down: small adapters, providers and constructors that follow one pattern.
const SMALL: usize = 12;

/// The fewest places that make a pattern. Of 69 smaller families read in the benchmark, 15 to 21 were real copies, too
/// many to set aside.
const PATTERN: usize = 5;

/// Why functions with these names and lengths may only follow the same pattern.
pub fn by_name(names: &[Option<String>], lines: usize) -> Option<&'static str> {
    let same = names.iter().all(|name| *name == names[0]);
    (!same && names.len() >= PATTERN && lines <= SMALL * names.len())
        .then_some("small, with different names")
}

/// The names of the elements a function writes, in order.
fn tags(text: &str) -> impl Iterator<Item = &str> {
    inside(text)
        .unwrap_or("")
        .split('<')
        .skip(1)
        .filter_map(|rest| {
            let end = rest
                .find(|c: char| !c.is_alphanumeric() && c != '.')
                .unwrap_or(rest.len());
            (end > 0 && rest.starts_with(|c: char| c.is_ascii_alphabetic())).then_some(&rest[..end])
        })
}

/// The outermost thing it draws is an SVG.
fn is_drawing(text: &str) -> bool {
    tags(text)
        .next()
        .is_some_and(|tag| tag.eq_ignore_ascii_case("svg"))
}

/// The body is a single call, value or piece of markup, so sharing it would replace one line with another.
fn is_one_expression(body: &[String]) -> bool {
    const BLOCKS: &[&str] = &["if", "for", "while", "try", "switch", "match", "with", "do"];
    const STARTS: &[&str] = &[
        "const ", "let ", "var ", "return", "throw ", "raise ", "yield ", "await ",
    ];
    let text = body.join("\n");
    let Some(inside) = inside(&text) else {
        return false;
    };
    let is_block = |line: &str| {
        BLOCKS.iter().any(|word| {
            line.strip_prefix(word)
                .is_some_and(|rest| rest.starts_with([' ', '(', ':', '{']))
        })
    };
    let lines: Vec<&str> = inside
        .lines()
        .map(str::trim)
        .filter(|line| {
            !matches!(*line, "" | "}")
                && !["//", "#", "/*", "*"]
                    .iter()
                    .any(|mark| line.starts_with(mark))
        })
        .collect();
    if lines.iter().any(|line| is_block(line)) {
        return false;
    }
    let ended = lines.iter().filter(|line| line.ends_with(';')).count();
    let statements = if ended > 0 {
        // Rust ends a body with a value that has no `;`.
        ended + usize::from(lines.last().is_some_and(|line| !line.ends_with(';')))
    } else {
        let starts =
            |line: &&&str| line.contains(" = ") || STARTS.iter().any(|word| line.starts_with(word));
        lines.iter().filter(starts).count()
    };
    statements <= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(file: &str, text: &str) -> Vec<String> {
        crate::body::code(file, &text.lines().collect::<Vec<_>>())
    }

    #[test]
    fn one_expression_is_told_from_real_work() {
        let one = |text: &str| is_one_expression(&code("a.ts", text));
        assert!(one("get ready(): boolean {\n  return this.flags.ready\n}"));
        assert!(one(
            "def find(db, id):\n    return db.query(User).filter(\n        User.id == id,\n    ).first()"
        ));
        assert!(one(
            "const Item = ({ a, ...props }) => (\n  <Menu.Item\n    className={a}\n    {...props}\n  />\n)"
        ));
        assert!(one("fn name(&self) -> &str {\n  &self.name\n}"));
        assert!(!one(
            "function save(key, value) {\n  try {\n    store.set(key, value)\n  } catch {}\n}"
        ));
        assert!(!one(
            "def number(x):\n    y = float(x)\n    return y if y == y else None"
        ));
        assert!(!one(
            "const f = async (a) => {\n  const b = await get(a)\n  return b.json()\n}"
        ));
    }

    #[test]
    fn only_small_functions_and_real_drawings_are_set_aside() {
        let reason = |text: &str| by_content(&[code("a.ts", text), code("a.ts", text)]);
        assert_eq!(
            reason("get ready() {\n  return this.flags.ready;\n}"),
            Some("one short expression")
        );
        assert_eq!(
            reason("const A = () => (\n  <div>\n    <Label>a</Label>\n    <Switch />\n  </div>\n)"),
            None
        );
        assert_eq!(
            reason(&format!(
                "const f = () => ({{\n{}}})",
                "  a: 1,\n".repeat(12)
            )),
            None
        );
        assert_eq!(
            reason(
                "const Icon = (p) => (\n  <svg {...p}>\n    <path d=\"M0 0\" />\n    <path d=\"M1 1\" />\n  </svg>\n)"
            ),
            Some("drawings")
        );
        assert_eq!(
            reason(
                "function B({ go }) {\n  const x = use();\n  return (\n    <button onClick={go}>\n      <svg><path /></svg>\n    </button>\n  );\n}"
            ),
            None
        );
    }

    #[test]
    fn many_small_functions_need_a_name_in_common() {
        let names = |list: &[&str]| -> Vec<Option<String>> {
            let name = |name: &&str| (!name.is_empty()).then(|| (*name).to_string());
            list.iter().map(name).collect()
        };
        let reason = Some("small, with different names");
        assert_eq!(by_name(&names(&["a", "a", "b", "c", "d"]), 60), reason);
        assert_eq!(by_name(&names(&["a", "a", "b", "c", "d"]), 61), None);
        assert_eq!(by_name(&names(&["a"; 5]), 15), None);
        // A few that look alike are more often copies than a pattern.
        assert_eq!(by_name(&names(&["a", "b", "c", "d"]), 12), None);
        // Callbacks have no names to tell apart.
        assert_eq!(by_name(&names(&[""; 5]), 15), None);
    }

    #[test]
    fn versions_of_one_file_and_separate_templates_are_known_by_their_paths() {
        assert_eq!(without_versions("api/v2/user_v12.py"), "api/user.py");
        assert_eq!(without_versions("src/v/a.ts"), "src/v/a.ts");
        assert_eq!(without_versions("dev/value2.ts"), "dev/value2.ts");
        let known: BTreeSet<String> = ["templates/a/package.json", "templates/b/package.json"]
            .map(String::from)
            .into();
        let reason = |files: &[&str]| by_place(files, &known);
        assert_eq!(
            reason(&["scopes.py", "scopes_v2.py"]),
            Some("versions of one file")
        );
        assert_eq!(
            reason(&["x/v1/a.ts", "x/v2/a.ts"]),
            Some("versions of one file")
        );
        assert_eq!(
            reason(&["templates/a/x.ts", "templates/b/x.ts"]),
            Some("separate templates")
        );
        assert_eq!(reason(&["templates/a/x.ts", "templates/a/y.ts"]), None);
        assert_eq!(
            reason(&["mail/templates/x.ts", "mail/templates/y.ts"]),
            None
        );
        assert_eq!(reason(&["a.ts", "a.ts"]), None);
    }
}
