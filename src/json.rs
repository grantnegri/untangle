//! Reads `package.json` and `tsconfig.json`, and quotes strings for output.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    /// Numbers, booleans and null: nothing here needs their values.
    Other,
    Text(String),
    List(Vec<Json>),
    Map(BTreeMap<String, Json>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Map(map) => map.get(key),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn list(&self) -> &[Json] {
        match self {
            Self::List(list) => list,
            _ => &[],
        }
    }

    pub fn map(&self) -> impl Iterator<Item = (&String, &Json)> {
        match self {
            Self::Map(map) => Some(map),
            _ => None,
        }
        .into_iter()
        .flatten()
    }

    /// Every text inside.
    pub fn texts<'j>(&'j self, found: &mut Vec<&'j str>) {
        match self {
            Self::Text(text) => found.push(text),
            Self::List(list) => list.iter().for_each(|item| item.texts(found)),
            Self::Map(map) => map.values().for_each(|item| item.texts(found)),
            Self::Other => {}
        }
    }

    /// The first text inside, which is what `exports` and `imports` conditions lead to.
    pub fn first_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::List(list) => list.iter().find_map(Self::first_text),
            Self::Map(map) => map.values().find_map(Self::first_text),
            Self::Other => None,
        }
    }
}

/// Parse JSON, allowing the comments and trailing commas that `tsconfig.json` may have.
pub fn parse(text: &str) -> Option<Json> {
    let mut reader = Reader {
        text,
        at: if text.starts_with('\u{feff}') { 3 } else { 0 },
    };
    let value = reader.value(0)?;
    reader.blank();
    (reader.at == text.len()).then_some(value)
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn peek(&self) -> u8 {
        self.text.as_bytes().get(self.at).copied().unwrap_or(0)
    }

    fn blank(&mut self) {
        loop {
            let rest = &self.text[self.at..];
            if rest.starts_with("//") {
                self.at += rest.find('\n').unwrap_or(rest.len());
            } else if rest.starts_with("/*") {
                self.at += rest.find("*/").map_or(rest.len(), |end| end + 2);
            } else if matches!(self.peek(), b' ' | b'\t' | b'\r' | b'\n') {
                self.at += 1;
            } else {
                return;
            }
        }
    }

    /// `depth` stops a hostile file from exhausting the stack.
    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > 200 {
            return None;
        }
        self.blank();
        match self.peek() {
            b'"' => self.string().map(Json::Text),
            open @ (b'{' | b'[') => {
                self.at += 1;
                let (mut map, mut list) = (BTreeMap::new(), Vec::new());
                loop {
                    self.blank();
                    match self.peek() {
                        b'}' if open == b'{' => {
                            self.at += 1;
                            return Some(Json::Map(map));
                        }
                        b']' if open == b'[' => {
                            self.at += 1;
                            return Some(Json::List(list));
                        }
                        b',' => self.at += 1,
                        _ if open == b'{' => {
                            let key = self.string()?;
                            self.blank();
                            if self.peek() != b':' {
                                return None;
                            }
                            self.at += 1;
                            map.insert(key, self.value(depth + 1)?);
                        }
                        _ => list.push(self.value(depth + 1)?),
                    }
                }
            }
            _ => {
                let rest = &self.text[self.at..];
                let length = rest
                    .find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '+' | '.'))
                    .unwrap_or(rest.len());
                self.at += length;
                (length > 0).then_some(Json::Other)
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        if self.peek() != b'"' {
            return None;
        }
        self.at += 1;
        let mut out = String::new();
        loop {
            let c = self.text[self.at..].chars().next()?;
            self.at += c.len_utf8();
            match c {
                '"' => return Some(out),
                '\\' => {
                    let c = self.text[self.at..].chars().next()?;
                    self.at += c.len_utf8();
                    match c {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        'u' => {
                            let code =
                                u32::from_str_radix(self.text.get(self.at..self.at + 4)?, 16)
                                    .ok()?;
                            self.at += 4;
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
    }
}

/// A JSON string, safe inside a `<script>` element too.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '<' | '\u{2028}' | '\u{2029}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `[a,b]` from already written values.
pub fn list(items: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_tsconfig_with_comments_and_trailing_commas() {
        let read = parse("{ // paths\n \"a\": {\"@/*\": [\"src/*\",],}, /* x */ \"n\": -1.5e3, \"t\": \"q\\\"\\u0041\" }\n").unwrap();
        assert_eq!(
            read.get("a").unwrap().get("@/*").unwrap().list()[0].text(),
            Some("src/*")
        );
        assert_eq!(read.get("t").unwrap().text(), Some("q\"A"));
        assert_eq!(parse("{\"a\": 1"), None);
        assert_eq!(parse("{} x"), None);
    }

    #[test]
    fn quoted_text_cannot_close_a_script_element() {
        assert_eq!(quote("</script>\n\"\\"), "\"\\u003c/script>\\n\\\"\\\\\"");
    }
}
