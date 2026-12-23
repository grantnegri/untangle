//! `untangle` finds what a codebase wrote twice. It also maps which way code depends.

mod apart;
mod body;
mod copies;
mod family;
mod files;
mod imports;
mod inventory;
mod json;
mod layers;
mod namesakes;
mod parts;
mod report;
mod reuse;
mod script;
mod text;
mod users;

use files::{Repo, SETTINGS};
use imports::Project;
use inventory::Inventory;
use namesakes::{Namesakes, Sets};
use parts::Part;
use reuse::Reuse;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use text::{Text, tame};

const HELP: &str = "\
Find what your codebase wrote twice.

Usage: untangle [COMMAND] [OPTIONS]

Commands:
  report       Both of these on one HTML page, with the maps of `layers` behind them (the default)
  components   Markup written again instead of reused, and components that share a name (TSX, JSX)
  copies       Functions written more than once (15 languages, through jscpd)

Also:
  layers       What depends on what, and what points backwards (TypeScript, JavaScript, Rust, Python)
  inventory    Every top-level function and component, for a reader to compare (TypeScript, JavaScript, Rust, Python)

Options:
  --repo DIR        The repository, or a folder in it [default: .]
  --skip PATTERN    Leave files out, as `skip` in untangle.txt does; repeatable
  --alike RATIO     components, copies, report: how alike copies must be, above 0 and up to 1 [default: 0.8]
  --by-hand         components, report: also list plain elements where a component exists. Most are right as they are
  --components      inventory: only components, with what each draws, its props and where it is used
  --all             List everything, not only the largest findings
  --json            Print JSON
  --out FILE        report: where to write the page [default: untangle.html in the system's temporary folder]
  --jscpd PATH      copies, report: use this jscpd instead of fetching the pinned one with npx
  --in DIR          layers: draw the map inside this folder
  --propose         layers: print layers for a first untangle.txt
  --check           layers: fail when code breaks the layers in untangle.txt
  -h, --help        Print this help
  -V, --version     Print the version

Nothing in the repository is changed. `copies` and `report` run jscpd through npx, which downloads it the first time.
Exit status: 0 done, 1 the check failed, 2 it could not run.";

#[derive(Default)]
struct Options {
    command: String,
    repo: PathBuf,
    skip: Vec<String>,
    alike: Option<f64>,
    all: bool,
    by_hand: bool,
    components: bool,
    json: bool,
    out: Option<PathBuf>,
    jscpd: Option<String>,
    inside: Option<String>,
    check: bool,
    propose: bool,
}

fn read_options(mut arguments: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        repo: PathBuf::from("."),
        ..Options::default()
    };
    while let Some(argument) = arguments.next() {
        let mut value = || {
            arguments
                .next()
                .ok_or_else(|| format!("{argument} needs a value"))
        };
        match argument.as_str() {
            "--repo" => options.repo = PathBuf::from(value()?),
            "--skip" => options.skip.push(value()?),
            "--alike" => {
                let ratio = value()?
                    .parse()
                    .ok()
                    .filter(|ratio| *ratio > 0.0 && *ratio <= 1.0);
                options.alike = Some(ratio.ok_or("--alike needs a number above 0 and up to 1")?);
            }
            "--all" => options.all = true,
            "--by-hand" => options.by_hand = true,
            "--components" => options.components = true,
            "--json" => options.json = true,
            "--out" => options.out = Some(PathBuf::from(value()?)),
            "--jscpd" => options.jscpd = Some(value()?),
            "--in" => options.inside = Some(value()?),
            "--check" => options.check = true,
            "--propose" => options.propose = true,
            "report" | "components" | "copies" | "layers" | "inventory"
                if options.command.is_empty() =>
            {
                options.command = argument;
            }
            "names" | "--docs" => {
                return Err(format!(
                    "`{argument}` moved to jit-doc-tree: https://github.com/grantnegri/jit-doc-tree"
                ));
            }
            other => return Err(format!("unknown argument `{other}`. See `untangle --help`")),
        }
    }
    if options.command.is_empty() {
        options.command = "report".to_string();
    }
    for (given, name, commands) in [
        (options.out.is_some(), "--out", &["report"][..]),
        (
            options.alike.is_some(),
            "--alike",
            &["components", "copies", "report"],
        ),
        (options.by_hand, "--by-hand", &["components", "report"]),
        (options.components, "--components", &["inventory"]),
        (options.jscpd.is_some(), "--jscpd", &["copies", "report"]),
        (options.inside.is_some(), "--in", &["layers"]),
        (options.check, "--check", &["layers"]),
        (options.propose, "--propose", &["layers"]),
        (
            options.json,
            "--json",
            &["components", "copies", "layers", "inventory"],
        ),
    ] {
        if given && !commands.contains(&options.command.as_str()) {
            return Err(format!("{name} works with: {}", commands.join(", ")));
        }
    }
    Ok(options)
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let asks = |short: &str, long: &str| {
        arguments
            .iter()
            .any(|argument| argument == short || argument == long)
    };
    let done = if asks("-h", "--help") {
        print(HELP).map(|()| true)
    } else if asks("-V", "--version") {
        print(concat!("untangle ", env!("CARGO_PKG_VERSION"))).map(|()| true)
    } else {
        read_options(arguments.into_iter()).and_then(|options| run(&options))
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(message) => {
            // It can quote the repository's settings, or what another program said on several lines.
            let message: Vec<String> = message.lines().map(tame).collect();
            let _ = writeln!(std::io::stderr(), "untangle: {}", message.join("\n"));
            ExitCode::from(2)
        }
    }
}

fn print(text: &str) -> Result<(), String> {
    match writeln!(std::io::stdout(), "{text}") {
        // `untangle … | head` stops reading early.
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => Err(error.to_string()),
        _ => Ok(()),
    }
}

/// Run one command and print what it found. `false` means a check failed.
fn run(options: &Options) -> Result<bool, String> {
    let repo = Repo::open(&options.repo, &options.skip)?;
    let mut text = Text {
        all: options.all,
        out: String::new(),
    };
    let alike = options.alike.unwrap_or(reuse::FLOOR);
    let mut passed = true;
    match options.command.as_str() {
        "components" => {
            let found = reuse::find(&repo, alike, options.by_hand);
            let named = Named::read(&repo, &Project::read(&repo), &found);
            if options.json {
                text.out = report::components(&found, &named);
            } else {
                text.components(&found, &named);
            }
        }
        "copies" => {
            let found = copies::find(&repo, options.jscpd.as_deref(), alike)?;
            let project = Project::read(&repo);
            let users = users::read(&repo, &project, &project.uses(), &found);
            if options.json {
                text.out = report::copies(&found, &users);
            } else {
                text.copies(&found, &users);
            }
        }
        "layers" => passed = run_layers(&repo, options, &mut text)?,
        "inventory" => {
            let found = inventory::read(&repo);
            let parts = if options.json || options.components {
                parts::read(&repo, &Project::read(&repo), &found)
            } else {
                Vec::new()
            };
            if options.json {
                text.out = report::inventory(&found, &parts, options.components);
            } else if options.components {
                text.parts(&found, &parts);
            } else {
                text.inventory(&found);
            }
        }
        _ => run_report(&repo, options, alike, &mut text)?,
    }
    print(text.out.trim_end())?;
    Ok(passed)
}

/// The components that share a name, and what is known of each.
struct Named {
    inventory: Inventory,
    parts: Vec<Option<Part>>,
    groups: Vec<Namesakes>,
    sets: Vec<Sets>,
}

impl Named {
    fn read(repo: &Repo, project: &Project, found: &Reuse) -> Self {
        let inventory = inventory::read(repo);
        let parts = parts::read(repo, project, &inventory);
        let mut groups = namesakes::find(repo, &inventory, &parts, &found.repeated);
        let sets = namesakes::sets(&inventory, &mut groups);
        Self {
            inventory,
            parts,
            groups,
            sets,
        }
    }
}

fn run_layers(repo: &Repo, options: &Options, text: &mut Text) -> Result<bool, String> {
    let project = Project::read(repo);
    let uses = project.uses();
    let check = (!repo.settings.layers.is_empty()).then(|| layers::check(repo, &uses));
    let passed = if options.check {
        let missing =
            || format!("{SETTINGS} sets no layers. Start with `untangle layers --propose`");
        check.as_ref().ok_or_else(missing)?.failures() == 0
    } else {
        true
    };
    let maps = match &options.inside {
        Some(folder) => vec![layers::inside(repo, &uses, folder)?],
        None => layers::maps(repo, &project.packages, &uses),
    };
    if options.json {
        text.out = report::layers(&maps, check.as_ref(), &uses);
    } else if options.propose {
        let map = maps
            .first()
            .ok_or("nothing here uses anything else, so there are no layers to propose")?;
        text.propose(&layers::propose(repo, &uses, map));
    } else {
        if !options.check {
            text.layers(&maps, &uses);
            text.line("");
        }
        if let Some(check) = &check {
            text.check(check);
        }
    }
    Ok(passed)
}

fn run_report(repo: &Repo, options: &Options, alike: f64, text: &mut Text) -> Result<(), String> {
    let project = Project::read(repo);
    let (copies, components, uses) = std::thread::scope(|scope| {
        let copies = scope.spawn(|| copies::find(repo, options.jscpd.as_deref(), alike));
        let components = scope.spawn(|| reuse::find(repo, alike, options.by_hand));
        let uses = project.uses();
        let done = "a check panicked";
        (
            copies.join().expect(done),
            components.join().expect(done),
            uses,
        )
    });
    let users = users::read(repo, &project, &uses, copies.as_deref().unwrap_or_default());
    let maps = layers::maps(repo, &project.packages, &uses);
    let check = (!repo.settings.layers.is_empty()).then(|| layers::check(repo, &uses));
    text.line("Written twice");
    let named = Named::read(repo, &project, &components);
    text.components_line(&components, &named);
    match &copies {
        Ok(copies) => text.copies_line(copies, &users),
        // The others need nothing from outside, so they are still worth having.
        Err(error) => {
            let error: Vec<&str> = error.lines().collect();
            text.line(&format!("Functions: not checked. {}", error.join(" ")));
        }
    }
    text.heading("Also on the page");
    text.layers_line(&maps);
    let page = report::page(
        repo,
        copies.as_deref().map(|copies| (copies, &users)),
        (&components, &named),
        &maps,
        check.as_ref(),
        &uses,
    );
    let path = options
        .out
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("untangle.html"));
    std::fs::write(&path, page).map_err(|error| format!("{}: {error}", path.display()))?;
    let path = std::path::absolute(&path).unwrap_or(path);
    text.heading(&path.display().to_string());
    Ok(())
}
