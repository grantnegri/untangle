//! Which file uses which: imports in JavaScript and TypeScript, paths in Rust, imports in Python.
//!
//! Only uses inside the repository are kept. A use that should land in the repository and does not is counted, so a
//! map with gaps says so.

use crate::files::{Lines, Repo, folder_of, is_product, is_test, parallel, upwards};
use crate::json::{self, Json};
use crate::script;
use std::collections::{BTreeMap, HashMap};

/// The modules Python 3.13 brings along.
const PYTHON: &str = "abc antigravity argparse array ast asyncio atexit base64 bdb binascii bisect builtins bz2 cProfile calendar \
    cmath cmd code codecs codeop collections colorsys compileall concurrent configparser contextlib contextvars copy \
    copyreg csv ctypes curses dataclasses datetime dbm decimal difflib dis doctest email encodings ensurepip enum \
    errno faulthandler fcntl filecmp fileinput fnmatch fractions ftplib functools gc genericpath getopt getpass \
    gettext glob graphlib grp gzip hashlib heapq hmac html http idlelib imaplib importlib inspect io ipaddress \
    itertools json keyword linecache locale logging lzma mailbox marshal math mimetypes mmap modulefinder msvcrt \
    multiprocessing netrc nt ntpath nturl2path numbers opcode operator optparse os pathlib pdb pickle pickletools \
    pkgutil platform plistlib poplib posix posixpath pprint profile pstats pty pwd py_compile pyclbr pydoc \
    pydoc_data pyexpat queue quopri random re readline reprlib resource rlcompleter runpy sched secrets select \
    selectors shelve shlex shutil signal site smtplib socket socketserver sqlite3 sre_compile sre_constants \
    sre_parse ssl stat statistics string stringprep struct subprocess symtable sys sysconfig syslog tabnanny tarfile \
    tempfile termios textwrap this threading time timeit tkinter token tokenize tomllib trace traceback tracemalloc \
    tty turtle turtledemo types typing unicodedata unittest urllib uuid venv warnings wave weakref webbrowser winreg \
    winsound wsgiref xml xmlrpc zipapp zipfile zipimport zlib zoneinfo";

/// The ones 3.12 and 3.13 dropped. Code that still imports them means Python's, unless a file of that name is beside it.
const DROPPED: &str = "aifc asynchat asyncore audioop cgi cgitb chunk crypt distutils imghdr imp lib2to3 mailcap msilib nis \
    nntplib ossaudiodev pipes smtpd sndhdr spwd sunau telnetlib uu xdrlib";

pub const SCRIPTS: &[&str] = &[
    "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "vue", "svelte",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    pub from: String,
    pub line: usize,
    pub to: String,
    /// Gone at run time, but still a reason one side cannot change alone.
    pub types_only: bool,
}

#[derive(Debug, Default)]
pub struct Uses {
    pub uses: Vec<Use>,
    /// `file:line name` for each use that points into the repository but at no tracked file.
    pub unplaced: Vec<String>,
    /// Rust files that a `mod name;` brings in, and the file it stands in. The map leaves these out: a module's head
    /// naming its parts says nothing about who needs them.
    pub declared: Vec<(String, String)>,
}

/// A folder with a manifest, by its path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub folder: String,
    pub name: String,
}

pub struct Project<'a> {
    repo: &'a Repo,
    pub packages: Vec<Package>,
    /// npm package name to folder and manifest.
    npm: HashMap<String, (String, Json)>,
    /// Folder to the alias patterns its tsconfig files set, with targets from the repository root.
    aliases: HashMap<String, Vec<(String, Vec<String>)>>,
    /// Crate name as written in code, to folder.
    crates: HashMap<String, String>,
    /// Dotted Python module name to files that answer to it.
    /// Python modules by dotted name: the file, and the start of the paths that can import it by that name.
    modules: HashMap<String, Vec<(String, String)>>,
}

pub fn join(folder: &str, path: &str) -> String {
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// The value of `key = "…"` in one table of a TOML file.
fn toml_text(text: &str, table: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == format!("[{table}]");
        } else if inside
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return value
                .trim()
                .strip_prefix('"')?
                .split('"')
                .next()
                .map(str::to_string);
        }
    }
    None
}

impl<'a> Project<'a> {
    pub fn read(repo: &'a Repo) -> Self {
        let mut project = Self {
            repo,
            packages: Vec::new(),
            npm: HashMap::new(),
            aliases: HashMap::new(),
            crates: HashMap::new(),
            modules: HashMap::new(),
        };
        let mut packages = BTreeMap::new();
        for file in repo.files.iter().filter(|file| !is_test(file)) {
            let folder = folder_of(file).to_string();
            let name = file.rsplit('/').next().unwrap_or(file);
            let text = || repo.text(file).unwrap_or_default();
            match name {
                "package.json" => {
                    let Some(manifest) = json::parse(&text()) else {
                        continue;
                    };
                    // A nameless one only sets the module type of its folder.
                    if let Some(name) = manifest.get("name").and_then(Json::text) {
                        packages.insert(folder.clone(), name.to_string());
                        project.npm.insert(name.to_string(), (folder, manifest));
                    }
                }
                "Cargo.toml" => {
                    let text = text();
                    if let Some(name) = toml_text(&text, "package", "name") {
                        let library =
                            toml_text(&text, "lib", "name").unwrap_or_else(|| name.clone());
                        project
                            .crates
                            .insert(library.replace('-', "_"), folder.clone());
                        packages.insert(folder, name);
                    }
                }
                "pyproject.toml" | "setup.py" => {
                    let name =
                        toml_text(&text(), "project", "name").unwrap_or_else(|| folder.clone());
                    packages.entry(folder).or_insert(name);
                }
                _ if name.starts_with("tsconfig") && name.ends_with(".json")
                    || name == "jsconfig.json" =>
                {
                    let aliases = project.read_aliases(file, 0);
                    project.aliases.entry(folder).or_default().extend(aliases);
                }
                _ => {}
            }
        }
        project.packages = packages
            .into_iter()
            .map(|(folder, name)| Package { folder, name })
            .collect();
        project.read_modules();
        project
    }

    fn read_aliases(&self, file: &str, depth: usize) -> Vec<(String, Vec<String>)> {
        // Eight is far past any real chain of `extends`; it stops one that loops.
        let Some(config) = self
            .repo
            .text(file)
            .and_then(|text| json::parse(&text))
            .filter(|_| depth < 8)
        else {
            return Vec::new();
        };
        let folder = folder_of(file);
        let mut aliases = Vec::new();
        if let Some(options) = config.get("compilerOptions") {
            let base = options.get("baseUrl").and_then(Json::text);
            let from = join(folder, base.unwrap_or("."));
            if let Some(paths) = options.get("paths") {
                for (pattern, targets) in paths.map() {
                    let targets = targets
                        .list()
                        .iter()
                        .filter_map(Json::text)
                        .map(|t| join(&from, t))
                        .collect();
                    aliases.push((pattern.clone(), targets));
                }
            }
            if base.is_some() {
                aliases.push(("*".to_string(), vec![join(&from, "*")]));
            }
        }
        // `paths` in this file replace the ones it extends, which come later here and so are tried last.
        if let Some(extends) = config.get("extends") {
            let parents: Vec<&str> = extends
                .text()
                .into_iter()
                .chain(extends.list().iter().filter_map(Json::text))
                .collect();
            for parent in parents
                .iter()
                .rev()
                .filter(|parent| parent.starts_with('.'))
            {
                let path = join(folder, parent);
                let path = if self.repo.known.contains(&path) {
                    path
                } else {
                    format!("{path}.json")
                };
                aliases.extend(self.read_aliases(&path, depth + 1));
            }
        }
        aliases
    }

    fn read_modules(&mut self) {
        for file in self.repo.with_extension(&["py"]) {
            let path = file.trim_end_matches(".py").trim_end_matches("/__init__");
            // The import root is above the outermost folder that has an `__init__.py`.
            let mut root = folder_of(file);
            while !root.is_empty() && self.repo.known.contains(&format!("{root}/__init__.py")) {
                root = folder_of(root);
            }
            // Without `__init__.py`, a package's own folder or its `src` is the root.
            let package = upwards(folder_of(file))
                .find(|folder| self.packages.iter().any(|p| p.folder == *folder));
            let mut roots = vec![root.to_string(), String::new()];
            if let Some(package) = package {
                roots.extend([package.to_string(), join(package, "src")]);
            }
            // A loose script is importable from beside it or below.
            let loose = root == folder_of(file) && roots[1..].iter().all(|other| other != root);
            let from = if loose {
                format!("{root}/")
            } else {
                String::new()
            };
            roots.sort();
            roots.dedup();
            for root in roots {
                let inside = if root.is_empty() {
                    Some(path)
                } else {
                    path.strip_prefix(&root).and_then(|p| p.strip_prefix('/'))
                };
                if let Some(inside) = inside.filter(|inside| !inside.is_empty()) {
                    // By its path from a wider root, the same script is an ordinary module.
                    let from = if inside.contains('/') { "" } else { &from };
                    self.modules
                        .entry(inside.replace('/', "."))
                        .or_default()
                        .push((file.to_string(), from.to_string()));
                }
            }
        }
    }

    /// Every use inside the repository, tests left out: a test may reach for anything.
    pub fn uses(&self) -> Uses {
        self.uses_of(|file| !is_test(file))
    }

    pub fn uses_by_tests(&self) -> Uses {
        self.uses_of(is_test)
    }

    fn uses_of(&self, wanted: impl Fn(&str) -> bool) -> Uses {
        let mut files = self.repo.with_extension(SCRIPTS);
        files.extend(self.repo.with_extension(&["rs", "py"]));
        files.retain(|file| wanted(file));
        let mut all = Uses::default();
        for found in parallel(&files, |file| self.uses_in(file)) {
            all.uses.extend(found.uses);
            all.unplaced.extend(found.unplaced);
            all.declared.extend(found.declared);
        }
        all.uses
            .sort_by(|a, b| (&a.from, a.line, &a.to).cmp(&(&b.from, b.line, &b.to)));
        all.uses.dedup();
        all.unplaced.sort();
        all
    }

    fn uses_in(&self, file: &str) -> Uses {
        let mut found = Uses::default();
        let Some(text) = self.repo.text(file) else {
            return found;
        };
        let lines = Lines::new(&text);
        let mut add = |at: usize, target: Target, types_only: bool, name: &str| match target {
            Target::File(to) if to != file => found.uses.push(Use {
                from: file.to_string(),
                line: lines.at(at),
                to,
                types_only,
            }),
            Target::Missing => found
                .unplaced
                .push(format!("{file}:{} {name}", lines.at(at))),
            _ => {}
        };
        if file.ends_with(".rs") {
            let (paths, declared) = rust_paths(&text);
            for named in &paths {
                let target = self.rust_target(file, named, &paths, &declared);
                add(named.at, target, false, &named.path.join("::"));
            }
            for name in &declared {
                let (last, inside) = name.split_last().expect("a name");
                let named = Named {
                    at: 0,
                    inside: inside.to_vec(),
                    path: vec!["self".to_string(), last.clone()],
                };
                if let Target::File(to) = self.rust_target(file, &named, &paths, &declared)
                    && to != file
                {
                    found.declared.push((to, file.to_string()));
                }
            }
        } else if file.ends_with(".py") {
            for (at, dots, module, names) in python_imports(&text) {
                for name in &names {
                    add(
                        at,
                        self.python_target(file, dots, &module, name),
                        false,
                        &module,
                    );
                }
            }
        } else {
            let jsx = ![".ts", ".mts", ".cts"]
                .iter()
                .any(|end| file.ends_with(end));
            for (offset, part) in script_parts(file, &text) {
                for import in script::read(part, jsx && offset == 0).imports {
                    add(
                        offset + import.at,
                        self.script_target(file, &import.specifier),
                        import.types_only,
                        &import.specifier,
                    );
                }
            }
        }
        found
    }

    /// The file a path means where `from` writes it as an import, or `None` when it leads nowhere known.
    pub fn leads_to(&self, from: &str, path: &str) -> Option<String> {
        let target = if from.ends_with(".py") {
            self.python_target(from, 0, path, "")
        } else if self.repo.known.contains(from) && is_product(from) && !from.ends_with(".rs") {
            self.script_target(from, path)
        } else {
            return None;
        };
        match target {
            Target::File(file) => Some(file),
            Target::Outside | Target::Missing => None,
        }
    }

    /// The path of a file from the folder of the package it is in.
    pub fn inside_package<'f>(&self, file: &'f str) -> &'f str {
        upwards(folder_of(file))
            .find(|folder| {
                self.packages
                    .iter()
                    .any(|package| package.folder == *folder)
            })
            .and_then(|folder| file.strip_prefix(folder)?.strip_prefix('/'))
            .unwrap_or(file)
    }

    /// Nuxt, and the plugins that import Vue components by name, find files without any import. Expo's router reads `app`.
    pub fn finds_files_itself(&self, file: &str) -> bool {
        self.npm.values().any(|(folder, manifest)| {
            let has = |name: &str| {
                ["dependencies", "devDependencies"].iter().any(|list| {
                    manifest
                        .get(list)
                        .is_some_and(|list| list.get(name).is_some())
                })
            };
            upwards(folder_of(file)).any(|above| above == folder)
                && (has("nuxt")
                    || has("unplugin-vue-components")
                    || has("unplugin-auto-import")
                    || has("expo-router")
                        && ["app/", "src/app/"]
                            .iter()
                            .any(|start| self.inside_package(file).starts_with(start)))
        })
    }

    /// The `package.json` whose entries lead to this file, by itself or through a `*`. An entry often names the built
    /// file, so `dist/a.js` stands for `src/a.ts` too.
    pub fn manifest_naming(&self, file: &str) -> Option<String> {
        let inside_any = |folder: &str| {
            if folder.is_empty() {
                Some(file)
            } else {
                file.strip_prefix(folder)?.strip_prefix('/')
            }
        };
        self.npm.values().find_map(|(folder, manifest)| {
            let inside = without_ending(inside_any(folder)?);
            let mut entries = Vec::new();
            for key in [
                "exports", "main", "module", "browser", "types", "typings", "bin",
            ] {
                if let Some(value) = manifest.get(key) {
                    value.texts(&mut entries);
                }
            }
            let named = entries.iter().any(|entry| {
                let entry = without_ending(entry.trim_start_matches("./"));
                let mut rest = entry;
                let mut guesses = vec![entry.to_string()];
                while let Some((built, after)) = rest.split_once('/')
                    && matches!(
                        built,
                        "dist" | "build" | "lib" | "out" | "esm" | "cjs" | "es"
                    )
                {
                    rest = after;
                    guesses.extend([format!("src/{rest}"), rest.to_string()]);
                }
                // A bare `*` would take in the settings and tests of the package as well.
                guesses
                    .iter()
                    .any(|guess| guess != "*" && fill(guess, inside).is_some())
            });
            named.then(|| join(folder, "package.json"))
        })
    }

    fn file_at(&self, path: &str) -> Option<String> {
        let known = |path: String| self.repo.known.contains(&path).then_some(path);
        if let Some(found) = known(path.to_string()) {
            return Some(found);
        }
        // TypeScript is imported by the name its output will have.
        for (written, sources) in [
            (".js", [".ts", ".tsx"]),
            (".jsx", [".tsx", ".ts"]),
            (".mjs", [".mts", ".ts"]),
            (".cjs", [".cts", ".ts"]),
        ] {
            if let Some(stem) = path.strip_suffix(written)
                && let Some(found) = sources.iter().find_map(|end| known(format!("{stem}{end}")))
            {
                return Some(found);
            }
        }
        let endings = [
            ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs", ".vue", ".svelte",
            ".json", ".d.ts",
        ];
        endings
            .iter()
            .find_map(|end| known(format!("{path}{end}")))
            .or_else(|| {
                endings
                    .iter()
                    .find_map(|end| known(join(path, &format!("index{end}"))))
            })
    }

    fn script_target(&self, file: &str, specifier: &str) -> Target {
        let specifier = specifier.split(['?', '!']).next().unwrap_or("");
        if specifier.starts_with('.') {
            let path = join(folder_of(file), specifier);
            return self.file_at(&path).map_or_else(
                // Styles, images and build output are not code, and are often made later.
                || {
                    if is_code(&path) {
                        Target::Missing
                    } else {
                        Target::Outside
                    }
                },
                Target::File,
            );
        }
        if specifier.starts_with('#') {
            for folder in upwards(folder_of(file)) {
                let Some((_, (_, manifest))) = self.npm.iter().find(|(_, (at, _))| at == folder)
                else {
                    continue;
                };
                let Some(imports) = manifest.get("imports") else {
                    continue;
                };
                let found = imports.map().find_map(|(pattern, target)| {
                    let middle = fill(pattern, specifier)?;
                    self.file_at(&join(folder, &target.first_text()?.replace('*', middle)))
                });
                if let Some(found) = found {
                    return Target::File(found);
                }
            }
        }
        for folder in upwards(folder_of(file)) {
            for (pattern, targets) in self.aliases.get(folder).into_iter().flatten() {
                let Some(middle) = fill(pattern, specifier) else {
                    continue;
                };
                if let Some(found) = targets
                    .iter()
                    .find_map(|target| self.file_at(&target.replace('*', middle)))
                {
                    return Target::File(found);
                }
            }
        }
        let mut parts = specifier.splitn(if specifier.starts_with('@') { 3 } else { 2 }, '/');
        let name = if specifier.starts_with('@') {
            format!(
                "{}/{}",
                parts.next().unwrap_or(""),
                parts.next().unwrap_or("")
            )
        } else {
            parts.next().unwrap_or("").to_string()
        };
        let Some((folder, manifest)) = self.npm.get(&name) else {
            return Target::Outside;
        };
        Target::File(self.package_file(folder, manifest, parts.next()))
    }

    /// The file behind a workspace package or one of its parts, or its manifest when only the build knows.
    fn package_file(&self, folder: &str, manifest: &Json, part: Option<&str>) -> String {
        let key = part.map_or(".".to_string(), |part| format!("./{part}"));
        let from_exports = manifest.get("exports").and_then(|exports| {
            exports
                .map()
                .find_map(|(pattern, target)| {
                    Some(target.first_text()?.replace('*', fill(pattern, &key)?))
                })
                .or_else(|| {
                    part.is_none()
                        .then(|| exports.first_text().map(str::to_string))
                        .flatten()
                })
        });
        let mut guesses: Vec<String> = from_exports.into_iter().collect();
        match part {
            Some(part) => guesses.extend([part.to_string(), format!("src/{part}")]),
            None => {
                guesses.extend(
                    ["types", "module", "main"]
                        .iter()
                        .filter_map(|key| manifest.get(key)?.text().map(str::to_string)),
                );
                guesses.extend(["src/index".to_string(), "index".to_string()]);
            }
        }
        guesses
            .iter()
            .find_map(|guess| self.file_at(&join(folder, guess)))
            .unwrap_or_else(|| join(folder, "package.json"))
    }

    /// Modules are followed by folder: `a::b` lives in `a/b.rs` or `a/b/mod.rs`, both reached here as `a/b`.
    fn rust_target(
        &self,
        file: &str,
        named: &Named,
        paths: &[Named],
        declared: &[Vec<String>],
    ) -> Target {
        let home = upwards(folder_of(file))
            .find(|folder| self.repo.known.contains(&join(folder, "Cargo.toml")));
        let Some(home) = home else {
            return Target::Outside;
        };
        let source = join(home, "src");
        let own = folder_of(file);
        let stem = file
            .rsplit('/')
            .next()
            .unwrap_or("")
            .trim_end_matches(".rs");
        // Files under `src` belong to the library, or to the program beside it. Others, and those in `src/bin`, start a
        // crate of their own.
        let bins = join(&source, "bin");
        let in_source = file.starts_with(&format!("{source}/"));
        let root = if in_source && !file.starts_with(&format!("{bins}/")) {
            source.clone()
        } else {
            upwards(own)
                .take_while(|folder| *folder != home && *folder != bins)
                .find(|folder| self.repo.known.contains(&join(folder, "main.rs")))
                .unwrap_or(own)
                .to_string()
        };
        let starts_crate = matches!(stem, "mod" | "lib" | "main") || own == root && root != source;
        let here = if starts_crate {
            own.to_string()
        } else {
            join(own, stem)
        };
        let inline = |depth: usize| {
            named.inside[..depth]
                .iter()
                .fold(here.clone(), |folder, name| join(&folder, name))
        };
        let own_file = |folder: &str| {
            ["lib.rs", "mod.rs", "main.rs"]
                .iter()
                .map(|name| join(folder, name))
                .chain([format!("{folder}.rs")])
                .find(|path| self.repo.known.contains(path))
        };
        let first = named.path[0].as_str();
        let mut library = None;
        let (mut folder, mut rest) = match first {
            "crate" => (root.clone(), &named.path[1..]),
            "self" => (inline(named.inside.len()), &named.path[1..]),
            "super" => (inline(named.inside.len()), &named.path[..]),
            _ => {
                // `mod a;` puts `a` in scope for the module it stands in and, through `use super::*`, those inside it.
                let depth = (0..=named.inside.len()).rev().find(|&depth| {
                    declared.iter().any(|name| {
                        name.len() == depth + 1
                            && name[..depth] == named.inside[..depth]
                            && name[depth] == first
                    })
                });
                // `use super::*` brings the parent's modules along, unless a `use` here names another by that name.
                let parent = folder_of(&here);
                let brought = || {
                    paths
                        .iter()
                        .any(|other| other.path == ["super"] && other.inside.is_empty())
                        && !paths.iter().any(|other| {
                            other.path.len() > 1 && other.path.last() == named.path.first()
                        })
                        && own_file(&join(parent, first)).is_some()
                };
                if let Some(depth) = depth {
                    (inline(depth), &named.path[..])
                } else if let Some(other) = self.crates.get(first) {
                    library = Some(other);
                    (join(other, "src"), &named.path[1..])
                } else if brought() {
                    (parent.to_string(), &named.path[..])
                } else {
                    return Target::Outside;
                }
            }
        };
        while rest.first().is_some_and(|part| part == "super") {
            folder = folder_of(&folder).to_string();
            rest = &rest[1..];
        }
        // From `main.rs`, the top of the crate is `main.rs`, whatever library sits beside it.
        let mut found = if library.is_none() && folder == root && own == root && stem == "main" {
            Some(file.to_string())
        } else {
            own_file(&folder)
        };
        for part in rest {
            folder = join(&folder, part);
            match own_file(&folder) {
                Some(file) => found = Some(file),
                None => break,
            }
        }
        match (found, library) {
            (Some(file), _) => Target::File(file),
            // A crate with its sources somewhere unusual is still that crate.
            (None, Some(other)) => Target::File(join(other, "Cargo.toml")),
            (None, None) => Target::Outside,
        }
    }

    fn python_target(&self, file: &str, dots: usize, module: &str, name: &str) -> Target {
        let find = |dotted: &str| {
            let files = self.modules.get(dotted)?;
            // Python looks in its own library before anywhere else, but for the folder of the script it runs. That is not
            // a folder with an `__init__.py`, whose files are run as parts of a package.
            let top = dotted.split('.').next().unwrap_or(dotted);
            let listed = |names: &str| names.split(' ').any(|name| name == top);
            let own = listed(PYTHON);
            let beside = |other: &str| {
                let module = other.trim_end_matches(".py").trim_end_matches("/__init__");
                let home = dotted.split('.').fold(module, |path, _| folder_of(path));
                home == folder_of(file) && !self.repo.known.contains(&join(home, "__init__.py"))
            };
            // Two packages can both have `utils`; the nearest one is meant.
            let shared = |other: &&String| {
                other
                    .bytes()
                    .zip(file.bytes())
                    .take_while(|(a, b)| a == b)
                    .count()
            };
            let near = files
                .iter()
                .filter(|(path, from)| file.starts_with(from.as_str()) && (!own || beside(path)))
                .map(|(path, _)| path)
                .max_by_key(shared);
            // A script elsewhere can add a folder to `sys.path`. A name only one file has means that file.
            let only = match &files[..] {
                [(path, _)] if !own && !listed(DROPPED) => Some(path),
                _ => None,
            };
            near.or(only).cloned()
        };
        if dots > 0 {
            let mut folder = folder_of(file);
            for _ in 1..dots {
                folder = folder_of(folder);
            }
            let base = join(folder, &module.replace('.', "/"));
            let known = |path: String| self.repo.known.contains(&path).then_some(path);
            return [
                join(&base, &format!("{name}.py")),
                join(&base, &format!("{name}/__init__.py")),
                format!("{base}.py"),
                join(&base, "__init__.py"),
            ]
            .into_iter()
            .find_map(known)
            .map_or(Target::Missing, Target::File);
        }
        let mut dotted = if name.is_empty() {
            module.to_string()
        } else {
            format!("{module}.{name}")
        };
        loop {
            if let Some(found) = find(&dotted) {
                return Target::File(found);
            }
            match dotted.rsplit_once('.') {
                Some((parent, _)) => dotted = parent.to_string(),
                None => return Target::Outside,
            }
        }
    }
}

enum Target {
    File(String),
    /// A library, or something that is not code.
    Outside,
    /// It points into the repository at a file that is not there.
    Missing,
}

/// A file name without the ending of a language this tool reads.
pub fn stem_of(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, "rs" | "py")) => stem,
        Some((stem, ending)) if SCRIPTS.contains(&ending) => {
            stem.strip_suffix(".d").unwrap_or(stem)
        }
        _ => name,
    }
}

pub fn without_ending(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    &path[..path.len() - name.len() + stem_of(name).len()]
}

fn is_code(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .is_none_or(|(_, extension)| SCRIPTS.contains(&extension) || extension.len() > 5)
}

/// What `*` stands for when `text` fits `pattern`; "" for a pattern without one.
fn fill<'t>(pattern: &str, text: &'t str) -> Option<&'t str> {
    match pattern.split_once('*') {
        None => (pattern == text).then_some(""),
        Some((before, after)) => text.strip_prefix(before)?.strip_suffix(after),
    }
}

/// The script inside a Vue or Svelte file, or the whole of any other.
pub fn script_parts<'t>(file: &str, text: &'t str) -> Vec<(usize, &'t str)> {
    if ![".vue", ".svelte"].iter().any(|end| file.ends_with(end)) {
        return vec![(0, text)];
    }
    let mut parts = Vec::new();
    let mut at = 0;
    while let Some(open) = text[at..].find("<script") {
        let Some(start) = text[at + open..].find('>').map(|end| at + open + end + 1) else {
            break;
        };
        let end = text[start..]
            .find("</script")
            .map_or(text.len(), |end| start + end);
        parts.push((start, &text[start..end]));
        at = end;
    }
    parts
}

/// A path a Rust file names, split at `::`.
#[derive(Debug)]
struct Named {
    at: usize,
    /// The `mod name { … }` blocks around it, outermost first.
    inside: Vec<String>,
    path: Vec<String>,
}

/// Every path in a Rust file, with `use a::{b, c::d}` written out, and the modules it declares with `mod name;`, each with
/// the blocks around it. Comments and strings do not count.
fn rust_paths(text: &str) -> (Vec<Named>, Vec<Vec<String>>) {
    let bytes = text.as_bytes();
    let (mut found, mut declared) = (Vec::new(), Vec::new());
    // The blocks around `at`, each with the brace depth it opened at.
    let (mut inside, mut depth): (Vec<(String, usize)>, usize) = (Vec::new(), 0);
    let names = |inside: &[(String, usize)]| -> Vec<String> {
        inside.iter().map(|(name, _)| name.clone()).collect()
    };
    let mut at = 0;
    while at < bytes.len() {
        if let Some(end) = skip_quoted(text, at) {
            at = end;
            continue;
        }
        match bytes[at] {
            b'{' => {
                depth += 1;
                at += 1;
            }
            b'}' => {
                if inside.last().is_some_and(|(_, opened)| *opened == depth) {
                    inside.pop();
                }
                depth = depth.saturating_sub(1);
                at += 1;
            }
            byte if is_word(byte) => {
                let start = at;
                while at < bytes.len() && is_word(bytes[at]) {
                    at += 1;
                }
                let word = &text[start..at];
                if matches!(word, "r" | "br" | "cr")
                    && let Some(end) = raw_string(text, at)
                {
                    at = end;
                    continue;
                }
                if word == "mod" {
                    let rest = text[at..].trim_start();
                    let length = rest.bytes().take_while(|byte| is_word(*byte)).count();
                    let (name, after) = rest.split_at(length);
                    let after = after.trim_start();
                    if !name.is_empty() && after.starts_with('{') {
                        depth += 1;
                        inside.push((name.to_string(), depth));
                        at = text.len() - after.len() + 1;
                    } else if !name.is_empty() && after.starts_with(';') {
                        declared.push([names(&inside), vec![name.to_string()]].concat());
                        at = text.len() - after.len() + 1;
                    }
                    continue;
                }
                let before = text[..start].trim_end();
                // `use other as name;` and `extern crate other;` name a crate without a `::`.
                let whole = before.len() < start
                    && ["use", "extern crate"].iter().any(|word| {
                        before.strip_suffix(word).is_some_and(|rest| {
                            !rest.ends_with(|c: char| c.is_alphanumeric() || c == '_')
                        })
                    });
                if !before.ends_with("::") && (whole || text[at..].starts_with("::")) {
                    let mut paths = Vec::new();
                    at = path_tree(text, start, &[], &mut paths);
                    found.extend(paths.into_iter().map(|(at, path)| Named {
                        at,
                        inside: names(&inside),
                        path,
                    }));
                }
            }
            _ => at += 1,
        }
    }
    (found, declared)
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Past the comment, string or character that starts at `at`, if one does.
pub fn skip_quoted(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    Some(match bytes[at] {
        b'/' if bytes.get(at + 1) == Some(&b'/') => {
            at + text[at..].find('\n').unwrap_or(text.len() - at)
        }
        b'/' if bytes.get(at + 1) == Some(&b'*') => {
            at + text[at..].find("*/").map_or(text.len() - at, |end| end + 2)
        }
        b'"' => {
            let mut end = at + 1;
            while end < bytes.len() && bytes[end] != b'"' {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            (end + 1).min(text.len())
        }
        b'\'' => after_quote(text, at),
        _ => return None,
    })
}

/// Past a character such as `'"'` or `'\n'`, or past only the quote when it starts a lifetime.
fn after_quote(text: &str, at: usize) -> usize {
    let rest = &text[at + 1..];
    match rest.chars().next() {
        // The character after the backslash may itself be a quote.
        Some('\\') => rest
            .char_indices()
            .skip(2)
            .find(|(_, c)| *c == '\'')
            .map_or(text.len(), |(end, _)| at + 1 + end + 1),
        Some(c) if rest[c.len_utf8()..].starts_with('\'') => at + 1 + c.len_utf8() + 1,
        _ => at + 1,
    }
}

/// The end of a raw string whose `#`s or opening quote are at `at`.
pub fn raw_string(text: &str, at: usize) -> Option<usize> {
    let hashes = text[at..].bytes().take_while(|byte| *byte == b'#').count();
    let inside = text[at + hashes..].strip_prefix('"')?;
    let close = format!("\"{}", "#".repeat(hashes));
    let start = text.len() - inside.len();
    Some(
        inside
            .find(&close)
            .map_or(text.len(), |end| start + end + close.len()),
    )
}

/// Far more names than any real path has in front of its braces.
const LONGEST: usize = 100;

/// Read one path from `at`, following braces, and return where it ends.
fn path_tree(
    text: &str,
    mut at: usize,
    before: &[String],
    found: &mut Vec<(usize, Vec<String>)>,
) -> usize {
    let start = at;
    let mut path = before.to_vec();
    let blank = |at: usize| at + (text[at..].len() - text[at..].trim_start().len());
    loop {
        let word = text[at..]
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .map_or(text.len(), |end| at + end);
        if word > at {
            path.push(text[at..word].to_string());
            at = word;
        } else if text[at..].starts_with('{') {
            // Rust refuses braces straight inside braces. A long run of either kind would exhaust the stack.
            if text[at + 1..].starts_with('{') || path.len() > LONGEST {
                return at + 1;
            }
            at += 1;
            loop {
                at = blank(at);
                if at >= text.len() || text[at..].starts_with('}') {
                    return (at + 1).min(text.len());
                }
                let next = path_tree(text, at, &path, found);
                // Step over `,`, `as name` and anything unexpected, so the loop always moves.
                at = text[next..]
                    .find([',', '}'])
                    .map_or(text.len(), |end| next + end);
                if text[at..].starts_with(',') {
                    at += 1;
                }
            }
        } else {
            break;
        }
        if !text[at..].starts_with("::") {
            break;
        }
        at += 2;
    }
    if !path.is_empty() {
        found.push((start, path));
    }
    at
}

/// `(offset, leading dots, module, names)` for each import statement. A plain `import a.b` has one empty name.
fn python_imports(text: &str) -> Vec<(usize, usize, String, Vec<String>)> {
    let mut found = Vec::new();
    let mut offset = 0;
    let mut quote: Option<&str> = None;
    let mut lines = text.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let at = offset;
        offset += line.len();
        // Text in a triple-quoted string is not code.
        let opened = quote.is_some();
        let mut rest = line;
        while let Some((end, mark)) = quote.map_or_else(
            || {
                ["\"\"\"", "'''"]
                    .iter()
                    .filter_map(|mark| rest.find(mark).map(|end| (end, *mark)))
                    .min()
            },
            |mark| rest.find(mark).map(|end| (end, mark)),
        ) {
            rest = &rest[end + 3..];
            quote = if quote.is_some() { None } else { Some(mark) };
        }
        if opened {
            continue;
        }
        let code = line.split('#').next().unwrap_or("").trim();
        let mut statement = code.to_string();
        if !(code.starts_with("import ") || code.starts_with("from ")) {
            continue;
        }
        while statement.ends_with('\\') || (statement.contains('(') && !statement.contains(')')) {
            let Some(next) = lines.next() else { break };
            offset += next.len();
            statement = format!(
                "{} {}",
                statement.trim_end_matches('\\'),
                next.split('#').next().unwrap_or("").trim()
            );
        }
        let name_of = |item: &str| item.split_whitespace().next().unwrap_or("").to_string();
        if let Some(modules) = statement.strip_prefix("import ") {
            for module in modules
                .split(',')
                .map(name_of)
                .filter(|module| !module.is_empty())
            {
                found.push((at, 0, module, vec![String::new()]));
            }
        } else if let Some((module, names)) = statement[5..].split_once(" import ") {
            let module = module.trim();
            let dots = module.len() - module.trim_start_matches('.').len();
            let names = names
                .trim_matches(['(', ')', ' '])
                .split(',')
                .map(name_of)
                .filter(|name| !name.is_empty())
                .collect();
            found.push((at, dots, module.trim_start_matches('.').to_string(), names));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_paths_follow_braces_and_skip_strings_and_comments() {
        let (paths, _) = rust_paths(
            "use crate::{a::{B, c}, d as e};\nuse super::x;\npub use json_lib as json;\n// crate::no\nlet s = \"crate::no\"; let r = r#\"crate::\"no\"#; let c = '\"'; other::run::<T>(crate::z::Z);\nlet b = br#\"\\\"crate::no\"#; let e = ['\\u{7d}', '\u{e9}', '\\'']; end::x();\n",
        );
        let paths: Vec<String> = paths.iter().map(|named| named.path.join("::")).collect();
        assert_eq!(
            paths,
            [
                "crate::a::B",
                "crate::a::c",
                "crate::d",
                "super::x",
                "json_lib",
                "other::run",
                "crate::z::Z",
                "end::x"
            ]
        );
    }

    #[test]
    fn rust_modules_are_followed_from_the_block_that_names_them() {
        let (paths, declared) = rust_paths(
            "mod a;\nmod inner {\n  pub mod deep;\n  fn f() { if x { super::y::z() } }\n}\nfn g() { a::h() }\n",
        );
        let short: Vec<String> = paths
            .iter()
            .map(|named| format!("{}/{}", named.inside.join("/"), named.path.join("::")))
            .collect();
        assert_eq!(short, ["inner/super::y::z", "/a::h"]);
        assert_eq!(
            declared,
            [
                vec!["a".to_string()],
                vec!["inner".to_string(), "deep".to_string()]
            ]
        );
    }

    #[test]
    fn a_file_cut_off_anywhere_is_still_read() {
        let rust = "use a::{b, c::{d}};\nmod x { fn f() { r#\"é\"#; b'\\''; 'é'; \"\\\"\"; /* é */ } }\nmod y;\n";
        let python = "from . import (a,\n  b)\nimport x.y as z; s = '''é'''\n";
        for text in [rust, python] {
            for (end, _) in text.char_indices() {
                rust_paths(&text[..end]);
                python_imports(&text[..end]);
            }
        }
        rust_paths(&format!("use {}", "{".repeat(200_000)));
        rust_paths(&format!("use {}", "a::{".repeat(200_000)));
    }

    #[test]
    fn python_imports_cover_relative_and_wrapped_forms() {
        let found = python_imports(
            "\"\"\"\nimport no\n\"\"\"\nimport a.b as c, d\nfrom . import x\nfrom ..p.q import (\n    y,  # why\n    z as w,\n)\n",
        );
        let short: Vec<_> = found
            .iter()
            .map(|(_, dots, module, names)| (*dots, module.as_str(), names.join(" ")))
            .collect();
        assert_eq!(
            short,
            [
                (0, "a.b", String::new()),
                (0, "d", String::new()),
                (1, "", "x".to_string()),
                (2, "p.q", "y z".to_string()),
            ]
        );
    }

    #[test]
    fn paths_join_and_patterns_fill() {
        assert_eq!(join("a/b", "../c/./d"), "a/c/d");
        assert_eq!(join("", "./x"), "x");
        assert_eq!(fill("@/*", "@/a/b"), Some("a/b"));
        assert_eq!(fill("lib", "lib"), Some(""));
        assert_eq!(fill("@/*", "react"), None);
        assert_eq!(upwards("a/b").collect::<Vec<_>>(), ["a/b", "a", ""]);
    }
}
