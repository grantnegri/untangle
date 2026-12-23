//! What a function holds once its comments are gone, and whether that is anything to share.

use crate::inventory::{Lang, past};

/// How strings and comments are written there. Every language but two is read as if it were a script.
fn lang_of(file: &str) -> Lang {
    if [".py", ".rb"].iter().any(|end| file.ends_with(end)) {
        Lang::Python
    } else if file.ends_with(".rs") {
        Lang::Rust
    } else {
        Lang::Script
    }
}

/// The lines of a function that are code: no comments, docstring or blank lines, each without its indentation.
pub fn code(file: &str, lines: &[&str]) -> Vec<String> {
    let text = lines.join("\n");
    let lang = lang_of(file);
    let hash = lang == Lang::Python;
    let mut kept = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let comment = if hash {
            rest.starts_with('#')
        } else {
            rest.starts_with("//") || rest.starts_with("/*")
        };
        let next = past(&text, at, lang);
        if !comment {
            kept.push_str(&text[at..next]);
        }
        at = next;
    }
    let mut kept = trimmed(&kept).join("\n");
    if hash && let Some(body) = inside(&kept) {
        let start = kept.len() - body.trim_start().len();
        let quote = kept[start..].trim_start_matches(['r', 'R', 'u', 'U']);
        if quote.starts_with(['"', '\'']) {
            let end = past(&kept, kept.len() - quote.len(), lang);
            // A string that is the whole statement, not the start of an expression.
            if kept[end..].is_empty() || kept[end..].starts_with('\n') {
                kept.replace_range(start..end, "");
            }
        }
    }
    trimmed(&kept)
}

/// The code without blanks and with every string emptied, and the strings in order.
pub fn strings_apart(file: &str, code: &str) -> (String, Vec<String>) {
    let lang = lang_of(file);
    let (mut plain, mut strings) = (String::new(), Vec::new());
    let mut at = 0;
    while at < code.len() {
        let next = past(code, at, lang);
        let part = &code[at..next];
        if part.len() > 1 && part.ends_with(['"', '\'', '`', '#']) {
            plain.push('"');
            strings.push(part.to_string());
        } else {
            plain.push_str(part.trim());
        }
        at = next;
    }
    (plain, strings)
}

fn trimmed(text: &str) -> Vec<String> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.map(str::to_string).collect()
}

/// What stands between a function's own braces, or after its `=>` or `:`.
pub fn inside(text: &str) -> Option<&str> {
    let mut depth = 0_i32;
    for (at, c) in text.char_indices() {
        let rest = &text[at + c.len_utf8()..];
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '{' if depth <= 0 => return Some(rest),
            ':' if depth <= 0 && rest.starts_with('\n') => return Some(rest),
            '=' if depth <= 0 && rest.starts_with('>') => {
                let rest = rest[1..].trim_start();
                return Some(rest.strip_prefix('{').unwrap_or(rest));
            }
            _ => {}
        }
    }
    None
}

/// The body is empty, gives back a fixed value or one of its own parameters, says that it is not written yet, or only
/// hands its parameters to another function. Two of those have nothing in them that was written twice.
pub fn does_nothing(code: &[String]) -> bool {
    let text = code.join("\n");
    let Some(inside) = inside(&text) else {
        return false;
    };
    let head = &text[..text.len() - inside.len()];
    let mut body = inside.trim();
    if head.ends_with('{') {
        body = body.trim_end_matches([';', ')', ',']).trim_end();
        body = body.strip_suffix('}').unwrap_or(body).trim_end();
    }
    body = body.trim_end_matches(';').trim_end();
    for word in ["return", "await", "void"] {
        if let Some(rest) = body.strip_prefix(word)
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            body = rest.trim_start();
        }
    }
    for end in ["?", ".await"] {
        body = body.strip_suffix(end).unwrap_or(body);
    }
    const FIXED: &[&str] = &[
        "",
        "pass",
        "...",
        "None",
        "null",
        "nil",
        "undefined",
        "true",
        "false",
        "True",
        "False",
        "0",
        "\"\"",
        "''",
        "[]",
        "{}",
        "()",
        "nullptr",
    ];
    const UNWRITTEN: &[&str] = &[
        "raise NotImplementedError",
        "throw new NotImplemented",
        "unimplemented!",
        "todo!",
    ];
    FIXED.contains(&body)
        || UNWRITTEN.iter().any(|start| body.starts_with(start))
        || is_own(body, head) && !body.contains('.')
        || hands_on(body, head)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

/// A bare name that the head of the function has too.
fn is_own(name: &str, head: &str) -> bool {
    !name.is_empty() && name.chars().all(is_word) && head.split(|c| !is_word(c)).any(|w| w == name)
}

/// `callee(a, b)` and nothing else, where `a` and `b` are parameters, passed on as they came.
fn hands_on(body: &str, head: &str) -> bool {
    let body = body.strip_prefix("super()").map_or(body, |rest| rest);
    let Some((callee, rest)) = body.split_once('(') else {
        return false;
    };
    let Some(arguments) = rest.strip_suffix(')') else {
        return false;
    };
    let path = |c| is_word(c) || matches!(c, '.' | ':' | '?' | '!' | '#');
    let callee_is_plain = callee.chars().any(is_word) && callee.chars().all(path);
    callee_is_plain
        && arguments
            .split(',')
            .map(str::trim)
            .filter(|argument| !argument.is_empty())
            .all(|argument| {
                let value = match argument.split_once('=') {
                    Some((name, value)) if name.trim().chars().all(is_word) => value,
                    _ => argument,
                };
                let value = value.trim().trim_start_matches(['*', '&', '.']);
                let value = value.strip_suffix("...").unwrap_or(value);
                is_own(value, head)
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(file: &str, text: &str) -> Vec<String> {
        code(file, &text.lines().collect::<Vec<_>>())
    }

    #[test]
    fn only_code_is_left() {
        assert_eq!(
            lines(
                "a.py",
                "def f(a):  # why\n    r'''Says.\n\n    # more\n    '''\n    # note\n    return a + '#'\n"
            ),
            ["def f(a):", "return a + '#'"]
        );
        assert_eq!(
            lines("a.py", "def f():\n    'a'.join(b)\n"),
            ["def f():", "'a'.join(b)"]
        );
        assert_eq!(
            lines("a.ts", "f() {\n  /* a\n b */ go('//')\n\n  // c\n}"),
            ["f() {", "go('//')", "}"]
        );
        assert_eq!(
            lines("a.rs", "fn f<'a>() {\n  '\"' // c\n}"),
            ["fn f<'a>() {", "'\"'", "}"]
        );
    }

    #[test]
    fn a_body_that_only_hands_on_is_told_from_one_that_works() {
        for (file, text) in [
            ("a.py", "def f(self, a):\n    \"\"\"Hook.\"\"\"\n    pass"),
            (
                "a.py",
                "async def f(self, ctx, *, handler):\n    return handler",
            ),
            (
                "a.py",
                "def f(cls, data):\n    '''Reads.'''\n    return make(cls, data)",
            ),
            (
                "a.py",
                "def f(self, a, **more):\n    super().__init__(a=a, **more)",
            ),
            (
                "a.py",
                "def f(self):\n    raise NotImplementedError('later')",
            ),
            (
                "a.ts",
                "async f(a: A, ...b: B[]): Promise<C> {\n  return await this.inner.f(a, ...b);\n}",
            ),
            ("a.ts", "const f = (a) => g(a)"),
            ("a.ts", "function f() {\n  // nothing\n}"),
            (
                "a.go",
                "func (s *S) F(ctx Ctx, a ...A) error {\n\treturn s.db.F(ctx, a...)\n}",
            ),
            (
                "a.rs",
                "async fn f(&self, a: &A) -> R {\n    self.inner.f(a).await\n}",
            ),
        ] {
            assert!(does_nothing(&lines(file, text)), "{text}");
        }
        for (file, text) in [
            ("a.py", "def f(self, a):\n    return make(a, 'fixed')"),
            ("a.py", "def f(a):\n    b = make(a)\n    return b"),
            ("a.ts", "f(a) {\n  g(a)\n  h(a)\n}"),
            ("a.ts", "f(a) {\n  return g(h(a))\n}"),
            ("a.ts", "f(a) {\n  return a + 1\n}"),
            (
                "a.go",
                "func F(a A) error {\n\tif a == nil {\n\t\treturn nil\n\t}\n\treturn g(a)\n}",
            ),
        ] {
            assert!(!does_nothing(&lines(file, text)), "{text}");
        }
    }
}
