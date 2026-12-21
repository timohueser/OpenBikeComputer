//! Join every way reference to its node, restoring PBF order after the merge.

use obc_bake_work::{sort, Column};
use obc_data::engine::stage;
use std::ops::Range;

// Keep the ID as well as the coordinates. Coincident nodes do not close a ring.
pub type Node = (i64, [i32; 2]);

#[derive(Default)]
pub struct Join {
    pub nodes: Column<Node>,
    references: Column<(i64, usize)>,
}

impl Join {
    pub fn way(&mut self, ids: impl Iterator<Item = i64>) -> Range<usize> {
        let start = self.references.len();
        for id in ids {
            self.references.push((id, self.references.len()));
        }
        start..self.references.len()
    }

    pub fn finish(self, run_bytes: usize) -> Column<Option<Node>> {
        stage("node-join");
        let Self { nodes, references } = self;
        let count = references.len();
        let refs = sort::with_run_bytes(references, run_bytes);
        let matches = if nodes.values().windows(2).all(|pair| pair[0].0 < pair[1].0) {
            let found = merge(nodes.values().iter().copied(), refs);
            drop(nodes);
            found
        } else {
            // The full tuple order also gives duplicate IDs a deterministic first coordinate.
            merge(sort::with_run_bytes(nodes, run_bytes), refs)
        };
        stage("reference-order");
        let mut ordered = sort::with_run_bytes(matches, run_bytes).peekable();
        (0..count).map(|i| ordered.next_if(|&(position, _)| position == i).map(|(_, node)| node)).collect()
    }
}

fn merge(nodes: impl Iterator<Item = Node>, references: impl Iterator<Item = (i64, usize)>) -> Column<(usize, Node)> {
    let mut nodes = nodes.peekable();
    let mut found = Column::default();
    found.reserve(references.size_hint().0);
    for (id, position) in references {
        while nodes.peek().is_some_and(|node| node.0 < id) {
            nodes.next();
        }
        if let Some(&node) = nodes.peek().filter(|node| node.0 == id) {
            found.push((position, node));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joining_restores_positions_across_runs_including_holes_and_repeated_nodes() {
        let a = (1, [12, 34]);
        let b = (5, [56, 78]);
        for nodes in [vec![a, b], vec![b, a], vec![a, b, (1, [98, 76])], vec![b, a, a]] {
            let mut join = Join::default();
            join.nodes.extend(&nodes);
            let first = join.way([5, 2, 1, 5].into_iter());
            let empty = join.way(std::iter::empty());
            let last = join.way([0, 1, 6].into_iter());
            let result = join.finish(2 * size_of::<Node>());
            assert_eq!(result.values()[first], [Some(b), None, Some(a), Some(b)]);
            assert!(result.values()[empty].is_empty());
            assert_eq!(result.values()[last], [None, Some(a), None]);
        }
    }
}
