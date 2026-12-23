//! Whether anything uses the file a copy is in. When nothing does, the right fix may be to delete that copy.
//!
//! This is known for whole files only, and only where this tool reads imports. A file can also be started by hand, named
//! in a settings file, or loaded by a framework from the folder it is in. Any sign of that is kept as the reason, and such
//! a file is not marked.

use crate::copies::Copies;
use crate::files::{Repo, folder_of, is_product, is_test, parallel};
use crate::imports::{Project, Uses, join, stem_of, without_ending};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Standing {
    /// Files that import this one, tests left out.
    pub importers: usize,
    /// Tests, stories and examples that import it. It may be a helper of theirs, or left over with its test.
    pub tests: usize,
    /// Why it may be in use though no file imports it.
    pub loaded: Option<String>,
}

impl Standing {
    fn idle(&self) -> bool {
        self.importers == 0 && self.tests == 0 && self.loaded.is_none()
    }
}

/// Every file with a copy in it whose imports this tool can read.
#[derive(Debug, Default)]
pub struct Users(BTreeMap<String, Standing>);

impl Users {
    pub fn of(&self, file: &str) -> Option<&Standing> {
        self.0.get(file)
    }

    /// The files that nothing imports, when another file of the same finding would be left to keep.
    pub fn idle<'f>(&self, files: impl Iterator<Item = &'f str>) -> BTreeSet<&'f str> {
        let files: BTreeSet<&str> = files.collect();
        let idle: BTreeSet<&str> = files
            .iter()
            .copied()
            .filter(|file| self.of(file).is_some_and(Standing::idle))
            .collect();
        if idle.len() < files.len() {
            idle
        } else {
            BTreeSet::new()
        }
    }
}

pub fn read(repo: &Repo, project: &Project, uses: &Uses, found: &[Copies]) -> Users {
    let mut users: BTreeMap<String, Standing> = found
        .iter()
        .flat_map(|group| &group.places)
        .filter(|place| is_product(&place.file))
        .map(|place| (place.file.clone(), Standing::default()))
        .collect();
    if users.is_empty() {
        return Users(users);
    }
    let pairs = |uses: &Uses| -> BTreeSet<(String, String)> {
        let uses = uses.uses.iter();
        uses.map(|using| (using.to.clone(), using.from.clone()))
            .collect()
    };
    let mut importers = pairs(uses);
    importers.extend(uses.declared.iter().cloned());
    for (to, _) in importers {
        if let Some(standing) = users.get_mut(&to) {
            standing.importers += 1;
        }
    }
    for (to, _) in pairs(&project.uses_by_tests()) {
        if let Some(standing) = users.get_mut(&to) {
            standing.tests += 1;
        }
    }
    let mut open: Vec<String> = Vec::new();
    for (file, standing) in &mut users {
        if standing.importers == 0 {
            standing.loaded = by_name(file, project)
                .or_else(|| {
                    is_variant(file, repo)
                        .then_some("a platform's version, which the bundler picks")
                })
                .or_else(|| by_what_it_says(file, &repo.text(file).unwrap_or_default()))
                .map(str::to_string)
                .or_else(|| {
                    let manifest = project.manifest_naming(file)?;
                    Some(format!("a package entry in {manifest}"))
                });
            if standing.loaded.is_none() {
                open.push(file.clone());
            }
        }
    }
    if !open.is_empty() {
        by_mention(repo, project, &open, &mut users);
        by_loader(repo, &open, &mut users);
    }
    Users(users)
}

/// Names and folders that a language or a framework starts or loads by itself. The list errs towards too many: a file
/// left unmarked costs a hint, and a file wrongly called unused can cost the file.
fn by_name(file: &str, project: &Project) -> Option<&'static str> {
    const ENTRY: &str = "an entry point by its name";
    const FRAMEWORK: &str = "a place frameworks load files from";
    let (folder, name) = file.rsplit_once('/').unwrap_or(("", file));
    let folders: Vec<&str> = folder.split('/').collect();
    let top = project.inside_package(file);
    let within = |names: &[&str]| folders.iter().any(|part| names.contains(part));
    let stem = stem_of(name);
    if folders.iter().any(|part| {
        matches!(
            part.trim_end_matches('s'),
            "template"
                | "scaffold"
                | "scaffolding"
                | "starter"
                | "boilerplate"
                | "skeleton"
                | "blueprint"
        )
    }) {
        return Some("in a template, which is copied whole");
    }
    if within(&["scripts", "bin"]) {
        return Some("in a folder of programs that are run by hand");
    }
    if name.ends_with(".rs") {
        return matches!(stem, "main" | "lib" | "mod" | "build").then_some(ENTRY);
    }
    if name.ends_with(".py") {
        if matches!(
            stem,
            "__init__"
                | "__main__"
                | "main"
                | "app"
                | "cli"
                | "manage"
                | "setup"
                | "wsgi"
                | "asgi"
                | "noxfile"
        ) {
            return Some(ENTRY);
        }
        let loaded = within(&["migrations", "versions", "commands", "templatetags", "dags"])
            || matches!(
                stem,
                "admin" | "apps" | "models" | "settings" | "signals" | "tasks" | "urls"
            );
        return loaded.then_some(FRAMEWORK);
    }
    let first = stem.split('.').next().unwrap_or(stem);
    if name.starts_with('.') || name.contains(".config.") || name.ends_with(".d.ts") {
        return Some("a settings or type file, found by its name");
    }
    if name.contains(".worker.")
        || first.starts_with("entry")
        || matches!(
            first,
            "index"
                | "main"
                | "server"
                | "cli"
                | "worker"
                | "preload"
                | "background"
                | "sw"
                | "service-worker"
        )
    {
        return Some(ENTRY);
    }
    // Next.js, by file name under `app`.
    let next = top.split('/').any(|part| part == "app")
        && matches!(
            first,
            "page"
                | "layout"
                | "route"
                | "loading"
                | "error"
                | "global-error"
                | "not-found"
                | "template"
                | "default"
                | "sitemap"
                | "robots"
                | "manifest"
                | "icon"
                | "apple-icon"
                | "opengraph-image"
                | "twitter-image"
        );
    let loaded = next
        || name.starts_with('+')
        || matches!(first, "middleware" | "instrumentation" | "proxy")
        || within(&["pages", "routes", "migrations"])
        || ["api/", "functions/"]
            .iter()
            .any(|start| top.starts_with(start))
        || project.finds_files_itself(file);
    loaded.then_some(FRAMEWORK)
}

/// The part of a file name that says which platform it is for.
pub const PLATFORMS: &[&str] = &[
    "android", "browser", "desktop", "electron", "ios", "macos", "native", "node", "web", "windows",
];

/// `card.ios.ts`, and `card.other.ts` beside it: an import of `./card` leads to whichever fits.
fn is_variant(file: &str, repo: &Repo) -> bool {
    let folder = folder_of(file);
    let split = |file: &str| {
        let name = file.rsplit('/').next().unwrap_or(file);
        let (base, version) = stem_of(name).rsplit_once('.')?;
        Some((base.to_string(), PLATFORMS.contains(&version)))
    };
    let Some((base, known)) = split(file) else {
        return false;
    };
    known
        || repo
            .known
            .range(format!("{folder}/{base}.")..)
            .take_while(|other| other.starts_with(&format!("{folder}/{base}.")))
            .any(|other| split(other) == Some((base.clone(), true)))
}

fn by_what_it_says(file: &str, text: &str) -> Option<&'static str> {
    if text.starts_with("#!")
        || text.lines().any(|line| {
            line.starts_with("if __name__") && line.contains("__main__")
                || line.starts_with("if (require.main === module")
        })
    {
        return Some("a program that can be run by itself");
    }
    let script = [".js", ".mjs", ".cjs", ".jsx", ".ts", ".mts", ".cts", ".tsx"];
    let offers = ["export", "exports", "module.exports"];
    let words = || text.split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '$' | '.'));
    let offers = words().any(|word| {
        offers.contains(&word)
            || word.starts_with("exports.")
            || word.starts_with("module.exports.")
    });
    (script.iter().any(|end| file.ends_with(end)) && !offers)
        .then_some("a program: it exports nothing")
}

/// Parts of a path as somebody may write it: `@/lib/a`, `~/lib/a`, `/app/lib/a`.
fn parts(path: &str) -> Vec<&str> {
    path.split('/')
        .map(|part| part.trim_start_matches(['@', '~', '#']))
        .filter(|part| !matches!(*part, "" | "." | ".."))
        .collect()
}

/// Whether `written` ends the path `file`. Its first part may be an alias, a build folder or a package name instead.
fn ends(file: &str, written: &[&str]) -> bool {
    let (Some((last, before)), true) = (written.split_last(), !file.is_empty()) else {
        return false;
    };
    let (folder, name) = file.rsplit_once('/').unwrap_or(("", file));
    if stem_of(last) != stem_of(name) {
        return false;
    }
    let same = folder
        .rsplit('/')
        .zip(before.iter().rev())
        .take_while(|(a, b)| a == *b)
        .count();
    same == before.len() || same > 0 && same + 1 == before.len()
}

/// Other files that name one of these by its path or file name: a settings file, a page, a Dockerfile, an import through
/// an alias this tool cannot read, or an import in a language or a generated file it does not read.
fn by_mention(
    repo: &Repo,
    project: &Project,
    open: &[String],
    users: &mut BTreeMap<String, Standing>,
) {
    let mut wanted: HashMap<&str, Vec<&str>> = HashMap::new();
    for file in open {
        let name = file.rsplit('/').next().unwrap_or(file);
        wanted.entry(stem_of(name)).or_default().push(file);
    }
    // Copied folders hold files of the same names, so a mention has to be told apart from one of its twins.
    let mut twins: HashMap<&str, Vec<&str>> = HashMap::new();
    for file in repo.files.iter().filter(|file| is_product(file)) {
        let stem = stem_of(file.rsplit('/').next().unwrap_or(file));
        if wanted.contains_key(stem) {
            twins.entry(stem).or_default().push(file);
        }
    }
    let texts: Vec<&str> = repo
        .listed
        .iter()
        .map(String::as_str)
        .filter(|file| names_what_runs(file))
        .collect();
    let mentions = parallel(&texts, |from| {
        let text = repo.any_text(from).unwrap_or_default();
        let mut found: BTreeMap<&str, usize> = BTreeMap::new();
        for (index, line) in text.lines().enumerate() {
            // A test names many files in what it checks. Only a line that brings one in counts.
            if is_test(from)
                && !["import", "require", "mock(", "from"]
                    .iter()
                    .any(|word| line.contains(word))
            {
                continue;
            }
            let mut run = false;
            for token in line.split(|c: char| {
                !c.is_alphanumeric() && !matches!(c, '_' | '-' | '.' | '/' | '@' | '~' | '#' | '+')
            }) {
                if RUNNERS.contains(&token) {
                    run = true;
                    continue;
                }
                let path = token.trim_end_matches(['.', '/']);
                if path.len() < 4 {
                    continue;
                }
                // `node a.js` runs the first path after it.
                let run = path.contains(['.', '/']) && std::mem::take(&mut run);
                for written in readings(path) {
                    let Some(last) = written.last() else { continue };
                    let stem = stem_of(last);
                    let Some(files) = wanted.get(stem) else {
                        continue;
                    };
                    // A lone word has to be a file name: `utils.ts`, not `utils`.
                    let beside = path.starts_with("./") || path.starts_with("../");
                    if written.len() == 1 && !beside && *last == stem {
                        continue;
                    }
                    for file in files {
                        // Prose, and a file's own words, say how to run it at most.
                        let counts = run || file != from && !is_prose(from);
                        if counts && means(project, from, path, &written, file, &twins[stem]) {
                            found.entry(file).or_insert(index + 1);
                        }
                    }
                }
            }
        }
        found
    });
    for (from, found) in texts.iter().zip(mentions) {
        for (file, line) in found {
            let standing = users.get_mut(file).expect("asked for");
            if is_test(from) {
                standing.tests += 1;
            } else {
                standing
                    .loaded
                    .get_or_insert_with(|| format!("named in {from}:{line}"));
            }
        }
    }
}

const RUNNERS: &[&str] = &[
    "node", "bun", "deno", "tsx", "ts-node", "python", "python3", "uv", "bash", "sh",
];

fn is_prose(file: &str) -> bool {
    [".md", ".txt", ".rst", ".adoc"]
        .iter()
        .any(|end| file.ends_with(end))
}

/// `a/b.ts` in one way. `a.b.c` can be the Python module `a/b/c.py`, or something called `c` inside `a/b.py`.
fn readings(path: &str) -> Vec<Vec<&str>> {
    let mut all = vec![parts(path)];
    if !path.contains('/') && path.contains('.') {
        let dotted: Vec<&str> = path.split('.').collect();
        for length in [dotted.len(), dotted.len() - 1] {
            if length > 1 && dotted[0] != "self" {
                all.push(dotted[..length].to_vec());
            }
        }
    }
    all
}

/// Whether a path written in `from` means `file` and not another file whose path ends the same.
fn means(
    project: &Project,
    from: &str,
    path: &str,
    written: &[&str],
    file: &str,
    twins: &[&str],
) -> bool {
    if path.starts_with("./") || path.starts_with("../") {
        let there = join(folder_of(from), path);
        let there = without_ending(&there);
        if let Some(meant) = twins.iter().find(|twin| without_ending(twin) == there) {
            return *meant == file;
        }
    }
    if written.len() == 1 && !path.contains('.') || !ends(file, written) {
        return false;
    }
    if let Some(meant) = project.leads_to(from, path) {
        return meant == file;
    }
    let near = |other: &str| {
        let (a, b) = (from.split('/'), other.split('/'));
        a.zip(b).take_while(|(x, y)| x == y).count()
    };
    twins
        .iter()
        .filter(|twin| ends(twin, written))
        .all(|twin| near(twin) <= near(file))
}

/// Lists of files to pass over, and records of past runs name files without using them.
fn names_what_runs(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    let ending = name.rsplit('.').next().unwrap_or("");
    !file.split('/').any(|part| part == "node_modules")
        && !matches!(
            ending,
            "lock" | "svg" | "csv" | "map" | "snap" | "tsbuildinfo"
        )
        && !name.contains("ignore")
        && !name.contains("suppressions")
        && !matches!(name, "CODEOWNERS" | "package-lock.json" | "pnpm-lock.yaml")
}

/// What one call that loads files by a pattern or a computed name can reach.
#[derive(Debug, PartialEq, Eq)]
enum Reach {
    /// Everything in this folder. It is written from the file itself when `true`.
    Folder(String, bool),
    /// The name is worked out elsewhere.
    Unknown,
}

/// Files that a call such as `import.meta.glob('./views/*.vue')` or `import(name)` may load.
fn by_loader(repo: &Repo, open: &[String], users: &mut BTreeMap<String, Standing>) {
    let sources: Vec<&str> = repo
        .files
        .iter()
        .map(String::as_str)
        .filter(|file| is_product(file) && !file.ends_with(".rs"))
        .collect();
    let loaders = parallel(&sources, |from| {
        let text = repo.text(from).unwrap_or_default();
        let reaches = reaches(&text);
        if reaches.is_empty() {
            return Vec::new();
        }
        let quoted: HashSet<&str> = if reaches.contains(&Reach::Unknown) {
            let pieces = text.split(['"', '\'', '`']);
            pieces
                .filter(|piece| piece.len() < 200)
                .flat_map(|piece| piece.split(['/', '.']))
                .collect()
        } else {
            HashSet::new()
        };
        let own = folder_of(from);
        let reached = open.iter().filter(|file| {
            let folder = folder_of(file);
            *file != from
                && reaches.iter().any(|reach| match reach {
                    Reach::Folder(path, true) => {
                        let there = join(own, path);
                        there.is_empty() || format!("{folder}/").starts_with(&format!("{there}/"))
                    }
                    Reach::Folder(path, false) => {
                        let written = parts(path);
                        !written.is_empty()
                            && crate::files::upwards(folder).any(|folder| ends(folder, &written))
                    }
                    Reach::Unknown => {
                        let last = folder.rsplit('/').next().unwrap_or("");
                        folder == own || !last.is_empty() && quoted.contains(last)
                    }
                })
        });
        reached.cloned().collect::<Vec<_>>()
    });
    for (from, reached) in sources.iter().zip(loaders) {
        for file in reached {
            users
                .get_mut(&file)
                .expect("asked for")
                .loaded
                .get_or_insert_with(|| format!("in a folder that {from} loads files from"));
        }
    }
}

fn reaches(text: &str) -> Vec<Reach> {
    // Whether a name that is worked out elsewhere says anything: `readdir(path)` is mostly not about code.
    const CALLS: &[(&str, bool)] = &[
        ("import(", true),
        ("require(", true),
        ("import_module(", true),
        ("__import__(", true),
        ("spec_from_file_location(", true),
        (".context(", false),
        ("glob(", false),
        ("globEager(", false),
        ("globSync(", false),
        ("glob.sync(", false),
        ("readdir(", false),
        ("readdirSync(", false),
        ("iter_modules(", false),
        ("walk_packages(", false),
    ];
    let mut found = Vec::new();
    for (call, computed) in CALLS {
        for (at, _) in text.match_indices(call) {
            let joined =
                text[..at].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$'));
            if joined || *computed && text[..at].ends_with(['.', '#']) && *call == "require(" {
                continue;
            }
            let mut rest = text[at + call.len()..].trim_start_matches(['[', ' ', '\n', '\r', '\t']);
            while let Some(comment) = rest.strip_prefix("/*") {
                rest = comment
                    .split_once("*/")
                    .map_or("", |(_, rest)| rest)
                    .trim_start();
            }
            let plain = rest.strip_prefix('f').unwrap_or(rest);
            let Some(quote) = plain
                .chars()
                .next()
                .filter(|c| matches!(c, '"' | '\'' | '`'))
            else {
                // `require(id: string)` declares a function of that name.
                let name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
                let after = rest.trim_start_matches(name).trim_start_matches('?');
                if rest.starts_with(')') || after.starts_with(':') {
                    continue;
                }
                if *computed {
                    found.push(Reach::Unknown);
                } else if call.ends_with("modules(") || call.ends_with("packages(") {
                    // These are given a package's own path nearly always.
                    found.push(Reach::Folder(".".to_string(), true));
                }
                continue;
            };
            let Some((written, after)) = plain[1..].split_once(quote) else {
                continue;
            };
            let open = written.find(['*', '{', '$', '%']);
            let whole = open.is_none() && !after.trim_start().starts_with('+');
            if whole && *computed {
                continue; // One file by its name, which is an import like any other.
            }
            let fixed = &written[..open.unwrap_or(written.len())];
            let folder = if whole {
                fixed.to_string()
            } else if let Some((folder, _)) = fixed.rsplit_once('/') {
                folder.to_string()
            } else if let Some((package, _)) = fixed.trim_start_matches('.').rsplit_once('.') {
                package.replace('.', "/")
            } else if fixed.is_empty() {
                // `**/*.ts` or `${name}`: it can mean any folder.
                if *computed {
                    found.push(Reach::Unknown);
                }
                continue;
            } else {
                continue;
            };
            let beside = folder.starts_with('.');
            found.push(Reach::Folder(folder, beside));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_written_path_ends_a_file_though_its_first_part_is_an_alias() {
        for (written, expected) in [
            ("@/lib/a", true),
            ("lib/a.js", true),
            ("/srv/lib/a.ts", true),
            ("dist/lib/a.js", true),
            ("other/a", false),
            ("one/two/lib/a", false),
            ("a.ts", true),
        ] {
            assert_eq!(ends("src/lib/a.ts", &parts(written)), expected, "{written}");
        }
        assert!(ends("app/jobs/clean.py", &readings("app.jobs.clean")[1]));
        assert!(ends(
            "app/jobs/clean.py",
            &readings("app.jobs.clean.run")[2]
        ));
    }

    #[test]
    fn calls_that_load_by_pattern_say_which_folder() {
        let folder = |path: &str, beside| vec![Reach::Folder(path.to_string(), beside)];
        for (text, expected) in [
            ("import.meta.glob('./views/*.vue')", folder("./views", true)),
            (
                "await import(`./langs/${name}.ts`)",
                folder("./langs", true),
            ),
            ("require('./langs/' + name)", folder("./langs", true)),
            ("import(/* @vite-ignore */ path)", vec![Reach::Unknown]),
            (
                "import_module(f\"app.plugins.{name}\")",
                folder("app/plugins", false),
            ),
            ("import('./one'); require(\"two\"); readdir(path)", vec![]),
            ("reimport(path); class A { require(id: string) {} }", vec![]),
        ] {
            assert_eq!(reaches(text), expected, "{text}");
        }
    }
}
