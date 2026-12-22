//! Turns pairs of look-alikes into families.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Family {
    /// Item numbers, ascending.
    pub members: Vec<usize>,
    /// The score of the least alike pair in the family.
    pub least: f64,
}

/// Every member of a family matches every other. Joining on any one match instead would chain A to C through B, and a
/// long chain ends up holding functions that have nothing in common.
pub fn families(mut pairs: Vec<(usize, usize, f64)>) -> Vec<Family> {
    pairs.sort_by(|a, b| b.2.total_cmp(&a.2).then((a.0, a.1).cmp(&(b.0, b.1))));
    let score: HashMap<(usize, usize), f64> = pairs
        .iter()
        .map(|&(a, b, score)| ((a.min(b), a.max(b)), score))
        .collect();
    let mut place: HashMap<usize, usize> = HashMap::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for &(a, b, _) in &pairs {
        let mut group_of = |item: usize| {
            *place.entry(item).or_insert_with(|| {
                groups.push(vec![item]);
                groups.len() - 1
            })
        };
        let (left, right) = (group_of(a), group_of(b));
        if left == right {
            continue;
        }
        let all_match = groups[left].iter().all(|&x| {
            groups[right]
                .iter()
                .all(|&y| score.contains_key(&(x.min(y), x.max(y))))
        });
        if all_match {
            let moved = std::mem::take(&mut groups[right]);
            for &item in &moved {
                place.insert(item, left);
            }
            groups[left].extend(moved);
        }
    }
    groups
        .into_iter()
        .filter(|members| members.len() > 1)
        .map(|mut members| {
            members.sort_unstable();
            let least = members
                .iter()
                .enumerate()
                .flat_map(|(at, &x)| members[at + 1..].iter().map(move |&y| (x, y)))
                .map(|pair| score[&pair])
                .fold(1.0, f64::min);
            Family { members, least }
        })
        .collect()
}

/// How far apart files sit: the folders between the two furthest members. 0 means one file, 1 means one folder.
pub fn spread(files: &[&str]) -> usize {
    let distance = |a: &str, b: &str| {
        if a == b {
            return 0;
        }
        let (a, b): (Vec<&str>, Vec<&str>) = (a.split('/').collect(), b.split('/').collect());
        let shared = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        (a.len() - 1 - shared) + (b.len() - 1 - shared) + 1
    };
    files
        .iter()
        .enumerate()
        .flat_map(|(at, a)| files[at + 1..].iter().map(move |b| distance(a, b)))
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_of_matches_does_not_make_one_family() {
        let found = families(vec![
            (0, 1, 0.95),
            (1, 2, 0.9),
            (3, 4, 0.8),
            (4, 5, 0.8),
            (3, 5, 0.85),
        ]);
        let members: Vec<_> = found.iter().map(|family| family.members.clone()).collect();
        assert_eq!(members, [vec![0, 1], vec![3, 4, 5]]);
        assert_eq!(found[1].least, 0.8);
    }

    #[test]
    fn spread_counts_folders_between_the_furthest_files() {
        assert_eq!(spread(&["a/b.ts", "a/b.ts"]), 0);
        assert_eq!(spread(&["a/b.ts", "a/c.ts"]), 1);
        assert_eq!(spread(&["a/b/x.ts", "a/c/y.ts", "a/b/z.ts"]), 3);
    }
}
