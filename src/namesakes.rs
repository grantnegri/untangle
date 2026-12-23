//! Components that share a name and are written in different files, and folders that share many of those names.
//!
//! The markup of two `StatCard`s can differ so much that no comparison joins them, but whoever wrote the second one had
//! the same thing in mind. Many are private to their file, which is often why there are two. A name alone says little,
//! so only those that also draw much the same or take much the same props are listed.

use crate::apart;
use crate::files::{Repo, folder_of};
use crate::inventory::{Entry, Inventory};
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

/// The fewest names that make two folders one set, such as a kit of components that was copied whole.
const SET: usize = 5;

/// Folders that hold components of the same names. One decision covers them all.
#[derive(Debug, PartialEq, Eq)]
pub struct Sets {
    pub folders: Vec<String>,
    pub names: Vec<String>,
}

/// Take the groups that only repeat a set of folders out of `groups`.
fn sets(entries: &[Entry], groups: &mut Vec<(&str, Vec<usize>)>) -> Vec<Sets> {
    let folders = |places: &[usize]| -> Vec<&str> {
        places
            .iter()
            .map(|&at| folder_of(&entries[at].file))
            .collect()
    };
    let mut shared: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for (_, places) in groups.iter() {
        let folders: BTreeSet<&str> = folders(places).into_iter().collect();
        for a in &folders {
            for b in folders.range(*a..).skip(1) {
                *shared.entry((a, b)).or_default() += 1;
            }
        }
    }
    let mut found: BTreeMap<Vec<&str>, Vec<String>> = BTreeMap::new();
    groups.retain(|(name, places)| {
        let mut folders = folders(places);
        folders.sort_unstable();
        // Two in one folder, or one somewhere else, is more than the folders being alike.
        let alike = folders.windows(2).all(|pair| pair[0] != pair[1])
            && folders.iter().enumerate().all(|(at, a)| {
                let mut later = folders[at + 1..].iter();
                later.all(|b| shared[&(*a, *b)] >= SET)
            });
        if alike {
            found.entry(folders).or_default().push(name.to_string());
        }
        !alike
    });
    let mut found: Vec<Sets> = found
        .into_iter()
        .map(|(folders, names)| Sets {
            folders: folders.into_iter().map(str::to_string).collect(),
            names,
        })
        .collect();
    found.sort_by_key(|set| Reverse(set.names.len()));
    found
}

/// Props that almost any dialog, form or box takes. Two components that share only these have nothing in common.
const ANY: &[&str] = &[
    "children",
    "className",
    "defaultValues",
    "disabled",
    "initialData",
    "isLoading",
    "isOpen",
    "isPending",
    "loading",
    "onCancel",
    "onChange",
    "onClose",
    "onOpenChange",
    "onSubmit",
    "onSuccess",
    "open",
    "style",
];

/// What a component is made of, to see whether two that share a name have more in common than that.
struct Made {
    /// Each element it draws, as often as it does.
    elements: BTreeMap<String, usize>,
    props: BTreeMap<String, usize>,
}

impl Made {
    fn of(part: &Part) -> Self {
        let mut elements = BTreeMap::new();
        for element in part.draws.split([' ', '|', '>', '(', ')', '+']) {
            let (name, times) = element.split_once('*').unwrap_or((element, "1"));
            if !name.is_empty() {
                *elements.entry(name.to_string()).or_default() += times.parse().unwrap_or(1);
            }
        }
        let props = part.props.iter().flatten();
        let props = props
            .map(|prop| prop.trim_end_matches('?'))
            .filter(|prop| !prop.starts_with("...") && !ANY.contains(prop))
            .map(|prop| (prop.to_string(), 1))
            .collect();
        Self { elements, props }
    }

    /// They share half of what they draw, or half of their props. Two forms of one name with other fields do not.
    fn is_like(&self, other: &Self) -> bool {
        let half = |a: &BTreeMap<String, usize>, b: &BTreeMap<String, usize>| {
            let both: usize = a
                .iter()
                .map(|(name, times)| *times.min(b.get(name).unwrap_or(&0)))
                .sum();
            let all = a.values().sum::<usize>() + b.values().sum::<usize>() - both;
            both > 0 && 2 * both >= all
        };
        half(&self.elements, &other.elements) || half(&self.props, &other.props)
    }
}

/// `places` in groups where each is like at least one other. Those like none are left out.
fn alike(places: &[usize], parts: &[Option<Part>]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<(usize, Made)>> = Vec::new();
    for &at in places {
        let Some(part) = &parts[at] else { continue };
        let made = Made::of(part);
        let (joined, rest): (Vec<_>, Vec<_>) = groups
            .into_iter()
            .partition(|group| group.iter().any(|(_, other)| made.is_like(other)));
        groups = rest;
        let mut joined: Vec<(usize, Made)> = joined.into_iter().flatten().collect();
        joined.push((at, made));
        groups.push(joined);
    }
    let mut groups: Vec<Vec<usize>> = groups
        .into_iter()
        .filter(|group| group.len() > 1)
        .map(|group| group.into_iter().map(|(at, _)| at).collect())
        .collect();
    for group in &mut groups {
        group.sort_unstable();
    }
    groups.sort();
    groups
}

pub fn find(
    repo: &Repo,
    inventory: &Inventory,
    parts: &[Option<Part>],
    repeated: &[Repeated],
) -> (Vec<Namesakes>, Vec<Sets>) {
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
    let is_new = |name: &str, places: &[usize]| {
        let files: BTreeSet<&str> = places
            .iter()
            .map(|&at| without_platform(&entries[at].file))
            .collect();
        files.len() > 1 && !is_listed(name, places)
    };
    let mut named: Vec<(&str, Vec<usize>)> = named
        .into_iter()
        .filter(|(name, places)| is_new(name, places))
        .collect();
    let sets = sets(entries, &mut named);
    let mut found: Vec<Namesakes> = named
        .into_iter()
        .flat_map(|(name, places)| {
            let groups = alike(&places, parts).into_iter();
            groups.map(move |places| (name, places))
        })
        .filter(|(name, places)| is_new(name, places))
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
    (found, sets)
}

/// `a/list` for `a/list.tsx`, `a/list.gpui.tsx` and `a/list.old.tsx`.
fn without_versions(file: &str) -> &str {
    let name = file.rfind('/').map_or(0, |slash| slash + 1);
    file[name..]
        .find('.')
        .map_or(file, |dot| &file[..name + dot])
}
