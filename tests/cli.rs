//! The commands, run through the binary on small Git repositories.

use std::fs;
use std::path::PathBuf;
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

    fn commit(&self, files: &[(&str, &str)]) {
        for (path, text) in files {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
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
    // Most of these are right as they are, so they have to be asked for.
    let (_, text) = repo.run(&["components"]);
    assert!(!text.contains("by hand"), "{text}");
    let (_, json) = repo.run(&["components", "--json"]);
    assert!(json.contains("\"bypassed\":null"), "{json}");
    let (status, text) = repo.run(&["components", "--by-hand"]);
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
    let (_, text) = repo.run(&["components", "--by-hand"]);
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

#[test]
fn components_that_share_a_name_are_listed_though_their_markup_differs() {
    let card = |draws: &str| {
        format!(
            "function StatCard({{ label }}) {{\n  return {draws}\n}}\nexport const use = () => <StatCard label=\"a\" />\n"
        )
    };
    let row = |name: &str| format!("export const {name} = () => <li><b>a</b></li>\n");
    let panel = "export const Panel = () => (\n  <div className=\"row gap\">\n    <Switch id=\"a\" checked={on} onCheckedChange={set} />\n    <Label htmlFor=\"a\" className=\"text small\">a</Label>\n  </div>\n)\n";
    let repo = Repo::new(&[
        ("package.json", "{}"),
        ("src/a.tsx", &card("<div><p>{label}</p><p>1</p></div>")),
        ("src/b.tsx", &card("<section>{label}</section>")),
        ("src/a.test.tsx", &card("<i>{label}</i>")),
        // Only loads the real one.
        (
            "src/app.tsx",
            "const StatCard = lazy(() => import('./a'))\n",
        ),
        // One component for two platforms, two versions of a file, and what a framework asks for.
        ("src/tab.tsx", &row("Tab")),
        ("src/tab.web.tsx", &row("Tab")),
        ("src/list.tsx", &row("List")),
        ("src/list.old.tsx", &row("List")),
        ("src/x/layout.tsx", &row("Layout")),
        ("src/y/layout.tsx", &row("Layout")),
        // Already listed as the same markup.
        ("src/c.tsx", panel),
        ("src/d.tsx", panel),
    ]);
    let (_, text) = repo.run(&["components"]);
    assert!(
        text.contains("1 name used by more than one component"),
        "{text}"
    );
    assert!(
        text.contains("  StatCard × 2\n      src/a.tsx:1  div>p*2\n      src/b.tsx:1  section\n"),
        "{text}"
    );
    assert!(
        text.contains("List × 2, often fine: versions of one file"),
        "{text}"
    );
    for name in ["Tab ×", "Layout ×", "Panel ×"] {
        assert!(!text.contains(name), "{name}\n{text}");
    }
    let (_, json) = repo.run(&["components", "--json"]);
    assert!(
        json.contains("\"sameName\":[{\"name\":\"StatCard\",\"apart\":null,\"onePackage\":true,\"places\":[{\"file\":\"src/a.tsx\",\"line\":1,\"endLine\":3,\"exported\":false,\"props\":[\"label\"],\"draws\":\"div>p*2\",\"usedIn\":1"),
        "{json}"
    );
}

#[test]
fn forms_that_share_a_name_but_not_their_fields_are_not_listed() {
    let form = |props: &str, fields: &str| {
        format!(
            "export function EditForm({{ {props}, onSubmit, onClose }}) {{\n  return <form onSubmit={{onSubmit}}>{fields}<Save /></form>\n}}\n"
        )
    };
    let place = form("street, city", "<Street /><City /><Zip />");
    let person = form("email", "<Email /><Photo /><Phone /><Birthday />");
    let same = form("city, street", "<Map /><Pin /><Search />");
    let repo = Repo::new(&[
        ("src/place.tsx", &place),
        ("src/person.tsx", &person),
        ("src/__fixtures__/place.tsx", &place),
    ]);
    let (_, text) = repo.run(&["components"]);
    assert!(!text.contains("EditForm"), "{text}");
    let repo = Repo::new(&[
        ("src/place.tsx", &place),
        ("src/person.tsx", &person),
        ("src/pick.tsx", &same),
    ]);
    let (_, text) = repo.run(&["components"]);
    assert!(
        text.contains("EditForm × 2") && !text.contains("person.tsx"),
        "{text}"
    );
}

#[test]
fn folders_that_share_many_names_take_one_line() {
    let names = ["Alert", "Badge", "Card", "Dialog", "Field"];
    let draw = |name: &str, tag: &str| {
        format!("export const {name} = () => (\n  <{tag}>\n    <{tag} />\n  </{tag}>\n)\n")
    };
    let mut files: Vec<(String, String)> = Vec::new();
    for name in names {
        files.push((format!("ui/{name}.tsx"), draw(name, "div")));
        files.push((format!("kit/ui/{name}.tsx"), draw(name, "p")));
    }
    // One in the two folders and somewhere else, and one that shares no more than its name.
    files.push(("src/Card.tsx".into(), draw("Card", "p")));
    files.push(("src/Tile.tsx".into(), draw("Tile", "b")));
    files.push(("ui/Tile.tsx".into(), draw("Tile", "i")));
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let repo = Repo::new(&files);
    let (_, text) = repo.run(&["components"]);
    assert!(
        text.contains("  kit/ui and ui share 4 names: Alert, Badge, Dialog, Field\n"),
        "{text}"
    );
    assert!(
        text.contains("Card × 2") && !text.contains("ui/Card.tsx:1  div"),
        "{text}"
    );
    assert!(
        !text.contains("Alert ×") && !text.contains("Tile"),
        "{text}"
    );
    let (_, json) = repo.run(&["components", "--json"]);
    assert!(
        json.contains("\"sameNameFolders\":[{\"folders\":[\"kit/ui\",\"ui\"],\"names\":[\"Alert\",\"Badge\",\"Dialog\",\"Field\"]}]"),
        "{json}"
    );
}

#[test]
fn a_component_of_one_element_is_compared_when_it_looks_like_something() {
    let dot = |name: &str, on: &str| {
        format!(
            "function {name}({{ status }}) {{\n  const color = status === '{on}' ? 'green' : 'red'\n  return <span className={{`inline-block h-2 w-2 rounded-full shrink-0 ${{color}}`}} title={{status}} />\n}}\n"
        )
    };
    let repo = Repo::new(&[
        (
            "src/a.tsx",
            &(dot("JobDot", "done") + &dot("MailDot", "sent")),
        ),
        // Too little to go by, and part of something larger.
        (
            "src/b.tsx",
            "export const A = () => <div className=\"flex\">a</div>\nexport const B = () => <div className=\"flex\">b</div>\n",
        ),
        (
            "src/c.tsx",
            "export const C = () => <p><span className=\"inline-block h-2 w-2 rounded-full shrink-0\" title=\"c\" /></p>\n",
        ),
    ]);
    let (_, text) = repo.run(&["components"]);
    assert!(
        text.contains("1 repeated piece of markup in 2 places"),
        "{text}"
    );
    assert!(
        text.contains("JobDot (all of it)") && text.contains("MailDot (all of it)"),
        "{text}"
    );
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

#[cfg(unix)]
#[test]
fn copies_and_the_page_use_the_report_jscpd_writes() {
    use std::os::unix::fs::PermissionsExt;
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
    fs::create_dir_all(&tools.0).unwrap();
    let side = |file: &str, line: usize| {
        format!(
            "{{:file \"{file}\", :start-line {line}, :end-line {}}}",
            line + 4
        )
    };
    let pair = |left: &str, right: &str| format!("{{:score 1.0 :left {left} :right {right}}}");
    let (a, b, c) = (
        side("src/a.ts", 1),
        side("src/b.ts", 2),
        side("src/generated/c.ts", 1),
    );
    let report = format!(
        "{{:candidates [{} {} {}]}}",
        pair(&a, &b),
        pair(&a, &c),
        pair(&b, &c)
    );
    let script = "#!/bin/sh\nwhile [ \"$1\" != --output ]; do shift; done\ncp \"$(dirname \"$0\")/report.edn\" \"$2/jscpd-report.edn\"\n";
    fs::write(tools.0.join("report.edn"), report).unwrap();
    let jscpd = tools.0.join("jscpd");
    fs::write(&jscpd, script).unwrap();
    fs::set_permissions(&jscpd, fs::Permissions::from_mode(0o755)).unwrap();
    let jscpd = jscpd.to_str().unwrap();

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

#[cfg(unix)]
#[test]
fn a_folder_with_a_license_of_its_own_and_a_built_file_are_not_ours_to_merge() {
    let code = "function f(x) {\n  return x + 1\n}\n";
    let built = format!("{code}{}\n", "b=c(d);".repeat(300));
    let mit = |name: &str| format!("MIT License\n\nCopyright (c) 2024 {name}\n");
    let repo = Repo::new(&[
        ("LICENSE", &mit("Our Company, Inc.")),
        ("src/a.ts", code),
        ("src/deps/theirs/COPYING", &mit("A. Person")),
        ("src/deps/theirs/lib/b.ts", code),
        // A package of this repository, and a part of it under other terms.
        ("packages/one/LICENSE", &mit("A. Person")),
        ("packages/one/package.json", "{}"),
        ("packages/one/c.ts", code),
        ("src/paid/LICENSE", &mit("Our Company")),
        ("src/paid/d.ts", code),
        ("src/app.js", &built),
    ]);
    let files = [
        "src/a.ts",
        "src/deps/theirs/lib/b.ts",
        "packages/one/c.ts",
        "src/paid/d.ts",
        "src/app.js",
    ];
    let (_tools, jscpd) = jscpd_that_finds(&repo, &[&files]);
    let (_, text) = repo.run(&["copies", "--jscpd", &jscpd]);
    for (file, listed) in files.iter().zip([true, false, true, true, false]) {
        assert_eq!(text.contains(file), listed, "{file}\n{text}");
    }
}

/// A jscpd that reports one function, on the first three lines of each of these files.
#[cfg(unix)]
fn jscpd_that_finds(repo: &Repo, families: &[&[&str]]) -> (Repo, String) {
    use std::os::unix::fs::PermissionsExt;
    let side = |file: &str| format!("{{:file \"{file}\", :start-line 1, :end-line 3}}");
    let mut pairs = String::new();
    for files in families {
        for (at, a) in files.iter().enumerate() {
            for b in &files[at + 1..] {
                pairs += &format!("{{:score 1.0 :left {} :right {}}}", side(a), side(b));
            }
        }
    }
    let tools = Repo(repo.0.with_extension("tools"));
    fs::create_dir_all(&tools.0).unwrap();
    fs::write(
        tools.0.join("report.edn"),
        format!("{{:candidates [{pairs}]}}"),
    )
    .unwrap();
    let jscpd = tools.0.join("jscpd");
    fs::write(&jscpd, "#!/bin/sh\nwhile [ \"$1\" != --output ]; do shift; done\ncp \"$(dirname \"$0\")/report.edn\" \"$2/jscpd-report.edn\"\n").unwrap();
    fs::set_permissions(&jscpd, fs::Permissions::from_mode(0o755)).unwrap();
    let jscpd = jscpd.to_str().unwrap().to_string();
    (tools, jscpd)
}

const TOTAL: &str = "export function total(x) {\n  return x * 2\n}\n";

#[cfg(unix)]
#[test]
fn many_small_functions_with_other_names_come_last_and_empty_ones_not_at_all() {
    let work = |name: &str| format!("def {name}(a):\n    b = a + 1\n    return b * 2\n");
    let hook = "def run(self, a):\n    \"\"\"Runs.\"\"\"\n    pass\n";
    let (a, b) = (work("one"), work("two"));
    let repo = Repo::new(&[
        ("a.py", &a),
        ("b.py", &b),
        ("c.py", &b),
        ("c2.py", &b),
        ("c3.py", &b),
        ("d.py", &work("same")),
        ("e.py", &work("same").replace("+ 1", "+ 3")),
        ("f.py", hook),
        ("g.py", hook),
        ("h.py", &work("left")),
        ("i.py", &work("right").replace("+ 1", "+ 3")),
    ]);
    let (_tools, jscpd) = jscpd_that_finds(
        &repo,
        &[
            &["a.py", "b.py", "c.py", "c2.py", "c3.py"],
            &["d.py", "e.py"],
            &["f.py", "g.py"],
            &["h.py", "i.py"],
        ],
    );
    let (_, text) = repo.run(&["copies", "--jscpd", &jscpd]);
    let same = text.find("same × 2").expect(&text);
    let other = text
        .find("two, one × 5, same shape, often fine: small, with different names")
        .expect(&text);
    assert!(same < other && !text.contains("f.py"), "{text}");
    // Two places are no pattern.
    assert!(
        text.contains("left, right × 2") && !text.contains("left, right × 2, same shape, often"),
        "{text}"
    );
    let (_, json) = repo.run(&["copies", "--json", "--jscpd", &jscpd]);
    let at = |name: &str| json.find(&format!("\"name\":\"{name}\"")).expect(&json);
    assert!(at("same") < at("two, one"), "{json}");
}

#[cfg(unix)]
#[test]
fn a_copy_is_marked_when_nothing_imports_its_file() {
    let repo = Repo::new(&[
        ("src/used.ts", TOTAL),
        ("src/left.ts", TOTAL),
        ("src/tested.ts", TOTAL),
        ("src/page.ts", "import { total } from './used'\n"),
        ("src/tested.test.ts", "import { total } from './tested'\n"),
        // Prose that names the file does not use it.
        ("README.md", "See src/left.ts\n"),
        // Nothing imports either of these, so there is no side to keep.
        ("src/one.ts", TOTAL),
        ("src/two.ts", TOTAL),
        ("lib/A.java", TOTAL),
        ("lib/B.java", TOTAL),
    ]);
    let (_tools, jscpd) = jscpd_that_finds(
        &repo,
        &[
            &["src/used.ts", "src/left.ts", "src/tested.ts"],
            &["src/one.ts", "src/two.ts"],
            &["lib/A.java", "lib/B.java"],
        ],
    );
    let (status, text) = repo.run(&["copies", "--jscpd", &jscpd]);
    assert_eq!(status, 0, "{text}");
    for line in [
        "In 1 of them a copy is in a file that nothing imports",
        "src/left.ts:1  nothing imports this file\n",
        "src/tested.ts:1\n",
        "src/used.ts:1\n",
        "src/one.ts:1\n",
        "lib/A.java:1\n",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    let (_, json) = repo.run(&["copies", "--json", "--jscpd", &jscpd]);
    for part in [
        "\"file\":\"src/left.ts\",\"line\":1,\"endLine\":3,\"unimported\":true,\"importedBy\":0,\"importedByTests\":0,\"maybeLoaded\":null",
        "\"file\":\"src/used.ts\",\"line\":1,\"endLine\":3,\"unimported\":false,\"importedBy\":1",
        "\"file\":\"src/one.ts\",\"line\":1,\"endLine\":3,\"unimported\":false,\"importedBy\":0",
        // Java's imports are not read, so nothing is known.
        "\"file\":\"lib/A.java\",\"line\":1,\"endLine\":3,\"unimported\":false,\"importedBy\":null",
    ] {
        assert!(json.contains(part), "{part}\n{json}");
    }
}

#[cfg(unix)]
#[test]
fn a_file_that_runs_without_an_import_is_not_marked() {
    let loaded = [
        ("app/src/main.ts", TOTAL),
        ("app/src/settings.ts", TOTAL),
        ("app/src/aliased.ts", TOTAL),
        ("app/src/lib/deep.ts", TOTAL),
        ("app/src/langs/en.ts", TOTAL),
        ("app/src/entries/public.ts", TOTAL),
        ("app/src/routes/about.ts", TOTAL),
        (
            "app/tools/run.ts",
            "#!/usr/bin/env node\nexport function total(x) {\n  return x * 2 }\n",
        ),
        (
            "app/tools/by_hand.ts",
            "function total(x) {\n  return x * 2\n}\ntotal(1)\n",
        ),
        ("app/tools/explained.ts", TOTAL),
        ("starter/src/card.ts", TOTAL),
        ("app/src/keys.ios.ts", TOTAL),
        ("app/src/keys.tv.ts", TOTAL),
        ("jobs/clean.py", "def total(x):\n  y = x\n  return y\n"),
        ("jobs/plugins/a.py", "def total(x):\n  y = x\n  return y\n"),
        (
            "jobs/alone.py",
            "def total(x):\n  y = x\n  return y\nif __name__ == '__main__':\n  total(1)\n",
        ),
        ("crate/src/declared.rs", "pub fn total() {\n\n}\n"),
    ];
    let around = [
        (
            "app/package.json",
            "{\"name\":\"app\",\"exports\":{\"./*\":\"./dist/entries/*.js\"}}",
        ),
        (
            "app/index.html",
            "<script src=\"/src/settings.ts\"></script>\n",
        ),
        // An alias that only the bundler knows.
        ("app/src/a.astro", "import { total } from '~/lib/deep'\n"),
        ("app/src/b.ts", "import { total } from '@src/aliased'\n"),
        (
            "app/src/i18n.ts",
            "export const load = name => import(`./langs/${name}.ts`)\n",
        ),
        (
            "app/README.md",
            "Run `node tools/explained.ts`. src/left.ts is old.\n",
        ),
        ("deploy/jobs.yaml", "run: jobs.clean:total\n"),
        (
            "jobs/load.py",
            "import importlib\nimportlib.import_module(f\"jobs.plugins.{name}\")\n",
        ),
        ("crate/Cargo.toml", "[package]\nname = \"krate\"\n"),
        ("crate/src/lib.rs", "mod declared;\n"),
        ("app/src/used.ts", TOTAL),
        ("app/src/c.ts", "import './used'\n"),
        ("app/src/left.ts", TOTAL),
    ];
    let repo = Repo::new(&[&loaded[..], &around[..]].concat());
    let mut files: Vec<&str> = loaded.iter().map(|(file, _)| *file).collect();
    files.extend(["app/src/used.ts", "app/src/left.ts"]);
    let (_tools, jscpd) = jscpd_that_finds(&repo, &[&files]);
    let (_, text) = repo.run(&["copies", "--all", "--jscpd", &jscpd]);
    let marked: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("nothing imports this file"))
        .collect();
    assert_eq!(marked.len(), 1, "{text}");
    assert!(marked[0].contains("app/src/left.ts"), "{text}");
}

/// Copied folders end in the same paths, so what names one must not stand for the other.
#[cfg(unix)]
#[test]
fn an_import_of_one_copy_does_not_count_for_its_twin() {
    let repo = Repo::new(&[
        ("a/package.json", "{\"name\":\"a\"}"),
        (
            "a/tsconfig.json",
            "{\"compilerOptions\":{\"paths\":{\"@/*\":[\"./src/*\"]}}}",
        ),
        ("a/src/lib/money.ts", TOTAL),
        ("a/src/page.ts", "import { total } from '@/lib/money'\n"),
        ("a/src/near.ts", "import { total } from './lib/money'\n"),
        ("b/package.json", "{\"name\":\"b\"}"),
        ("b/src/lib/money.ts", TOTAL),
        ("p/jobs/clean.py", TOTAL),
        ("p/run.py", "from jobs.clean import total\n"),
        ("q/jobs/clean.py", TOTAL),
    ]);
    let (_tools, jscpd) = jscpd_that_finds(
        &repo,
        &[
            &["a/src/lib/money.ts", "b/src/lib/money.ts"],
            &["p/jobs/clean.py", "q/jobs/clean.py"],
        ],
    );
    let (_, text) = repo.run(&["copies", "--jscpd", &jscpd]);
    for (file, marked) in [
        ("a/src/lib/money.ts", false),
        ("b/src/lib/money.ts", true),
        ("p/jobs/clean.py", false),
        ("q/jobs/clean.py", true),
    ] {
        let line = format!("{file}:1  nothing imports this file");
        assert_eq!(text.contains(&line), marked, "{file}\n{text}");
    }
}

#[test]
fn a_wrong_option_says_what_is_right() {
    let repo = Repo::new(&[("a.ts", "")]);
    let (status, text) = repo.run(&["copies", "--check"]);
    assert_eq!(status, 2);
    assert!(text.contains("--check works with: layers"), "{text}");
    let (status, text) = repo.run(&["names"]);
    assert_eq!(status, 2);
    assert!(text.contains("moved to jit-doc-tree"), "{text}");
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
    let repo = Repo::new(LOOPED);
    repo.commit(&[(".gitattributes", "* filter=x diff=x\n")]);
    let ran = repo.0.join(".git/ran");
    let program = format!("touch '{}'; cat", ran.display());
    for key in ["filter.x.clean", "diff.x.textconv", "core.fsmonitor"] {
        repo.git(&["config", key, &program]);
    }
    fs::write(repo.0.join("new.ts"), "").unwrap();
    for command in ["layers", "components", "inventory"] {
        assert_eq!(repo.run(&[command]).0, 0);
    }
    assert!(!ran.exists());
}

/// Containers and CI pass `safe.directory` this way, and Git reads nothing without it.
#[test]
fn git_settings_from_the_environment_still_count() {
    let repo = Repo::new(LOOPED);
    let output = Command::new(env!("CARGO_BIN_EXE_untangle"))
        .arg("layers")
        .current_dir(&repo.0)
        .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "safe.directory")
        .env("GIT_CONFIG_VALUE_0", "*")
        .status()
        .unwrap();
    assert!(output.success());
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

#[test]
fn a_component_says_what_it_draws_what_it_takes_and_who_uses_it() {
    let repo = Repo::new(&[
        (
            "src/ui/card.tsx",
            "// A box with a heading.\nexport function Card({ title, children }: { title: string; children?: Node }) {\n  return <section><h2>{title}</h2>{children}</section>\n}\nexport const Lone = () => <Card title=\"a\"><p/></Card>\n",
        ),
        (
            "src/ui/popover.tsx",
            "import * as Base from 'base'\nexport const Popover = Base.Root\nexport default Popover\n",
        ),
        ("src/ui/rail.tsx", "export const Rail = () => <nav/>\n"),
        ("src/ui/rail.web.tsx", "export const Rail = () => <div/>\n"),
        // Files that only hand names on.
        (
            "src/ui/index.ts",
            "export * from './card'\nexport { default as Popover } from './popover'\nexport { Rail } from './rail'\n",
        ),
        ("src/index.ts", "export * from './ui'\n"),
        (
            "src/a.tsx",
            "import { Card as Box, Popover, Rail } from '.'\nexport const A = () => (\n  <Box title=\"x\"><Popover/><Rail/></Box>\n)\n",
        ),
        (
            "src/b.tsx",
            "import * as ui from './ui'\nexport const B = () => <ui.Card/>\n",
        ),
        (
            "src/c.ts",
            "import { Card } from './ui/card'\nexport const views = { card: Card }\n",
        ),
        // None of these is a use of it.
        (
            "src/d.tsx",
            "import type { Card } from './ui/card'\nimport { Rail } from 'other'\nexport const D = () => <Rail/>\n",
        ),
        (
            "src/a.test.tsx",
            "import { Card } from './ui'\nexport const T = () => <Card/>\n",
        ),
        (
            "src/plain.ts",
            "export function total(a: number) {\n  return a\n}\n",
        ),
    ]);
    let (status, json) = repo.run(&["inventory", "--components", "--json"]);
    assert_eq!(status, 0, "{json}");
    for part in [
        "\"props\":[\"title\",\"children?\"],\"draws\":\"section>h2\",\"usedIn\":4,\"usedAt\":\"src/a.tsx:3\"",
        "\"signature\":\"Popover = Base.Root\"",
        "\"props\":null,\"draws\":\"Base.Root\",\"usedIn\":1,\"usedAt\":\"src/a.tsx:3\"",
        "\"draws\":\"nav\",\"usedIn\":1,",
        "\"draws\":\"div\",\"usedIn\":1,",
        "\"props\":[],\"draws\":\"Card>p\",\"usedIn\":0,\"usedAt\":null",
    ] {
        assert!(json.contains(part), "{part}\n{json}");
    }
    assert!(!json.contains("total"), "{json}");
    // The full list has the same facts, and functions as before.
    let (_, json) = repo.run(&["inventory", "--json"]);
    assert!(
        json.contains("\"draws\":\"section>h2\"") && json.contains("total(a: number)"),
        "{json}"
    );

    let (_, text) = repo.run(&["inventory", "--components"]);
    let line = "  2  export Card(title, children?)  4 files  section>h2  # A box with a heading.\n";
    assert!(text.contains(line) && !text.contains("total"), "{text}");
    assert_eq!(repo.run(&["copies", "--components"]).0, 2);
}

#[test]
fn a_long_outline_is_cut_short_only_without_all() {
    let rows: String = (0..30).map(|n| format!("<Row{n} />")).collect();
    let props: Vec<String> = (0..30).map(|n| format!("prop{n}")).collect();
    let long = format!(
        "export const Long = ({{ {} }}) => <div>{rows}</div>\n",
        props.join(", ")
    );
    let repo = Repo::new(&[("src/a.tsx", &long)]);
    let (_, text) = repo.run(&["inventory", "--components"]);
    assert!(
        text.contains("--all has all of it") && !text.contains("Row29") && !text.contains("prop29"),
        "{text}"
    );
    let (_, text) = repo.run(&["inventory", "--components", "--all"]);
    assert!(
        text.contains("Row29") && text.contains("prop29") && !text.contains('…'),
        "{text}"
    );
}

#[test]
fn the_inventory_lists_functions_and_says_which_are_exported() {
    let repo = Repo::new(&[
        (
            "src/money.ts",
            "import x from 'x'\n\n/** Adds the tax.\n * Rounds up. */\nexport function withTax(net: number): number {\n  return net\n}\nfunction own() {}\n",
        ),
        (
            "src/Card.tsx",
            "export const Card = ({ a }: Props) => <div />\n",
        ),
        ("src/lib.rs", "/// Says \"hi\".\npub fn hi() {}\n"),
        (
            "jobs/clean.py",
            "def clean(a, b=1):\n    \"\"\"Cleans.\"\"\"\n",
        ),
        ("src/money.test.ts", "export const helper = () => 1\n"),
        ("src/a.gen.ts", "export const made = () => 1\n"),
        ("src/types.d.ts", "export function typed(): void\n"),
    ]);
    let (status, json) = repo.run(&["inventory", "--json"]);
    assert_eq!(status, 0);
    assert_eq!(
        json,
        r#"{"files":4,"functions":[
{"name":"clean","kind":"function","exported":true,"signature":"clean(a, b=1)","file":"jobs/clean.py","line":1,"endLine":2,"doc":"Cleans."},
{"name":"Card","kind":"component","exported":true,"signature":"Card({ a }: Props)","file":"src/Card.tsx","line":1,"endLine":1,"doc":null,"props":["...Props","a"],"draws":"div","usedIn":0,"usedAt":null},
{"name":"hi","kind":"function","exported":true,"signature":"hi()","file":"src/lib.rs","line":2,"endLine":2,"doc":"Says \"hi\"."},
{"name":"withTax","kind":"function","exported":true,"signature":"withTax(net: number): number","file":"src/money.ts","line":5,"endLine":7,"doc":"Adds the tax.\nRounds up."},
{"name":"own","kind":"function","exported":false,"signature":"own()","file":"src/money.ts","line":8,"endLine":8,"doc":null}
]}
"#
    );
    let (_, text) = repo.run(&["inventory"]);
    assert!(
        text.contains("4 functions and 1 component in 4 files. Other files can use those marked `export`, 4 of them")
            && text.contains("src/money.ts\n  5-7  export withTax(net: number): number  # Adds the tax.\n  8-8  own()\n"),
        "{text}"
    );
}
