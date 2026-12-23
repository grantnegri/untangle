//! What a reader needs to recognise a component without opening it: what it draws, what it takes, how many files use it,
//! and one place that does.
//!
//! These are facts from the code. Nothing here says which components belong together.

use crate::files::{Lines, Repo, is_product, parallel};
use crate::imports::{Project, SCRIPTS, script_parts, without_ending};
use crate::inventory::{
    Entry, Inventory, Lang, blank, closed, is_name, names_in_braces, past, type_end, word,
};
use crate::script::{self, Element};
use crate::users::PLATFORMS;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Part {
    /// The elements, nested: `a>(b+c)` is an `a` around a `b` and a `c`, `b*3` is three of them, and ` | ` stands between
    /// parts that are drawn apart, as by an early `return`. Empty when the markup can't be read.
    pub draws: String,
    /// Prop names, `?` behind an optional one. `...Name` stands for all that a type from elsewhere adds. `None` when the
    /// code does not say.
    pub props: Option<Vec<String>>,
    /// Files that use it, its own among them when another part of that file does. Tests and stories do not count.
    pub used_in: usize,
    /// One of those places, as `file:line`.
    pub used_at: Option<String>,
}

/// A name that a file takes from another one, or hands on from it.
struct Binding {
    local: String,
    /// The name in the other file: `default`, or `*` for all of it.
    name: String,
    to: String,
    /// `export … from`, which uses nothing by itself.
    handed_on: bool,
    at: usize,
}

struct Source {
    text: String,
    lines: Lines,
    trees: Vec<Element>,
    bindings: Vec<Binding>,
}

/// One for each entry of the inventory, `None` for functions.
pub fn read(repo: &Repo, project: &Project, inventory: &Inventory) -> Vec<Option<Part>> {
    let entries = &inventory.entries;
    let mut own: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (at, entry) in entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.component)
    {
        own.entry(entry.file.as_str()).or_default().push(at);
    }
    let mut parts: Vec<Option<Part>> = vec![None; entries.len()];
    if own.is_empty() {
        return parts;
    }
    let files: Vec<&str> = repo
        .with_extension(SCRIPTS)
        .into_iter()
        .filter(|file| is_product(file))
        .collect();
    let read = parallel(&files, |file| source(repo, project, file));
    let sources: HashMap<&str, Source> = files
        .iter()
        .zip(read)
        .filter_map(|(file, source)| Some((*file, source?)))
        .collect();
    for (file, own) in &own {
        let Some(source) = sources.get(file) else {
            continue;
        };
        for &at in own {
            let entry = &entries[at];
            let inside = |element: &&Element| {
                let line = source.lines.at(element.start);
                (entry.line..=entry.end_line).contains(&line)
            };
            let drawn: Vec<String> = source.trees.iter().filter(inside).map(outline).collect();
            parts[at] = Some(Part {
                draws: if drawn.is_empty() {
                    made_of(&entry.signature)
                } else {
                    drawn.join(" | ")
                },
                props: props(&source.text, &entry.signature),
                ..Part::default()
            });
        }
    }

    let mut versions: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for file in &files {
        let version = versions.entry(without_platform(file)).or_default();
        version.push(file);
    }
    let code = Code {
        entries,
        sources,
        own,
        versions,
    };
    // For each component, the files that use it, each with the first place and whether it is drawn there.
    let mut used: BTreeMap<usize, BTreeMap<&str, (bool, usize)>> = BTreeMap::new();
    let found = parallel(&files, |file| {
        let mut found = Vec::new();
        if let Some(source) = code.sources.get(file) {
            uses(file, &code, source, &mut found);
        }
        found
    });
    for (file, found) in files.iter().zip(found) {
        for (component, drawn, line) in found {
            let place = used.entry(component).or_default().entry(file);
            let place = place.or_insert((drawn, line));
            if drawn && !place.0 {
                *place = (drawn, line);
            }
        }
    }
    // `rail.web.tsx` and `rail.tsx` are one component to those who use it: the bundler picks the file.
    let mut twins: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for &at in code.own.values().flatten() {
        let entry = &entries[at];
        let version = (without_platform(&entry.file), entry.name.as_str());
        twins.entry(version).or_default().push(at);
    }
    for twins in twins.values().filter(|twins| twins.len() > 1) {
        let mut all: BTreeMap<&str, (bool, usize)> = BTreeMap::new();
        for places in twins.iter().filter_map(|at| used.get(at)) {
            all.extend(places);
        }
        for &at in twins {
            used.insert(at, all.clone());
        }
    }
    for (component, places) in used.into_iter().filter(|(_, places)| !places.is_empty()) {
        let Some(part) = &mut parts[component] else {
            continue;
        };
        part.used_in = places.len();
        // Best a place in another file that draws it.
        let home = entries[component].file.as_str();
        part.used_at = places
            .iter()
            .max_by_key(|(file, (drawn, _))| (**file != home, *drawn, std::cmp::Reverse(**file)))
            .map(|(file, (_, line))| format!("{file}:{line}"));
    }
    parts
}

/// `a/rail` for `a/rail.web.tsx` and for `a/rail.tsx`.
pub fn without_platform(file: &str) -> &str {
    let path = without_ending(file);
    match path.rsplit_once('.') {
        Some((base, version)) if PLATFORMS.contains(&version) => base,
        _ => path,
    }
}

fn has_markup(file: &str) -> bool {
    [".tsx", ".jsx", ".js", ".mjs", ".cjs"]
        .iter()
        .any(|end| file.ends_with(end))
}

fn source(repo: &Repo, project: &Project, file: &str) -> Option<Source> {
    let text = repo.text(file)?;
    let mut trees = Vec::new();
    let mut bindings = Vec::new();
    for (offset, part) in script_parts(file, &text) {
        let read = script::read(part, has_markup(file));
        trees.extend(read.trees.into_iter().map(|tree| tree.root));
        for import in read.imports.iter().filter(|import| !import.types_only) {
            let named = clause(part, import.at);
            if named.is_empty() {
                continue;
            }
            let Some(to) = project.leads_to(file, &import.specifier) else {
                continue;
            };
            let handed_on = part[import.at..].starts_with("export");
            bindings.extend(named.into_iter().map(|(name, local)| Binding {
                local,
                name,
                to: to.clone(),
                handed_on,
                at: offset + import.at,
            }));
        }
    }
    let lines = Lines::new(&text);
    Some(Source {
        text,
        lines,
        trees,
        bindings,
    })
}

/// The names in `import a, { b as c } from`, `export * from` or `import(…)` at `at`: in the other file, and here.
/// A dynamic import has no name here.
pub fn clause(text: &str, at: usize) -> Vec<(String, String)> {
    let (first, end) = word(text, at);
    let mut at = blank(text, end);
    if first == "import" && text[at..].starts_with('(') {
        // `import('./a').then((m) => ({ default: m.Card }))` or `.then((m) => m.Card)`
        let end = closed(text, at, Lang::Script).unwrap_or(text.len());
        let next = blank(text, end);
        let name = text[next..]
            .starts_with(".then(")
            .then(|| closed(text, next + 5, Lang::Script))
            .flatten()
            .and_then(|end| {
                let (_, given) = text[next..end].split_once("=>")?;
                let (_, name) = given.rsplit_once('.')?;
                Some(word(name, 0).0.to_string())
            })
            .filter(|name| !name.is_empty());
        return vec![(name.unwrap_or("default".to_string()), String::new())];
    }
    let mut found = Vec::new();
    if !matches!(first, "import" | "export") {
        return found;
    }
    while at < text.len() {
        let rest = &text[at..];
        if rest.starts_with('{') {
            found.extend(names_in_braces(text, at));
            let Some(end) = closed(text, at, Lang::Script) else {
                break;
            };
            at = blank(text, end);
        } else if rest.starts_with('*') {
            at = blank(text, at + 1);
            let (next, end) = word(text, at);
            if next == "as" {
                let (name, end) = word(text, blank(text, end));
                found.push(("*".to_string(), name.to_string()));
                at = blank(text, end);
            } else {
                found.push(("*".to_string(), String::new()));
            }
        } else if rest.starts_with(',') {
            at = blank(text, at + 1);
        } else {
            let (name, end) = word(text, at);
            if name.is_empty() || name == "from" {
                break;
            }
            found.push(("default".to_string(), name.to_string()));
            at = blank(text, end);
        }
    }
    found
}

/// All that is needed to follow a name to its component.
struct Code<'a> {
    entries: &'a [Entry],
    sources: HashMap<&'a str, Source>,
    /// The components of each file.
    own: BTreeMap<&'a str, Vec<usize>>,
    /// Files that are one module on different platforms.
    versions: BTreeMap<&'a str, Vec<&'a str>>,
}

/// The component that `name` of `file` stands for, through files that only hand it on.
fn resolve(code: &Code, file: &str, name: &str, hops: usize) -> Option<usize> {
    let source = code.sources.get(file)?;
    let here = code.own.get(file).map_or(&[][..], Vec::as_slice);
    let entry = |at: usize| &code.entries[at];
    let named = |name: &str| here.iter().copied().find(|&at| entry(at).name == name);
    if name == "default" {
        if let Some(found) = default_names(&source.text).into_iter().find_map(named) {
            return Some(found);
        }
        // A Vue or Svelte file, or a default without a name, is listed under the name of its file.
        let single = [".vue", ".svelte"].iter().any(|end| file.ends_with(end));
        if let [only] = here
            && (single || source.text.contains("export default"))
        {
            return Some(*only);
        }
    } else if let Some(found) = named(name).filter(|&at| entry(at).exported) {
        return Some(found);
    }
    if hops == 0 {
        return None;
    }
    let follow = |binding: &Binding, name: &str| resolve(code, &binding.to, name, hops - 1);
    let mut bound = source
        .bindings
        .iter()
        .filter(|binding| binding.local == name && binding.name != "*");
    let mut found = bound.find_map(|binding| follow(binding, &binding.name));
    // `export *` leaves the default out.
    if found.is_none() && name != "default" {
        let mut all = source
            .bindings
            .iter()
            .filter(|binding| binding.handed_on && binding.name == "*" && binding.local.is_empty());
        found = all.find_map(|binding| follow(binding, name));
    }
    // `rail.ts` can be an empty stand-in for the `rail.web.tsx` that draws.
    found.or_else(|| {
        let others = code.versions.get(without_platform(file))?;
        let mut others = others.iter().filter(|other| **other != file);
        others.find_map(|other| resolve(code, other, name, 0))
    })
}

/// The names in `export default …`, outermost first: `memo` and `Card` for `memo(Card)`.
fn default_names(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices("export default") {
        let rest = text[at + 14..].lines().next().unwrap_or("");
        let words = rest.split(|c| !is_name(c)).filter(|word| !word.is_empty());
        found.extend(words.take(6));
    }
    for (at, _) in text.match_indices(" as default") {
        found.extend(text[..at].rsplit(|c| !is_name(c)).next());
    }
    found
}

/// Every component `file` uses: which, whether it draws it, and the line.
fn uses(file: &str, code: &Code, source: &Source, found: &mut Vec<(usize, bool, usize)>) {
    /// More files than this that only hand a name on, one after the other, is no code anyone wrote.
    const HOPS: usize = 8;
    let mut tags: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut next: Vec<&Element> = source.trees.iter().collect();
    while let Some(element) = next.pop() {
        tags.entry(element.tag.as_str())
            .or_default()
            .push(element.start);
        next.extend(&element.children);
    }
    let line = |at: usize| source.lines.at(at);
    for &at in code.own.get(file).into_iter().flatten() {
        let entry = &code.entries[at];
        // Another component of the file draws it. By itself it may only repeat.
        let places = tags
            .get(entry.name.as_str())
            .into_iter()
            .flatten()
            .map(|at| line(*at));
        let outside = places.filter(|line| !(entry.line..=entry.end_line).contains(line));
        if let Some(line) = outside.min() {
            found.push((at, true, line));
        }
    }
    for binding in source.bindings.iter().filter(|binding| !binding.handed_on) {
        let to = |name: &str| resolve(code, &binding.to, name, HOPS);
        if binding.local.is_empty() {
            if let Some(component) = to(&binding.name) {
                found.push((component, false, line(binding.at)));
            }
            continue;
        }
        // `<Dialog.Title>` belongs to `Dialog`, or is the `Title` of a file imported as `Dialog`.
        let drawn = tags.iter().filter_map(|(tag, at)| {
            let rest = tag.strip_prefix(binding.local.as_str())?;
            (rest.is_empty() || rest.starts_with('.')).then(|| (&rest[rest.len().min(1)..], at))
        });
        if binding.name == "*" {
            for (name, at) in drawn {
                if let Some(component) = to(name) {
                    found.push((component, true, line(*at.iter().min().expect("a place"))));
                }
            }
            continue;
        }
        let Some(component) = to(&binding.name) else {
            continue;
        };
        if let Some(at) = drawn.flat_map(|(_, at)| at).min() {
            found.push((component, true, line(*at)));
        } else if let Some((drawn, at)) = mention(file, &source.text, binding) {
            found.push((component, drawn, line(at)));
        }
    }
}

/// Where a name is used without being a tag this tool read: in the template of a Vue or Svelte file, or as a value.
fn mention(file: &str, text: &str, binding: &Binding) -> Option<(bool, usize)> {
    let whole = |at: usize, name: &str| {
        !text[..at].ends_with(|c| is_name(c) || c == '.')
            && !text[at + name.len()..].starts_with(|c| is_name(c) || c == '-')
    };
    let name = binding.local.as_str();
    if [".vue", ".svelte"].iter().any(|end| file.ends_with(end)) {
        let mut kebab = String::new();
        for c in name.chars() {
            if c.is_uppercase() && !kebab.is_empty() {
                kebab.push('-');
            }
            kebab.extend(c.to_lowercase());
        }
        for name in [name, &kebab] {
            let tag = format!("<{name}");
            let mut places = text.match_indices(&tag).map(|(at, _)| at + 1);
            if let Some(at) = places.find(|&at| whole(at, name)) {
                return Some((true, at));
            }
        }
    }
    let import = binding.at..closing(text, binding.at);
    text.match_indices(name)
        .map(|(at, _)| at)
        .filter(|at| !import.contains(at) && whole(*at, name))
        .find(|at| {
            let start = text[..*at].rfind('\n').map_or(0, |end| end + 1);
            let before = text[start..*at].trim_start();
            !before.starts_with(['*', '/'])
                && !before.contains("//")
                && !before.starts_with("import")
        })
        .map(|at| (false, at))
}

/// Behind the clause of an import: at its `from`.
fn closing(text: &str, at: usize) -> usize {
    text[at..].find("from").map_or(text.len(), |end| at + end)
}

fn outline(element: &Element) -> String {
    let drawn: Vec<String> = element
        .children
        .iter()
        .map(outline)
        .filter(|drawn| !drawn.is_empty())
        .collect();
    let mut groups: Vec<(String, usize)> = Vec::new();
    for drawn in drawn {
        match groups.last_mut() {
            Some((last, times)) if *last == drawn => *times += 1,
            _ => groups.push((drawn, 1)),
        }
    }
    let many = groups.len() > 1;
    let inside: Vec<String> = groups
        .into_iter()
        .map(|(drawn, times)| {
            // `>` reaches to the end of its group, so a nested one needs brackets beside others.
            let nested = drawn.contains('>') && !(drawn.starts_with('(') && drawn.ends_with(')'));
            let drawn = if nested && (many || times > 1) || times > 1 && drawn.contains('+') {
                format!("({drawn})")
            } else {
                drawn
            };
            if times > 1 {
                format!("{drawn}*{times}")
            } else {
                drawn
            }
        })
        .collect();
    let inside = inside.join("+");
    let kind = element
        .values
        .iter()
        .find(|(name, _)| *name == "type" && element.tag == "input");
    let tag = kind.map_or(element.tag.clone(), |(_, kind)| {
        format!("{}[{kind}]", element.tag)
    });
    match (tag.is_empty(), inside.is_empty()) {
        (true, _) if many => format!("({inside})"),
        (true, _) => inside,
        (_, true) => tag,
        _ if many => format!("{tag}>({inside})"),
        _ => format!("{tag}>{inside}"),
    }
}

/// What a component without markup of its own stands for: `div` for `styled.div`, `Dialog.Root` for `Box = Dialog.Root`.
fn made_of(signature: &str) -> String {
    let Some((_, value)) = signature.split_once(" = ") else {
        return String::new();
    };
    let value = value.trim();
    let made = if let Some(tag) = value.strip_prefix("styled.") {
        tag
    } else if let Some(inside) = value.strip_prefix("styled(") {
        inside
    } else if value.chars().all(|c| is_name(c) || c == '.') {
        value
    } else {
        return String::new();
    };
    made.split(|c| !is_name(c) && c != '.')
        .next()
        .unwrap_or("")
        .to_string()
}

/// `text` cut at each `mark` outside brackets, strings and comments.
fn split(text: &str, mark: char) -> Vec<&str> {
    let mut found = Vec::new();
    let (mut start, mut at) = (0, 0);
    while let Some(c) = text[at..].chars().next() {
        if c == mark {
            found.push(text[start..at].trim());
            at += 1;
            start = at;
        } else if matches!(c, '(' | '[' | '{' | '<') {
            at = closed(text, at, Lang::Script).unwrap_or(text.len());
        } else if text[at..].starts_with("=>") {
            at += 2;
        } else {
            at = past(text, at, Lang::Script);
        }
    }
    found.push(text[start..].trim());
    found.retain(|part| !part.is_empty());
    found
}

/// The type arguments of the first `name<…>` in `text`.
fn arguments<'t>(text: &'t str, name: &str) -> Option<Vec<&'t str>> {
    let at =
        text.match_indices(name).map(|(at, _)| at).find(|&at| {
            !text[..at].ends_with(is_name) && text[at + name.len()..].starts_with('<')
        })? + name.len();
    let end = closed(text, at, Lang::Script)?;
    Some(split(&text[at + 1..end - 1], ','))
}

/// The names of a component's props, from its signature and the types written in the same file.
fn props(text: &str, signature: &str) -> Option<Vec<String>> {
    let mut found: Vec<String> = Vec::new();
    let mut known = false;
    let mut add_type = |of: &str, found: &mut Vec<String>| {
        known = true;
        members(text, of, 0, found);
    };
    let mut pattern = "";
    if let Some((_, call)) = signature.split_once("defineProps") {
        if let Some(of) = arguments(signature, "defineProps").and_then(|list| list.first().copied())
        {
            add_type(of, &mut found);
        } else {
            let end = closed(call, 0, Lang::Script)?;
            let inside = call[1..end - 1].trim();
            let inside = inside
                .strip_prefix(['{', '['])
                .and_then(|rest| rest.strip_suffix(['}', ']']))?;
            known = true;
            found.extend(split(inside, ',').into_iter().map(|item| {
                let name = item.trim_matches(|c| matches!(c, '\'' | '"'));
                name.split([':', '\'', '"'])
                    .next()
                    .unwrap_or(name)
                    .trim()
                    .to_string()
            }));
        }
    } else if signature.contains("$props()") {
        let start = signature.find('{')?;
        let end = closed(signature, start, Lang::Script)?;
        pattern = &signature[start..end];
        if let Some(of) = signature[end..].trim_start().strip_prefix(':') {
            add_type(of.split(" = $props").next().unwrap_or(of), &mut found);
        }
    } else {
        let listed = [
            ("FC", 0),
            ("FunctionComponent", 0),
            ("forwardRef", 1),
            ("memo", 0),
            ("Component", 0),
            ("PureComponent", 0),
        ]
        .iter()
        .find_map(|(name, at)| arguments(signature, name)?.get(*at).copied());
        if let Some(of) = listed {
            add_type(of, &mut found);
        }
        let parameter = parameters(signature);
        let first = parameter.and_then(|inside| split(inside, ',').first().copied());
        if parameter.is_some_and(|inside| inside.trim().is_empty()) && listed.is_none() {
            return Some(Vec::new());
        }
        if let Some(first) = first {
            let end = if first.starts_with('{') {
                closed(first, 0, Lang::Script)?
            } else {
                word(first, 0).1
            };
            if first.starts_with('{') {
                pattern = &first[..end];
            }
            let rest = first[end..].trim_start_matches('?').trim_start();
            if let Some(of) = rest.strip_prefix(':') {
                add_type(split(of, '=').first().copied().unwrap_or(of), &mut found);
            }
        }
    }
    if let Some(inside) = pattern
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
    {
        for item in split(inside, ',') {
            let name = item.trim_matches('"');
            let name = if let Some(rest) = name.strip_prefix("...") {
                // The type says what the rest is.
                if known {
                    continue;
                }
                format!("...{}", word(rest, 0).0)
            } else {
                name.split([':', '=', '"'])
                    .next()
                    .unwrap_or(name)
                    .trim()
                    .to_string()
            };
            let same = |known: &String| known.trim_end_matches('?') == name;
            if !name.is_empty() && !found.iter().any(same) {
                found.push(name);
            }
        }
        known = true;
    }
    known.then_some(found)
}

/// What stands between the brackets of the function itself, past any `memo(` or `forwardRef(` around it.
fn parameters(signature: &str) -> Option<&str> {
    let mut at = 0;
    while let Some(c) = signature[at..].chars().next() {
        match c {
            '(' => match closed(signature, at, Lang::Script) {
                Some(end) => return Some(&signature[at + 1..end - 1]),
                // A call that goes on behind the signature.
                None => at += 1,
            },
            '<' | '{' | '[' => at = closed(signature, at, Lang::Script)?,
            _ => at += c.len_utf8(),
        }
    }
    None
}

/// Add the members of a type to `found`: its own, those of types in the same file, and `...Name` for any other.
fn members(text: &str, of: &str, depth: usize, found: &mut Vec<String>) {
    /// Types that build on each other further than this may go round in a circle.
    const DEPTH: usize = 6;
    let mut add = |name: String| {
        let plain = |name: &str| name.trim_end_matches('?').to_string();
        if !found.iter().any(|known| plain(known) == plain(&name)) {
            found.push(name);
        }
    };
    let of = of.trim().trim_start_matches(['|', '&']).trim();
    let parts: Vec<&str> = split(of, '&')
        .into_iter()
        .flat_map(|part| split(part, '|'))
        .collect();
    if parts.len() > 1 {
        for part in parts {
            members(text, part, depth + 1, found);
        }
        return;
    }
    if of.starts_with('(') && of.ends_with(')') {
        members(text, &of[1..of.len() - 1], depth, found);
    } else if of.starts_with('{') {
        for name in fields(of) {
            add(name);
        }
    } else if !of.is_empty() && of != "any" && of != "object" && of != "unknown" {
        let short = of.trim_start_matches("React.");
        for around in ["PropsWithChildren", "Readonly", "Required", "Partial"] {
            if short.starts_with(around)
                && let Some(inside) = arguments(short, around)
            {
                for inside in inside {
                    members(text, inside, depth + 1, found);
                }
                if around == "PropsWithChildren"
                    && !found.iter().any(|name| name.starts_with("children"))
                {
                    found.push("children?".to_string());
                }
                return;
            }
        }
        let (name, end) = word(of, 0);
        let declared = (depth < DEPTH && !of[end..].starts_with('.'))
            .then(|| type_here(text, name))
            .flatten();
        if let Some((bases, own)) = declared {
            if !own.is_empty() {
                members(text, own, depth + 1, found);
            }
            for base in bases {
                members(text, base, depth + 1, found);
            }
        } else {
            add(format!(
                "...{}",
                of.split_whitespace().collect::<Vec<_>>().join(" ")
            ));
        }
    }
}

/// `interface Name extends A, B { … }` or `type Name = …` in this file: what it extends, and its own part.
fn type_here<'t>(text: &'t str, name: &str) -> Option<(Vec<&'t str>, &'t str)> {
    for kind in ["interface", "type"] {
        for (at, _) in text.match_indices(kind) {
            if text[..at].ends_with(is_name) {
                continue;
            }
            let next = blank(text, at + kind.len());
            let (found, end) = word(text, next);
            if found != name || next == at + kind.len() {
                continue;
            }
            let mut end = blank(text, end);
            if text[end..].starts_with('<') {
                end = blank(text, closed(text, end, Lang::Script)?);
            }
            if kind == "interface" {
                // `extends Base<{ a: B }> {` has a brace of its own.
                let mut here = end;
                while here < text.len() && !text[here..].starts_with('{') {
                    here = if text[here..].starts_with('<') {
                        closed(text, here, Lang::Script)?
                    } else {
                        past(text, here, Lang::Script)
                    };
                }
                let open = here;
                let bases = text[end..open].trim().strip_prefix("extends").unwrap_or("");
                return Some((
                    split(bases, ','),
                    &text[open..closed(text, open, Lang::Script)?],
                ));
            }
            if let Some(rest) = text[end..].strip_prefix('=') {
                let start = text.len() - rest.len();
                return Some((Vec::new(), &text[start..whole_type(text, start)]));
            }
        }
    }
    None
}

/// The end of a type, `=>` in it included.
fn whole_type(text: &str, at: usize) -> usize {
    let mut end = type_end(text, at);
    while text[end..].starts_with("=>") {
        end = type_end(text, end + 2);
    }
    end
}

/// The names in `{ a: A; b?: B; c(): void }`.
fn fields(of: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut at = 1;
    loop {
        at = blank(of, at);
        let Some(first) = of[at..].chars().next() else {
            return found;
        };
        match first {
            '}' => return found,
            ';' | ',' => {
                at += 1;
                continue;
            }
            '[' => match closed(of, at, Lang::Script) {
                Some(end) => at = end,
                None => return found,
            },
            _ => {
                let quoted = matches!(first, '"' | '\'');
                let (name, mut end) = if quoted {
                    let end = past(of, at, Lang::Script);
                    (of[at..end].trim_matches(first), end)
                } else {
                    word(of, at)
                };
                if name.is_empty() {
                    return found;
                }
                let next = blank(of, end);
                if name == "readonly"
                    && of[next..].starts_with(|c| is_name(c) || matches!(c, '"' | '\''))
                {
                    at = next;
                    continue;
                }
                end = next;
                let optional = of[end..].starts_with('?');
                found.push(format!("{name}{}", if optional { "?" } else { "" }));
                at = end + usize::from(optional);
            }
        }
        // Past the parameters of a method, and the type.
        at = blank(of, at);
        if of[at..].starts_with('<') || of[at..].starts_with('(') {
            let Some(end) = closed(of, at, Lang::Script) else {
                return found;
            };
            at = blank(of, end);
            if of[at..].starts_with('(') {
                at = blank(of, closed(of, at, Lang::Script).unwrap_or(of.len()));
            }
        }
        if of[at..].starts_with(['?', ':']) {
            at = whole_type(of, at + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_shows_what_is_nested_in_what() {
        let draws = |text: &str| outline(&script::read(text, true).trees[0].root);
        assert_eq!(
            draws("const A = () => <a><b/><c><d/><e/></c><f>{x.map(() => <g/>)}</f></a>"),
            "a>(b+(c>(d+e))+(f>g))"
        );
        assert_eq!(
            draws("const A = () => <a><b/><b/><c><d/></c><c><d/></c></a>"),
            "a>(b*2+(c>d)*2)"
        );
        assert_eq!(
            draws("const A = () => <><b/>{y ? <c/> : <d/>}</>"),
            "(b+c+d)"
        );
        assert_eq!(
            draws("const A = () => <A.B icon={<c/>}><input type=\"radio\"/></A.B>"),
            "A.B>(c+input[radio])"
        );
        assert_eq!(draws("const A = () => <a><><b/></></a>"), "a>b");
    }

    #[test]
    fn a_component_without_markup_says_what_it_is_made_of() {
        for (signature, made) in [
            ("Box = styled.div", "div"),
            ("Box = styled(Card)", "Card"),
            ("Dialog = DialogPrimitive.Root", "DialogPrimitive.Root"),
            ("Box = memo(Card)", ""),
            ("Box()", ""),
        ] {
            assert_eq!(made_of(signature), made, "{signature}");
        }
    }

    #[test]
    fn props_come_from_the_signature_and_the_types_beside_it() {
        let text = "\
interface Base { id: string }
export interface CardProps extends Base, Omit<Other, 'a'> {
  // The heading.
  title: string
  onPick?: (id: string) => void
  readonly size?:
    | 'a'
    | 'b';
  render(a: A): B, 'aria-label'?: string
}
type Both<T> = CardProps & { items: T[] } & React.ComponentProps<'div'>
type Loop = Loop & { a: B }
";
        for (signature, expected) in [
            (
                "Card({title, onPick}: CardProps)",
                "title onPick? size? render aria-label? id ...Omit<Other, 'a'>",
            ),
            (
                "Card<T>({items, ...rest}: Both<T>): B",
                "title onPick? size? render aria-label? id ...Omit<Other, 'a'> items ...React.ComponentProps<'div'>",
            ),
            ("Card({a, b: c = 1, ...rest})", "a b ...rest"),
            ("Card({a}: Elsewhere)", "...Elsewhere a"),
            ("Card({a = {}, b}: {a?: B; b: () => void} = {})", "a? b"),
            (
                "Card = forwardRef<HTMLDivElement, {a: B}>((props, ref)",
                "a",
            ),
            ("Card = memo(({a}: {a: B})", "a"),
            (
                "Card = memo(forwardRef(function Card({a}: Base, ref)",
                "id a",
            ),
            ("Card: FC<PropsWithChildren<Base>> = ({id})", "id children?"),
            ("Card extends React.Component<Base, State>", "id"),
            ("Card: const props = defineProps<{a: B, b?: C}>()", "a b?"),
            (
                "Card: const props = defineProps({a: String, b: {type: C}})",
                "a b",
            ),
            ("Card: defineProps(['a', 'b'])", "a b"),
            ("Card: let {a, b = 1}: Base = $props()", "id a b"),
            ("Card()", ""),
            ("Card({}: Loop)", "...Loop a"),
        ] {
            let found = props(text, signature).unwrap_or_else(|| panic!("{signature}"));
            assert_eq!(found.join(" "), expected, "{signature}");
        }
        assert_eq!(props(text, "Card(props)"), None);
        assert_eq!(props(text, "Card = styled.div"), None);
    }

    #[test]
    fn the_names_of_an_import_are_read() {
        let read = |text: &str| -> String {
            let pairs = clause(text, 0).into_iter();
            pairs
                .map(|(name, local)| format!("{name}:{local}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        for (text, expected) in [
            (
                "import A, { B, C as D, type E } from 'x'",
                "default:A B:B C:D",
            ),
            ("import * as A from 'x'", "*:A"),
            ("export * from 'x'", "*:"),
            ("export { default as A, B } from 'x'", "default:A B:B"),
            ("import 'x'", ""),
            ("import('x')", "default:"),
            ("import('x').then((m) => ({ default: m.Card }))", "Card:"),
            ("import('x').then(m => m.Card)", "Card:"),
        ] {
            assert_eq!(read(text), expected, "{text}");
        }
    }

    #[test]
    fn code_that_is_cut_off_is_read_without_a_panic() {
        let text = "interface P<T> extends B<{a: C}> { a?: (é: D) => E; 'b'(c): d }\nimport F, { g as h } from 'i'\n";
        for (end, _) in text.char_indices() {
            let text = &text[..end];
            type_here(text, "P");
            for start in ["interface", "import"] {
                text.find(start).map(|at| clause(text, at));
            }
            for head in [
                "A({a}: P<T>)",
                "A = memo(({a",
                "A: defineProps(",
                "A: defineProps<",
                "A: let {a",
            ] {
                props(text, head);
            }
        }
        let head = "A = forwardRef<é, {a: B}>(({a = 'x', ...b}: P, c)";
        for (end, _) in head.char_indices() {
            props(text, &head[..end]);
        }
    }
}
