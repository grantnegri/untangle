//! Components that were rebuilt instead of reused.
//!
//! Three signs: the same markup written out in several places, a plain `<button>` where the project has a `Button`, and an
//! element that carries the class names of an existing wrapper.

use crate::apart::{self, MIN_ELEMENTS};
use crate::family::{Family, families, spread};
use crate::files::{Lines, Repo, folder_of, is_generated, is_test, parallel};
use crate::script::{self, Element};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The lowest similarity reported, unless `--alike` says otherwise. jscpd, dupehound and fallow all start at 0.8 for
/// whole functions, so one word means one thing across this report.
pub const FLOOR: f64 = 0.8;

/// An author's choice, for the same reason as `MIN_ELEMENTS`: how many different tags, attributes, classes and nestings
/// a tree has to compare. Counting repeats would let any two plain tables match on their rows of `<th>`.
const MIN_FEATURES: usize = 12;

/// The same for a component that is only one or two elements, such as a status dot. The label in a box is a component
/// already, so less will do, but it has to look like something: a tag and at least
/// this many classes, attributes and nestings.
const MIN_SMALL: usize = 6;

/// Attributes that say where an element sits or how it is wired, not what it is.
const IGNORED: &[&str] = &["key", "ref", "id", "style", "class", "className"];

/// HTML elements a design system replaces with its own component. `<Section>` for `<section>` says nothing.
const CONTROLS: &[&str] = &[
    "a", "button", "details", "dialog", "form", "iframe", "img", "input", "kbd", "label",
    "progress", "select", "table", "textarea", "video",
];

/// Nesting that HTML asks for. Every table has rows, so it is no sign that two tables are the same.
const REQUIRED: &[(&str, &str)] = &[
    ("table", "thead"),
    ("table", "tbody"),
    ("table", "tfoot"),
    ("thead", "tr"),
    ("tbody", "tr"),
    ("tfoot", "tr"),
    ("tr", "th"),
    ("tr", "td"),
    ("ul", "li"),
    ("ol", "li"),
    ("dl", "dt"),
    ("dl", "dd"),
    ("select", "option"),
];

/// Inputs that are not the text field a component called `Input` stands for.
const NOT_TEXT: &[&str] = &["checkbox", "radio", "file", "range", "color", "hidden"];

#[derive(Debug, Clone)]
pub struct Place {
    pub file: String,
    pub line: usize,
    pub end_line: usize,
    /// The component it is written in.
    pub owner: String,
    /// It is everything that component draws.
    pub whole: bool,
}

/// The same markup in two or more places.
#[derive(Debug)]
pub struct Repeated {
    pub opening: String,
    pub elements: usize,
    /// Elements that would go if every copy but the largest became a use of one component.
    pub removable: usize,
    pub least: f64,
    /// Why this group is often fine as it is.
    pub apart: Option<&'static str>,
    pub spread: usize,
    pub places: Vec<Place>,
}

/// A component most of the project uses, and the places that write its element by hand.
#[derive(Debug)]
pub struct Bypassed {
    pub component: String,
    pub uses: usize,
    pub used_in: usize,
    /// The plain element, with the class names that give it away when the match is by class.
    pub element: String,
    pub places: Vec<Place>,
}

#[derive(Debug, Default)]
pub struct Reuse {
    pub files: usize,
    pub elements: usize,
    pub repeated: Vec<Repeated>,
    /// `None` when nobody asked for it.
    pub bypassed: Option<Vec<Bypassed>>,
}

struct Item<'a> {
    file: usize,
    owner: &'a str,
    element: &'a Element,
    /// Items are in document order, so an element's own markup is `at + 1..end`.
    end: usize,
    whole: bool,
    /// It is the only markup its component has.
    alone: bool,
    /// Sorted feature numbers, with repeats.
    features: Vec<u32>,
}

/// `by_hand` also looks for elements that skip a component of the project.
pub fn find(repo: &Repo, alike: f64, by_hand: bool) -> Reuse {
    let files: Vec<&str> = repo
        .with_extension(&["tsx", "jsx", "js"])
        .into_iter()
        .filter(|file| !is_test(file))
        .collect();
    let read = parallel(&files, |file| {
        let text = repo.text(file).unwrap_or_default();
        // Most `.js` files hold no markup, and their text can be large.
        let trees = if (text.contains("</") || text.contains("/>")) && !is_generated(file, &text) {
            script::read(&text, true).trees
        } else {
            Vec::new()
        };
        (trees, Lines::new(&text))
    });

    let mut names: HashMap<String, u32> = HashMap::new();
    let mut items: Vec<Item> = Vec::new();
    for (file, (trees, _)) in read.iter().enumerate() {
        for tree in trees {
            let at = items.len();
            add(&mut items, &mut names, file, &tree.owner, &tree.root, true);
            let own = trees.iter().filter(|other| other.owner == tree.owner);
            items[at].alone = is_component(&tree.owner) && own.count() == 1;
        }
    }
    let place = |item: &Item| {
        let lines = &read[item.file].1;
        Place {
            file: files[item.file].to_string(),
            line: lines.at(item.element.start),
            end_line: lines.at(item.element.end),
            owner: item.owner.to_string(),
            whole: item.whole,
        }
    };
    Reuse {
        files: read.iter().filter(|(trees, _)| !trees.is_empty()).count(),
        elements: items.len(),
        repeated: repeated(&items, names.len(), repo, alike, &place),
        bypassed: by_hand.then(|| bypassed(&items, &files, repo, &place)),
    }
}

fn add<'a>(
    items: &mut Vec<Item<'a>>,
    names: &mut HashMap<String, u32>,
    file: usize,
    owner: &'a str,
    element: &'a Element,
    whole: bool,
) -> Vec<u32> {
    let mut number = |feature: String| {
        let next = u32::try_from(names.len()).expect("fewer than 4 billion features");
        *names.entry(feature).or_insert(next)
    };
    let tag = &element.tag;
    let mut features = vec![number(format!("<{tag}"))];
    features.extend(
        element
            .attributes
            .iter()
            .filter(|name| !IGNORED.contains(&name.as_str()))
            .map(|name| number(format!("{tag}@{name}"))),
    );
    features.extend(
        element
            .classes
            .iter()
            .map(|word| number(format!("{tag}.{word}"))),
    );
    features.extend(
        element
            .children
            .iter()
            .filter(|child| !REQUIRED.contains(&(tag.as_str(), child.tag.as_str())))
            .map(|child| number(format!("{tag}>{}", child.tag))),
    );
    // Two icons share every tag and attribute. What they draw tells them apart.
    features.extend(
        element
            .values
            .iter()
            .filter(|(name, _)| matches!(*name, "d" | "points"))
            .map(|(name, value)| number(format!("{tag}@{name}={value}"))),
    );
    let at = items.len();
    items.push(Item {
        file,
        owner,
        element,
        end: at,
        whole,
        alone: false,
        features: Vec::new(),
    });
    for child in &element.children {
        features.extend(add(items, names, file, owner, child, false));
    }
    features.sort_unstable();
    items[at].end = items.len();
    items[at].features.clone_from(&features);
    features
}

/// Whether an element of one list holds one of the other. An element always resembles its own only child: that is nesting,
/// not repetition.
fn nested(items: &[Item], a: &[usize], b: &[usize]) -> bool {
    let holds = |outer: &[usize], inner: &[usize]| {
        outer.iter().any(|&at| {
            let next = inner.partition_point(|&other| other <= at);
            inner.get(next).is_some_and(|&other| other < items[at].end)
        })
    };
    holds(a, b) || holds(b, a)
}

/// How many different numbers a sorted list holds.
fn distinct(features: &[u32]) -> usize {
    features.chunk_by(|a, b| a == b).count()
}

/// Shared features over all features, counting repeats.
fn similarity(a: &[u32], b: &[u32]) -> f64 {
    let (mut i, mut j, mut shared) = (0, 0, 0_usize);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    ratio(shared, a.len() + b.len() - shared)
}

#[allow(clippy::cast_precision_loss)]
fn ratio(part: usize, whole: usize) -> f64 {
    part as f64 / whole as f64
}

fn repeated(
    items: &[Item],
    features: usize,
    repo: &Repo,
    alike: f64,
    place: &impl Fn(&Item) -> Place,
) -> Vec<Repeated> {
    let size = |at: usize| items[at].end - at;
    let mut common = vec![0_u32; features];
    for item in items {
        for feature in &item.features {
            common[*feature as usize] += 1;
        }
    }
    // Two trees at least this alike share a feature among the rarest of either (a fifth of them at 0.8), so only those
    // need an index.
    let mut index: HashMap<u32, Vec<usize>> = HashMap::new();
    // Trees with the same features stand together from the start, and one of them is compared for all.
    let mut same: BTreeMap<&[u32], Vec<usize>> = BTreeMap::new();
    for (at, item) in items.iter().enumerate() {
        let kinds = distinct(&item.features);
        // Two icons differ in what they draw, and little else is there to compare.
        let small = item.alone
            && is_plain(&item.element.tag)
            && !item.element.tag.eq_ignore_ascii_case("svg")
            && kinds > MIN_SMALL;
        let enough = size(at) >= MIN_ELEMENTS && kinds >= MIN_FEATURES;
        if item.element.tag.is_empty() || !(enough || small) {
            continue;
        }
        same.entry(&item.features).or_default().push(at);
    }
    let twins: HashMap<usize, &Vec<usize>> = same.values().map(|twins| (twins[0], twins)).collect();
    let mut heads: Vec<(usize, Vec<u32>)> = Vec::new();
    for &at in twins.keys() {
        let mut rare = items[at].features.clone();
        rare.sort_unstable_by_key(|feature| (common[*feature as usize], *feature));
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let keep = ((1.0 - alike) * rare.len() as f64) as usize + 1;
        rare.truncate(keep);
        rare.dedup();
        for &feature in &rare {
            index.entry(feature).or_default().push(at);
        }
        heads.push((at, rare));
    }
    heads.sort_unstable();
    let pairs: Vec<(usize, usize, f64)> = parallel(&heads, |(a, rare)| {
        let a = *a;
        let lists = rare.iter().flat_map(|feature| &index[feature]);
        let mut others: Vec<usize> = lists.copied().filter(|&b| b > a).collect();
        others.sort_unstable();
        others.dedup();
        let mut found = Vec::new();
        for b in others {
            let (x, y) = (items[a].features.len(), items[b].features.len());
            if ratio(x.min(y), x.max(y)) < alike {
                continue;
            }
            let score = similarity(&items[a].features, &items[b].features);
            if score >= alike && !nested(items, twins[&a], twins[&b]) {
                found.push((a, b, score));
            }
        }
        found
    })
    .into_iter()
    .flatten()
    .collect();

    let mut groups = families(pairs);
    let joined: HashSet<usize> = groups
        .iter()
        .flat_map(|group| group.members.clone())
        .collect();
    for group in &mut groups {
        group.members = group
            .members
            .iter()
            .flat_map(|at| twins[at].clone())
            .collect();
        group.members.sort_unstable();
    }
    groups.extend(
        twins
            .iter()
            .filter(|(at, twins)| twins.len() > 1 && !joined.contains(at))
            .map(|(_, twins)| Family {
                members: (*twins).clone(),
                least: 1.0,
            }),
    );
    groups.sort_by_key(|group| {
        let largest = group.members.iter().map(|&at| size(at)).max();
        (std::cmp::Reverse(largest), group.members.clone())
    });
    // Copies of a card also hold copies of its header. Report the card.
    let mut covered: HashSet<usize> = HashSet::new();
    let mut found = Vec::new();
    for group in groups {
        if group.members.iter().all(|at| covered.contains(at)) {
            continue;
        }
        for &at in &group.members {
            covered.extend(at..items[at].end);
        }
        let mut sizes: Vec<usize> = group.members.iter().map(|&at| size(at)).collect();
        sizes.sort_unstable();
        let elements = sizes.pop().unwrap_or(0);
        let places: Vec<Place> = group.members.iter().map(|&at| place(&items[at])).collect();
        let files: Vec<&str> = places.iter().map(|place| place.file.as_str()).collect();
        found.push(Repeated {
            opening: opening(items[group.members[0]].element),
            elements,
            removable: sizes.iter().sum(),
            least: group.least,
            apart: apart::by_place(&files, &repo.known).or_else(|| {
                let drawings: BTreeSet<Vec<&str>> = group
                    .members
                    .iter()
                    .map(|&at| drawn(&items[at..items[at].end]))
                    .collect();
                let differ = drawings.len() == group.members.len();
                let svg = |at: &usize| items[*at].element.tag.eq_ignore_ascii_case("svg");
                (differ && group.members.iter().all(svg)).then_some("drawings")
            }),
            spread: spread(&files),
            places,
        });
    }
    found.sort_by_key(|group| std::cmp::Reverse(group.removable));
    found
}

/// The shapes an SVG draws.
fn drawn<'a>(items: &[Item<'a>]) -> Vec<&'a str> {
    items
        .iter()
        .flat_map(|item| &item.element.values)
        .filter(|(name, _)| matches!(*name, "d" | "points"))
        .map(|(_, value)| value.as_str())
        .collect()
}

fn opening(element: &Element) -> String {
    if element.classes.is_empty() {
        format!("<{}>", element.tag)
    } else {
        format!("<{} class=\"{}\">", element.tag, element.classes.join(" "))
    }
}

fn is_plain(tag: &str) -> bool {
    tag.starts_with(|c: char| c.is_ascii_lowercase()) && !tag.contains(['.', ':', '-'])
}

/// The npm package each file belongs to: the nearest folder above it with a `package.json`.
fn packages<'a>(repo: &'a Repo, files: &[&str]) -> Vec<&'a str> {
    let folders: Vec<&str> = repo
        .files
        .iter()
        .filter_map(|file| file.strip_suffix("package.json"))
        .filter(|folder| folder.is_empty() || folder.ends_with('/'))
        .collect();
    let above = |file: &str| {
        folders
            .iter()
            .filter(|folder| file.starts_with(**folder))
            .max_by_key(|folder| folder.len())
    };
    files
        .iter()
        .map(|file| above(file).copied().unwrap_or(""))
        .collect()
}

/// A plain element that does a job the component of its name does not.
fn is_something_else(item: &Item) -> bool {
    let element = item.element;
    let has = |name: &str| element.attributes.iter().any(|known| known == name);
    let value = |name: &str| {
        element
            .values
            .iter()
            .find(|(known, _)| *known == name)
            .map_or("", |(_, value)| value.as_str())
    };
    // A component that is this element and nothing else is a neighbour, not a place that forgot one.
    (item.whole && element.wraps)
        // An option, a tab or a radio button drawn with a plain element.
        || has("role")
        || match element.tag.as_str() {
            // A router's link serves pages of the app, not files, other sites or places on the same page.
            "a" => {
                let href = value("href");
                has("download") || has("target") || href.starts_with('#') || href.contains(':')
            }
            "input" => NOT_TEXT.contains(&value("type")),
            // An icon and a label sit side by side. Boxes inside boxes make a card or a row that can be clicked.
            "button" => element.children.iter().any(|child| !child.children.is_empty()),
            _ => false,
        }
}

/// Other files can use `name`: an `export` in front of it or a list that holds it.
fn exports(text: &str, name: &str) -> bool {
    text.match_indices("export").any(|(at, word)| {
        let rest = text[at + word.len()..].trim_start();
        let end = if rest.starts_with('{') {
            rest.find('}')
        } else {
            rest.find('\n')
        };
        rest[..end.unwrap_or(rest.len())]
            .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '$')
            .any(|word| word == name)
    })
}

fn is_component(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
}

/// How one package uses a component from another file.
#[derive(Default)]
struct Used {
    times: usize,
    files: BTreeSet<usize>,
}

fn bypassed(
    items: &[Item],
    files: &[&str],
    repo: &Repo,
    place: &impl Fn(&Item) -> Place,
) -> Vec<Bypassed> {
    let packages = packages(repo, files);
    // Where each component is written. Several files can each have a small `Container` of their own.
    let mut written: HashMap<&str, BTreeSet<usize>> = HashMap::new();
    for item in items
        .iter()
        .filter(|item| item.whole && is_component(item.owner))
    {
        written.entry(item.owner).or_default().insert(item.file);
    }
    let writes = |name: &str, file: usize| {
        let stem = files[file]
            .rsplit('/')
            .next()
            .and_then(|file| file.split('.').next());
        written
            .get(name)
            .is_some_and(|written| written.contains(&file))
            || stem.is_some_and(|stem| stem.eq_ignore_ascii_case(name))
    };
    let mut used: BTreeMap<&str, BTreeMap<&str, Used>> = BTreeMap::new();
    let mut plain: BTreeMap<&str, Vec<&Item>> = BTreeMap::new();
    // `<Button asChild><a …></a></Button>` is a use of the component.
    let mut worn = vec![false; items.len()];
    for (at, item) in items.iter().enumerate() {
        if item.element.attributes.iter().any(|name| name == "asChild") {
            worn[at + 1..item.end]
                .iter_mut()
                .take(1)
                .for_each(|worn| *worn = true);
        }
    }
    for (at, item) in items.iter().enumerate() {
        let tag = item.element.tag.as_str();
        if is_component(tag) && !writes(tag, item.file) {
            let used = used
                .entry(tag)
                .or_default()
                .entry(packages[item.file])
                .or_default();
            used.times += 1;
            used.files.insert(item.file);
        } else if is_plain(tag) && !worn[at] && !is_something_else(item) {
            plain.entry(tag).or_default().push(item);
        }
    }

    let mut found = Vec::new();
    // One row per component, over the packages that share it and mostly use it. Where a package writes the element by
    // hand more often, the component is the exception there and nothing was bypassed.
    let mut report =
        |name: &str, element: String, reaches: &dyn Fn(&str) -> bool, by_hand: &[&Item]| {
            let mut row = Bypassed {
                component: name.to_string(),
                uses: 0,
                used_in: 0,
                element,
                places: Vec::new(),
            };
            for (package, used) in &used[name] {
                let here: Vec<&&Item> = by_hand
                    .iter()
                    .filter(|item| packages[item.file] == *package)
                    .collect();
                if used.files.len() > 1
                    && !here.is_empty()
                    && here.len() <= used.times
                    && reaches(package)
                {
                    row.uses += used.times;
                    row.used_in += used.files.len();
                    row.places.extend(here.into_iter().map(|item| place(item)));
                }
            }
            if !row.places.is_empty() {
                found.push(row);
            }
        };

    for name in used.keys() {
        let lower = name.to_lowercase();
        let tag = if lower == "link" { "a" } else { lower.as_str() };
        if !CONTROLS.contains(&tag) {
            continue;
        }
        // The component writes the element itself, and so do its neighbours in the same library.
        let library: BTreeSet<&str> = (0..files.len())
            .filter(|&file| writes(name, file))
            .map(|file| folder_of(files[file]))
            .collect();
        let by_hand: Vec<&Item> = plain
            .get(tag)
            .into_iter()
            .flatten()
            .filter(|item| !library.contains(folder_of(files[item.file])))
            .copied()
            .collect();
        report(name, format!("<{tag}>"), &|_| true, &by_hand);
    }

    let mut drawn: BTreeMap<(usize, &str), Vec<&Item>> = BTreeMap::new();
    for item in items
        .iter()
        .filter(|item| item.whole && used.contains_key(item.owner))
    {
        drawn.entry((item.file, item.owner)).or_default().push(item);
    }
    for ((file, owner), roots) in drawn {
        let [root] = roots.as_slice() else { continue };
        let words = &root.element.classes;
        if !root.element.wraps || !is_plain(&root.element.tag) || words.is_empty() {
            continue;
        }
        let by_hand: Vec<&Item> = plain
            .get(root.element.tag.as_str())
            .into_iter()
            .flatten()
            .filter(|item| {
                let other = &item.element.classes;
                let same = words.iter().filter(|word| other.contains(word)).count();
                item.file != file && ratio(same, words.len() + other.len() - same) >= FLOOR
            })
            .copied()
            .collect();
        if by_hand.is_empty() || !exports(&repo.text(files[file]).unwrap_or_default(), owner) {
            continue;
        }
        // A package with its own component of this name uses that one.
        let reaches = |package: &str| {
            package == packages[file]
                || !written[owner]
                    .iter()
                    .any(|&other| packages[other] == package)
        };
        report(owner, opening(root.element), &reaches, &by_hand);
    }
    found.sort_by_key(|item| (std::cmp::Reverse(item.places.len()), item.component.clone()));
    found
}
