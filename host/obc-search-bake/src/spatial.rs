//! Packed bounding boxes for lookups whose winner is independent of traversal order.

use super::geometry::Entry;
use obc_bake_work::Column;
use rstar::{Envelope, AABB};

type Bounds = AABB<[f64; 2]>;

#[derive(Clone, Copy)]
struct Branch {
    bounds: Bounds,
    // Nodes are in preorder. A miss skips the entire subtree.
    after: usize,
    first: usize,
    count: usize,
}

pub struct Spatial {
    entries: Column<Entry>,
    branches: Column<Branch>,
}

fn build(branches: &mut Column<Branch>, entries: &mut [Entry], first: usize, axis: usize) -> Bounds {
    let here = branches.len();
    let mut branch = Branch { bounds: entries[0].envelope, after: 0, first, count: entries.len() };
    branches.push(branch);
    if entries.len() <= 16 {
        for entry in &entries[1..] {
            branch.bounds.merge(&entry.envelope);
        }
    } else {
        let mid = entries.len() / 2;
        entries.select_nth_unstable_by(mid, |a, b| a.envelope.center()[axis].total_cmp(&b.envelope.center()[axis]));
        let (left, right) = entries.split_at_mut(mid);
        branch.bounds = build(branches, left, first, 1 - axis);
        branch.bounds.merge(&build(branches, right, first + mid, 1 - axis));
        branch.count = 0;
    }
    branch.after = branches.len();
    branches.values_mut()[here] = branch;
    branch.bounds
}

impl Spatial {
    pub fn new(mut entries: Column<Entry>) -> Self {
        let mut branches = Column::default();
        if !entries.is_empty() {
            build(&mut branches, entries.values_mut(), 0, 0);
        }
        Self { entries, branches }
    }

    pub fn size(&self) -> usize {
        self.entries.len()
    }

    pub fn locate_in_envelope_intersecting(&self, query: &Bounds) -> impl Iterator<Item = &Entry> {
        let query = *query;
        let mut next = 0;
        let mut leaf = 0..0;
        std::iter::from_fn(move || loop {
            for i in leaf.by_ref() {
                let entry = &self.entries.values()[i];
                if entry.envelope.intersects(&query) {
                    return Some(entry);
                }
            }
            let branch = self.branches.values().get(next)?;
            if branch.bounds.intersects(&query) {
                next += 1;
                leaf = branch.first..branch.first + branch.count;
            } else {
                next = branch.after;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_crossing_splits_and_touching_edges_match_a_scan() {
        for n in [0, 1, 16, 17, 1003] {
            let entries: Vec<_> = (0..n)
                .map(|index| {
                    let x = (index % 11) as f64;
                    let y = (index % 23) as f64;
                    Entry { index, envelope: Bounds::from_corners([x, y], [x + (index % 7) as f64, y]) }
                })
                .collect();
            let tree = Spatial::new(entries.iter().copied().collect());
            for i in -1..25 {
                let query = Bounds::from_corners([4., i as f64], [7., i as f64]);
                let mut hits: Vec<_> = tree.locate_in_envelope_intersecting(&query).map(|e| e.index).collect();
                hits.sort_unstable();
                assert_eq!(
                    hits,
                    entries.iter().filter(|e| e.envelope.intersects(&query)).map(|e| e.index).collect::<Vec<_>>()
                );
            }
        }
    }
}
