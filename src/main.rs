//! `untangle` finds what was rebuilt instead of reused, which way code depends, and guides that name code that is gone.

mod apart;
mod copies;
mod drift;
mod family;
mod files;
mod history;
mod imports;
mod json;
mod layers;
mod names;
mod report;
mod reuse;
mod script;
mod text;

use files::{Repo, SETTINGS};
use imports::Project;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use text::{Text, tame};

const HELP: &str = "\
Find what was rebuilt instead of reused, and which way the code depends.

Usage: untangle [COMMAND] [OPTIONS]

Commands:
  report       Everything below on one HTML page (the default)
  components   Markup written again instead of reused (TSX, JSX)
  copies       Functions written more than once (15 languages, through jscpd)
  layers       What depends on what, and what points backwards (TypeScript, JavaScript, Rust, Python)
  names        Guides that name code which no longer exists
  drift        What has grown worse since the counts you accepted: checks switched off, loops, copies

Options:
  --repo DIR        The repository, or a folder in it [default: .]
  --skip PATTERN    Leave files out, as `skip` in untangle.txt does; repeatable. Not for drift
  --alike RATIO     components, copies, report: how alike copies must be, above 0 and up to 1 [default: 0.8]
  --all             List everything, not only the largest findings
  --json            Print JSON
  --out FILE        report: where to write the page [default: untangle.html in the system's temporary folder]
  --jscpd PATH      copies, report, drift: use this jscpd instead of fetching the pinned one with npx
  --in DIR          layers: draw the map inside this folder
  --propose         layers: print layers for a first untangle.txt
  --check           layers: fail when code breaks the layers in untangle.txt
  --docs PATTERN    names, report: read these files as guides too; repeatable
  --accept          drift: save the counts of committed code in untangle-baseline.json, unless one rose
  --copies          drift: count copied functions too; once accepted, every later run counts them
  -h, --help        Print this help
  -V, --version     Print the version

Nothing in the repository is changed, except that `drift --accept` writes untangle-baseline.json at the top of it.
`copies`, `report` and `drift --copies` run jscpd through npx, which downloads it the first time.
Exit status: 0 done, 1 the check failed or a count rose, 2 it could not run.";

#[derive(Default)]
struct Options {
    command: String,
    repo: PathBuf,
    skip: Vec<String>,
    alike: Option<f64>,
    all: bool,
    json: bool,
    out: Option<PathBuf>,
    jscpd: Option<String>,
    inside: Option<String>,
    check: bool,
    propose: bool,
    docs: Vec<String>,
    accept: bool,
    copies: bool,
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
            "--json" => options.json = true,
            "--out" => options.out = Some(PathBuf::from(value()?)),
            "--jscpd" => options.jscpd = Some(value()?),
            "--in" => options.inside = Some(value()?),
            "--check" => options.check = true,
            "--propose" => options.propose = true,
            "--docs" => options.docs.push(value()?),
            "--accept" => options.accept = true,
            "--copies" => options.copies = true,
            "report" | "components" | "copies" | "layers" | "names" | "drift"
                if options.command.is_empty() =>
            {
                options.command = argument;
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
        (
            options.jscpd.is_some(),
            "--jscpd",
            &["copies", "report", "drift"],
        ),
        (options.inside.is_some(), "--in", &["layers"]),
        (options.check, "--check", &["layers"]),
        (options.propose, "--propose", &["layers"]),
        (!options.docs.is_empty(), "--docs", &["names", "report"]),
        (
            options.json,
            "--json",
            &["components", "copies", "layers", "names", "drift"],
        ),
        (options.accept, "--accept", &["drift"]),
        (options.copies, "--copies", &["drift"]),
    ] {
        if given && !commands.contains(&options.command.as_str()) {
            return Err(format!("{name} works with: {}", commands.join(", ")));
        }
    }
    // The baseline does not say which files it counted. `untangle.txt` does, for every run.
    if options.command == "drift" && !options.skip.is_empty() {
        return Err(format!(
            "drift takes no --skip. Put `skip PATTERN` lines in {SETTINGS}, so that every run counts the same files as the baseline"
        ));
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
    let mut repo = Repo::open(&options.repo, &options.skip)?;
    let mut text = Text {
        all: options.all,
        out: String::new(),
    };
    let alike = options.alike.unwrap_or(reuse::FLOOR);
    let mut passed = true;
    match options.command.as_str() {
        "components" => {
            let found = reuse::find(&repo, alike);
            if options.json {
                text.out = report::components(&found);
            } else {
                text.components(&found);
            }
        }
        "copies" => {
            let found = copies::find(&repo, options.jscpd.as_deref(), alike)?;
            if options.json {
                text.out = report::copies(&found);
            } else {
                text.copies(&found);
            }
        }
        "layers" => passed = run_layers(&repo, options, &mut text)?,
        "drift" => passed = run_drift(&mut repo, options, &mut text)?,
        "names" => {
            let found = names::find(&repo, &options.docs);
            if options.json {
                text.out = report::names(&found);
            } else {
                text.names(&found);
            }
        }
        _ => run_report(&repo, options, alike, &mut text)?,
    }
    print(text.out.trim_end())?;
    Ok(passed)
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

/// Count, compare with the baseline, and with `--accept` save. `false` means a count rose.
fn run_drift(repo: &mut Repo, options: &Options, text: &mut Text) -> Result<bool, String> {
    let accepted = drift::accepted(repo)?;
    let not_in_git = if options.accept {
        drift::as_committed(repo)?
    } else {
        0
    };
    // The baseline remembers `--copies`.
    let copies = options.copies || accepted.is_some_and(|counts| counts.copied.is_some());
    let found = drift::measure(repo, copies, options.jscpd.as_deref())?;
    let passed = found.counts.rose(accepted.as_ref()).is_empty();
    let saved = options.accept && passed;
    if saved {
        drift::save(repo, &found.counts)?;
    }
    if options.json {
        text.out = report::drift(&found, accepted.as_ref(), saved, not_in_git);
        return Ok(passed);
    }
    text.drift(&found, accepted.as_ref());
    if not_in_git > 0 {
        text.heading(&format!(
            "Left out {} of code not in Git, so that the baseline matches the commit",
            text::plural(not_in_git, "file")
        ));
    }
    if saved {
        text.heading(&format!("Saved {}. Commit it.", drift::BASELINE));
    } else if options.accept {
        let copies = if copies { " --copies" } else { "" };
        text.heading(&format!(
            "Not accepted, since a count rose. If that is right, delete {}, run `untangle drift --accept{copies}` and say why in the commit.",
            drift::BASELINE
        ));
    }
    Ok(passed)
}

fn run_report(repo: &Repo, options: &Options, alike: f64, text: &mut Text) -> Result<(), String> {
    let project = Project::read(repo);
    let (copies, components, uses, names) = std::thread::scope(|scope| {
        let copies = scope.spawn(|| copies::find(repo, options.jscpd.as_deref(), alike));
        let components = scope.spawn(|| reuse::find(repo, alike));
        let names = scope.spawn(|| names::find(repo, &options.docs));
        let uses = project.uses();
        let done = "a check panicked";
        (
            copies.join().expect(done),
            components.join().expect(done),
            uses,
            names.join().expect(done),
        )
    });
    let maps = layers::maps(repo, &project.packages, &uses);
    let check = (!repo.settings.layers.is_empty()).then(|| layers::check(repo, &uses));
    text.components_line(&components);
    match &copies {
        Ok(copies) => text.copies_line(copies),
        // The other three need nothing from outside, so they are still worth having.
        Err(error) => {
            let error: Vec<&str> = error.lines().collect();
            text.line(&format!("Functions: not checked. {}", error.join(" ")));
        }
    }
    text.layers_line(&maps);
    text.names_line(&names);
    let page = report::page(
        repo,
        copies.as_deref(),
        &components,
        &maps,
        check.as_ref(),
        &uses,
        &names,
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
