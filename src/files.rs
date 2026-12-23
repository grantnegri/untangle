//! Which files are looked at, and the one settings file.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

pub const SETTINGS: &str = "untangle.txt";

/// Layers from `untangle.txt`, top first, with what each may hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layer {
    pub name: String,
    pub units: Vec<String>,
    pub why: String,
}

/// A backwards dependency the owner accepts for now, and how many files it may come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allowed {
    pub from: String,
    pub to: String,
    pub files: usize,
    pub why: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Settings {
    pub skip: Vec<String>,
    pub layers: Vec<Layer>,
    pub allowed: Vec<Allowed>,
}

/// One setting a line: `skip PATTERN…`, `layer NAME: UNIT…`, `allow FROM -> TO FILES`. `#` starts the reason.
pub fn parse_settings(text: &str) -> Result<Settings, String> {
    let mut settings = Settings::default();
    // A file saved by some editors starts with a byte-order mark.
    for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let (line, why) = without_reason(line);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let bad = |expected: &str| {
            format!(
                "{SETTINGS}:{}: expected `{expected}`, found `{line}`",
                index + 1
            )
        };
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match word {
            "skip" => settings.skip.extend(units(rest)),
            "layer" => {
                let (name, units) = rest
                    .split_once(':')
                    .ok_or_else(|| bad("layer NAME: UNIT UNIT"))?;
                settings.layers.push(Layer {
                    name: name.trim().to_string(),
                    units: self::units(units),
                    why: why.to_string(),
                });
            }
            "allow" => {
                let expected = "allow FROM -> TO FILES";
                let (from, rest) = split_outside(rest, "->").ok_or_else(|| bad(expected))?;
                let (to, files) = rest
                    .trim()
                    .rsplit_once(char::is_whitespace)
                    .ok_or_else(|| bad(expected))?;
                settings.allowed.push(Allowed {
                    from: from.trim().trim_matches('"').to_string(),
                    to: to.trim().trim_matches('"').to_string(),
                    files: files.parse().map_err(|_| bad(expected))?,
                    why: why.to_string(),
                });
            }
            _ => return Err(bad("skip, layer or allow")),
        }
    }
    Ok(settings)
}

/// `*` stays inside one folder, `**` crosses folders, and a pattern that names a folder holds everything in it.
pub fn matches(pattern: &str, path: &str) -> bool {
    let pattern = pattern.trim_start_matches("./").trim_end_matches('/');
    if pattern == "." {
        return true;
    }
    let path = path.as_bytes();
    // `fits[at]`: whether the part of the pattern read so far, from its end, fits the path from `at` on. Working back
    // from the end costs one pass for each piece, however many stars there are.
    let mut fits: Vec<bool> = (0..=path.len())
        .map(|at| path[at..].first().is_none_or(|byte| *byte == b'/'))
        .collect();
    let mut rest = pattern.as_bytes();
    while let Some((&last, before)) = rest.split_last() {
        let mut next = vec![false; path.len() + 1];
        if rest.ends_with(b"**/") {
            // Any number of whole folders.
            let mut later = false;
            for at in (0..=path.len()).rev() {
                later |= path.get(at) == Some(&b'/') && fits[at + 1];
                next[at] = fits[at] || later;
            }
            rest = &rest[..rest.len() - 3];
        } else if rest.ends_with(b"**") {
            for at in (0..=path.len()).rev() {
                next[at] = fits[at] || at < path.len() && next[at + 1];
            }
            rest = &rest[..rest.len() - 2];
        } else {
            for at in (0..=path.len()).rev() {
                let byte = path.get(at);
                next[at] = match last {
                    b'*' => fits[at] || byte.is_some_and(|byte| *byte != b'/') && next[at + 1],
                    b'?' => byte.is_some_and(|byte| *byte != b'/') && fits[at + 1],
                    _ => byte == Some(&last) && fits[at + 1],
                };
            }
            rest = before;
        }
        fits = next;
    }
    fits[0]
}

/// Whether a unit holds a file. A folder's own `.rs` file beside it is the head of the same Rust module.
pub fn holds(unit: &str, file: &str) -> bool {
    matches(unit, file)
        || file
            .strip_suffix(".rs")
            .is_some_and(|module| matches(unit, module))
}

/// Split at blanks, except inside `"…"`, so a folder can have a space in its name.
fn units(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, part) in text.split('"').enumerate() {
        if at % 2 == 1 {
            found.push(part.to_string());
        } else {
            found.extend(part.split_whitespace().map(str::to_string));
        }
    }
    found
}

/// A unit as `untangle.txt` takes it. What cannot be written there, such as a line break, becomes `?`, which fits any one
/// byte.
pub fn quoted(unit: &str) -> String {
    let unit: String = unit
        .chars()
        .flat_map(|c| {
            let odd = c == '"' || c.is_control();
            let (c, times) = if odd { ('?', c.len_utf8()) } else { (c, 1) };
            std::iter::repeat_n(c, times)
        })
        .collect();
    if unit.contains(char::is_whitespace) || unit.contains('#') || unit.contains("->") {
        format!("\"{unit}\"")
    } else {
        unit.to_string()
    }
}

/// The setting on a line and the reason after `#`.
fn without_reason(line: &str) -> (&str, &str) {
    split_outside(line, "#").map_or((line, ""), |(setting, why)| (setting, why.trim()))
}

/// Split at the first `mark` that is not inside `"…"`.
fn split_outside<'a>(text: &'a str, mark: &str) -> Option<(&'a str, &'a str)> {
    let mut inside = false;
    for (at, c) in text.char_indices() {
        inside ^= c == '"';
        if !inside && text[at..].starts_with(mark) {
            return Some((&text[..at], &text[at + mark.len()..]));
        }
    }
    None
}

/// Tests, stories and fixtures repeat themselves on purpose and may import anything.
pub fn is_test(path: &str) -> bool {
    // A folder or file named for what it holds, whatever comes before: `cuj-tests`, `AppTests`, `androidTest`.
    const HELPERS: &[&str] = &[
        "testutil",
        "testutils",
        "testhelper",
        "testhelpers",
        "testsupport",
        "testkit",
        "fixture",
        "fixtures",
        "__fixtures__",
        "mocks",
    ];
    // Languages that name a class and its file `CartTest`. A `SpeedTest.tsx` may be part of the product.
    const CLASSES: &[&str] = &["java", "kt", "scala", "cs", "swift", "php", "groovy"];
    let folder = |name: &str| {
        HELPERS.contains(&name)
            || ["-tests", "_tests", ".tests", "Tests", ".Test"]
                .iter()
                .any(|end| name.ends_with(end))
            // Gradle's source sets.
            || matches!(name, "androidTest" | "commonTest" | "jvmTest" | "integrationTest")
    };
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    is_known_test(path)
        || folders.split('/').any(folder)
        || HELPERS.contains(&stem)
        || stem == "tests"
        || [".fixture", ".fixtures"]
            .iter()
            .any(|end| stem.ends_with(end))
        || ["-test", "-tests", "_test", "_tests", "_spec"]
            .iter()
            .any(|end| stem.ends_with(end))
        || CLASSES.contains(&extension) && (stem.ends_with("Test") || stem.ends_with("Tests"))
}

/// The files that `names` leaves out of its hints. It is being compared with its new version, so it stays as it was.
fn is_known_test(path: &str) -> bool {
    const FOLDERS: &[&str] = &[
        "test",
        "tests",
        "testing",
        "testdata",
        "testutils",
        "__tests__",
        "__mocks__",
        "mocks",
        "spec",
        "e2e",
        "stories",
        "fixtures",
        "benches",
        "examples",
    ];
    const NAMES: &[&str] = &[
        ".test.",
        ".spec.",
        ".stories.",
        ".e2e.",
        "_test.",
        "_tests.",
        ".test_",
        ".test-",
    ];
    let part = |part: &str| {
        FOLDERS.contains(&part) || part.starts_with("test-") || part.starts_with("test_")
    };
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    folders.split('/').any(part)
        || part(name)
        || NAMES.iter().any(|part| name.contains(part))
        || name == "conftest.py"
}

/// Written by a tool, by its folder, its name, what its first lines say, or lines longer than anyone writes. GitHub's
/// Linguist calls a `.js` file minified when its lines average more than 110 characters.
pub fn is_generated(path: &str, text: &str) -> bool {
    path.split('/')
        .any(|part| matches!(part, "generated" | "__generated__"))
        || path.contains(".generated.")
        || path.contains(".gen.")
        || path.ends_with(".js") && text.len() > 110 * text.lines().count().max(1)
        || text.lines().take(10).any(|line| {
            // `auto-generated`, `autogenerated` and `Auto generated` are one word here.
            let line: String = line
                .to_ascii_lowercase()
                .chars()
                .filter(|c| !matches!(c, ' ' | '-' | '_'))
                .collect();
            line.contains("@generated")
                || line.contains("donotedit")
                || line.contains("autogenerated")
                || line.contains("automaticallygenerated")
                || line.contains("generated") && line.contains("donotmodify")
        })
}

/// Put together by a bundler, by what it writes at the top, or by over 2,000 characters of code on one
/// line. A long line that is a drawing's path, a picture or a paragraph is no sign of that.
pub fn is_built(text: &str) -> bool {
    const BANNERS: &[&str] = &[
        "webpackBootstrap",
        "__webpack_require__",
        "/******/",
        "parcelRequire",
        "var __defProp = Object.defineProperty;",
        "var __create = Object.create;",
        "This code was bundled using `deno bundle`",
        "For license information please see",
    ];
    // `/*! name v1.2.3`, which a build puts over a library.
    let released = text.starts_with("/*!")
        && text.lines().take(3).any(|line| {
            line.split_whitespace().any(|word| {
                let number = word.trim_start_matches(['v', '@']);
                number.starts_with(|c: char| c.is_ascii_digit()) && number.matches('.').count() == 2
            })
        });
    released
        || text
            .lines()
            .take(10)
            .any(|line| BANNERS.iter().any(|banner| line.contains(banner)))
        || text.lines().any(|line| {
            let marks = line.bytes().filter(|b| b";{}()=".contains(b)).count();
            line.len() > 2000 && 20 * marks > line.len()
        })
}

/// Folders that hold somebody else's code, because they carry a license of their own. A package of this repository
/// often carries one too, so a folder with a manifest is not vendored, nor one whose license names the same holder as
/// the repository's.
pub fn vendored_folders(repo: &Repo) -> BTreeSet<String> {
    let licenses = |folder: &str| -> Vec<&String> {
        let files = repo.listed.iter();
        files
            .filter(|file| folder_of(file) == folder && is_license(file))
            .collect()
    };
    let holders = |file: &String| {
        repo.any_text(file)
            .map(|text| holders(&text))
            .unwrap_or_default()
    };
    let ours: Vec<String> = licenses("").into_iter().flat_map(holders).collect();
    let packages: BTreeSet<&str> = repo
        .listed
        .iter()
        .filter(|file| is_manifest(file))
        .map(|file| folder_of(file))
        .collect();
    repo.listed
        .iter()
        .filter(|file| is_license(file))
        .filter(|file| !folder_of(file).is_empty() && !packages.contains(folder_of(file)))
        .filter(|file| {
            !holders(file).iter().any(|holder| {
                ours.iter()
                    .any(|our| our.contains(holder) || holder.contains(our))
            })
        })
        .map(|file| folder_of(file).to_string())
        .collect()
}

fn is_license(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let (stem, extension) = name.split_once('.').unwrap_or((name, ""));
    // `LICENSE-MIT`, but not a page called `license-guide`.
    let stem = match stem.split_once('-') {
        Some((kind, _)) if kind.chars().all(|c| c.is_ascii_uppercase()) => kind,
        _ => stem,
    };
    matches!(extension, "" | "md" | "txt" | "rst")
        && matches!(
            stem.to_ascii_lowercase().as_str(),
            "license" | "licence" | "copying"
        )
}

fn is_manifest(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(
        name,
        "package.json"
            | "Cargo.toml"
            | "pyproject.toml"
            | "setup.py"
            | "setup.cfg"
            | "go.mod"
            | "Package.swift"
            | "pom.xml"
            | "build.gradle"
            | "build.gradle.kts"
            | "composer.json"
    ) || [".csproj", ".podspec", ".gemspec"]
        .iter()
        .any(|end| name.ends_with(end))
}

/// Whom a license names, as in `Copyright (c) 2024-present Some Company, Inc.`, in small letters without the rest.
fn holders(license: &str) -> Vec<String> {
    license
        .lines()
        .filter_map(|line| {
            let line = line.trim_start_matches([' ', '\t', '*', '#', '/']);
            let line = line.to_lowercase();
            let rest = line.strip_prefix("copyright")?;
            let given = |c: char| c.is_ascii_digit() || c == '©';
            if !rest.contains(given) && !rest.contains("(c)") {
                return None;
            }
            let words = rest
                .split(|c: char| !c.is_alphanumeric())
                .filter(|word| !word.is_empty())
                .skip_while(|word| {
                    matches!(*word, "c" | "present" | "by")
                        || word.starts_with(|c: char| c.is_ascii_digit())
                });
            let name = words.collect::<Vec<_>>().join(" ");
            let name = name.trim_end_matches(" all rights reserved");
            (!name.is_empty()).then(|| name.to_string())
        })
        .collect()
}

pub fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// A path and the folders above it, ending with the root, "".
pub fn upwards(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(path), |path| {
        (!path.is_empty()).then(|| folder_of(path))
    })
}

/// Code the map and the inventory read: a language this tool knows, and not a test.
pub fn is_product(file: &str) -> bool {
    !is_test(file) && is_known(file)
}

fn is_known(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, extension)| {
        matches!(
            extension,
            "ts" | "tsx"
                | "mts"
                | "cts"
                | "js"
                | "jsx"
                | "mjs"
                | "cjs"
                | "vue"
                | "svelte"
                | "rs"
                | "py"
        )
    })
}

pub struct Repo {
    pub root: PathBuf,
    /// Tracked files that are not skipped, vendored or generated, sorted.
    pub files: Vec<String>,
    pub known: BTreeSet<String>,
    /// Every file Git lists, those left out of `files` included.
    pub listed: Vec<String>,
    pub settings: Settings,
}

impl Repo {
    pub fn open(path: &Path, skip: &[String]) -> Result<Self, String> {
        let root = PathBuf::from(git(path, &["rev-parse", "--show-toplevel"], None)?.trim());
        let root = root
            .canonicalize()
            .map_err(|error| format!("{}: {error}", root.display()))?;
        let mut settings = if root.join(SETTINGS).symlink_metadata().is_ok() {
            let text = read(&root, SETTINGS)
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .ok_or_else(|| format!("{SETTINGS} is not a text file"))?;
            parse_settings(&text)?
        } else {
            Settings::default()
        };
        settings.skip.extend_from_slice(skip);
        // New files count before their first commit; ignored ones never do.
        let listed = git(
            &root,
            &[
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
            ],
            None,
        )?;
        let marked = marked_files(&root, &listed)?;
        let mut listed: Vec<String> = listed
            .split('\0')
            .filter(|file| !file.is_empty())
            .map(str::to_string)
            .collect();
        listed.sort();
        listed.dedup();
        let files: Vec<String> = listed
            .iter()
            .filter(|file| {
                !marked.contains(*file)
                    && !file
                        .split('/')
                        .any(|part| matches!(part, "node_modules" | "vendor" | "third_party"))
                    && !file.ends_with(".min.js")
                    && !settings.skip.iter().any(|pattern| matches(pattern, file))
            })
            .cloned()
            .collect();
        Ok(Self {
            root,
            known: files.iter().cloned().collect(),
            files,
            listed,
            settings,
        })
    }

    /// Where a file is, or `None` when it is gone or a link out of the repository.
    pub fn path(&self, file: &str) -> Option<PathBuf> {
        inside(&self.root, file)
    }

    /// The text of a file, or `None` when it is gone, binary or a link out of the repository.
    pub fn text(&self, file: &str) -> Option<String> {
        String::from_utf8(read(&self.root, file)?).ok()
    }

    /// The same for a file in any encoding. Letters outside ASCII may come out wrong; names in code do not.
    pub fn any_text(&self, file: &str) -> Option<String> {
        any_text(&read(&self.root, file)?)
    }

    pub fn with_extension(&self, extensions: &[&str]) -> Vec<&str> {
        self.files
            .iter()
            .map(String::as_str)
            .filter(|file| {
                file.rsplit_once('.')
                    .is_some_and(|(_, extension)| extensions.contains(&extension))
            })
            .collect()
    }
}

/// Where a file is, unless it is a link or lies behind one that leaves the repository.
fn inside(root: &Path, file: &str) -> Option<PathBuf> {
    let path = root.join(file);
    let inside =
        path.symlink_metadata().ok()?.is_file() && path.canonicalize().ok()?.starts_with(root);
    inside.then_some(path)
}

fn read(root: &Path, file: &str) -> Option<Vec<u8>> {
    std::fs::read(inside(root, file)?).ok()
}

/// Text in any encoding that keeps ASCII, or `None` for binary data.
fn any_text(bytes: &[u8]) -> Option<String> {
    (!bytes.contains(&0)).then(|| String::from_utf8_lossy(bytes).into_owned())
}

/// Git, without the programs a repository's own settings can have it start: a file watcher, or a transport that fetches
/// what a partial clone left out.
fn git_command(folder: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(folder)
        .args(["-c", "core.fsmonitor=false"])
        .env("GIT_ALLOW_PROTOCOL", "none");
    command
}

/// Files `.gitattributes` calls generated or vendored.
fn marked_files(root: &Path, listed: &str) -> Result<BTreeSet<String>, String> {
    let out = git(
        root,
        &[
            "check-attr",
            "-z",
            "--stdin",
            "linguist-generated",
            "linguist-vendored",
        ],
        Some(listed),
    )?;
    let fields: Vec<&str> = out.split('\0').collect();
    Ok(fields
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|field| matches!(field[2], "set" | "true"))
        .map(|field| field[0].to_string())
        .collect())
}

fn git(folder: &Path, arguments: &[&str], input: Option<&str>) -> Result<String, String> {
    output(git_command(folder).args(arguments), input)
}

/// What a Git command prints, or what it says went wrong.
fn output(command: &mut Command, input: Option<&str>) -> Result<String, String> {
    let mut child = command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not run git: {error}"))?;
    let writer = input.map(|input| {
        let (mut stdin, input) = (child.stdin.take().expect("piped"), input.to_string());
        // Written from its own thread: git answers while it reads, and both pipes can fill.
        std::thread::spawn(move || stdin.write_all(input.as_bytes()))
    });
    let out = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Run `work` over the items on every core and keep the order. Each core takes the next item when it is free, because
/// one file can cost as much as a thousand others.
pub fn parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
        let running: Vec<_> = (0..threads.min(items.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(at) else {
                            return done;
                        };
                        done.push((at, work(item)));
                    }
                })
            })
            .collect();
        running
            .into_iter()
            .flat_map(|thread| thread.join().expect("a worker panicked"))
            .collect()
    });
    done.sort_unstable_by_key(|(at, _)| *at);
    done.into_iter().map(|(_, result)| result).collect()
}

/// Line numbers for byte offsets.
pub struct Lines(Vec<usize>);

impl Lines {
    pub fn new(text: &str) -> Self {
        Self(
            text.bytes()
                .enumerate()
                .filter(|(_, byte)| *byte == b'\n')
                .map(|(at, _)| at)
                .collect(),
        )
    }

    pub fn at(&self, offset: usize) -> usize {
        self.0.partition_point(|newline| *newline < offset) + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_and_their_helpers_are_known_by_their_paths() {
        for path in [
            "internal/testutil/integration/corruption.go",
            "bench/cuj-tests/shop/data.ts",
            "src/cart-test.ts",
            "src/cart_test.go",
            "spec/cart_spec.rb",
            "src/fixtures.ts",
            "src/__fixtures__/a.tsx",
            "app/cart.fixture.js",
            "app/tests.py",
            "Shop.Tests/Cart.cs",
            "ios/ShopTests/Cart.swift",
            "app/src/androidTest/a/Cart.kt",
            "src/CartTest.java",
            "tests/a.rs",
        ] {
            assert!(is_test(path), "{path}");
        }
        for path in [
            "src/latest.ts",
            "src/contests/a.ts",
            "src/SpeedTest.tsx",
            "src/fixtures-list.ts",
            "src/ab-test/plan.ts",
            "src/attest.go",
            "src/openapi-spec.ts",
        ] {
            assert!(!is_test(path), "{path}");
        }
    }

    #[test]
    fn a_license_names_its_holder() {
        for (line, name) in [
            (
                "Copyright (c) 2024-present Some Company, Inc.",
                "some company inc",
            ),
            (
                "   Copyright 2025 Some Company. All rights reserved.",
                "some company",
            ),
            (
                "Copyright © 2021 by A. Person <a@b.example>",
                "a person a b example",
            ),
        ] {
            assert_eq!(holders(line), [name], "{line}");
        }
        assert!(holders("   Copyright [yyyy] [name of copyright owner]\n").is_empty());
        assert!(holders("copyright notice that is included in 2 places\n").len() == 1);
        for file in ["a/LICENSE", "a/LICENSE-MIT", "a/COPYING", "a/license.txt"] {
            assert!(is_license(file), "{file}");
        }
        for file in ["a/license.ts", "a/license-guide.md", "a/LICENSES/x"] {
            assert!(!is_license(file), "{file}");
        }
    }

    #[test]
    fn built_files_show_it_at_the_top_or_by_a_long_line() {
        for text in [
            "/******/ (() => { // webpackBootstrap\n",
            "\"use strict\";\nvar __defProp = Object.defineProperty;\n",
            "/*! For license information please see a.js.LICENSE.txt */\n",
            "/*!\n * thing.js v1.2.3\n */\n",
            &format!("a\n{}\n", "b=c(d);".repeat(300)),
        ] {
            assert!(is_built(text), "{text}");
        }
        for text in [
            "/*!\n * Copyright (c) Some Company\n */\n",
            "// Entry point, bundled by esbuild.\nrun();\n",
            "/* v1.2.3 */\n",
            &format!("<path d=\"{}\" />\n", "M8.4 2c0".repeat(300)),
        ] {
            assert!(!is_built(text), "{text}");
        }
    }

    #[test]
    fn generated_files_say_so_in_several_ways() {
        for text in [
            "# This file was autogenerated by a crate.\n",
            "// Code generated by x. DO NOT EDIT.\n",
            "/* Auto Generated */\n",
            "// @generated\n",
            "// automatically-generated file\n",
            "# Generated by x, do not modify\n",
        ] {
            assert!(is_generated("a.py", text), "{text}");
        }
        for text in ["// Ids are generated by the server.\n", "x = 1\n"] {
            assert!(!is_generated("a.py", text), "{text}");
        }
        assert!(!is_generated(
            "a.py",
            &format!("{}# autogenerated\n", "x = 1\n".repeat(20))
        ));
    }

    #[test]
    fn patterns_stay_in_a_folder_unless_told_otherwise() {
        for (pattern, path, expected) in [
            ("apps/*", "apps/web/src/a.ts", true),
            ("apps/*", "apps", false),
            ("src", "src/a.ts", true),
            ("src", "src2/a.ts", false),
            ("**/releases/**", "data/releases/x/y.py", true),
            ("**/releases", "releases/y.py", true),
            ("*.ts", "src/a.ts", false),
            ("**/*.gen.ts", "src/a/b.gen.ts", true),
            ("packages/ui-?", "packages/ui-a/x", true),
            (".", "any/file.ts", true),
            ("build", "build.rs", false),
            ("a**c", "a/b/c", true),
            ("**/b/*.ts", "a/b/b/c.ts", true),
            ("**/b/*.ts", "a/b/c/d.ts", false),
            (&"*".repeat(400_000), "any", true),
            (&format!("{}b", "**/".repeat(100_000)), "a/c.ts", false),
            (
                "src/*a*a*a*a*a*a*a*a*a*a*a*a*b",
                &format!("src/{}", "a".repeat(200)),
                false,
            ),
        ] {
            assert_eq!(matches(pattern, path), expected, "{pattern:.40} on {path}");
        }
        assert!(holds("src/rules", "src/rules.rs") && holds("src/rules", "src/rules/a.rs"));
        assert!(!holds("src/rules", "src/rules.ts"));
        assert_eq!(quoted("a\n\"b"), "a??b");
        assert_eq!(quoted("a->b"), "\"a->b\"");
        assert!(matches(&quoted("a\n\"b"), "a\n\"b/c.ts"));
    }

    #[test]
    fn settings_name_the_line_that_is_wrong() {
        let good = parse_settings(
            "skip data/** old\n\nlayer screens: src/screens src/app # what people see\nallow src/domain -> src/online 14 # until the client moves\n",
        )
        .unwrap();
        assert_eq!(good.skip, ["data/**", "old"]);
        assert_eq!(good.layers[0].units, ["src/screens", "src/app"]);
        assert_eq!(good.layers[0].why, "what people see");
        assert_eq!(
            (good.allowed[0].to.as_str(), good.allowed[0].files),
            ("src/online", 14)
        );
        assert!(
            parse_settings("\nallow a b")
                .unwrap_err()
                .contains("untangle.txt:2")
        );
        assert!(parse_settings("layers a: b").is_err());
        let odd =
            parse_settings("\u{feff}layer a: \"my app\" \"c#\" b # why\nallow \"my app\" -> b 2\n")
                .unwrap();
        assert_eq!(odd.layers[0].units, ["my app", "c#", "b"]);
        assert_eq!(
            (odd.layers[0].why.as_str(), odd.allowed[0].from.as_str()),
            ("why", "my app")
        );
        let arrow = parse_settings("allow \"a->b\" -> \"c -> d\" 2\n").unwrap();
        assert_eq!(
            (arrow.allowed[0].from.as_str(), arrow.allowed[0].to.as_str()),
            ("a->b", "c -> d")
        );
        assert_eq!(
            (quoted("my app"), quoted("app")),
            ("\"my app\"".to_string(), "app".to_string())
        );
    }

    #[test]
    fn lines_count_from_one() {
        let lines = Lines::new("a\nbc\n");
        assert_eq!([0, 1, 2, 4, 5].map(|at| lines.at(at)), [1, 1, 2, 2, 3]);
    }
}
