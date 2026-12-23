//! Components that share a name and are written in different files.
//!
//! The markup of two `StatCard`s can differ so much that no comparison joins them, but whoever wrote the second one had
//! the same thing in mind. Many are private to their file, which is often why there are two.

use crate::apart;
use crate::files::{Repo, folder_of};
use crate::inventory::Inventory;
use crate::parts::{Part, without_platform};
use crate::reuse::Repeated;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// Files that a framework finds by name. It asks for a `Layout` in every `layout.tsx`.
const ROUTES: &[&str] = &[
    "page",
    "layout",
    "template",
    "loading",
    "error",
    "not-found",
    "default",
    "_app",
    "_document",
];

#[derive(Debug, PartialEq, Eq)]
pub struct Namesakes {
    pub name: String,
    /// Why this group is often fine as it is.
    pub apart: Option<&'static str>,
    /// Two of them are in one npm package, so one can use the other as things stand.
    pub one_package: bool,
    /// Numbers of the inventory's entries.
    pub places: Vec<usize>,
}

pub fn find(
    repo: &Repo,
    inventory: &Inventory,
    parts: &[Option<Part>],
    repeated: &[Repeated],
) -> Vec<Namesakes> {
    let entries = &inventory.entries;
    let mut named: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (at, (entry, part)) in entries.iter().zip(parts).enumerate() {
        // One that draws nothing loads or hands on the real one.
        let draws = part.as_ref().is_some_and(|part| !part.draws.is_empty());
        let stem = without_versions(&entry.file).rsplit('/').next();
        if draws && !stem.is_some_and(|stem| ROUTES.contains(&stem)) {
            named.entry(&entry.name).or_default().push(at);
        }
    }
    let package = |file: &str| {
        let mut folder = folder_of(file);
        while !folder.is_empty() && !repo.known.contains(&format!("{folder}/package.json")) {
            folder = folder_of(folder);
        }
        folder.to_string()
    };
    // The markup list already holds a group when it has every one of them, whole.
    let mut listed: BTreeMap<&str, Vec<BTreeSet<(&str, usize)>>> = BTreeMap::new();
    for group in repeated {
        let mut owners: BTreeMap<&str, BTreeSet<(&str, usize)>> = BTreeMap::new();
        for place in group.places.iter().filter(|place| place.whole) {
            let place_at = (place.file.as_str(), place.line);
            owners.entry(&place.owner).or_default().insert(place_at);
        }
        for (owner, places) in owners {
            listed.entry(owner).or_default().push(places);
        }
    }
    let is_listed = |name: &str, places: &[usize]| {
        listed.get(name).into_iter().flatten().any(|group| {
            places.iter().all(|&at| {
                let entry = &entries[at];
                let lines = entry.line..=entry.end_line;
                group
                    .iter()
                    .any(|(file, line)| *file == entry.file && lines.contains(line))
            })
        })
    };
    let mut found: Vec<Namesakes> = named
        .into_iter()
        .filter(|(name, places)| {
            let files: BTreeSet<&str> = places
                .iter()
                .map(|&at| without_platform(&entries[at].file))
                .collect();
            files.len() > 1 && !is_listed(name, places)
        })
        .map(|(name, places)| {
            let files: Vec<&str> = places.iter().map(|&at| entries[at].file.as_str()).collect();
            let packages: BTreeSet<String> = files.iter().map(|file| package(file)).collect();
            Namesakes {
                name: name.to_string(),
                apart: apart::by_place(&files, &repo.known).or_else(|| {
                    let plain: BTreeSet<&str> =
                        files.iter().map(|file| without_versions(file)).collect();
                    (plain.len() == 1).then_some("versions of one file")
                }),
                one_package: packages.len() < files.len(),
                places,
            }
        })
        .collect();
    found.sort_by_key(|group| {
        (
            group.apart.is_some(),
            !group.one_package,
            Reverse(group.places.len()),
        )
    });
    found
}

/// `a/list` for `a/list.tsx`, `a/list.gpui.tsx` and `a/list.old.tsx`.
fn without_versions(file: &str) -> &str {
    let name = file.rfind('/').map_or(0, |slash| slash + 1);
    file[name..]
        .find('.')
        .map_or(file, |dot| &file[..name + dot])
}
