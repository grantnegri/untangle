//! JSON for each command, and the HTML page that holds them all.

use crate::Named;
use crate::copies::{self, Copies};
use crate::files::Repo;
use crate::imports::Uses;
use crate::inventory::Inventory;
use crate::json::{list, quote};
use crate::layers::{Check, Map};
use crate::parts::Part;
use crate::reuse::{Bypassed, Place, Reuse};
use crate::users::Users;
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

/// One of several components with the same name.
fn namesake(named: &Named, at: usize) -> String {
    let entry = &named.inventory.entries[at];
    format!(
        "{{\"file\":{},\"line\":{},\"endLine\":{},\"exported\":{}{}}}",
        quote(&entry.file),
        entry.line,
        entry.end_line,
        entry.exported,
        named.parts[at].as_ref().map_or(String::new(), known_of)
    )
}

/// What is known of a component beside its place.
fn known_of(part: &Part) -> String {
    let props = part.props.as_ref();
    let props = props.map(|props| list(props.iter().map(|name| quote(name))));
    format!(
        ",\"props\":{},\"draws\":{},\"usedIn\":{},\"usedAt\":{}",
        props.unwrap_or("null".to_string()),
        reason((!part.draws.is_empty()).then_some(part.draws.as_str())),
        part.used_in,
        reason(part.used_at.as_deref())
    )
}

pub fn components(found: &Reuse, named: &Named) -> String {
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
    let item = |item: &Bypassed| {
        format!(
            "{{\"component\":{},\"uses\":{},\"usedIn\":{},\"element\":{},\"places\":{}}}",
            quote(&item.component),
            item.uses,
            item.used_in,
            quote(&item.element),
            list(item.places.iter().map(place))
        )
    };
    let same_name = named.groups.iter().map(|group| {
        format!(
            "{{\"name\":{},\"apart\":{},\"onePackage\":{},\"places\":{}}}",
            quote(&group.name),
            reason(group.apart),
            group.one_package,
            list(group.places.iter().map(|&at| namesake(named, at)))
        )
    });
    let sets = named.sets.iter().map(|set| {
        format!(
            "{{\"folders\":{},\"names\":{}}}",
            list(set.folders.iter().map(|folder| quote(folder))),
            list(set.names.iter().map(|name| quote(name)))
        )
    });
    // `null` says that nobody looked.
    let bypassed = found.bypassed.as_ref();
    let bypassed = bypassed.map_or("null".to_string(), |found| list(found.iter().map(item)));
    format!(
        "{{\"files\":{},\"elements\":{},\"repeated\":{},\"sameName\":{},\"sameNameFolders\":{},\"bypassed\":{}}}",
        found.files,
        found.elements,
        list(repeated),
        list(same_name),
        list(sets),
        bypassed
    )
}

pub fn copies(found: &[Copies], users: &Users) -> String {
    let shared = copies::shared(found);
    let files = shared.iter().map(|pair| {
        let idle = users.idle(pair.files.iter().map(String::as_str));
        format!(
            "{{\"files\":{},\"functions\":{},\"lines\":{},\"unimported\":{}}}",
            list(pair.files.iter().map(|file| quote(file))),
            pair.functions,
            pair.lines,
            list(idle.iter().map(|file| quote(file)))
        )
    });
    let families = list(found.iter().map(|group| {
        let idle = users.idle(group.files());
        format!(
            "{{\"name\":{},\"kind\":{},\"apart\":{},\"least\":{:.3},\"removable\":{},\"spread\":{},\"places\":{}}}",
            quote(&group.name),
            quote(group.kind.label()),
            reason(group.apart),
            group.least,
            group.removable,
            group.spread,
            list(group.places.iter().map(|function| {
                let users = users.of(&function.file);
                let count = |count: Option<usize>| count.map_or("null".to_string(), |count| count.to_string());
                format!(
                    "{{\"file\":{},\"line\":{},\"endLine\":{},\"unimported\":{},\"importedBy\":{},\"importedByTests\":{},\"maybeLoaded\":{}}}",
                    quote(&function.file),
                    function.line,
                    function.end_line,
                    idle.contains(function.file.as_str()),
                    count(users.map(|users| users.importers)),
                    count(users.map(|users| users.tests)),
                    reason(users.and_then(|users| users.loaded.as_deref()))
                )
            }))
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

/// One entry a line, so a long inventory can be searched and cut up by lines too.
/// `parts` has one for each entry, and only components have more to say.
pub fn inventory(found: &Inventory, parts: &[Option<Part>], components: bool) -> String {
    let entries: Vec<String> = found
        .entries
        .iter()
        .zip(parts)
        .filter(|(entry, _)| entry.component || !components)
        .map(|(entry, part)| {
            let part = part.as_ref().map_or(String::new(), known_of);
            format!(
                "{{\"name\":{},\"kind\":\"{}\",\"exported\":{},\"signature\":{},\"file\":{},\"line\":{},\"endLine\":{},\"doc\":{}{part}}}",
                quote(&entry.name),
                if entry.component { "component" } else { "function" },
                entry.exported,
                quote(&entry.signature),
                quote(&entry.file),
                entry.line,
                entry.end_line,
                reason(entry.doc.as_deref())
            )
        })
        .collect();
    format!(
        "{{\"files\":{},\"{}\":[\n{}\n]}}",
        found.files,
        if components {
            "components"
        } else {
            "functions"
        },
        entries.join(",\n")
    )
}

/// The page, with the findings and the source lines they point at written into it. It loads nothing.
pub fn page(
    repo: &Repo,
    found: Result<(&[Copies], &Users), &String>,
    (reuse, named): (&Reuse, &Named),
    maps: &[Map],
    check: Option<&Check>,
    uses: &Uses,
) -> String {
    let mut wanted: BTreeMap<&str, Vec<(usize, usize)>> = BTreeMap::new();
    let groups = found.iter().flat_map(|(groups, _)| groups.iter());
    for function in groups.flat_map(|group| &group.places) {
        wanted
            .entry(&function.file)
            .or_default()
            .push((function.line, function.end_line));
    }
    let places = reuse.repeated.iter().flat_map(|group| &group.places);
    for place in places.chain(
        reuse
            .bypassed
            .iter()
            .flatten()
            .flat_map(|item| &item.places),
    ) {
        wanted
            .entry(&place.file)
            .or_default()
            .push((place.line, place.end_line));
    }
    for &at in named.groups.iter().flat_map(|group| &group.places) {
        let entry = &named.inventory.entries[at];
        wanted
            .entry(&entry.file)
            .or_default()
            .push((entry.line, entry.end_line));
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
        "{{\"repo\":{},\"components\":{},\"copies\":{},\"copiesError\":{},\"layers\":{},\"source\":{{{}}}}}",
        quote(&name),
        components(reuse, named),
        found.map_or("null".to_string(), |(found, users)| copies(found, users)),
        found.err().map_or("null".to_string(), |error| quote(error)),
        layers(maps, check, uses),
        sources.collect::<Vec<_>>().join(",")
    );
    include_str!("page.html").replacen("/*DATA*/null", &data, 1)
}
