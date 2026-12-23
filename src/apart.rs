//! Copies that are often fine as they are. They are listed apart, with the reason, and left out of the counts.
//!
//! The rules come from reading a sample of findings by hand (EVALUATION.md): most findings that only looked alike to a
//! machine fitted one of them.

use crate::body::{inside, strings_apart};
use crate::inventory::{Lang, past};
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

/// Why copies of a function may have to stay copies when all but one of them only show how something is used. An example
/// is there to be read by itself, and a starter becomes its solution by being written again.
pub fn by_example(files: &[&str]) -> Option<&'static str> {
    const WORDS: &[&str] = &[
        "demo",
        "demos",
        "example",
        "examples",
        "starter",
        "starters",
        "solution",
        "solutions",
    ];
    let shows = |file: &&&str| {
        let folder = file.rfind('/').map_or("", |slash| &file[..slash]);
        folder
            .split(['/', '-', '_', '.'])
            .any(|word| WORDS.iter().any(|known| word.eq_ignore_ascii_case(known)))
    };
    (files.iter().filter(shows).count() + 1 >= files.len()).then_some("demo or example code")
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

/// Why functions in these files, with these names, may have to be written once for each type.
/// `traits` says of each whether it stands in a Rust `impl Trait for Type`.
pub fn by_role(
    files: &[&str],
    names: &[Option<String>],
    traits: impl Fn(usize) -> bool,
) -> Option<&'static str> {
    let constructor = |(file, name): (&&str, &Option<String>)| {
        let end = file.rsplit('.').next().unwrap_or("");
        match name.as_deref() {
            Some("constructor") => {
                ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"].contains(&end)
            }
            Some("__init__") => end == "py",
            Some("__construct") => end == "php",
            Some("initialize") => end == "rb",
            Some("init") => end == "swift",
            Some("new") => end == "rs",
            _ => false,
        }
    };
    if files.iter().zip(names).all(constructor) {
        return Some("constructors");
    }
    let one_name = names[0].is_some() && names.iter().all(|name| *name == names[0]);
    (one_name && (0..files.len()).all(traits)).then_some("one trait method for each type")
}

/// Whether the function on this line, counted from 1, is written in a Rust `impl Trait for Type { … }`.
pub fn in_trait_impl(text: &str, line: usize) -> bool {
    let until: usize = text
        .split_inclusive('\n')
        .take(line - 1)
        .map(str::len)
        .sum();
    let mut open: Vec<bool> = Vec::new();
    // Where the item that may open a brace starts.
    let mut head = 0;
    let mut at = 0;
    while at < until {
        match text.as_bytes()[at] {
            b'{' => {
                let words: Vec<&str> = text[head..at].split_whitespace().collect();
                let starts = words
                    .iter()
                    .any(|word| *word == "impl" || word.starts_with("impl<"));
                open.push(starts && words.contains(&"for") && !words.contains(&"fn"));
                head = at + 1;
            }
            b'}' => {
                open.pop();
                head = at + 1;
            }
            b';' => head = at + 1,
            _ => {}
        }
        at = past(text, at, Lang::Rust);
    }
    open.last() == Some(&true)
}

/// Functions that do the same around another query. What they share is how the database is called.
pub fn by_query(files: &[&str], bodies: &[Vec<String>]) -> Option<&'static str> {
    let parts: Vec<(String, Vec<String>)> = files
        .iter()
        .zip(bodies)
        .map(|(file, body)| strings_apart(file, inside(&body.join("\n")).unwrap_or("")))
        .collect();
    // Two with the same query are copies, whatever the rest of the family asks for.
    let differ = |(at, (code, strings)): (usize, &(String, Vec<String>))| {
        parts[at + 1..].iter().all(|(other, texts)| {
            let mut pairs = strings.iter().zip(texts);
            other == code
                && texts.len() == strings.len()
                && pairs.any(|(a, b)| a != b && is_query(a) && is_query(b))
        })
    };
    parts
        .iter()
        .enumerate()
        .all(differ)
        .then_some("the same around another query")
}

/// Whether a string is SQL. `Select a file` is not.
fn is_query(text: &str) -> bool {
    let text = text.to_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty())
        .collect();
    let has = |word: &str| words.contains(&word);
    match words.first().copied().unwrap_or("") {
        "select" => has("from"),
        "update" => has("set"),
        "insert" | "replace" => has("into"),
        "delete" => has("from"),
        "with" => has("select"),
        "create" | "alter" | "drop" => has("table") || has("index") || has("view"),
        _ => false,
    }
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
    fn functions_written_once_for_each_type_are_known_by_their_role() {
        let some = |list: &[&str]| -> Vec<Option<String>> {
            list.iter().map(|name| Some((*name).to_string())).collect()
        };
        let role =
            |files: &[&str], names: &[&str], traits| by_role(files, &some(names), |_| traits);
        let constructors = Some("constructors");
        let both = ["constructor"; 2];
        assert_eq!(role(&["a.ts", "b.ts"], &both, false), constructors);
        assert_eq!(role(&["a.rs", "b.rs"], &["new"; 2], false), constructors);
        // In Go, `init` runs by itself and is no constructor.
        assert_eq!(role(&["a.go", "b.go"], &["init"; 2], false), None);
        assert_eq!(role(&["a.ts", "b.ts"], &["constructor", "b"], false), None);
        let method = Some("one trait method for each type");
        assert_eq!(role(&["a.rs", "b.rs"], &["fmt"; 2], true), method);
        assert_eq!(role(&["a.rs", "b.rs"], &["fmt", "run"], true), None);

        let text = "impl<T: for<'a> F<'a>> A<T> {\n  fn f() { r#\"{\"# }\n}\nfn g(a: impl B) { for x in a {\n    h()\n} }\nimpl fmt::Display for A {\n  type X = u8;\n  fn fmt() {}\n}\nfn i() {}\n";
        let inside: Vec<usize> = (1..=11).filter(|&line| in_trait_impl(text, line)).collect();
        assert_eq!(inside, [8, 9, 10]);
    }

    #[test]
    fn the_same_code_around_another_query_is_often_fine() {
        let run = |query: &str| {
            code(
                "a.ts",
                &format!("f(a) {{\n  const b = db.run('{query}')\n  return b\n}}"),
            )
        };
        let reason = |queries: &[&str]| {
            let bodies: Vec<Vec<String>> = queries.iter().map(|query| run(query)).collect();
            by_query(&vec!["a.ts"; bodies.len()], &bodies)
        };
        let (users, orders) = ("SELECT * FROM users", "select id from orders");
        assert_eq!(
            reason(&[users, orders]),
            Some("the same around another query")
        );
        // Two of the three ask the same.
        assert_eq!(reason(&[users, orders, users]), None);
        assert_eq!(reason(&["Select a file", "Select a folder"]), None);
        let other = code("a.ts", "f(a) {\n  return db.run('SELECT a FROM b')\n}");
        assert_eq!(by_query(&["a.ts"; 2], &[run(users), other]), None);
    }

    #[test]
    fn copies_that_only_show_how_something_is_used_are_often_fine() {
        let reason = Some("demo or example code");
        assert_eq!(by_example(&["starter/a.py", "solution/a.py"]), reason);
        assert_eq!(by_example(&["src/a.ts", "live-demo/a.ts"]), reason);
        // Two copies are in the product, whatever the third is.
        assert_eq!(by_example(&["src/a.ts", "src/b.ts", "examples/a.ts"]), None);
        assert_eq!(by_example(&["src/democracy/a.ts", "src/demo.ts"]), None);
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
