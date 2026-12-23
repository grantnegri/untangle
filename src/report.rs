//! JSON for each command, and the HTML page that holds all four.

use crate::copies::{self, Copies};
use crate::drift::{Counts, Drift};
use crate::files::Repo;
use crate::imports::Uses;
use crate::json::{list, quote};
use crate::layers::{Check, Map};
use crate::names::Names;
use crate::reuse::{Place, Reuse};
use std::collections::BTreeMap;

fn place(place: &Place) -> String {
    format!(
        "{{\"file\":{},\"line\":{},\"endLine\":{},\"owner\":{},\"whole\":{}}}",
        quote(&place.file),
        place.line,
        place.end_line,
        quote(&place.owner),
        place.whole
    )
}

fn reason(apart: Option<&str>) -> String {
    apart.map_or("null".to_string(), quote)
}

pub fn components(found: &Reuse) -> String {
    let repeated = found.repeated.iter().map(|group| {
        format!(
            "{{\"opening\":{},\"apart\":{},\"elements\":{},\"removable\":{},\"least\":{:.3},\"spread\":{},\"places\":{}}}",
            quote(&group.opening),
            reason(group.apart),
            group.elements,
            group.removable,
            group.least,
            group.spread,
            list(group.places.iter().map(place))
        )
    });
    let bypassed = found.bypassed.iter().map(|item| {
        format!(
            "{{\"component\":{},\"uses\":{},\"usedIn\":{},\"element\":{},\"places\":{}}}",
            quote(&item.component),
            item.uses,
            item.used_in,
            quote(&item.element),
            list(item.places.iter().map(place))
        )
    });
    format!(
        "{{\"files\":{},\"elements\":{},\"repeated\":{},\"bypassed\":{}}}",
        found.files,
        found.elements,
        list(repeated),
        list(bypassed)
    )
}

pub fn copies(found: &[Copies]) -> String {
    let shared = copies::shared(found);
    let files = shared.iter().map(|pair| {
        format!(
            "{{\"files\":{},\"functions\":{},\"lines\":{}}}",
            list(pair.files.iter().map(|file| quote(file))),
            pair.functions,
            pair.lines
        )
    });
    let families = list(found.iter().map(|group| {
        format!(
            "{{\"name\":{},\"kind\":{},\"apart\":{},\"least\":{:.3},\"removable\":{},\"spread\":{},\"places\":{}}}",
            quote(&group.name),
            quote(group.kind.label()),
            reason(group.apart),
            group.least,
            group.removable,
            group.spread,
            list(group.places.iter().map(|function| format!(
                "{{\"file\":{},\"line\":{},\"endLine\":{}}}",
                quote(&function.file),
                function.line,
                function.end_line
            )))
        )
    }));
    format!("{{\"files\":{},\"families\":{families}}}", list(files))
}

pub fn layers(maps: &[Map], check: Option<&Check>, uses: &Uses) -> String {
    let maps = maps.iter().map(|map| {
        let units = map.units.iter().enumerate().map(|(at, unit)| {
            format!(
                "{{\"path\":{},\"name\":{},\"files\":{},\"rank\":{}}}",
                quote(&unit.path),
                quote(map.short(at)),
                unit.files,
                map.ranks[at]
            )
        });
        let edges = map.edges.iter().map(|edge| {
            let way = if edge.backwards { map.way(edge.to, edge.from) } else { Vec::new() };
            format!(
                "{{\"from\":{},\"to\":{},\"files\":{},\"typesOnly\":{},\"backwards\":{},\"way\":{},\"example\":{}}}",
                edge.from,
                edge.to,
                edge.files,
                edge.types_only,
                edge.backwards,
                list(way.iter().map(ToString::to_string)),
                quote(&format!("{}:{} uses {}", edge.example.from, edge.example.line, edge.example.to))
            )
        });
        format!(
            "{{\"level\":{},\"units\":{},\"edges\":{},\"knots\":{}}}",
            quote(&map.level),
            list(units),
            list(edges),
            list(map.knots.iter().map(|knot| list(knot.iter().map(ToString::to_string))))
        )
    });
    let check = check.map_or("null".to_string(), |check| {
        let upward = check.upward.iter().map(|upward| {
            format!(
                "{{\"from\":{},\"to\":{},\"fromLayer\":{},\"toLayer\":{},\"files\":{},\"allowed\":{},\"why\":{},\"uses\":{}}}",
                quote(&upward.from),
                quote(&upward.to),
                quote(&upward.from_layer),
                quote(&upward.to_layer),
                upward.files,
                upward.allowed,
                quote(&upward.why),
                list(upward.uses.iter().map(|using| quote(&format!("{}:{} uses {}", using.from, using.line, using.to))))
            )
        });
        format!(
            "{{\"failures\":{},\"upward\":{},\"homeless\":{}}}",
            check.failures(),
            list(upward),
            list(check.homeless.iter().map(|file| quote(file)))
        )
    });
    format!(
        "{{\"maps\":{},\"check\":{check},\"unplaced\":{}}}",
        list(maps),
        list(uses.unplaced.iter().map(|using| quote(using)))
    )
}

pub fn names(found: &Names) -> String {
    let missing = found.missing.iter().map(|missing| {
        format!(
            "{{\"name\":{},\"file\":{},\"line\":{},\"gone\":{},\"near\":{}}}",
            quote(&missing.name),
            quote(&missing.file),
            missing.line,
            missing.gone,
            list(missing.near.iter().map(|name| quote(name)))
        )
    });
    format!(
        "{{\"guides\":{},\"checked\":{},\"history\":{},\"missing\":{}}}",
        found.guides,
        found.checked,
        found.history,
        list(missing)
    )
}

pub fn drift(found: &Drift, accepted: Option<&Counts>, saved: bool, not_in_git: usize) -> String {
    let or_null = |value: Option<String>| value.unwrap_or_else(|| "null".to_string());
    let counts = |counts: &Counts| {
        let fields: Vec<String> = counts
            .named()
            .iter()
            .map(|(name, _, count)| {
                format!("{}:{}", quote(name), or_null(count.map(|c| c.to_string())))
            })
            .collect();
        format!("{{{}}}", fields.join(","))
    };
    let mut missing = Vec::new();
    if found.copied.is_none() {
        missing.push("\"copiedLines\":\"add --copies\"".to_string());
    }
    if found.history.is_none() {
        missing.push("\"history\":\"the full history is not here\"".to_string());
    }
    let off = found.off.iter().flat_map(|(file, lines)| {
        lines
            .iter()
            .map(move |line| quote(&format!("{file}:{line}")))
    });
    let links = found.links.iter().map(|link| {
        format!(
            "{{\"files\":{},\"level\":{},\"from\":{},\"to\":{},\"example\":{}}}",
            link.files,
            quote(&link.level),
            quote(&link.from),
            quote(&link.to),
            quote(&format!(
                "{}:{} uses {}",
                link.example.from, link.example.line, link.example.to
            ))
        )
    });
    let copied = found.copied.as_ref().map(|families| {
        list(families.iter().map(|family| {
            format!(
                "{{\"name\":{},\"removable\":{},\"places\":{}}}",
                quote(&family.name),
                family.removable,
                list(
                    family
                        .places
                        .iter()
                        .map(|place| quote(&format!("{}:{}", place.file, place.line)))
                )
            )
        }))
    });
    let longest = found
        .longest
        .iter()
        .map(|(lines, file)| format!("{{\"lines\":{lines},\"file\":{}}}", quote(file)));
    let widest = found
        .widest
        .iter()
        .map(|(files, folder)| format!("{{\"files\":{files},\"folder\":{}}}", quote(folder)));
    let history = found.history.as_ref();
    let together = history.map(|history| {
        list(history.together.iter().map(|(commits, pair)| {
            format!(
                "{{\"commits\":{commits},\"folders\":{}}}",
                list(pair.iter().map(|folder| quote(folder)))
            )
        }))
    });
    format!(
        "{{\"counts\":{},\"accepted\":{},\"rose\":{},\"saved\":{saved},\"notInGit\":{not_in_git},\"missing\":{{{}}},\"shown\":{{\"suppressionsInTests\":{},\"partsPerCommit\":{}}},\"lists\":{{\"suppressions\":{},\"backwardsLinks\":{},\"copiedLines\":{},\"longestFiles\":{},\"widestFolders\":{},\"changedTogether\":{}}}}}",
        counts(&found.counts),
        or_null(accepted.map(counts)),
        list(found.counts.rose(accepted).into_iter().map(quote)),
        missing.join(","),
        found.off_in_tests,
        or_null(history.map(|history| format!("{:.2}", history.parts_per_commit))),
        list(off),
        list(links),
        or_null(copied),
        list(longest),
        list(widest),
        or_null(together),
    )
}

/// The page, with the findings and the source lines they point at written into it. It loads nothing.
pub fn page(
    repo: &Repo,
    found: Result<&[Copies], &String>,
    reuse: &Reuse,
    maps: &[Map],
    check: Option<&Check>,
    uses: &Uses,
    missing: &Names,
) -> String {
    let mut wanted: BTreeMap<&str, Vec<(usize, usize)>> = BTreeMap::new();
    let groups = found.iter().flat_map(|groups| groups.iter());
    for function in groups.flat_map(|group| &group.places) {
        wanted
            .entry(&function.file)
            .or_default()
            .push((function.line, function.end_line));
    }
    let places = reuse.repeated.iter().flat_map(|group| &group.places);
    for place in places.chain(reuse.bypassed.iter().flat_map(|item| &item.places)) {
        wanted
            .entry(&place.file)
            .or_default()
            .push((place.line, place.end_line));
    }
    let sources = wanted.into_iter().map(|(file, mut ranges)| {
        ranges.sort_unstable();
        ranges.dedup();
        let text = repo.text(file).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let parts = ranges.iter().map(|&(from, to)| {
            let part = lines
                .get(from - 1..to.min(lines.len()))
                .unwrap_or(&[])
                .join("\n");
            format!("{}:{}", quote(&format!("{from}-{to}")), quote(&part))
        });
        format!(
            "{}:{{{}}}",
            quote(file),
            parts.collect::<Vec<_>>().join(",")
        )
    });
    let name = repo
        .root
        .file_name()
        .map_or_else(|| "repository".into(), |name| name.to_string_lossy());
    let data = format!(
        "{{\"repo\":{},\"components\":{},\"copies\":{},\"copiesError\":{},\"layers\":{},\"names\":{},\"source\":{{{}}}}}",
        quote(&name),
        components(reuse),
        found.map_or("null".to_string(), copies),
        found.err().map_or("null".to_string(), |error| quote(error)),
        layers(maps, check, uses),
        names(missing),
        sources.collect::<Vec<_>>().join(",")
    );
    include_str!("page.html").replacen("/*DATA*/null", &data, 1)
}
