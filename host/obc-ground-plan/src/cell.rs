//! The build of one cell from its request bytes, stage by stage, with the time of each stage.

use crate::faces::{records, EdgeKind, FacePlan, Rules, Storeys, OUTSIDE};
use crate::frame::CellKey;
use crate::graph::{self, WayGraph};
use crate::mesh;
use crate::openings;
use crate::tile::TileCache;
use crate::transport::{fnv, Request};
use crate::CellInput;

/// The stages in their order: `times` holds one time per stage.
pub const STAGES: [&str; 3] = ["input", "graph", "faces"];

/// A built cell: what its request held, its plan and the time of each stage in milliseconds.
#[derive(Clone, Debug)]
pub struct CellBuild {
    pub key: CellKey,
    /// The digest of the request bytes, for a build from them.
    pub request: Option<String>,
    pub tiles: usize,
    pub pages: usize,
    pub graph: WayGraph,
    /// The faces of level 0.
    pub faces: FacePlan,
    /// The near records of the faces (`records::Built::near`): the block that the GPU reads and whose
    /// labels the mesh's corners name.
    pub records: Vec<u32>,
    /// The far block of the records' lines (`records::far`), or why it is refused: the records stand
    /// either way.
    pub far: Result<Vec<u32>, String>,
    pub times: Vec<f64>,
    /// The storeys over the ground, whose records `records` holds after storey 0's; none unless asked
    /// (`build_storeys`).
    pub storeys: Storeys,
    /// With the storeys: the time of the storeys' faces and records (ms).
    pub storey_time: f64,
}

/// Builds the cell of a request: `input` decodes the request, the feature tiles and the terrain;
/// `graph` builds the way graph; `faces` builds the faces of level 0, their records and the far block
/// in one pass.
/// `now` gives milliseconds; no output byte depends on it, so a caller that does not time passes
/// `&mut || 0.0`.
pub fn build_cell(bytes: &[u8], rules: &Rules, now: &mut dyn FnMut() -> f64) -> Result<CellBuild, String> {
    build_cell_with(bytes, &mut TileCache::new(4), rules, now)
}

/// `build_cell` with the tiles that `cache` holds parsed: a caller that keeps one cache from cell to
/// cell parses each tile once. A cache keys a tile by its column and row, so it serves one feature
/// archive.
pub fn build_cell_with(
    bytes: &[u8],
    cache: &mut TileCache,
    rules: &Rules,
    now: &mut dyn FnMut() -> f64,
) -> Result<CellBuild, String> {
    let start = now();
    let request = Request::decode(bytes)?;
    Ok(CellBuild { request: Some(fnv(bytes)), ..stages(start, request, cache, rules, now)?.0 })
}

/// `build_cell_with` of a request that is not encoded, without its digest. A tile that the request
/// lacks and `cache` does not hold counts as absent.
pub fn build_request(
    request: Request,
    cache: &mut TileCache,
    rules: &Rules,
    now: &mut dyn FnMut() -> f64,
) -> Result<CellBuild, String> {
    Ok(stages(now(), request, cache, rules, now)?.0)
}

/// `build_request`, then the storeys over the ground: their faces, their records after storey 0's in the one block
/// (`records::storeys`) and what their shells read. The graph splits each way at the end lines that the tiles carry
/// (`graph::level_tags::split`). Storey 0's faces and far block are those of `build_request`.
/// Records-only builds skip shell and detail placement but still append every storey's records.
pub fn build_storeys(
    request: Request,
    mesh: bool,
    cache: &mut TileCache,
    rules: &Rules,
    now: &mut dyn FnMut() -> f64,
) -> Result<CellBuild, String> {
    let (mut b, input) = stages(now(), request, cache, rules, now)?;
    let start = now();
    add_storeys(&mut b, &input, rules, mesh);
    b.storey_time = now() - start;
    Ok(b)
}

fn add_storeys(b: &mut CellBuild, input: &CellInput, rules: &Rules, mesh: bool) {
    b.storeys = records::storeys(&b.graph, input, rules, b.key, &mut b.records, mesh);
    if !mesh {
        return;
    }
    b.storeys.edges = mesh::edges::place(&b.graph, input, rules);
    b.storeys.details = mesh::details::place(&b.graph, input, rules, &b.records);
    let plan = &b.faces;
    let sharp = |f: u32| f != OUTSIDE && mesh::params::sharp_face(&plan.faces[f as usize]);
    let origin_y = b.key.origin().y as f64;
    let label = |f: u32| mesh::face_labels(std::slice::from_ref(&plan.faces[f as usize]), &b.records)[0];
    for e in plan.edges.iter().filter(|e| {
        e.kind == EdgeKind::DeckEdge && e.left != OUTSIDE && e.right != OUTSIDE && (sharp(e.left) || sharp(e.right))
    }) {
        let (left, right) = (label(e.left), label(e.right));
        for pair in mesh::points::edge_points(plan, e, origin_y).windows(2) {
            b.storeys.ground_ends.insert([pair[0], pair[1]], left);
            b.storeys.ground_ends.insert([pair[1], pair[0]], right);
        }
    }
}

/// The far block of a request's cell alone (`records::far_block`): the stages input and graph of
/// `build_request`, then the records' lines without their faces. It is the `far` of a full build of
/// the request.
pub fn far_request(request: Request, cache: &mut TileCache, rules: &Rules) -> Result<Vec<u32>, String> {
    let key = request.key;
    let input = request.input(cache)?;
    records::far_block(&cell_graph(key, &input, rules), &input, rules, key)
}

/// The way graph of a cell: with the storeys, its ways follow the levels that the tiles carry. The ways of the built
/// tunnel ends lie on the ground up to their openings (`openings::built`), and each room with a clear front has its
/// forecourt (`graph::forecourt`).
pub fn cell_graph(key: CellKey, input: &CellInput, rules: &Rules) -> WayGraph {
    let levelled = cfg!(feature = "storeys").then_some(rules.structures.edge_band_m);
    let built = openings::built(input);
    let mut graph = graph::build_open(key, input, &rules.sections, levelled, &built.open);
    graph.mouths = built.mouths;
    graph::forecourt::add(&mut graph);
    graph
}

fn stages(
    start: f64,
    request: Request,
    cache: &mut TileCache,
    rules: &Rules,
    now: &mut dyn FnMut() -> f64,
) -> Result<(CellBuild, CellInput), String> {
    let (tiles, pages) = (request.tiles.len(), request.pages.len());
    let input = request.input(cache)?;
    let read = now();
    let mut b = level_0(&input, rules, read, now);
    (b.tiles, b.pages, b.times[0]) = (tiles, pages, read - start);
    Ok((b, input))
}

/// The graph, the faces of level 0, their records and the far block of a cell's input, timed from `read`.
fn level_0(input: &CellInput, rules: &Rules, read: f64, now: &mut dyn FnMut() -> f64) -> CellBuild {
    let key = input.key;
    let graph = cell_graph(key, input, rules);
    let built = now();
    let (faces, records, far) = records::near(&graph, input, rules, key, 0, true);
    let times = vec![0.0, built - read, now() - built];
    let records = records.words;
    let (storeys, storey_time) = (Storeys::default(), 0.0);
    let (tiles, pages) = (0, 0);
    CellBuild { key, request: None, tiles, pages, graph, faces, records, far, times, storeys, storey_time }
}

#[cfg(all(test, feature = "storeys"))]
#[test]
fn angled_deck_ends_share_the_ground_carriageway_label() {
    use crate::faces::tests::{cell, input_of, line};
    use crate::faces::Surface;

    let tags = [("highway", "tertiary"), ("levels", "O 10 A D 30 A O")];
    let input = input_of(cell(), &[line("road", &tags, &[[0.0, 0.0], [30.0, 40.0]])]);
    let rules = Rules::embedded();
    let mut b = level_0(&input, rules, 0.0, &mut || 0.0);
    let mut records_only = level_0(&input, rules, 0.0, &mut || 0.0);
    add_storeys(&mut records_only, &input, rules, false);
    add_storeys(&mut b, &input, rules, true);
    assert_eq!(records_only.records, b.records);
    assert!(records_only.storeys.plans.is_empty());
    let mesh = mesh::shell::mesh_storeys(cell(), &b.storeys, &b.records, &rules.structures).unwrap();
    let mut ends = std::collections::BTreeSet::new();
    for (&[a, c], &label) in &b.storeys.ground_ends {
        let Some(g) = label else { continue };
        if records::label(&b.records, g)[0] & 0xff != Surface::Carriageway as u32 {
            continue;
        }
        assert!(a[0] != c[0] && a[1] != c[1]);
        for p in [a, c] {
            assert!((0..mesh.corners.len()).any(|k| mesh.corner(k) == (p, g, 0.0)));
        }
        ends.insert(g);
    }
    assert_eq!(ends.len(), 2);
}

#[cfg(all(test, feature = "storeys"))]
#[test]
fn staggered_decks_keep_barriers_only_on_exposed_sides() {
    use crate::faces::tests::{cell, input_of, line, main_road, mpu, Line};
    use crate::frame::CELL_UNITS;

    let rules = Rules::embedded();
    let half = CELL_UNITS as f64 / 2.0;
    let barriers = |path: bool, offset: f64, mut neighbours: Vec<Line>| {
        let (kind, class) = if path { ("path", "footway") } else { ("road", "tertiary") };
        let tags = [("highway", class), ("bridge", "yes"), ("levels", "D 25 A O")];
        neighbours.push(line(kind, &tags, &[[offset - 25.0, 0.0], [offset + 25.0, 0.0]]));
        let input = input_of(cell(), &neighbours);
        let mut b = level_0(&input, rules, 0.0, &mut || 0.0);
        add_storeys(&mut b, &input, rules, true);
        let mesh = mesh::shell::mesh_storeys(cell(), &b.storeys, &b.records, &rules.structures).unwrap();
        let mut sides = [false; 2];
        let parts: &[_] = if path { &["railing", "post"] } else { &["parapet"] };
        for name in parts {
            let part = mesh::shell::PARTS.iter().position(|p| p == name).unwrap();
            for t in &mesh.triangles[mesh.part(part)] {
                let [x, y] = [0, 1].map(|i| {
                    let centre = t.iter().map(|&v| f64::from(mesh.corner(v as usize).0[i])).sum::<f64>() / 3.0;
                    (centre - half) * mpu()
                });
                if (-5.0..0.0).contains(&(x - offset)) && y.abs() < 4.0 {
                    sides[usize::from(y > 0.0)] = true;
                }
            }
        }
        sides
    };
    for (path, y) in [(false, 5.0), (true, 3.0)] {
        let next = |y, offset: f64, end: f64, storey| {
            let tags = [("highway", "tertiary"), ("levels", "D 20 A O"), ("storey", storey)];
            line("road", &tags, &[[offset - 25.0, y], [offset + end, y]])
        };
        let approach = next(y, 0.0, 25.0, "1");
        let mut below = approach.clone();
        below.z.fill(495.0);
        let split = vec![next(y, 0.0, -3.0, "1"), main_road(&[[-3.0, y], [25.0, y]])];
        let unrelated = main_road(&[[-25.0, y], [25.0, y]]);
        let cut = half * mpu() + 2.5;
        assert_eq!(barriers(path, 0.0, vec![approach]), [true, false]);
        assert_eq!(barriers(path, 0.0, split), [true, false]);
        assert_eq!(barriers(path, 0.0, vec![below]), [true, true]);
        assert_eq!(barriers(path, 0.0, vec![unrelated]), [true, true]);
        assert_eq!(barriers(path, 0.0, vec![next(10.0, 0.0, 25.0, "1")]), [true, true]);
        assert_eq!(barriers(path, 0.0, vec![next(y, 0.0, 25.0, "2")]), [true, true]);
        assert_eq!(barriers(path, 0.0, vec![next(y, 0.0, -4.5, "1")]), [true, true]);
        assert_eq!(barriers(path, cut, vec![next(y, cut, 25.0, "1")]), [true, true]);
    }
}

#[cfg(all(test, feature = "storeys"))]
#[test]
fn staggered_deck_paint_stays_on_the_shared_edge() {
    use crate::faces::tests::{cell, input_of, line, mpu};
    use crate::frame::CELL_UNITS;

    let rules = Rules::embedded();
    let half = CELL_UNITS as f64 / 2.0;
    let paint = |offset: f64, z: f64, level: &'static str, surface: &'static str| {
        let tags = [("highway", "primary"), ("levels", "D 20 A O"), ("storey", level), ("surface", surface)];
        let mut next = line("road", &tags, &[[offset - 25.0, 5.0], [offset + 25.0, 5.0]]);
        next.z.fill(z);
        let tags = [("highway", "primary"), ("levels", "D 25 A O"), ("bridge", "yes")];
        let own = line("road", &tags, &[[offset - 25.0, 0.0], [offset + 25.0, 0.0]]);
        let input = input_of(cell(), &[own, next]);
        let mut b = level_0(&input, rules, 0.0, &mut || 0.0);
        add_storeys(&mut b, &input, rules, true);
        let upper = mesh::shell::mesh_storeys(cell(), &b.storeys, &b.records, &rules.structures).unwrap();
        let ground = mesh::mesh_cell(&b.faces, &b.records, &mesh::Reads::of(&b.faces, &[]), &mut || 0.).unwrap();
        let before: Vec<_> = (0..ground.corners.len()).map(|k| ground.corner(k)).collect();
        let ground = ground.with_approaches(&b.storeys, &b.records);
        assert!(before.iter().enumerate().all(|(i, &c)| ground.corner(i) == c));
        let mut painted = [false; 2];
        // The shader requires three covered corners. Check their whole extent, including the side away from the join.
        let mut check = |side: usize, corners: [([i32; 2], bool); 3]| {
            if corners.iter().all(|c| c.1) {
                for (p, _) in corners {
                    let [x, y] = p.map(|v| (f64::from(v) - half) * mpu());
                    assert!((-5.01..=0.01).contains(&(x - offset)) && (0.0..5.2).contains(&y));
                }
                painted[side] = true;
            }
        };
        for t in &upper.triangles[upper.part(0)] {
            check(
                0,
                t.map(|v| {
                    let k = v as usize;
                    (upper.corner(k).0, upper.corners[k][1] >> 31 != 0)
                }),
            );
        }
        for t in &ground.triangles {
            check(
                1,
                t.map(|v| {
                    let k = v as usize;
                    let (p, _, terrain) = ground.corner(k);
                    (p, !terrain && ground.corners[k][1] >> 31 != 0)
                }),
            );
        }
        painted
    };
    let cut = half * mpu();
    for offset in [0., cut + 2.5, -cut + 2.5] {
        assert_eq!(paint(offset, 500., "1", "asphalt"), [true, true]);
    }
    assert_eq!(paint(0., 500., "1", "concrete"), [false, false]);
    assert_eq!(paint(0., 495., "1", "asphalt"), [false, false]);
    assert_eq!(paint(0., 500., "2", "asphalt"), [false, false]);
}
