//! What the terminal shows. Lists stop after the largest findings and say how many more there are.

use crate::copies::{self, Copies, Kind};
use crate::drift::{Counts, Drift};
use crate::files::{SETTINGS, Settings, quoted};
use crate::imports::Uses;
use crate::layers::{Check, Edge, Map};
use crate::names::{Missing, Names};
use crate::reuse::Reuse;
use std::cmp::Reverse;
use std::collections::BTreeSet;

/// An author's choice: about a screen of findings. `--all` lists the rest.
const SHOWN: usize = 15;

/// `drift` has six lists, so it shows the largest five of each, as the script it replaced did. `--all` lists the rest.
const SHOWN_OF_EACH: usize = 5;

/// How many places one finding shows.
const PLACES: usize = 4;

pub struct Text {
    pub all: bool,
    pub out: String,
}

/// How many of `total` to show: the first `most`, or with `--all` every one.
fn shown(all: bool, most: usize, total: usize) -> usize {
    if all { total } else { most.min(total) }
}

/// The first few of one finding's places, on a line.
fn few(all: bool, places: &[String]) -> String {
    let shown = shown(all, PLACES, places.len());
    let rest = if shown < places.len() {
        format!(" and {} more", places.len() - shown)
    } else {
        String::new()
    };
    format!("{}{rest}", places[..shown].join(", "))
}

/// What is worth reading, then what is often fine as it is.
fn real_first<T>(found: &[T], apart: impl Fn(&T) -> Option<&'static str>) -> Vec<&T> {
    let (real, fine): (Vec<&T>, Vec<&T>) = found.iter().partition(|item| apart(item).is_none());
    [real, fine].concat()
}

fn often_fine(apart: Option<&str>) -> String {
    apart.map_or(String::new(), |reason| format!(", often fine: {reason}"))
}

fn alike(share: f64) -> String {
    if share >= 1.0 {
        "the same structure".to_string()
    } else {
        // Rounded down, so "at least" stays true.
        format!("at least {}% alike", (share * 100.0).floor())
    }
}

pub fn plural(count: usize, one: &str) -> String {
    let many = match one.strip_suffix('y') {
        Some(stem) => format!("{stem}ies"),
        None => format!("{one}s"),
    };
    format!("{count} {}", if count == 1 { one } else { &many })
}

/// A file's name can hold characters that would steer the terminal or start a line of their own. Those are spelled out.
pub fn tame(text: &str) -> String {
    let mut tamed = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() {
            tamed.extend(c.escape_default());
        } else {
            tamed.push(c);
        }
    }
    tamed
}

impl Text {
    pub fn line(&mut self, text: &str) {
        self.out.push_str(&tame(text));
        self.out.push('\n');
    }

    /// A heading, with a blank line above it.
    pub fn heading(&mut self, text: &str) {
        self.out.push('\n');
        self.line(text);
    }

    fn list<T>(&mut self, items: &[T], show: impl FnMut(&mut Self, &T)) {
        self.first(SHOWN, items, show);
    }

    /// The first `most` findings and how many more there are, or with `--all` every one.
    fn first<T>(&mut self, most: usize, items: &[T], mut show: impl FnMut(&mut Self, &T)) {
        let shown = shown(self.all, most, items.len());
        for item in &items[..shown] {
            show(self, item);
        }
        if shown < items.len() {
            self.line(&format!("  … {} more. Use --all", items.len() - shown));
        }
    }

    /// The first few places of a finding, whatever the number of findings.
    fn places<T>(&mut self, places: &[T], show: impl Fn(&T) -> String) {
        let shown = shown(self.all, PLACES, places.len());
        for place in &places[..shown] {
            self.line(&format!("      {}", show(place)));
        }
        if shown < places.len() {
            self.line(&format!("      … {} more", places.len() - shown));
        }
    }

    pub fn components_line(&mut self, found: &Reuse) {
        let real = || found.repeated.iter().filter(|group| group.apart.is_none());
        let places: usize = real().map(|group| group.places.len()).sum();
        let by_hand: usize = found.bypassed.iter().map(|item| item.places.len()).sum();
        self.line(&format!(
            "Components: {} of markup in {}; {} written by hand where a component exists",
            plural(real().count(), "repeated piece"),
            plural(places, "place"),
            plural(by_hand, "element"),
        ));
    }

    pub fn components(&mut self, found: &Reuse) {
        self.components_line(found);
        if !found.bypassed.is_empty() {
            self.heading("Written by hand, though a component exists");
        }
        self.list(&found.bypassed, |page, item| {
            page.line(&format!(
                "  {} is used {} in {}; {} is written by hand {}",
                item.component,
                plural(item.uses, "time"),
                plural(item.used_in, "file"),
                item.element,
                plural(item.places.len(), "time")
            ));
            page.places(&item.places, |place| {
                format!("{}:{}  {}", place.file, place.line, place.owner)
            });
        });
        if !found.repeated.is_empty() {
            self.heading("The same markup in several places");
        }
        self.list(
            &real_first(&found.repeated, |group| group.apart),
            |page, group| {
                page.line(&format!(
                    "  {} × {}, {}{}  {}",
                    plural(group.elements, "element"),
                    group.places.len(),
                    alike(group.least),
                    often_fine(group.apart),
                    group.opening
                ));
                page.places(&group.places, |place| {
                    let whole = if place.whole { " (all of it)" } else { "" };
                    format!("{}:{}  {}{whole}", place.file, place.line, place.owner)
                });
            },
        );
    }

    pub fn copies_line(&mut self, found: &[Copies]) {
        let real = || found.iter().filter(|group| group.apart.is_none());
        let removable: usize = real().map(|group| group.removable).sum();
        let count = |kind| real().filter(|group| group.kind == kind).count();
        self.line(&format!(
            "Functions: {} written more than once, about {} ({} identical, {} same shape, {} edited); {} more often fine",
            real().count(),
            plural(removable, "removable line"),
            count(Kind::Identical),
            count(Kind::SameShape),
            count(Kind::Edited),
            found.len() - real().count(),
        ));
    }

    pub fn copies(&mut self, found: &[Copies]) {
        self.copies_line(found);
        let shared = copies::shared(found);
        if !shared.is_empty() {
            self.heading("Files that hold several of the same functions");
        }
        self.list(&shared, |page, pair| {
            let [a, b] = &pair.files;
            page.line(&format!(
                "  {} in {}  {a} and {b}",
                plural(pair.lines, "line"),
                plural(pair.functions, "function")
            ));
        });
        if !found.is_empty() {
            self.heading("Each function");
        }
        self.list(&real_first(found, |group| group.apart), |page, group| {
            let alike = if group.kind == Kind::Edited {
                format!(", {}", alike(group.least))
            } else {
                String::new()
            };
            page.line(&format!(
                "  {}  {} × {}, {}{alike}{}",
                plural(group.removable, "line"),
                group.name,
                group.places.len(),
                group.kind.label(),
                often_fine(group.apart),
            ));
            page.places(&group.places, |place| {
                format!("{}:{}", place.file, place.line)
            });
        });
    }

    pub fn layers_line(&mut self, maps: &[Map]) {
        let looped: usize = maps.iter().flat_map(|map| &map.knots).map(Vec::len).sum();
        let backwards = maps
            .iter()
            .flat_map(|map| &map.edges)
            .filter(|edge| edge.backwards)
            .count();
        self.line(&format!(
            "Layers: {}, {} in loops, {} to turn round to open them",
            plural(maps.len(), "map"),
            plural(looped, "unit"),
            plural(backwards, "dependency"),
        ));
    }

    pub fn layers(&mut self, maps: &[Map], uses: &Uses) {
        self.layers_line(maps);
        if !uses.unplaced.is_empty() {
            self.line(&format!(
                "{} left out: the file is generated, skipped or not tracked",
                plural(uses.unplaced.len(), "import")
            ));
        }
        self.list(maps, |page, map| page.map(map));
    }

    fn map(&mut self, map: &Map) {
        self.heading(&format!(
            "{}: {}, {}",
            map.level,
            plural(map.units.len(), "unit"),
            plural(map.edges.len(), "dependency")
        ));
        let direct = |unit: usize| map.edges.iter().filter(|edge| edge.to == unit).count();
        let mut used: Vec<usize> = (0..map.units.len())
            .filter(|&unit| direct(unit) > 0)
            .collect();
        used.sort_by_key(|&unit| (Reverse(direct(unit)), unit));
        let most: Vec<String> = used
            .iter()
            .take(3)
            .map(|&unit| {
                format!(
                    "{} (by {}, {} in all)",
                    map.short(unit),
                    direct(unit),
                    map.reach(unit, true)
                )
            })
            .collect();
        self.line(&format!("  Most depended on: {}", most.join("; ")));
        for knot in &map.knots {
            let names: Vec<&str> = knot.iter().map(|&unit| map.short(unit)).collect();
            let shown = shown(self.all, SHOWN, names.len());
            let rest = if shown < names.len() {
                format!(" and {} more", names.len() - shown)
            } else {
                String::new()
            };
            self.line(&format!(
                "  Loop of {}: {}{rest}",
                names.len(),
                names[..shown].join(", ")
            ));
        }
        let mut backwards: Vec<&Edge> = map.edges.iter().filter(|edge| edge.backwards).collect();
        backwards.sort_by_key(|edge| (edge.files, edge.from, edge.to));
        if !backwards.is_empty() {
            self.line("  Lightest side of each loop. That is a guess at which way was meant:");
        }
        self.list(&backwards, |page, edge| {
            let way: Vec<&str> = map
                .way(edge.to, edge.from)
                .into_iter()
                .map(|unit| map.short(unit))
                .collect();
            page.line(&format!(
                "    {} -> {} in {}{}, against {}",
                map.short(edge.from),
                map.short(edge.to),
                plural(edge.files, "file"),
                if edge.types_only { ", types only" } else { "" },
                way.join(" -> "),
            ));
            page.line(&format!(
                "      {}:{} uses {}",
                edge.example.from, edge.example.line, edge.example.to
            ));
        });
    }

    pub fn check(&mut self, check: &Check) {
        let failures = check.failures();
        let verdict = if failures == 0 {
            "kept".to_string()
        } else {
            plural(failures, "problem")
        };
        self.line(&format!("Layers in {SETTINGS}: {verdict}"));
        let all = self.all;
        for upward in check
            .upward
            .iter()
            .filter(|upward| all || upward.files > upward.allowed)
        {
            self.line(&format!(
                "  {} ({}) uses {} ({}), which is above it, in {}; {} accepted",
                upward.from,
                upward.from_layer,
                upward.to,
                upward.to_layer,
                plural(upward.files, "file"),
                upward.allowed
            ));
            if !upward.why.is_empty() {
                self.line(&format!(
                    "      {} is for: {}",
                    upward.from_layer, upward.why
                ));
            }
            let mut last = "";
            for using in upward
                .uses
                .iter()
                .filter(|using| std::mem::replace(&mut last, &using.from) != using.from)
            {
                self.line(&format!(
                    "      {}:{} uses {}",
                    using.from, using.line, using.to
                ));
            }
        }
        if !check.homeless.is_empty() {
            self.line(&format!(
                "  {} in no layer:",
                plural(check.homeless.len(), "file")
            ));
            self.places(&check.homeless, String::clone);
        }
        for (allowed, now) in &check.loose {
            let instead = if *now == 0 {
                "delete its line".to_string()
            } else {
                format!(
                    "change it to `allow {} -> {} {now}`",
                    quoted(&allowed.from),
                    quoted(&allowed.to)
                )
            };
            self.line(&format!(
                "  `allow {} -> {} {}` accepts more than there is: {instead}",
                quoted(&allowed.from),
                quoted(&allowed.to),
                allowed.files
            ));
        }
    }

    pub fn propose(&mut self, draft: &Settings) {
        self.line(&format!(
            "# {SETTINGS}: top first. Code may use its own layer and any layer below it."
        ));
        self.line("# These ranks are how the code stands now. Merge them into the few layers you mean, and name them.");
        for layer in &draft.layers {
            let units: Vec<String> = layer.units.iter().map(|unit| quoted(unit)).collect();
            self.line(&format!("layer {}: {}", layer.name, units.join(" ")));
        }
        if !draft.allowed.is_empty() {
            self.line(
                "# Links that run against that order today. The number may go down, never up.",
            );
        }
        for allowed in &draft.allowed {
            self.line(&format!(
                "allow {} -> {} {}",
                quoted(&allowed.from),
                quoted(&allowed.to),
                allowed.files
            ));
        }
    }

    /// One of `drift`'s lists, under its heading, or nothing when it is empty.
    fn largest<T>(&mut self, heading: &str, items: &[T], show: impl Fn(&T) -> String) {
        if !items.is_empty() {
            self.heading(heading);
        }
        self.first(SHOWN_OF_EACH, items, |page, item| {
            page.line(&show(item));
        });
    }

    pub fn drift(&mut self, found: &Drift, accepted: Option<&Counts>) {
        let was = accepted.map(Counts::named);
        let rose = found.counts.rose(accepted);
        for (at, (name, meaning, now)) in found.counts.named().into_iter().enumerate() {
            let Some(now) = now else {
                self.line(&format!(
                    "       -  {meaning}: not counted. Add --copies (needs Node, and downloads jscpd the first time)"
                ));
                continue;
            };
            let mark = if rose.contains(&name) { ", ROSE" } else { "" };
            let was = match was.and_then(|was| was[at].2) {
                Some(was) => format!("was {was}{mark}"),
                None => "no baseline".to_string(),
            };
            self.line(&format!("{now:>8}  {meaning} ({was})"));
        }
        self.line(&format!(
            "{:>8}  checks switched off in tests (only shown)",
            found.off_in_tests
        ));
        self.line(&match &found.history {
            Some(history) => format!(
                "{:>8.2}  parts touched per commit, on average (only shown)",
                history.parts_per_commit
            ),
            None => "       -  parts touched per commit: not counted without the full history"
                .to_string(),
        });
        let all = self.all;
        self.largest(
            "Checks switched off, by file",
            &found.off,
            |(file, lines)| {
                let places: Vec<String> = lines.iter().map(ToString::to_string).collect();
                format!("{:>6}  {file}:{}", lines.len(), few(all, &places))
            },
        );
        self.largest("Links that run against the rest", &found.links, |link| {
            format!(
                "{:>6}  {}: {} -> {}  {}:{} uses {}",
                link.files,
                link.level,
                link.from,
                link.to,
                link.example.from,
                link.example.line,
                link.example.to
            )
        });
        self.largest(
            "Copied functions, by lines that would go",
            found.copied.as_deref().unwrap_or_default(),
            |family| {
                let places: Vec<String> = family
                    .places
                    .iter()
                    .map(|place| format!("{}:{}", place.file, place.line))
                    .collect();
                format!(
                    "{:>6}  {}  {}",
                    family.removable,
                    family.name,
                    few(all, &places)
                )
            },
        );
        self.largest(
            "Longest files, by lines",
            &found.longest,
            |(lines, file)| format!("{lines:>6}  {file}"),
        );
        self.largest(
            "Widest folders, by files of code",
            &found.widest,
            |(files, folder)| format!("{files:>6}  {folder}"),
        );
        if let Some(history) = &found.history {
            self.largest(
                "Folders that change together, by commits",
                &history.together,
                |(commits, [a, b])| format!("{commits:>6}  {a}  +  {b}"),
            );
        }
    }

    pub fn names_line(&mut self, found: &Names) {
        let count = |gone: bool| {
            let names = found.missing.iter().filter(|missing| missing.gone == gone);
            names
                .map(|missing| missing.name.as_str())
                .collect::<BTreeSet<_>>()
                .len()
        };
        let checked = format!(
            "{} code names in {}",
            found.checked,
            plural(found.guides, "guide")
        );
        self.line(&if found.history {
            format!("Names: {} of {checked} are gone from the code; {} were not in it when written", count(true), count(false))
        } else {
            format!("Names: {} of {checked} are not in the code. Without its full history, some may never have been", count(false))
        });
    }

    pub fn names(&mut self, found: &Names) {
        self.names_line(found);
        for gone in [true, false] {
            let missing: Vec<&Missing> = found
                .missing
                .iter()
                .filter(|missing| missing.gone == gone)
                .collect();
            if missing.is_empty() {
                continue;
            }
            self.heading(match (gone, found.history) {
                (true, _) => "Gone: the code had it when the line was written",
                (false, true) => {
                    "Not in the code when written: often another tool's name, sometimes a mistake"
                }
                (false, false) => "Not in the code",
            });
            self.list(&missing, |page, missing| {
                let near = if missing.near.is_empty() {
                    String::new()
                } else {
                    format!("  the code has {}", missing.near.join(", "))
                };
                page.line(&format!(
                    "  {}:{}  {}{near}",
                    missing.file, missing.line, missing.name
                ));
            });
        }
    }
}
