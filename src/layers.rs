//! The dependency map: units, who uses whom, which way things point, and what the owner has said about it.
//!
//! A map is drawn at one level: packages, or the folders inside one package. Without stated layers, only loops can be
//! wrong, because any graph without a loop has some order that fits. Stated layers in `untangle.txt` say which order was
//! meant, and are checked file by file, whatever the map shows.

use crate::files::{Allowed, Layer, Repo, Settings, folder_of, holds, is_product, upwards};
use crate::imports::{Package, Use, Uses};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

#[derive(Debug, Clone)]
pub struct Unit {
    /// Its path from the repository root.
    pub path: String,
    pub files: usize,
}

#[derive(Debug)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    /// Importing files.
    pub files: usize,
    pub types_only: bool,
    /// One of the lightest edges whose removal would open every loop. A suggestion, not a verdict.
    pub backwards: bool,
    pub example: Use,
}

#[derive(Debug)]
pub struct Map {
    /// `packages`, or the folder the units sit in.
    pub level: String,
    pub units: Vec<Unit>,
    pub edges: Vec<Edge>,
    /// Longest way down from each unit, leaving backwards edges out. 0 uses nothing here.
    pub ranks: Vec<usize>,
    /// Groups that all reach each other.
    pub knots: Vec<Vec<usize>>,
}

/// The package map first, then one for the inside of each package that has folders to compare, largest first.
pub fn maps(repo: &Repo, packages: &[Package], uses: &Uses) -> Vec<Map> {
    let folders: BTreeSet<&str> = packages
        .iter()
        .map(|package| package.folder.as_str())
        .collect();
    let package_of = |file: &str| -> Option<String> {
        upwards(folder_of(file))
            .find(|folder| folders.contains(folder))
            .map(str::to_string)
    };
    let mut found = Vec::new();
    let whole = map("packages".to_string(), &repo.files, &uses.uses, &|file| {
        package_of(file).map(|folder| {
            if folder.is_empty() {
                ".".to_string()
            } else {
                folder
            }
        })
    });
    if !whole.edges.is_empty() {
        found.push(whole);
    }
    let module = module(repo);
    let mut code: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for file in repo.files.iter().filter(|file| is_product(file)) {
        code.entry(package_of(file).unwrap_or_default())
            .or_default()
            .push(file);
    }
    let mut inner: Vec<(usize, Map)> = code
        .into_iter()
        .filter_map(|(folder, files)| {
            let root = branching(&folder, &files);
            let inside: Vec<Use> = uses
                .uses
                .iter()
                .filter(|using| {
                    child(&root, &using.from).is_some() && child(&root, &using.to).is_some()
                })
                .filter(|using| package_of(&using.from) == package_of(&using.to))
                .cloned()
                .collect();
            let level = if root.is_empty() {
                ".".to_string()
            } else {
                root.clone()
            };
            let owned: Vec<String> = files.iter().map(|file| (*file).to_string()).collect();
            let map = map(level, &owned, &inside, &|file| {
                child(&root, file).map(&module)
            });
            // Two units can only point at each other; that shows in the package's own code.
            (map.units.len() > 2 && !map.edges.is_empty()).then_some((files.len(), map))
        })
        .collect();
    inner.sort_by_key(|(files, _)| std::cmp::Reverse(*files));
    found.extend(inner.into_iter().map(|(_, map)| map));
    found
}

/// The map inside one folder the user names.
pub fn inside(repo: &Repo, uses: &Uses, folder: &str) -> Result<Map, String> {
    let given = folder;
    let folder = match folder.trim_start_matches("./").trim_end_matches('/') {
        "." => "",
        folder => folder,
    };
    let level = if folder.is_empty() { "." } else { folder };
    let module = module(repo);
    let map = map(level.to_string(), &repo.files, &uses.uses, &|file| {
        child(folder, file).map(&module)
    });
    if map.units.is_empty() {
        return Err(format!(
            "no code in `{given}`. --in takes a folder's path from the top of the repository"
        ));
    }
    Ok(map)
}

/// The first folder below `folder` where the code splits up: `src`, or `src/myapp`.
fn branching(folder: &str, files: &[&str]) -> String {
    let mut at = folder.to_string();
    loop {
        let mut children: BTreeMap<String, usize> = BTreeMap::new();
        for file in files {
            if let Some(child) = child(&at, file) {
                *children.entry(child).or_default() += 1;
            }
        }
        // Follow a folder that holds most of the code. Build scripts beside `src` do not make it a branch.
        let next = children.iter().find(|(child, count)| {
            **count * 2 > files.len()
                && files
                    .iter()
                    .any(|file| file.starts_with(&format!("{child}/")))
        });
        match next {
            Some((child, _)) => at.clone_from(child),
            None => return at,
        }
    }
}

/// `src/rules.rs` and the folder `src/rules` are one Rust module, and so one unit.
fn module(repo: &Repo) -> impl Fn(String) -> String {
    let mut folders: BTreeSet<&str> = BTreeSet::new();
    for file in repo.with_extension(&["rs"]) {
        let mut folder = folder_of(file);
        while !folder.is_empty() && folders.insert(folder) {
            folder = folder_of(folder);
        }
    }
    move |unit| match unit.strip_suffix(".rs") {
        Some(name) if folders.contains(name) => name.to_string(),
        _ => unit,
    }
}

/// The unit of `file` directly inside `folder`: a subfolder, or the file itself.
fn child(folder: &str, file: &str) -> Option<String> {
    let inside = if folder.is_empty() {
        file
    } else {
        file.strip_prefix(folder)?.strip_prefix('/')?
    };
    let name = inside.split('/').next()?;
    Some(if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}/{name}")
    })
}

fn map(
    level: String,
    files: &[String],
    uses: &[Use],
    unit_of: &dyn Fn(&str) -> Option<String>,
) -> Map {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for file in files.iter().filter(|file| is_product(file)) {
        if let Some(unit) = unit_of(file) {
            *counts.entry(unit).or_default() += 1;
        }
    }
    // A unit can be reached through a manifest or a data file it holds and have no code of its own.
    for using in uses {
        if let (Some(from), Some(to)) = (unit_of(&using.from), unit_of(&using.to)) {
            counts.entry(from).or_default();
            counts.entry(to).or_default();
        }
    }
    let units: Vec<Unit> = counts
        .into_iter()
        .map(|(path, files)| Unit { path, files })
        .collect();
    let number: HashMap<&str, usize> = units
        .iter()
        .enumerate()
        .map(|(at, unit)| (unit.path.as_str(), at))
        .collect();
    let mut between: BTreeMap<(usize, usize), Vec<&Use>> = BTreeMap::new();
    for using in uses {
        if let (Some(from), Some(to)) = (unit_of(&using.from), unit_of(&using.to))
            && from != to
        {
            between
                .entry((number[from.as_str()], number[to.as_str()]))
                .or_default()
                .push(using);
        }
    }
    let mut edges: Vec<Edge> = between
        .into_iter()
        .map(|((from, to), uses)| Edge {
            from,
            to,
            files: uses
                .iter()
                .map(|using| &using.from)
                .collect::<BTreeSet<_>>()
                .len(),
            types_only: uses.iter().all(|using| using.types_only),
            backwards: false,
            example: (*uses
                .iter()
                .find(|using| !using.types_only)
                .unwrap_or(&uses[0]))
            .clone(),
        })
        .collect();
    let knots = knots(units.len(), &edges);
    for knot in &knots {
        let place = order(knot, &edges);
        for edge in &mut edges {
            if let (Some(from), Some(to)) = (place.get(&edge.from), place.get(&edge.to)) {
                edge.backwards = from > to;
            }
        }
    }
    let ranks = ranks(units.len(), &edges);
    Map {
        level,
        units,
        edges,
        ranks,
        knots,
    }
}

/// Groups of two or more units that all reach each other (Tarjan's algorithm, without recursion).
fn knots(count: usize, edges: &[Edge]) -> Vec<Vec<usize>> {
    let mut next = vec![Vec::new(); count];
    for edge in edges {
        next[edge.from].push(edge.to);
    }
    let (mut index, mut low) = (vec![usize::MAX; count], vec![0; count]);
    let (mut on_stack, mut stack, mut clock, mut found) =
        (vec![false; count], Vec::new(), 0, Vec::new());
    for root in 0..count {
        if index[root] != usize::MAX {
            continue;
        }
        let mut work = vec![(root, 0)];
        while let Some((at, step)) = work.pop() {
            if step == 0 {
                (index[at], low[at]) = (clock, clock);
                clock += 1;
                stack.push(at);
                on_stack[at] = true;
            } else {
                low[at] = low[at].min(low[next[at][step - 1]]);
            }
            let mut step = step;
            while step < next[at].len() {
                let to = next[at][step];
                step += 1;
                if index[to] == usize::MAX {
                    work.push((at, step));
                    work.push((to, 0));
                    step = usize::MAX;
                    break;
                }
                if on_stack[to] {
                    low[at] = low[at].min(index[to]);
                }
            }
            if step != usize::MAX && low[at] == index[at] {
                let from = stack
                    .iter()
                    .rposition(|unit| *unit == at)
                    .expect("on the stack");
                let mut group = stack.split_off(from);
                for unit in &group {
                    on_stack[*unit] = false;
                }
                if group.len() > 1 {
                    group.sort_unstable();
                    found.push(group);
                }
            }
        }
    }
    found.sort_by_key(|group| (std::cmp::Reverse(group.len()), group.clone()));
    found
}

/// Put a knot in the order that leaves the fewest importing files pointing up, and return each unit's place, top first.
/// Starts from the Eades-Lin-Smyth order, then moves single units while that helps. Good, not proven best.
fn order(knot: &[usize], edges: &[Edge]) -> HashMap<usize, usize> {
    let number: HashMap<usize, usize> = knot
        .iter()
        .enumerate()
        .map(|(at, unit)| (*unit, at))
        .collect();
    // For each unit and each one it shares an edge with: how many more files point down than up when it is the higher.
    let mut net: Vec<BTreeMap<usize, i64>> = vec![BTreeMap::new(); knot.len()];
    for edge in edges {
        if let (Some(&from), Some(&to)) = (number.get(&edge.from), number.get(&edge.to)) {
            let files = i64::try_from(edge.files).unwrap_or(i64::MAX);
            *net[from].entry(to).or_default() += files;
            *net[to].entry(from).or_default() -= files;
        }
    }
    // The unit that uses the most for how much it is used goes on top.
    let mut lean: Vec<i64> = net.iter().map(|others| others.values().sum()).collect();
    let mut left: BTreeSet<usize> = (0..knot.len()).collect();
    let mut sequence = Vec::new();
    while let Some(best) = left
        .iter()
        .copied()
        .max_by_key(|&unit| (lean[unit], std::cmp::Reverse(unit)))
    {
        left.remove(&best);
        sequence.push(best);
        for (&other, files) in &net[best] {
            lean[other] += files;
        }
    }
    let mut place = vec![0; knot.len()];
    for (at, &unit) in sequence.iter().enumerate() {
        place[unit] = at;
    }
    let mut improved = true;
    while improved {
        improved = false;
        for from in 0..sequence.len() {
            let unit = sequence[from];
            let mut others: Vec<(usize, i64)> = net[unit]
                .iter()
                .map(|(&other, &files)| (place[other], files))
                .collect();
            others.sort_unstable();
            // Passing a unit turns the edges between the two round. Passing one without any changes nothing.
            let above = others.partition_point(|(at, _)| *at < from);
            let down = others[above..].iter().map(|(at, files)| (*at, -files));
            let up = others[..above].iter().rev().copied();
            let (mut best, mut best_to) = (0, from);
            let mut gain = 0;
            for (to, files) in down {
                gain += files;
                if gain > best {
                    (best, best_to) = (gain, to);
                }
            }
            gain = 0;
            for (to, files) in up {
                gain += files;
                if gain > best {
                    (best, best_to) = (gain, to);
                }
            }
            if best > 0 {
                sequence.remove(from);
                sequence.insert(best_to, unit);
                for at in from.min(best_to)..=from.max(best_to) {
                    place[sequence[at]] = at;
                }
                improved = true;
            }
        }
    }
    knot.iter()
        .enumerate()
        .map(|(at, unit)| (*unit, place[at]))
        .collect()
}

fn ranks(count: usize, edges: &[Edge]) -> Vec<usize> {
    let (mut ranks, mut waiting, mut users) =
        (vec![0; count], vec![0; count], vec![Vec::new(); count]);
    for edge in edges.iter().filter(|edge| !edge.backwards) {
        waiting[edge.from] += 1;
        users[edge.to].push(edge.from);
    }
    let mut ready: Vec<usize> = (0..count).filter(|unit| waiting[*unit] == 0).collect();
    while let Some(unit) = ready.pop() {
        for &user in &users[unit] {
            ranks[user] = ranks[user].max(ranks[unit] + 1);
            waiting[user] -= 1;
            if waiting[user] == 0 {
                ready.push(user);
            }
        }
    }
    ranks
}

impl Map {
    /// The shortest way from one unit to another that uses no backwards edge.
    pub fn way(&self, from: usize, to: usize) -> Vec<usize> {
        let mut came: HashMap<usize, usize> = HashMap::new();
        let mut queue = VecDeque::from([from]);
        while let Some(at) = queue.pop_front() {
            if at == to {
                let mut way = vec![to];
                while let Some(&before) = came
                    .get(way.last().expect("not empty"))
                    .filter(|_| way.last() != Some(&from))
                {
                    way.push(before);
                }
                way.reverse();
                return way;
            }
            for edge in self
                .edges
                .iter()
                .filter(|edge| edge.from == at && !edge.backwards)
            {
                if edge.to != from && !came.contains_key(&edge.to) {
                    came.insert(edge.to, at);
                    queue.push_back(edge.to);
                }
            }
        }
        Vec::new()
    }

    /// Every unit reached from `unit`: what it depends on, or with `up`, what depends on it.
    pub fn reach(&self, unit: usize, up: bool) -> usize {
        let mut seen = BTreeSet::from([unit]);
        let mut left = vec![unit];
        while let Some(at) = left.pop() {
            for edge in &self.edges {
                let (from, to) = if up {
                    (edge.to, edge.from)
                } else {
                    (edge.from, edge.to)
                };
                if from == at && seen.insert(to) {
                    left.push(to);
                }
            }
        }
        seen.len() - 1
    }

    /// The unit's name without the folder the whole map sits in.
    pub fn short(&self, unit: usize) -> &str {
        let path = &self.units[unit].path;
        if path == "." {
            return "(top)";
        }
        path.strip_prefix(&self.level)
            .and_then(|rest| rest.strip_prefix('/'))
            .unwrap_or(path)
    }
}

/// Files in one layer that use a higher one.
#[derive(Debug)]
pub struct Upward {
    pub from: String,
    pub to: String,
    pub from_layer: String,
    pub to_layer: String,
    pub why: String,
    pub uses: Vec<Use>,
    pub files: usize,
    /// How many files `allow` accepts.
    pub allowed: usize,
}

#[derive(Debug, Default)]
pub struct Check {
    pub upward: Vec<Upward>,
    /// Files that use others and that no layer holds. A stray config file that uses nothing needs no layer.
    pub homeless: Vec<String>,
    /// `allow` lines that accept more than there is, with the present count.
    pub loose: Vec<(Allowed, usize)>,
}

impl Check {
    pub fn failures(&self) -> usize {
        self.upward
            .iter()
            .filter(|upward| upward.files > upward.allowed)
            .count()
            + usize::from(!self.homeless.is_empty())
    }
}

/// Hold the code to the layers in `untangle.txt`.
pub fn check(repo: &Repo, uses: &Uses) -> Check {
    let layers = &repo.settings.layers;
    // The longest pattern that fits decides, so a folder can sit in another layer than the wider one that holds it.
    let place = |file: &str| -> Option<(usize, &str)> {
        let units = layers.iter().enumerate();
        units
            .flat_map(|(at, layer)| layer.units.iter().map(move |unit| (at, unit.as_str())))
            .filter(|(_, unit)| holds(unit, file))
            // `.` holds what nothing else does.
            .max_by_key(|(at, unit)| (*unit != ".", unit.len(), std::cmp::Reverse(*at)))
    };
    let mut between: BTreeMap<(usize, &str, usize, &str), Vec<Use>> = BTreeMap::new();
    for using in &uses.uses {
        if let (Some((from, from_unit)), Some((to, to_unit))) =
            (place(&using.from), place(&using.to))
            && to < from
        {
            between
                .entry((from, from_unit, to, to_unit))
                .or_default()
                .push(using.clone());
        }
    }
    let count = |uses: &[Use]| {
        uses.iter()
            .map(|using| &using.from)
            .collect::<BTreeSet<_>>()
            .len()
    };
    let mut check = Check {
        homeless: uses
            .uses
            .iter()
            .flat_map(|using| [&using.from, &using.to])
            .filter(|file| place(file).is_none())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .cloned()
            .collect(),
        ..Check::default()
    };
    for allowed in &repo.settings.allowed {
        let now: usize = between
            .iter()
            .filter(|((_, from, _, to), _)| *from == allowed.from && *to == allowed.to)
            .map(|(_, uses)| count(uses))
            .sum();
        if now < allowed.files {
            check.loose.push((allowed.clone(), now));
        }
    }
    let name = |at: usize| layers[at].name.clone();
    for ((from, from_unit, to, to_unit), uses) in between {
        let allowed = repo
            .settings
            .allowed
            .iter()
            .find(|allowed| allowed.from == from_unit && allowed.to == to_unit);
        check.upward.push(Upward {
            from: from_unit.to_string(),
            to: to_unit.to_string(),
            from_layer: name(from),
            to_layer: name(to),
            why: layers[from].why.clone(),
            files: count(&uses),
            allowed: allowed.map_or(0, |allowed| allowed.files),
            uses,
        });
    }
    check
        .upward
        .sort_by_key(|upward| std::cmp::Reverse(upward.files));
    check
}

/// A first `untangle.txt` from the shape the map has now. The ranks are real; the names are for the owner to give.
pub fn propose(repo: &Repo, uses: &Uses, map: &Map) -> Settings {
    let map = completed(repo, uses, map);
    let top = map.ranks.iter().max().copied().unwrap_or(0);
    let path = |unit: usize| map.units[unit].path.clone();
    Settings {
        skip: Vec::new(),
        layers: (0..=top)
            .rev()
            .map(|rank| Layer {
                name: format!("rank-{rank}"),
                units: (0..map.units.len())
                    .filter(|&unit| map.ranks[unit] == rank)
                    .map(path)
                    .collect(),
                why: String::new(),
            })
            .collect(),
        allowed: map
            .edges
            .iter()
            .filter(|edge| map.ranks[edge.to] > map.ranks[edge.from])
            .map(|edge| Allowed {
                from: path(edge.from),
                to: path(edge.to),
                files: edge.files,
                why: String::new(),
            })
            .collect(),
    }
}

/// The map with units added for the code outside it. The check asks for a layer for every file that takes part, so a
/// draft from one package's folders alone would fail.
fn completed(repo: &Repo, uses: &Uses, first: &Map) -> Map {
    let own: BTreeSet<&str> = first.units.iter().map(|unit| unit.path.as_str()).collect();
    let above: BTreeSet<&str> = own
        .iter()
        .filter(|unit| **unit != ".")
        .flat_map(|unit| upwards(folder_of(unit)))
        .collect();
    let module = module(repo);
    map(first.level.clone(), &repo.files, &uses.uses, &|file| {
        let holder = upwards(file)
            .chain(file.strip_suffix(".rs"))
            .filter(|path| own.contains(path))
            .max_by_key(|path| path.len());
        if holder.is_some() || own.contains(".") {
            return Some(holder.unwrap_or(".").to_string());
        }
        // The widest folder that holds none of the map's own units, or the file itself.
        upwards(file)
            .filter(|path| !path.is_empty() && !above.contains(path))
            .last()
            .map(|path| module(path.to_string()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn using(from: &str, to: &str) -> Use {
        Use {
            from: from.to_string(),
            line: 1,
            to: to.to_string(),
            types_only: false,
        }
    }

    fn draw(uses: &[Use]) -> Map {
        let files: BTreeSet<String> = uses
            .iter()
            .flat_map(|using| [using.from.clone(), using.to.clone()])
            .collect();
        map(
            String::new(),
            &files.into_iter().collect::<Vec<_>>(),
            uses,
            &|file| child("", file),
        )
    }

    #[test]
    fn a_loop_is_opened_at_its_lightest_edge() {
        let map = draw(&[
            using("app/a.ts", "domain/a.ts"),
            using("app/b.ts", "domain/a.ts"),
            using("domain/a.ts", "base/a.ts"),
            using("domain/b.ts", "base/a.ts"),
            using("base/a.ts", "app/a.ts"),
        ]);
        assert_eq!(map.knots, [vec![0, 1, 2]]);
        let backwards: Vec<_> = map
            .edges
            .iter()
            .filter(|edge| edge.backwards)
            .map(|edge| (map.short(edge.from), map.short(edge.to)))
            .collect();
        assert_eq!(backwards, [("base", "app")]);
        assert_eq!(map.ranks, [2, 0, 1]);
        let way: Vec<_> = map
            .way(0, 1)
            .into_iter()
            .map(|unit| map.short(unit))
            .collect();
        assert_eq!(way, ["app", "domain", "base"]);
        assert_eq!((map.reach(1, true), map.reach(1, false)), (2, 2));
    }

    #[test]
    fn a_graph_without_loops_has_nothing_backwards() {
        let map = draw(&[
            using("a/x.ts", "b/x.ts"),
            using("b/x.ts", "c/x.ts"),
            using("a/x.ts", "c/x.ts"),
        ]);
        assert!(map.knots.is_empty() && map.edges.iter().all(|edge| !edge.backwards));
        assert_eq!(map.ranks, [2, 1, 0]);
    }

    #[test]
    fn the_first_branching_folder_is_found_past_build_scripts() {
        let files = [
            "app/vite.config.ts",
            "app/src/a/x.ts",
            "app/src/b/y.ts",
            "app/src/main.ts",
        ];
        assert_eq!(branching("app", &files), "app/src");
    }
}
