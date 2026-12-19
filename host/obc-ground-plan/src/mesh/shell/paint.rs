//! At staggered ends either sheet can be uppermost. Open the two road edges where the other
//! carriageway covers them, using the same approach and height checks as for the barrier.
use super::{approach, edge_distance, face_labels, in_face, records, Lines, Storeys, Surface, NO_LABEL};
use crate::faces::DECK_END_UNITS;
use crate::mesh::{edges::bbox, CellMesh};
use crate::sections::Finish;

fn asphalt(lines: &Lines, l: u32) -> bool {
    let Some(line) = lines.line(l) else { return false };
    let finish = line[1];
    finish & (records::PLANKS | (15 << records::MATERIAL_SHIFT)) == 0
        && [Finish::Main, Finish::Road, Finish::Oneway].iter().any(|f| f.code() == finish as u8)
}

fn road(lines: &Lines, l: u32, deck: bool) -> bool {
    let surface = records::label(lines.words, l)[0] & 255;
    (surface == Surface::Shoulder as u32
        || surface == Surface::Carriageway as u32
        || deck && surface == Surface::DeckEdge as u32)
        && asphalt(lines, l)
}

pub(super) fn deck(lines: &Lines, storeys: &Storeys, l: u32, q: [f64; 2]) -> bool {
    if l == NO_LABEL || storeys.approaches.is_empty() {
        return false;
    }
    let Some(line) = lines.line(l) else { return false };
    if line[1] & records::STOREY == 0 || !road(lines, l, true) {
        return false;
    }
    let level = (line[1] >> records::LEG_SHIFT) as i8;
    let covered = |q| {
        records::find(lines.words, q)
            .is_some_and(|g| asphalt(lines, g) && approach(lines, storeys, level, l, g, q).is_some())
    };
    if covered(q) {
        return true;
    }
    // An exact end-line tie can pick the unpaved side of the seam.
    let Some((_, dir)) = lines.along(l, q) else {
        return false;
    };
    [-DECK_END_UNITS, DECK_END_UNITS].into_iter().any(|d| covered([q[0] + dir[0] * d, q[1] + dir[1] * d]))
}

impl CellMesh {
    /// Mark ground approach corners inside another deck's carriageway. The mesh stays at its own heights.
    pub fn with_approaches(mut self, storeys: &Storeys, words: &[u32]) -> Self {
        if storeys.approaches.is_empty() {
            return self;
        }
        let lines = Lines { words };
        for plan in &storeys.plans {
            let labels = face_labels(&plan.faces, words);
            let roads: Vec<_> = plan
                .faces
                .iter()
                .enumerate()
                .filter_map(|(i, f)| {
                    let l = labels[i]?;
                    if f.surface != Surface::Carriageway || !asphalt(&lines, l) {
                        return None;
                    }
                    let points: Vec<_> =
                        f.rings.iter().flatten().map(|&v| plan.vertices[v as usize].map(f64::from)).collect();
                    Some((i, l, bbox(&points)))
                })
                .collect();
            if roads.is_empty() {
                continue;
            }
            for k in 0..self.corners.len() {
                let (p, g, _) = self.corner(k);
                if g == NO_LABEL || !road(&lines, g, false) {
                    continue;
                }
                let Some(stub) = lines.way(g) else { continue };
                let Some(&Some((deck, level))) = storeys.approaches.get(&stub) else { continue };
                if level != plan.level {
                    continue;
                }
                let q = p.map(f64::from);
                let covered = roads.iter().any(|&(i, l, b)| {
                    plan.faces[i].material != Some(deck)
                        && (0..2).all(|j| q[j] >= b[j] - DECK_END_UNITS && q[j] <= b[j + 2] + DECK_END_UNITS)
                        && (in_face(plan, i, q) || edge_distance(plan, i, q) <= DECK_END_UNITS)
                        && super::same_grade(words, l, g, q)
                });
                if covered {
                    self.corners[k][1] |= 1 << 31;
                }
            }
        }
        self
    }
}
