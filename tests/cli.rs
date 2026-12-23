//! The commands, run through the binary on small Git repositories.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Repo(PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Repo {
    fn new(files: &[(&str, &str)]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "untangle-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let repo = Repo(std::env::temp_dir().join(name));
        fs::create_dir_all(&repo.0).unwrap();
        repo.git(&["init", "-q", "-b", "main"]);
        repo.commit(files);
        repo
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    fn commit(&self, files: &[(&str, &str)]) {
        for (path, text) in files {
            self.write(path, text);
        }
        self.git(&["add", "-A"]);
        self.git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-qm",
            "change",
        ]);
    }

    fn git(&self, arguments: &[&str]) {
        let done = Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .arg("-C")
            .arg(&self.0)
            .args(arguments)
            .status()
            .unwrap();
        assert!(done.success(), "git {arguments:?}");
    }

    /// The exit status and everything printed.
    fn run(&self, arguments: &[&str]) -> (i32, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_untangle"))
            .args(arguments)
            .arg("--repo")
            .arg(&self.0)
            .output()
            .unwrap();
        let text = [out.stdout, out.stderr].concat();
        (out.status.code().unwrap(), String::from_utf8(text).unwrap())
    }
}

const BUTTON: &str =
    "export function Button(props) {\n  return <button className=\"btn\" {...props} />\n}\n";
const USES_BUTTON: &str = "import { Button } from './ui/button'\nexport const Page = () => <Button onClick={go}>Go</Button>\n";

#[test]
fn a_plain_element_is_reported_only_where_its_package_uses_the_component() {
    let repo = Repo::new(&[
        ("app/package.json", "{\"name\":\"app\"}"),
        ("app/src/ui/button.tsx", BUTTON),
        (
            "app/src/ui/toggle.tsx",
            "export const Toggle = () => <button>on</button>\n",
        ),
        ("app/src/a.tsx", USES_BUTTON),
        ("app/src/b.tsx", USES_BUTTON),
        (
            "app/src/c.tsx",
            "export const Late = () => <button onClick={go}>Go</button>\n",
        ),
        ("site/package.json", "{\"name\":\"site\"}"),
        (
            "site/src/d.tsx",
            "export const Site = () => <button>Go</button>\n",
        ),
    ]);
    let (status, text) = repo.run(&["components"]);
    assert_eq!(status, 0);
    assert!(
        text.contains("Button is used 2 times in 2 files; <button> is written by hand 1 time"),
        "{text}"
    );
    assert!(text.contains("app/src/c.tsx:1  Late"), "{text}");
    // Its neighbour in the library, and a package that has no Button.
    assert!(
        !text.contains("toggle.tsx") && !text.contains("site/"),
        "{text}"
    );
}

#[test]
fn small_components_that_share_a_name_are_not_one_component() {
    let local = |body: &str| {
        format!(
            "const Label = (props) => <span className=\"x y\">{{props.children}}</span>\nexport const {body} = () => <div><Label>a</Label><label>b</label></div>\n"
        )
    };
    let repo = Repo::new(&[
        ("package.json", "{}"),
        ("src/a.tsx", &local("A")),
        ("src/b.tsx", &local("B")),
    ]);
    let (_, text) = repo.run(&["components"]);
    assert!(text.contains("0 elements written by hand"), "{text}");
}

#[test]
fn the_same_markup_is_grouped_once_at_its_largest() {
    let row = |name: &str, label: &str| {
        format!(
            "export const {name} = () => (\n  <div className=\"row gap\">\n    <Switch id=\"{label}\" checked={{on}} onCheckedChange={{set}} />\n    <Label htmlFor=\"{label}\" className=\"text small\">{label}</Label>\n  </div>\n)\n"
        )
    };
    let repo = Repo::new(&[
        ("src/a.tsx", &row("SoundSwitch", "Sound")),
        ("src/b.tsx", &row("LightSwitch", "Light")),
        ("src/a.test.tsx", &row("TestSwitch", "Test")),
    ]);
    let (_, text) = repo.run(&["components"]);
    assert!(
        text.contains("1 repeated piece of markup in 2 places"),
        "{text}"
    );
    assert!(
        text.contains("3 elements × 2, the same structure"),
        "{text}"
    );
    assert!(text.contains("SoundSwitch (all of it)"), "{text}");
}

const LOOPED: &[(&str, &str)] = &[
    (
        "src/ui/page.ts",
        "import { save } from '../store/save'\nimport { rule } from '../rules/rule'\n",
    ),
    ("src/ui/format.ts", "export const format = 1\n"),
    (
        "src/store/save.ts",
        "import { rule } from '../rules/rule'\nexport const save = rule\n",
    ),
    (
        "src/rules/rule.ts",
        "import { format } from '../ui/format'\nexport const rule = format\n",
    ),
    ("src/rules/more.ts", "export const more = 1\n"),
];

#[test]
fn a_loop_names_its_lightest_link_and_the_way_it_runs_against() {
    let (status, text) = Repo::new(LOOPED).run(&["layers"]);
    assert_eq!(status, 0);
    assert!(text.contains("Loop of 3: rules, store, ui"), "{text}");
    assert!(
        text.contains("rules -> ui in 1 file, against ui -> rules"),
        "{text}"
    );
    assert!(
        text.contains("src/rules/rule.ts:1 uses src/ui/format.ts"),
        "{text}"
    );
}

#[test]
fn the_check_holds_code_to_the_layers_as_written() {
    let repo = Repo::new(LOOPED);
    let (status, text) = repo.run(&["layers", "--check"]);
    assert_eq!(status, 2);
    assert!(text.contains("sets no layers"), "{text}");

    let layers = "layer screens: src/ui\nlayer state: src/store\nlayer rules: src/rules # plain functions, no screens\n";
    repo.commit(&[("untangle.txt", layers)]);
    let (status, text) = repo.run(&["layers", "--check"]);
    assert_eq!(status, 1);
    assert!(
        text.contains(
            "src/rules (rules) uses src/ui (screens), which is above it, in 1 file; 0 accepted"
        ),
        "{text}"
    );
    assert!(
        text.contains("rules is for: plain functions, no screens"),
        "{text}"
    );

    repo.commit(&[(
        "untangle.txt",
        &format!("{layers}allow src/rules -> src/ui 1 # until format moves down\n"),
    )]);
    assert_eq!(repo.run(&["layers", "--check"]).0, 0);

    // One more file is over what was accepted.
    repo.commit(&[(
        "src/rules/more.ts",
        "import { format } from '../ui/format'\nexport const more = format\n",
    )]);
    assert_eq!(repo.run(&["layers", "--check"]).0, 1);

    // With the links gone, the check passes and asks for the allowance back.
    repo.commit(&[
        ("src/rules/more.ts", "export const more = 1\n"),
        ("src/rules/rule.ts", "export const rule = 1\n"),
    ]);
    let (status, text) = repo.run(&["layers", "--check"]);
    assert_eq!(status, 0);
    assert!(text.contains("delete its line"), "{text}");

    repo.commit(&[("src/new/thing.ts", "import { rule } from '../rules/rule'\n")]);
    let (status, text) = repo.run(&["layers", "--check"]);
    assert_eq!(status, 1);
    assert!(
        text.contains("1 file in no layer") && text.contains("src/new/thing.ts"),
        "{text}"
    );
}

#[test]
fn proposed_layers_pass_their_own_check() {
    let repo = Repo::new(&[
        ("src/ui/page.ts", "import '../store/save'\n"),
        ("src/store/save.ts", "import '../rules/rule'\n"),
        ("src/rules/rule.ts", "export const rule = 1\n"),
    ]);
    let (_, proposed) = repo.run(&["layers", "--propose"]);
    repo.commit(&[("untangle.txt", &proposed)]);
    let (status, text) = repo.run(&["layers", "--check"]);
    assert_eq!(status, 0, "{proposed}\n{text}");
}

#[test]
fn history_tells_a_name_that_went_from_one_that_was_never_here() {
    let guide = "Call `parse_config` first, then `external_tool`. See `still_here`.\n";
    let repo = Repo::new(&[
        ("README.md", guide),
        ("a.py", "def parse_config(): pass\ndef still_here(): pass\n"),
    ]);
    repo.commit(&[(
        "a.py",
        "def parse_config_file(): pass\ndef still_here(): pass\n",
    )]);
    let (status, text) = repo.run(&["names"]);
    assert_eq!(status, 0);
    assert!(
        text.contains(
            "1 of 3 code names in 1 guide are gone from the code; 1 were not in it when written"
        ),
        "{text}"
    );
    let (gone, never) = text.split_once("Not in the code when written").unwrap();
    assert!(
        gone.contains("README.md:1  parse_config  the code has parse_config_file"),
        "{text}"
    );
    assert!(
        never.contains("external_tool") && !text.contains("still_here"),
        "{text}"
    );

    // A shallow copy cannot tell them apart, and says so.
    let copy = Repo(repo.0.with_extension("shallow"));
    let from = format!("file://{}", repo.0.display());
    repo.git(&[
        "clone",
        "-q",
        "--depth",
        "1",
        &from,
        copy.0.to_str().unwrap(),
    ]);
    let (_, text) = copy.run(&["names"]);
    assert!(
        text.contains("2 of 3 code names") && text.contains("Without its full history"),
        "{text}"
    );
}

/// One side of a pair in jscpd's report: five lines of a file.
fn side(file: &str, line: usize) -> String {
    format!(
        "{{:file \"{file}\", :start-line {line}, :end-line {}}}",
        line + 4
    )
}

/// What jscpd writes when these are alike.
fn candidates(pairs: &[(&str, &str)]) -> String {
    let pairs: Vec<String> = pairs
        .iter()
        .map(|(left, right)| format!("{{:score 1.0 :left {left} :right {right}}}"))
        .collect();
    format!("{{:candidates [{}]}}", pairs.join(" "))
}

/// A jscpd that hands over `report.edn` from beside it, whatever it is asked to read.
#[cfg(unix)]
fn stand_in_jscpd(folder: &Path, report: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(folder).unwrap();
    let script = "#!/bin/sh\nwhile [ \"$1\" != --output ]; do shift; done\ncp \"$(dirname \"$0\")/report.edn\" \"$2/jscpd-report.edn\"\n";
    fs::write(folder.join("report.edn"), report).unwrap();
    let jscpd = folder.join("jscpd");
    fs::write(&jscpd, script).unwrap();
    fs::set_permissions(&jscpd, fs::Permissions::from_mode(0o755)).unwrap();
    jscpd.to_str().unwrap().to_string()
}

#[cfg(unix)]
#[test]
fn copies_and_the_page_use_the_report_jscpd_writes() {
    let body = "  const a = 1\n  const b = 2\n  return a + b + x\n}\n";
    let repo = Repo::new(&[
        ("src/a.ts", &format!("export function total(x) {{\n{body}")),
        (
            "src/b.ts",
            &format!("// </script>\nexport function total(x) {{\n{body}"),
        ),
        (
            "src/generated/c.ts",
            &format!("export function total(x) {{\n{body}"),
        ),
    ]);
    let tools = Repo(repo.0.with_extension("tools"));
    let (a, b, c) = (
        side("src/a.ts", 1),
        side("src/b.ts", 2),
        side("src/generated/c.ts", 1),
    );
    let report = candidates(&[(&a, &b), (&a, &c), (&b, &c)]);
    let jscpd = &stand_in_jscpd(&tools.0, &report);

    let (status, text) = repo.run(&["copies", "--jscpd", jscpd]);
    assert_eq!(status, 0, "{text}");
    assert!(text.contains("5 lines  total × 2, identical"), "{text}");
    assert!(!text.contains("generated"), "{text}");

    let page = tools.0.join("page.html");
    let (status, text) = repo.run(&["--jscpd", jscpd, "--out", page.to_str().unwrap()]);
    assert_eq!(status, 0, "{text}");
    let page = fs::read_to_string(page).unwrap();
    assert!(page.contains("\"name\":\"total\"") && !page.contains("/*DATA*/null"));
    // Source text cannot end the page's own script.
    assert_eq!(page.matches("</script>").count(), 1);

    // Without jscpd the other three checks still make a page.
    let (status, text) = repo.run(&[
        "--jscpd",
        "/nonexistent/jscpd",
        "--out",
        tools.0.join("p.html").to_str().unwrap(),
    ]);
    assert_eq!(status, 0);
    assert!(
        text.contains("Functions: not checked. could not run jscpd"),
        "{text}"
    );
}

#[test]
fn a_wrong_option_says_what_is_right() {
    let repo = Repo::new(&[("a.ts", "")]);
    let (status, text) = repo.run(&["names", "--check"]);
    assert_eq!(status, 2);
    assert!(text.contains("--check works with: layers"), "{text}");
    let (status, text) = repo.run(&["components", "--alike", "80"]);
    assert_eq!(status, 2);
    assert!(text.contains("above 0 and up to 1"), "{text}");
}

#[cfg(unix)]
#[test]
fn a_repository_cannot_supply_the_jscpd_that_runs() {
    use std::os::unix::fs::PermissionsExt;
    let program = |path: PathBuf, script: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    // Git tracks a file that `.gitignore` names, once somebody added it by force.
    let repo = Repo::new(&[("a.ts", ""), ("gen/b.java", "")]);
    repo.commit(&[(".gitignore", "gen\n"), (".ignore", "a.ts\n")]);
    let tools = Repo(repo.0.with_extension("tools"));
    // npx looks for packages and settings in the folder it starts in and those above, up to one with a manifest.
    let npx = format!(
        "#!/bin/sh\npwd > '{0}/started'\nls >> '{0}/started'\ncat config.json >> '{0}/started'\nwhile [ \"$1\" != --output ]; do shift; done\necho '{{:candidates []}}' > \"$2/jscpd-report.edn\"\n",
        tools.0.display()
    );
    program(tools.0.join("npx"), &npx);
    let path = format!("{}:{}", tools.0.display(), std::env::var("PATH").unwrap());
    let out = Command::new(env!("CARGO_BIN_EXE_untangle"))
        .current_dir(&repo.0)
        .env("PATH", path)
        .arg("copies")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let started = fs::read_to_string(tools.0.join("started")).unwrap();
    let (folder, files) = started.split_once('\n').unwrap();
    assert!(!folder.starts_with(repo.0.to_str().unwrap()), "{started}");
    assert!(files.contains("package.json"), "{started}");
    assert!(
        files.contains("/a.ts\"") && files.contains("/gen/b.java\""),
        "{started}"
    );

    // A path to jscpd is read from where the user stands, not from inside the repository.
    program(repo.0.join("bin/jscpd"), "#!/bin/sh\ntouch ran\n");
    let out = Command::new(env!("CARGO_BIN_EXE_untangle"))
        .current_dir(&tools.0)
        .args(["copies", "--jscpd", "bin/jscpd", "--repo"])
        .arg(&repo.0)
        .output()
        .unwrap();
    assert!(!out.status.success() && !repo.0.join("ran").exists());
}

#[test]
fn rust_paths_reach_the_module_they_mean() {
    let repo = Repo::new(&[
        ("Cargo.toml", "[package]\nname = \"tool\"\n"),
        ("src/lib.rs", "pub mod a;\npub mod b;\npub mod c;\n"),
        (
            "src/main.rs",
            "use tool::a::f;\nmod local;\nfn main() { local::go(); f() }\nmod tests { use super::*; }\n",
        ),
        ("src/local.rs", "pub fn go() {}\n"),
        // `super` in the test module is `a` itself, not the crate.
        (
            "src/a.rs",
            "mod part;\npub fn f() { part::p(); self::part::p() }\nmod checks {\n  use super::f;\n  use super::super::b::g;\n}\n",
        ),
        ("src/a/part.rs", "pub fn p() { super::f() }\n"),
        ("src/deep/mod.rs", "mod one;\nmod two;\n"),
        ("src/deep/one.rs", "use super::*;\nfn f() { two::g() }\n"),
        ("src/deep/two.rs", "pub fn g() {}\n"),
        ("src/b.rs", "pub fn g() {}\n"),
        ("src/c.rs", "use crate::a;\n"),
        // A program in `src/bin` is a crate of its own.
        (
            "src/bin/extra.rs",
            "mod b { pub fn g() {} }\nfn main() { crate::b::g(); tool::b::g() }\n",
        ),
    ]);
    let (_, text) = repo.run(&["layers", "--json", "--in", "src"]);
    let (_, deep) = repo.run(&["layers", "--json", "--in", "src/deep"]);
    assert!(
        deep.contains("src/deep/one.rs:2 uses src/deep/two.rs"),
        "{deep}"
    );
    let units: Vec<&str> = text
        .split("\"name\":\"")
        .skip(1)
        .map(|part| part.split('"').next().unwrap())
        .collect();
    let edges: Vec<String> = text
        .split("{\"from\":")
        .skip(1)
        .map(|part| {
            let number = |text: &str| {
                units[text[..text.find(',').unwrap()].parse::<usize>().unwrap()].to_string()
            };
            let to = part.split_once("\"to\":").unwrap().1;
            format!("{} -> {}", number(part), number(to))
        })
        .collect();
    assert_eq!(
        edges,
        [
            "a -> b.rs",
            "bin -> b.rs",
            "c.rs -> a",
            "main.rs -> a",
            "main.rs -> local.rs"
        ],
        "{text}"
    );
}

#[test]
fn a_loose_script_does_not_stand_in_for_a_standard_module() {
    let repo = Repo::new(&[
        ("tools/json.py", "x = 1\n"),
        ("tools/run.py", "import json\n"),
        ("app/main.py", "import json\nimport tools.json\n"),
        ("app/other.py", "import json\n"),
        ("app/adds_a_path.py", "import run\n"),
        ("app/deep/x.py", "y = 1\n"),
        ("svc/pyproject.toml", ""),
        ("svc/json.py", "x = 1\n"),
        ("svc/near.py", "import json\n"),
        ("svc/pkg/__init__.py", ""),
        ("svc/pkg/json.py", "x = 1\n"),
        ("svc/pkg/far.py", "import json\n"),
        ("mail/email/utils.py", "x = 1\n"),
        ("mail/sends.py", "import email.utils\n"),
        ("mailer/reads.py", "from email.utils import parseaddr\n"),
        ("old/imp.py", "x = 1\n"),
        ("old/loads.py", "import imp\n"),
        ("older/loads_too.py", "import imp\n"),
    ]);
    let (_, text) = repo.run(&["layers", "--in", ".", "--json"]);
    assert!(text.contains("\"files\":2,\"typesOnly\":false"), "{text}");
    assert!(
        !text.contains("mailer/") && !text.contains("older/"),
        "{text}"
    );
    assert!(
        text.contains("app/adds_a_path.py:1 uses tools/run.py") && !text.contains("uses svc"),
        "{text}"
    );
    let (_, text) = repo.run(&["layers", "--in", "svc", "--json"]);
    assert!(
        text.contains("svc/near.py:1 uses svc/json.py") && !text.contains("far.py"),
        "{text}"
    );
}

#[test]
fn a_draft_of_the_layers_passes_whatever_the_folders_are_called() {
    let package = |name: &str| format!("{{\"name\":\"{name}\"}}");
    let repo = Repo::new(&[
        ("package.json", &package("top")),
        ("start.ts", "import 'my-app'\n"),
        ("src/my app/package.json", &package("my-app")),
        ("src/my app/index.ts", "import 'inner'\nimport 'c'\n"),
        ("src/my app/inner/package.json", &package("inner")),
        ("src/my app/inner/index.ts", "import 'c'\n"),
        ("c/package.json", &package("c")),
        ("c/index.ts", "import 'my-app'\n"),
        ("c/more.ts", "import 'inner'\n"),
    ]);
    let (_, draft) = repo.run(&["layers", "--propose"]);
    assert!(
        draft.contains(": .\n") && draft.contains("\"src/my app\""),
        "{draft}"
    );
    assert_eq!(draft.matches("\nallow ").count(), 2, "{draft}");
    repo.commit(&[("untangle.txt", &draft)]);
    let (status, text) = repo.run(&["layers", "--check"]);
    assert_eq!(status, 0, "{draft}\n{text}");
    assert!(
        !text.contains("accepts more than there is"),
        "{draft}\n{text}"
    );
}

#[test]
fn the_map_of_a_folder_needs_a_folder_with_code() {
    let repo = Repo::new(LOOPED);
    let (status, text) = repo.run(&["layers", "--in", "nope"]);
    assert_eq!(status, 2);
    assert!(text.contains("no code in `nope`"), "{text}");
    assert_eq!(repo.run(&["layers", "--in", "."]).0, 0);
}

#[test]
fn a_name_is_looked_for_in_everything_but_the_guides() {
    let repo = Repo::new(&[
        (
            "AGENTS.md",
            "`made_by_tool`, `from_vendor`, `old_letters`, `only_a_rule`, `only_a_note`\n",
        ),
        ("src/a.gen.py", "made_by_tool = 1\n"),
        ("vendor/lib.py", "from_vendor = 1\n"),
        (".gitattributes", "*.gen.py linguist-generated\n"),
        (".cursor/rules/style.mdc", "only_a_rule\n"),
        ("notes/one.txt", "only_a_note\n"),
    ]);
    fs::write(repo.0.join("old.py"), b"# caf\xe9\nold_letters = 1\n").unwrap();
    let (_, text) = repo.run(&["names", "--docs", "notes/*.txt"]);
    assert!(
        text.contains("only_a_rule") && text.contains("only_a_note"),
        "{text}"
    );
    for there in ["made_by_tool", "from_vendor", "old_letters"] {
        assert!(!text.contains(there), "{text}");
    }
}

#[test]
fn a_file_that_moved_takes_its_old_name_with_it() {
    let repo = Repo::new(&[
        ("AGENTS.md", "Run `old_thing`.\n"),
        ("old_thing.py", "x = 1\n"),
    ]);
    repo.git(&["mv", "old_thing.py", "new_thing.py"]);
    let gone = "1 of 1 code names in 1 guide are gone";
    let (_, text) = repo.run(&["names"]);
    assert!(text.contains(gone), "{text}");
    repo.commit(&[]);
    let (_, text) = repo.run(&["names"]);
    assert!(text.contains(gone), "{text}");
}

#[test]
fn a_rename_not_committed_yet_is_still_a_name_that_went() {
    let repo = Repo::new(&[
        ("AGENTS.md", "Call `parse_config`.\n"),
        ("a.py", "def parse_config(): pass\n"),
    ]);
    // Settings that name a missing file stop `git blame` by itself.
    repo.git(&["config", "blame.ignoreRevsFile", ".missing"]);
    fs::write(repo.0.join("a.py"), "def read_config(): pass\n").unwrap();
    let (_, text) = repo.run(&["names"]);
    assert!(
        text.contains("1 of 1 code names in 1 guide are gone"),
        "{text}"
    );
}

#[cfg(unix)]
#[test]
fn links_out_of_the_repository_are_not_followed() {
    let repo = Repo::new(&[("inside/a.ts", "import '../b'\n"), ("b.ts", "")]);
    let outside = Repo(repo.0.with_extension("outside"));
    fs::create_dir_all(&outside.0).unwrap();
    fs::write(outside.0.join("a.ts"), "import '../b'\n").unwrap();
    fs::write(outside.0.join("rules"), "layer secret: inside\n").unwrap();
    fs::remove_dir_all(repo.0.join("inside")).unwrap();
    std::os::unix::fs::symlink(&outside.0, repo.0.join("inside")).unwrap();
    let (_, text) = repo.run(&["layers", "--json"]);
    assert!(!text.contains("uses b.ts"), "{text}");
    std::os::unix::fs::symlink(outside.0.join("rules"), repo.0.join("untangle.txt")).unwrap();
    let (status, text) = repo.run(&["layers", "--check"]);
    assert_eq!(status, 2);
    assert!(!text.contains("secret"), "{text}");
}

#[cfg(unix)]
#[test]
fn a_file_name_cannot_steer_the_terminal() {
    let repo = Repo::new(&[
        ("src/\u{1b}[2Jx.ts", "import './ok'\n"),
        ("src/ok.ts", "import './\u{1b}[2Jx'\n"),
        ("src/z.ts", "import './ok'\n"),
    ]);
    let (_, text) = repo.run(&["layers", "--in", "src"]);
    assert!(
        text.contains("\\u{1b}[2Jx.ts") && !text.contains('\u{1b}'),
        "{text}"
    );
    let (_, draft) = repo.run(&["layers", "--propose"]);
    fs::write(repo.0.join("untangle.txt"), &draft).unwrap();
    assert_eq!(repo.run(&["layers", "--check"]).0, 0, "{draft}");
    fs::write(repo.0.join("untangle.txt"), "\u{1b}[2J x\n").unwrap();
    let (status, text) = repo.run(&["layers"]);
    assert_eq!(status, 2);
    assert!(!text.contains('\u{1b}'), "{text}");
}

#[test]
fn a_draft_gives_every_file_that_takes_part_a_layer() {
    let one = [
        ("package.json", "{}"),
        ("src/a/x.ts", "import '../b/x'\n"),
        ("src/b/x.ts", "import '../c/x'\n"),
        ("src/c/x.ts", ""),
    ];
    let two = [
        ("p1/package.json", "{\"name\":\"p1\"}"),
        ("p1/src/a/x.ts", "import '../b/x'\nimport '../c/x'\n"),
        ("p1/src/b/x.ts", ""),
        ("p1/src/c/x.ts", ""),
        ("p2/package.json", "{\"name\":\"p2\"}"),
    ];
    for (files, more) in [
        (&one[..], vec![("vite.config.ts", "import './src/a/x'\n")]),
        (
            &one,
            vec![
                ("scripts/build.ts", "import './lib'\nimport '../src/c/x'\n"),
                ("scripts/lib.ts", ""),
                ("src/c/y.ts", "import '../../scripts/lib'\n"),
            ],
        ),
        (
            &two,
            vec![
                ("p2/src/a/x.ts", "import '../b/x'\n"),
                ("p2/src/b/x.ts", ""),
            ],
        ),
        (
            &two,
            vec![
                ("p2/src/a.ts", "import 'p1/src/a/x'\n"),
                ("tools/run.ts", "import './lib'\n"),
                ("tools/lib.ts", ""),
            ],
        ),
    ] {
        let repo = Repo::new(&[files, &more].concat());
        let (_, draft) = repo.run(&["layers", "--propose"]);
        repo.commit(&[("untangle.txt", &draft)]);
        let (status, text) = repo.run(&["layers", "--check"]);
        assert_eq!(status, 0, "{draft}\n{text}");
        assert!(!text.contains("accepts more"), "{draft}\n{text}");
    }
}

/// A repository can come with its own `.git`, whose settings name programs.
#[cfg(unix)]
#[test]
fn a_repository_cannot_have_git_start_its_programs() {
    let repo = Repo::new(&[
        ("AGENTS.md", "Call `parse_config`.\n"),
        ("a.py", "def parse_config(): pass\n"),
        (".gitattributes", "* filter=x diff=x\n"),
    ]);
    // A repository inside this one has settings of its own.
    let inner = repo.0.join("inner");
    fs::create_dir_all(&inner).unwrap();
    let inner = Repo(inner);
    inner.git(&["init", "-q", "-b", "main"]);
    inner.commit(&[(".gitattributes", "* filter=inner\n"), ("a.txt", "a\n")]);
    repo.commit(&[]);
    let ran = repo.0.join(".git/ran");
    let program = format!("touch '{}'; cat", ran.display());
    for key in [
        "filter.x.clean",
        "filter.x.process",
        "diff.x.textconv",
        "core.fsmonitor",
    ] {
        repo.git(&["config", key, &program]);
    }
    repo.git(&["config", "filter.x.required", "true"]);
    inner.git(&["config", "filter.inner.clean", &program]);
    fs::write(inner.0.join("a.txt"), "b\n").unwrap();
    fs::write(repo.0.join("AGENTS.md"), "Call `parse_config` now.\n").unwrap();
    fs::write(repo.0.join("a.py"), "def read_config(): pass\n").unwrap();
    let (_, text) = repo.run(&["names"]);
    assert!(text.contains("1 of 1 code names"), "{text}");
    repo.run(&["layers"]);
    repo.run(&["drift"]);
    // A change that keeps the size makes Git read the file to tell, and it would pass it through the filter first.
    fs::write(repo.0.join("a.py"), "def parse_config(): fail\n").unwrap();
    let (_, text) = repo.run(&["drift", "--accept"]);
    assert!(text.contains("commit your changes first"), "{text}");
    assert!(!ran.exists());
}

/// Containers and CI pass `safe.directory` this way, and Git reads nothing without it.
#[test]
fn git_settings_from_the_environment_still_count() {
    let repo = Repo::new(&[
        ("AGENTS.md", "Call `parse_config`.\n"),
        ("a.py", "def parse_config(): pass\n"),
    ]);
    repo.commit(&[("a.py", "def read_config(): pass\n")]);
    let output = Command::new(env!("CARGO_BIN_EXE_untangle"))
        .arg("names")
        .current_dir(&repo.0)
        .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "safe.directory")
        .env("GIT_CONFIG_VALUE_0", "*")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("are gone from the code"), "{text}");
}

#[cfg(unix)]
#[test]
fn a_reader_that_stops_early_is_not_an_error() {
    let repo = Repo::new(LOOPED);
    for arguments in [
        &["--help"][..],
        &["--version"],
        &["layers"],
        &["layers", "--json"],
        &["drift"],
    ] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let status = Command::new(env!("CARGO_BIN_EXE_untangle"))
            .args(arguments)
            .current_dir(&repo.0)
            .stdout(writer)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0), "{arguments:?}");
    }
}

const BASELINE: &str = "untangle-baseline.json";

#[test]
fn drift_passes_what_was_accepted_and_names_what_rose() {
    let repo = Repo::new(&[
        ("src/a.py", "import os  # noqa\n"),
        ("src/tests/test_a.py", "x = 1  # type: ignore\n"),
        ("vendor/lib.ts", "// @ts-nocheck\n"),
        ("README.md", "# noqa is explained here\n"),
    ]);
    // Nothing to hold it to yet.
    let (status, text) = repo.run(&["drift"]);
    assert_eq!(status, 0, "{text}");
    assert!(
        text.contains("1  checks switched off in the code (no baseline)")
            && text.contains("src/a.py:1"),
        "{text}"
    );

    let (status, text) = repo.run(&["drift", "--accept"]);
    assert_eq!(status, 0, "{text}");
    assert!(text.contains("Saved untangle-baseline.json"), "{text}");
    let saved = repo.read(BASELINE);
    assert_eq!(
        saved,
        "{\n \"counts\": {\n  \"suppressions\": 1,\n  \"backwardsLinks\": 0\n }\n}\n"
    );
    repo.commit(&[]);
    assert_eq!(repo.run(&["drift"]).0, 0);

    // Tests may switch checks off.
    repo.commit(&[(
        "src/tests/test_a.py",
        "x = 1  # type: ignore\ny = 2  # noqa\n",
    )]);
    let (status, text) = repo.run(&["drift"]);
    assert_eq!(status, 0, "{text}");
    assert!(text.contains("2  checks switched off in tests"), "{text}");

    // A new file counts before it is committed.
    repo.write("src/b.py", "y = 1  # noqa\n");
    let (status, text) = repo.run(&["drift"]);
    assert_eq!(status, 1, "{text}");
    assert!(
        text.contains("2  checks switched off in the code (was 1, ROSE)"),
        "{text}"
    );

    // A rise is not accepted.
    repo.commit(&[]);
    let (status, text) = repo.run(&["drift", "--accept"]);
    assert_eq!(status, 1, "{text}");
    assert!(text.contains("Not accepted, since a count rose"), "{text}");
    assert_eq!(repo.read(BASELINE), saved);

    // A fall is.
    repo.commit(&[("src/a.py", "import os\n"), ("src/b.py", "y = 1\n")]);
    assert_eq!(repo.run(&["drift", "--accept"]).0, 0);
    assert!(repo.read(BASELINE).contains("\"suppressions\": 0"));
}

#[test]
fn drift_counts_the_files_behind_backwards_links() {
    let repo = Repo::new(LOOPED);
    assert_eq!(repo.run(&["drift", "--accept"]).0, 0);
    assert!(repo.read(BASELINE).contains("\"backwardsLinks\": 1"));
    // A second loop, apart from the first.
    repo.commit(&[
        ("src/x/a.ts", "import '../y/a'\n"),
        ("src/y/a.ts", "import '../x/a'\n"),
    ]);
    let (status, text) = repo.run(&["drift"]);
    assert_eq!(status, 1, "{text}");
    assert!(
        text.contains("2  files whose imports run against the rest (loops) (was 1, ROSE)"),
        "{text}"
    );
    let (status, text) = repo.run(&["drift", "--json"]);
    assert_eq!(status, 1, "{text}");
    assert!(
        text.contains("\"rose\":[\"backwardsLinks\"]") && text.contains("\"copiedLines\":null"),
        "{text}"
    );
}

#[test]
fn drift_saves_only_what_matches_a_commit() {
    let repo = Repo::new(&[
        ("a.py", "import os  # noqa\n"),
        ("made/b.py", "x = 1  # noqa\n"),
    ]);
    repo.write("a.py", "import os\n");
    let (status, text) = repo.run(&["drift", "--accept"]);
    assert_eq!(status, 2, "{text}");
    assert!(text.contains("commit your changes first"), "{text}");
    assert!(!repo.0.join(BASELINE).exists());
    repo.git(&["checkout", "-q", "a.py"]);

    // A `skip` line that is not committed changes what is counted.
    repo.write("untangle.txt", "skip made\n");
    let (status, text) = repo.run(&["drift", "--accept"]);
    assert_eq!(status, 2, "{text}");
    assert!(text.contains("commit untangle.txt first"), "{text}");
    repo.commit(&[]);

    // A file that Git does not hold is left out of what is saved, and counted by the next run.
    repo.write("new.py", "y = 1  # noqa\n");
    let (status, text) = repo.run(&["drift", "--accept"]);
    assert_eq!(status, 0, "{text}");
    assert!(
        text.contains("Left out 1 file of code not in Git"),
        "{text}"
    );
    assert!(repo.read(BASELINE).contains("\"suppressions\": 1"));
    assert_eq!(repo.run(&["drift"]).0, 1);

    // The baseline does not say which files it counted, so only `untangle.txt` may choose them.
    let (status, text) = repo.run(&["drift", "--skip", "new.py"]);
    assert_eq!(status, 2, "{text}");
    assert!(text.contains("lines in untangle.txt"), "{text}");
}

#[test]
fn drift_shows_what_changes_together_when_the_history_is_there() {
    let repo = Repo::new(&[
        ("app/a.py", "x = 1\n"),
        ("lib/b.py", "y = 1\n"),
        ("tools/tests/c.py", "z = 1\n"),
    ]);
    repo.commit(&[("app/a.py", "x = 2\n")]);
    let (_, text) = repo.run(&["drift"]);
    // Two parts in one commit and one in the other: tests are not a part.
    assert!(
        text.contains("1.50  parts touched per commit") && text.contains("1  app  +  lib"),
        "{text}"
    );

    let copy = Repo(repo.0.with_extension("shallow"));
    let from = format!("file://{}", repo.0.display());
    repo.git(&[
        "clone",
        "-q",
        "--depth",
        "1",
        &from,
        copy.0.to_str().unwrap(),
    ]);
    let (status, text) = copy.run(&["drift"]);
    assert_eq!(status, 0, "{text}");
    assert!(
        text.contains("not counted without the full history") && !text.contains("app  +  lib"),
        "{text}"
    );
}

#[test]
fn a_damaged_baseline_is_an_error_not_a_first_run() {
    let repo = Repo::new(&[("a.py", "x = 1\n")]);
    for damaged in [
        "<<<<<<< ours\n",
        "{}",
        "{\"counts\": {}}",
        "{\"counts\": {\"suppressions\": -1, \"backwardsLinks\": 0}}",
    ] {
        repo.write(BASELINE, damaged);
        let (status, text) = repo.run(&["drift"]);
        assert_eq!(status, 2, "{damaged}: {text}");
        assert!(text.contains("Restore it from Git"), "{text}");
    }
    // A count made by a later version cannot be left unchecked.
    let newer = "{\"counts\": {\"suppressions\": 0, \"backwardsLinks\": 0, \"newer\": 1}}";
    repo.write(BASELINE, newer);
    let (status, text) = repo.run(&["drift", "--accept"]);
    assert_eq!(status, 2, "{text}");
    assert!(text.contains("cannot make: newer"), "{text}");
    assert_eq!(repo.read(BASELINE), newer);
}

#[cfg(unix)]
#[test]
fn drift_does_not_write_through_a_link() {
    let repo = Repo::new(&[("a.py", "x = 1\n")]);
    let outside = repo.0.with_extension("elsewhere");
    std::os::unix::fs::symlink(&outside, repo.0.join(BASELINE)).unwrap();
    let (status, text) = repo.run(&["drift", "--accept"]);
    assert_eq!(status, 2, "{text}");
    assert!(!outside.exists());
}

#[cfg(unix)]
#[test]
fn drift_keeps_counting_copies_once_they_are_accepted() {
    let total = "export function total(x) {\n  const a = 1\n  const b = 2\n  return a + b + x\n}\n";
    let repo = Repo::new(&[("src/a.ts", total), ("src/b.ts", total)]);
    let tools = Repo(repo.0.with_extension("tools"));
    let (a, b, c) = (
        side("src/a.ts", 1),
        side("src/b.ts", 1),
        side("src/c.ts", 1),
    );
    let jscpd = &stand_in_jscpd(&tools.0, &candidates(&[(&a, &b)]));
    let (_, text) = repo.run(&["drift", "--jscpd", jscpd]);
    assert!(text.contains("not counted. Add --copies"), "{text}");
    let (status, text) = repo.run(&["drift", "--accept", "--copies", "--jscpd", jscpd]);
    assert_eq!(status, 0, "{text}");
    assert!(repo.read(BASELINE).contains("\"copiedLines\": 5"));
    repo.commit(&[]);

    // Without --copies from here on.
    let (status, text) = repo.run(&["drift", "--jscpd", jscpd]);
    assert_eq!(status, 0, "{text}");
    assert!(
        text.contains("5  lines that would go if each function had one copy (was 5)"),
        "{text}"
    );
    // A count in the baseline that cannot be made is not passed over.
    let (status, text) = repo.run(&["drift", "--accept", "--jscpd", "/nonexistent/jscpd"]);
    assert_eq!(status, 2, "{text}");
    assert!(
        text.contains("copied functions could not be counted"),
        "{text}"
    );

    repo.commit(&[("src/c.ts", total)]);
    let three = candidates(&[(&a, &b), (&a, &c), (&b, &c)]);
    fs::write(tools.0.join("report.edn"), three).unwrap();
    let (status, text) = repo.run(&["drift", "--jscpd", jscpd]);
    assert_eq!(status, 1, "{text}");
    assert!(
        text.contains("10  lines that would go if each function had one copy (was 5, ROSE)"),
        "{text}"
    );
    // Starting over has to ask for the copies again.
    let (status, text) = repo.run(&["drift", "--accept", "--jscpd", jscpd]);
    assert_eq!(status, 1, "{text}");
    assert!(text.contains("drift --accept --copies"), "{text}");
}
