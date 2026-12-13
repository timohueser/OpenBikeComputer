// The stamps: per texel, the interval [lo, hi] of each feature near it, intersected in priority
// buckets that combine from the top, and the metres past a way's core of a cut or a fill that holds
// a bound. stamp.wgsl rounds the base at such a bound, then clamps it to the interval. The result does not
// depend on the order of the features, and neighbouring nodes get the same stamp where their data overlap.
// The records draw the roads, paths and railways; the stamps shape the ground for the water, the bridges below
// the near levels, the tunnels, the pads and the areas. stamp.wgsl stamps pages with it and audit.wgsl checks
// against it. Include it with `// #include stamp-core.wgsl`; bins.ts packs the data and the profiles, and mirrors
// the gate of `road_shows`.

// Per node: the record count, the entry count, GRID² + 1 cell offsets (each with the move of the
// cell's origin in its top byte, x then y, 8 + units), the cell entries, then RECORD
// words per primitive. A cell lists per lake, sea polygon, pad and area its edges and its marker, then the
// segments of the rivers, bridges and tunnels, line by line: so no list of lakes or lines has a size limit. Word 5
// of an area's marker is 1 for a river's area.
@group(0) @binding(1) var<storage, read> stamp_data: array<u32>;

// The profile of a class, as `Profile` in bins.ts: the core tolerance, the reach of the cut and fill, the least
// of them that a level must fit to stamp a way, the cut and the fill slopes, and the width of a road's sidewalks.
// `tilt` and `ditch` keep the table's layout.
struct Profile {
    tol: f32,
    reach: f32,
    least: f32,
    cut: f32,
    fill: f32,
    tilt: f32,
    walk: f32,
    ditch: f32,
}

// Per class, the row that a segment record names, and the shoulders by surface code. A uniform, as the
// audit has every storage buffer that a stage may have.
struct Rules {
    profiles: array<Profile, PROFILE_ROWS>,
    shoulders: array<vec4f, 4>,
}
@group(0) @binding(4) var<uniform> stamp_rules: Rules;
const PROFILE_ROWS: u32 = 32u;

const GRID: i32 = 18;
const CELL_TEXELS: i32 = 16;
const RECORD: u32 = 16u;
const HEAD: u32 = 2u;
const OFFSETS: u32 = 325u;
const INSIDE: u32 = 0x40000000u;
const NO_DATA: u32 = 0xffffffffu;
const EDGE: u32 = 3u;
const LAKE: u32 = 4u;
const RIVER: u32 = 6u;
const STREAM: u32 = 7u;
const BRIDGE: u32 = 8u;
const TUNNEL: u32 = 9u;
const PAD: u32 = 11u;
const AREA: u32 = 12u;
const SEA: u32 = 13u;
// As RAIL_CODE and SLEEPER_M of bins.ts: the surface code of the first track, and the spacing of its sleepers.
const TRACK_CODE: u32 = 9u;
const SLEEPER_M: f32 = 0.6;
const CORE_A: u32 = 2u;
const CORE_B: u32 = 4u;
const CONE_A: u32 = 8u;
const CONE_B: u32 = 16u;
const PORTAL_A: u32 = 32u;
const PORTAL_B: u32 = 64u;
// A segment's low byte holds the sides with a sidewalk, as LEFT and RIGHT of town.ts: its left and its right.
const LEFT_WALK: u32 = 16u;
const RIGHT_WALK: u32 = 32u;

// The buckets, from the top.
// The water's own shape: its core under water, and elsewhere its edge (edge_cap), which no way outranks.
const WATER: u32 = 0u;
// Nothing on the ground rises through the road of a deck.
const DECK: u32 = 1u;
// The road of a bridge's end on the ground.
const ROAD_CORE: u32 = 2u;
// A tunnel's road into its portal yields to every road over it, as under a road on an embankment.
const PORTAL_CORE: u32 = 3u;
// The sea's bed yields to the cores of a pier or a quay in it, and holds against the slopes and the cover of a tunnel.
const SEA_BED: u32 = 4u;
const BANKS: u32 = 5u;
// The slopes of the ways.
const CONES: u32 = 6u;
// The ground under a deck yields to every road beside it and under it.
const TROUGH: u32 = 7u;
const COVER: u32 = 8u;
const BUCKETS: u32 = 9u;

// Where a way's cut or fill meets the ground, the ground rounds over DAYLIGHT_M of height instead of a
// crease. Near the road the slope keeps its crease: the rounding grows from SOFT_FROM_M to SOFT_FULL_M past
// the core.
const DAYLIGHT_M: f32 = 0.8;
const SOFT_FROM_M: f32 = 1.5;
const SOFT_FULL_M: f32 = 4.0;

const PI: f32 = 3.14159265;
// As EARTH_RADIUS of frame.ts.
const RADIUS: f32 = 6371000.0;
// The buffer of the feature tiles: no stamp reaches further, less two texels and a metre.
const BUFFER_M: f32 = 40.0;
// A level shows a road or a river at least one texel wide, with the same width and shape on every
// level, so the mesh draws its edges soft by up to a mesh cell (MESH_TEXELS). The gates of a level use
// its texel at 45° N, so that a feature shows on all of a level or on none of it.
const GATE_COS: f32 = 0.70710678;
const MESH_TEXELS: f32 = 4.0;
// Room for a bank on either side of the waterline, about two near mesh cells.
const RIVER_BANK_M: f32 = 3.0;
// A lake's bed falls from its shore at SHORE_SLOPE to BED_DEPTH (bed_depth). On the levels that can hold it, the
// terrain about the lake stays under a ramp that rises from the shore at SHORE_SLOPE over SHORE_CELLS
// mesh cells, then widens until it stops binding at the buffer. So every mesh triangle across a shore
// crosses the level at the shore, and the lake's outline is the water's edge. The land beside the sea
// keeps its height: a cliff keeps its face down to the coast, and dry land never dips under the sea. A
// step down at the coast would be finer than the mesh, whose triangles across it would stand in turn as
// teeth. So inside the coast the ground comes down over a shore band (`Stamp.sea`): it keeps a share of
// its height above the sea that falls smoothly from all at the coast to none at the band's end, and it
// falls from the coast at SHELF_SLOPE besides, so ground at the sea's level goes under it. Past the band
// the share turns negative: the ground runs on down under the sea at the slope that it reached it with,
// under a bed that falls at SHORE_SLOPE to BED_DEPTH. So every mesh triangle across the band's end crosses the sea level
// there, and the waterline is a smooth line within a band of the coast. The band ends its slope within
// the buffer, where every node sees the same coast.
const SHORE_SLOPE: f32 = 0.5;
const SHORE_CELLS: f32 = 1.5;
const BED_DEPTH: f32 = 4.0;
// Past BED_DEPTH a lake's bed falls on evenly, SHELF_FALL more at SHELF_M from the shore. The fall is small, as a
// frame costs more over a deeper bed: the centimetres by which a 16-bit page of an alpine range rounds a height
// are under a metre from the shore.
const SHELF_FALL: f32 = 0.5;
const SHELF_M: f32 = 24.0;
const SHELF_SLOPE: f32 = 0.25;
// The least widening that a level must fit past the ramp.
const SHORE_EASE: f32 = 4.0;
// Water lies LIFT_M plus LIFT of a mesh cell above the terrain that it meets, so that the mesh between
// the vertices of a ribbon, and the terrain at a lake's shore, stay under it.
const LIFT_M: f32 = 0.03;
const LIFT: f32 = 0.02;
const INF: f32 = 1e30;
// A bridge rests on its abutments for ABUTMENT_CELLS mesh cells from an end that meets the ground: the
// road's core runs on under the deck, so no mesh triangle there reaches the trough. Past them the
// ground stays CLEAR_M under the deck's underside, out to TROUGH_M past the deck's edge, and widens
// from there at 45° until it stops binding TROUGH_REACH_M out.
const ABUTMENT_CELLS: f32 = 2.0;
const CLEAR_M: f32 = 1.0;
const TROUGH_M: f32 = 1.0;
const TROUGH_REACH_M: f32 = 15.0;
// The ground under a deck's road stays at least DECK_GAP_M under it, whatever road beside it holds the ground.
const DECK_GAP_M: f32 = 0.1;
// A tunnel runs on the ground into its portal for PORTAL_CELLS mesh cells from an end that meets the
// ground. Past them the ground stays COVER_M over its bore, out to BORE_WALL_M past the road's edge, and
// falls from there at 45° until it stops binding COVER_REACH_M out.
const PORTAL_CELLS: f32 = 2.0;
const COVER_M: f32 = 1.0;
const BORE_WALL_M: f32 = 1.0;
const COVER_REACH_M: f32 = 15.0;
// The shoulder of a surface code, as SHOULDER_M of bins.ts.
fn shoulder_of(code: u32) -> f32 {
    return stamp_rules.shoulders[code >> 2u][code & 3u];
}

// Metres per world unit at world row y.
fn unit_metres(y: i32) -> f32 {
    return 2.0 * PI * RADIUS / 1073741824.0 / cosh(PI * (1.0 - f32(y) / 536870912.0));
}

fn reach_limit(texel: f32) -> f32 {
    return BUFFER_M - 2.0 * texel - 1.0;
}

// The texel of a level at 45° N: north of it the texels are smaller, so a gate that holds there holds on every row.
fn gate_texel(level: u32) -> f32 {
    return 2.0 * PI * RADIUS * GATE_COS / 256.0 / f32(1u << level);
}

// Whether a level shows a road of half-width h and a profile.
fn road_shows(h: f32, rule: Profile, level: u32) -> bool {
    let texel = gate_texel(level);
    return 2.0 * h >= texel && h + rule.least <= reach_limit(texel);
}

fn cone_reach(h: f32, rule: Profile, texel: f32) -> f32 {
    return min(rule.reach, reach_limit(texel) - h);
}

fn shore_band(texel: f32) -> f32 {
    return SHORE_CELLS * MESH_TEXELS * texel;
}

// Whether a level cuts the sea: on a coarser one the lift of water passes the bed's depth, and the sea,
// at a share of that lift, lies over the terrain about sea level without a cut.
fn sea_shows(level: u32) -> bool {
    return water_lift(gate_texel(level)) < BED_DEPTH;
}

// How far inside its coast the sea's bed starts to slope: the band over which the ground comes down to the sea.
fn sea_band(texel: f32) -> f32 {
    return clamp(reach_limit(texel) - BED_DEPTH / SHORE_SLOPE, 0.0, shore_band(texel));
}

// Whether a level holds the terrain about a lake under its ramp.
fn shore_shows(level: u32) -> bool {
    let texel = gate_texel(level);
    return shore_band(texel) + SHORE_EASE <= reach_limit(texel);
}

// How far water lies above the terrain that it meets, on a level with texels of this size.
fn water_lift(texel: f32) -> f32 {
    return LIFT_M + LIFT * MESH_TEXELS * texel;
}

// The depth of the bed d metres inside the shore: it falls at SHORE_SLOPE to BED_DEPTH, as the ramp of the land
// rises, so a mesh triangle across a shore crosses the level there. A lake's falls on to SHELF_M, so the depth of
// its water tells the distance to the shore that far (bed_shore).
fn bed_depth(d: f32, lake: bool) -> f32 {
    let steep = BED_DEPTH / SHORE_SLOPE;
    let shelf = SHELF_FALL * clamp((d - steep) / (SHELF_M - steep), 0.0, 1.0);
    return min(BED_DEPTH, SHORE_SLOPE * d) + select(0.0, shelf, lake);
}

// Metres from the shore to where a lake's bed is this deep: SHELF_M where the bed is at its depth.
fn bed_shore(depth: f32) -> f32 {
    let steep = BED_DEPTH / SHORE_SLOPE;
    return min(depth, BED_DEPTH) / SHORE_SLOPE + (SHELF_M - steep) * clamp((depth - BED_DEPTH) / SHELF_FALL, 0.0, 1.0);
}

// The most that the terrain may rise d metres from a lake's shore.
fn shore_cap(d: f32, texel: f32) -> f32 {
    let band = shore_band(texel);
    return SHORE_SLOPE * d + widen(max(0.0, d - band), reach_limit(texel) - band, 1.0);
}

// How far the ground may leave the water's level d metres past its edge, whatever way holds it: a bank's
// slope at the edge that steepens to nothing at the end of the shore band. It is looser than a river's
// banks and a lake's ramp, so it binds only where a way holds the ground beyond them.
fn edge_cap(d: f32, texel: f32) -> f32 {
    return widen(d, shore_band(texel), SHORE_SLOPE);
}

// A width that grows at `slope` and goes to infinity at `reach`, so an interval stops binding
// smoothly instead of with a step.
fn widen(x: f32, reach: f32, slope: f32) -> f32 {
    if (x >= reach) {
        return INF;
    }
    return slope * x * reach / (reach - x);
}

// The ground before the clamp: a soft minimum with the top of a cut, a soft maximum with the foot of a fill.
fn rounded(base: f32, s: Stamp) -> f32 {
    var h = base;
    if (s.cut) {
        let r = DAYLIGHT_M * smoothstep(SOFT_FROM_M, SOFT_FULL_M, s.cut_x);
        let k = max(r - abs(h - s.hi), 0.0) / max(r, 1e-3);
        h = min(h, s.hi) - k * k * r * 0.25;
    }
    if (s.fill) {
        let r = DAYLIGHT_M * smoothstep(SOFT_FROM_M, SOFT_FULL_M, s.fill_x);
        let k = max(r - abs(h - s.lo), 0.0) / max(r, 1e-3);
        h = max(h, s.lo) + k * k * r * 0.25;
    }
    return h;
}

// The ground at a point after the stamps: a known base rounded at a bound of the cones, brought down to the
// sea inside its coast, then clamped to the bounds.
fn stamped_ground(base: f32, s: Stamp) -> f32 {
    let h = rounded(base, s);
    return clamp(min(h, s.sea.x * h + s.sea.y), s.lo, s.hi);
}

// The height of a record over that ground: a paved one keeps its height, every other one keeps within the bounds.
fn stamp_bounded(h: f32, paved: bool, s: Stamp) -> f32 {
    return select(clamp(h, s.bank, s.hi), h, paved);
}

fn word(at: u32) -> u32 {
    return stamp_data[at];
}

fn real(at: u32) -> f32 {
    return bitcast<f32>(stamp_data[at]);
}

fn point(at: u32) -> vec2i {
    return vec2i(i32(stamp_data[at]), i32(stamp_data[at + 1u]));
}

// Where a texel lies on a segment: metres from its line, the height there, the side, and whether the core
// and the cone apply. Inside the segment's mitre quad the height runs from end to end along it, tilted by
// its bank; past an end of a line, a round cap holds the end's height.
struct Along {
    lateral: f32,
    z: f32,
    side: f32,
    core: bool,
    cone: bool,
    // Metres from the segment's line where the foot of the perpendicular lies on the segment, else INF.
    beside: f32,
    // Metres past the mitre lines of the start and of the end, measured along the segment.
    da: f32,
    db: f32,
}

fn along(r: u32, p: vec2i, unit: f32) -> Along {
    let a = point(r);
    let b = point(r + 2u);
    let flags = (word(r + 5u) >> 8u) & 0xffu;
    let ab = vec2f(b - a);
    let ap = vec2f(p - a);
    let bp = vec2f(p - b);
    let dir = ab / max(length(ab), 1e-6);
    // Distances past the mitre lines, measured along the segment, so that the height grows evenly along its middle.
    let ma = unpack2x16snorm(word(r + 9u));
    let mb = unpack2x16snorm(word(r + 10u));
    let da = dot(ap, ma) / max(dot(dir, ma), 0.1);
    let db = -dot(bp, mb) / max(dot(dir, mb), 0.1);
    let cross = dir.x * ap.y - dir.y * ap.x;
    // The rise to the right of the bank at the start and the end.
    let bank = unpack2x16snorm(word(r + 11u));
    let tilt = cross * unit * mix(bank.x, bank.y, clamp(da / max(da + db, 1e-6), 0.0, 1.0));
    let foot = dot(ap, dir);
    let beside = select(INF, abs(cross) * unit, foot >= 0.0 && foot <= length(ab));
    if (da >= 0.0 && db >= 0.0) {
        let t = da / max(da + db, 1e-6);
        return Along(abs(cross) * unit, mix(real(r + 6u), real(r + 7u), t) + tilt, sign(cross), true, true, beside, da * unit, db * unit);
    }
    if (da < 0.0 && db >= 0.0 && (flags & (CORE_A | CONE_A)) != 0u) {
        return Along(length(ap) * unit, real(r + 6u) + tilt, sign(cross), (flags & CORE_A) != 0u, (flags & CONE_A) != 0u, beside, da * unit, db * unit);
    }
    if (db < 0.0 && da >= 0.0 && (flags & (CORE_B | CONE_B)) != 0u) {
        return Along(length(bp) * unit, real(r + 7u) + tilt, sign(cross), (flags & CORE_B) != 0u, (flags & CONE_B) != 0u, beside, da * unit, db * unit);
    }
    return Along(INF, 0.0, 0.0, false, false, beside, da * unit, db * unit);
}

fn segment_distance(p: vec2f, a: vec2f, b: vec2f) -> f32 {
    let ab = b - a;
    let t = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
    return length(p - a - t * ab);
}

// Whether w + ε(1, ε) lies left of u. A point on a shore line takes the side of that tiny step,
// so its side does not depend on the origin that counts the crossings. The products are compared,
// not subtracted, so that no fused multiply-add makes a tie uneven.
fn left(u: vec2f, w: vec2f) -> bool {
    let l = u.x * w.y;
    let r = u.y * w.x;
    return l > r || (l == r && (u.y < 0.0 || (u.y == 0.0 && u.x > 0.0)));
}

// Whether segment c-p crosses edge a-b. The origin c lies off every edge.
fn crosses(c: vec2f, p: vec2f, a: vec2f, b: vec2f) -> bool {
    let one = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x) > 0.0;
    return left(a - c, p - c) != left(b - c, p - c) && one != left(b - a, p - a);
}

// The intervals at a texel, whether they conflict, and the water height (-1e30 without water).
struct Stamp {
    lo: f32,
    hi: f32,
    // The lower bound before tunnel cover. A paved cut may need its own slope below it.
    bank: f32,
    conflict: bool,
    water: f32,
    // The nearest lake shore alone, negative in a lake.
    lake: f32,
    // Whether the cones of the ways hold the lower bound (a fill) and the upper bound (a cut), and the
    // metres past the way's core there.
    fill: bool,
    cut: bool,
    fill_x: f32,
    cut_x: f32,
    // Whether p lies in water or in a building, where nothing stands.
    taken: bool,
    // Inside the sea's coast the ground stands no higher than x of its height plus y: (1, 0) elsewhere.
    sea: vec2f,
}

// The stamp of world point p, a texel centre of a node of `level` whose first texel is `first`, from
// the node's data at `data`.
fn stamp_at(level: u32, first: vec2i, data: u32, p: vec2i) -> Stamp {
    var out = Stamp(-INF, INF, -INF, false, -1e30, INF, false, false, INF, INF, false, vec2f(1.0, 0.0));
    if (data == NO_DATA) {
        return out;
    }
    let shift = 22u - level;
    let unit = unit_metres(p.y);
    let texel = unit * f32(1 << shift);
    let size = CELL_TEXELS << shift;
    let origin = (first << vec2u(shift)) - vec2i(size);
    let cell = clamp((p - origin) / size, vec2i(0), vec2i(GRID - 1));
    let c = cell.y * GRID + cell.x;
    let offset = word(data + HEAD + u32(c));
    // The cell's origin of the lake crossings: its centre, held inside the node, where the feature tile
    // is valid, moved off every shore line of the cell by the worker.
    let nudge = vec2i(i32((offset >> 24u) & 15u), i32(offset >> 28u)) - vec2i(8);
    let centre = clamp(origin + cell * size + vec2i(size / 2), first << vec2u(shift), ((first + vec2i(255)) << vec2u(shift)) + vec2i((1 << shift) - 1)) + nudge;
    let records = data + HEAD + OFFSETS + word(data + 1u);
    var lo: array<f32, BUCKETS>;
    var hi: array<f32, BUCKETS>;
    for (var b = 0u; b < BUCKETS; b++) {
        lo[b] = -INF;
        hi[b] = INF;
    }
    // The lake of the edges so far: whether they cross the way from the cell's origin to p, and the shore distance.
    var crossed = false;
    var shore = INF;
    var water_in = -1e30;
    var in_lake = false;
    // In a river's area: the sums of its river segments' weights, and of their levels and tolerances by weight.
    // Signed metres to the river bank. The worker keeps the bank's edges within RIVER_BANK_M.
    var river_d = INF;
    var area_river = vec3f(0.0);
    // The bounds of the water's edge, and whether p lies on a bridge's abutment, which keeps its ground against them.
    var edge = vec2f(-INF, INF);
    var abutment = false;
    // The line of the segments so far: whether p lies in its core band, and whether a segment holds it
    // there. Inside a bend tighter than the core, none does: a conflict, which the mask flags.
    var line = NO_DATA;
    var line_near = false;
    var line_held = false;
    // The metres from the way that holds each bound of the cones, and whether a way's core holds it, not a cover.
    var cone_lo_x = INF;
    var cone_hi_x = INF;
    var cone_lo_road = false;
    var cone_hi_road = false;
    // Whether p lies under the road of a deck.
    var under_deck = false;
    var portal_cut = INF;
    let first_entry = offset & 0xffffffu;
    let last_entry = word(data + HEAD + u32(c) + 1u) & 0xffffffu;
    for (var e = first_entry; e < last_entry; e++) {
        let entry = word(data + HEAD + OFFSETS + e);
        let r = records + RECORD * (entry & 0x3fffffffu);
        let kind = word(r + 4u);
        if (kind == EDGE) {
            // Relative to the cell's origin and to the edge, so that every node that holds the edge gets the same bits.
            let a = point(r);
            let b = point(r + 2u);
            crossed = crossed != crosses(vec2f(0.0), vec2f(p - centre), vec2f(a - centre), vec2f(b - centre));
            shore = min(shore, segment_distance(vec2f(p - a), vec2f(0.0), vec2f(b - a)) * unit);
            continue;
        } else if (kind == PAD) {
            // A platform holds the ground inside it under its top.
            if (((entry & INSIDE) != 0u) != crossed) {
                hi[BANKS] = min(hi[BANKS], real(r + 6u));
            }
            crossed = false;
            shore = INF;
            continue;
        } else if (kind == AREA) {
            let inside = ((entry & INSIDE) != 0u) != crossed;
            out.taken = out.taken || inside;
            if (word(r + 5u) == 1u) {
                river_d = min(river_d, select(shore, -shore, inside));
            }
            crossed = false;
            shore = INF;
            continue;
        } else if (kind == LAKE || kind == SEA) {
            // bins.ts lists the sea's coast only where its bed slopes: farther off, `shore` may exceed the
            // distance to the coast, and the bed is at its depth either way.
            let water = real(r + 6u);
            let lake = kind == LAKE;
            if (((entry & INSIDE) != 0u) != crossed) {
                let band = select(sea_band(texel), 0.0, lake);
                if (shore >= band) {
                    let bucket = select(SEA_BED, WATER, lake);
                    hi[bucket] = min(hi[bucket], water - bed_depth(shore - band, lake));
                }
                if (band > 0.0) {
                    // The share is 1 at the coast, 0 at the band's end and negative past it, to -1 at most and
                    // only as far as the bed slopes, where `shore` is the distance to the coast.
                    let u = 1.0 - min(shore, band + min(band, BED_DEPTH / SHORE_SLOPE)) / band;
                    let share = u * (2.0 - abs(u));
                    if (share < out.sea.x) {
                        out.sea = vec2f(share, (1.0 - share) * water - SHELF_SLOPE * min(shore, band));
                    }
                }
                water_in = max(water_in, water);
                in_lake = true;
                out.lake = select(out.lake, min(out.lake, -shore), lake);
            } else if (lake) {
                if (shore_shows(level)) {
                    hi[BANKS] = min(hi[BANKS], water + shore_cap(shore, texel));
                    edge.y = min(edge.y, water + edge_cap(shore, texel));
                }
                out.lake = min(out.lake, shore);
            }
            crossed = false;
            shore = INF;
            continue;
        }
        let own = real(r + 8u);
        let flags = word(r + 5u);
        let rule = stamp_rules.profiles[(flags >> 16u) & 0xffu];
        let g = along(r, p, unit);
        let shows = road_shows(own, rule, level);
        if (kind == RIVER || kind == STREAM) {
            // A river holds its level over its width as a road holds its height, with banks for cones.
            // In a lake the lake's bed holds: its river line runs on through it. In a river's area a level holds
            // over the whole area, whose water lies on the ground: a level over the line's width alone would leave
            // banks inside the area, whose tops show through its water. The level blends the segments' levels by a
            // weight that falls smoothly to 0 at the reach, so where lines of other levels share the area no ridge
            // stands between them. The cell lists its outlines before its lines, so in_lake and river_d are
            // final here.
            if (g.lateral >= INF || in_lake || (kind == RIVER && !shows)) {
                continue;
            }
            if (river_d < RIVER_BANK_M) {
                let w = max(0.0, 1.0 - g.lateral / reach_limit(texel)) / (g.lateral + 1.0);
                area_river += w * w * vec3f(1.0, g.z, rule.tol);
            }
            if (river_d <= 0.0 || kind == STREAM) {
                continue;
            }
            let x = g.lateral - own;
            if (g.core && x <= 0.0) {
                lo[WATER] = max(lo[WATER], g.z - rule.tol);
                hi[WATER] = min(hi[WATER], g.z + rule.tol);
                water_in = max(water_in, g.z);
            }
            let reach = cone_reach(own, rule, texel);
            if (g.cone && max(x, 0.0) < reach) {
                lo[BANKS] = max(lo[BANKS], g.z - (rule.tol + widen(max(x, 0.0), reach, rule.fill)));
                hi[BANKS] = min(hi[BANKS], g.z + (rule.tol + widen(max(x, 0.0), reach, rule.cut)));
            }
            if (g.cone && x > 0.0 && shore_shows(level)) {
                edge = vec2f(max(edge.x, g.z - rule.tol - edge_cap(x, texel)), min(edge.y, g.z + rule.tol + edge_cap(x, texel)));
            }
        } else {
            let shape = word(r + 13u);
            if ((shape & 0xffffu) != line) {
                out.conflict = out.conflict || (line_near && !line_held);
                line = shape & 0xffffu;
                line_near = false;
                line_held = false;
            }
            // The line's own half-width gates it on every segment alike. Beside the line's index, the 2 cm steps
            // that its edge lies out at the segment's start and end taper it to a partner's at a joint.
            let taper = bitcast<i32>(shape);
            let h = own + mix(f32((taper << 8u) >> 24u), f32(taper >> 24u), clamp(g.da / max(g.da + g.db, 1e-6), 0.0, 1.0)) * 0.02;
            // Let the hill meet the portal below its crown. Measure from the whole sill
            // on both sides of the facade, even past a short first segment.
            let portals = (flags >> 8u) & (PORTAL_A | PORTAL_B);
            if (shows && portals != 0u) {
                let ab = vec2f(point(r + 2u) - point(r));
                let axis = ab / max(length(ab), 1.0);
                let reach = min(COVER_REACH_M, reach_limit(texel) - own);
                for (var e = 0u; e < 2u; e++) {
                    if ((portals & (PORTAL_A << e)) == 0u) { continue; }
                    let offset = vec2f(p - point(r + 2u * e)) * unit;
                    let across = abs(axis.x * offset.y - axis.y * offset.x);
                    let d = length(vec2f(dot(axis, offset), max(0.0, across - own)));
                    let crown = real(r + 6u + e) + f32(flags >> 24u) * 0.1;
                    portal_cut = min(portal_cut, crown - COVER_M + widen(d, reach, 1.0));
                }
            }
            // A bridge past its abutments holds the ground under its deck.
            let bridge = kind == BRIDGE;
            let into = min(real(r + 14u) + g.da, real(r + 15u) + g.db) / (MESH_TEXELS * texel);
            if (bridge && g.lateral < INF && shows && into >= ABUTMENT_CELLS) {
                let x = max(0.0, g.lateral - h - TROUGH_M);
                // Taper the cut laterally at the abutment so it cannot slice across a hillside.
                let reach = min(min(TROUGH_REACH_M, reach_limit(texel) - h - TROUGH_M), (into - ABUTMENT_CELLS) * MESH_TEXELS * texel);
                hi[TROUGH] = min(hi[TROUGH], g.z - f32(flags >> 24u) * 0.1 - CLEAR_M + widen(x, reach, 1.0));
                if (g.lateral <= h) {
                    hi[DECK] = min(hi[DECK], g.z - DECK_GAP_M);
                    under_deck = true;
                }
                continue;
            }
            // A tunnel that draws as parts stamps nothing from its openings to the start of its parts' cover: the ground
            // there is the ground that the bake's measure read to fit the parts. Word 12 holds the decimetres of that stretch from
            // the segment's start and from its end (`nodeStamps` of bins.ts).
            if (kind == TUNNEL && g.lateral < INF) {
                let bare = word(r + 12u);
                if (bare != 0u && (g.da < f32(bare & 0xffffu) * 0.1 || g.db < f32(bare >> 16u) * 0.1)) {
                    continue;
                }
                // Keep the first texel level at the threshold. Inside a fallback portal's
                // cut box the ground can rise to the roof without a vertical step in the hill.
                if (shows && into >= select(PORTAL_CELLS, 1.0 / MESH_TEXELS, level >= 17u && bare == 0u)) {
                    let x = max(0.0, g.lateral - h - BORE_WALL_M);
                    let reach = min(COVER_REACH_M, reach_limit(texel) - h - BORE_WALL_M);
                    let rise = (f32(flags >> 24u) * 0.1 + COVER_M) * min(1.0, into / PORTAL_CELLS);
                    lo[COVER] = max(lo[COVER], g.z + rise - widen(x, reach, 1.0));
                    continue;
                }
            }
            // A town road's sidewalk lies at the height of its edge: its core reaches past it.
            let core_half = h + select(0.0, rule.walk, (flags & select(LEFT_WALK, RIGHT_WALK, g.side > 0.0)) != 0u);
            let held = g.core && g.lateral <= core_half;
            if (shows && (g.beside <= core_half || held)) {
                line_near = true;
                line_held = line_held || held;
            }
            if (g.lateral >= INF) {
                continue;
            }
            if (shows) {
                let tol = rule.tol;
                if (held) {
                    let bucket = select(ROAD_CORE, PORTAL_CORE, kind == TUNNEL);
                    lo[bucket] = max(lo[bucket], g.z - tol);
                    hi[bucket] = min(hi[bucket], g.z + tol);
                    abutment = abutment || bridge;
                }
                let x = max(0.0, g.lateral - core_half);
                let reach = cone_reach(core_half, rule, texel);
                // The facade retains the hill beside a portal. Keep lateral cuts for open ramps.
                if (g.cone && x < reach && (kind != TUNNEL || into < 0.0)) {
                    let l = g.z - (tol + widen(x, reach, rule.fill));
                    let u = g.z + tol + widen(x, reach, rule.cut);
                    if (l > lo[CONES] || (l == lo[CONES] && x < cone_lo_x)) {
                        lo[CONES] = l;
                        cone_lo_x = x;
                        cone_lo_road = true;
                    }
                    if (u < hi[CONES] || (u == hi[CONES] && x < cone_hi_x)) {
                        hi[CONES] = u;
                        cone_hi_x = x;
                        cone_hi_road = true;
                    }
                }
            }
        }
    }
    if (area_river.x > 0.0) {
        let z = area_river.y / area_river.x;
        let tol = area_river.z / area_river.x;
        if (river_d <= 0.0) {
            // A submerged bed gives the triangles across the bank room to cross the waterline.
            let bed = z + select(0.0, max(-0.6, SHORE_SLOPE * river_d), level >= 16u);
            lo[WATER] = max(lo[WATER], bed - tol);
            hi[WATER] = min(hi[WATER], bed + tol);
            water_in = max(water_in, z);
        } else if (level >= 16u) {
            hi[BANKS] = min(hi[BANKS], z + widen(river_d, RIVER_BANK_M, SHORE_SLOPE));
        }
    }
    out.conflict = out.conflict || (line_near && !line_held);
    out.water = water_in;
    out.taken = out.taken || water_in > -1e30;
    // Under a deck the ground falls away: no fill of a road or a path holds it up. Their cuts hold, so a
    // road under a bridge keeps its cut slopes. Beside the deck the fills of the roads there hold: the
    // deck's face hides their step.
    if (under_deck) {
        lo[CONES] = -INF;
    }
    // Under water no bank holds: where a river meets a lake or another river. Elsewhere the water's edge
    // holds, but on a bridge's abutment: its deck hides the step, and its road meets the deck.
    if (hi[WATER] < INF) {
        lo[BANKS] = -INF;
        hi[BANKS] = INF;
    } else if (!abutment) {
        // The floor of a stream's edge never lifts the ground through a road: it stays under the road's core.
        lo[WATER] = min(edge.x, hi[ROAD_CORE]);
        hi[WATER] = edge.y;
    }
    // A bank or a cut digs no deeper than a bore's cover: a lake's shore ramp, a river's bank and the cut
    // of a road or a path leave a tunnel buried.
    hi[BANKS] = max(hi[BANKS], lo[COVER]);
    hi[TROUGH] = min(hi[TROUGH], max(portal_cut, lo[COVER]));
    if (lo[COVER] > hi[CONES]) {
        hi[CONES] = lo[COVER];
        cone_hi_road = false;
    }
    // A conflict, which the mask flags: an empty bucket holds the middle of its bounds, but for the
    // cones and the road cores, and a bucket outside the interval pulls it to its nearest end. So the height has no step
    // where a conflict begins.
    for (var b = 0u; b < BUCKETS; b++) {
        // COVER comes last. Its roof lifts the base ground, but cannot leave a vertical lip beside a path.
        out.bank = out.lo;
        if (lo[b] <= -INF && hi[b] >= INF) {
            continue;
        }
        var l = lo[b];
        var u = hi[b];
        // The sea holds against the buckets below its bed in its shore band too: their floor comes down as the ground does.
        if (b > SEA_BED) {
            l = min(l, out.sea.x * l + out.sea.y);
        }
        // A portal, the ground under a deck and the cover of a tunnel yield to the buckets above them without a conflict.
        if ((b == PORTAL_CORE || b == TROUGH || b == COVER) && (l > out.hi || u < out.lo)) {
            continue;
        }
        // The cones of two ways: the ground ramps from the fill of the one to the cut of the other by
        // the share of the way between them, so it has no step where the conflict begins nor inside it.
        // A ramp is ground, never a wall: a retaining wall holds the slope beside one road.
        let ramp = l > u && b == CONES;
        if (l > u) {
            out.conflict = true;
            l = select(0.5 * (l + u), mix(l, u, cone_lo_x / max(cone_lo_x + cone_hi_x, 1e-3)), ramp);
            // Two road cores: the lower.
            l = select(l, u, b == ROAD_CORE);
            u = l;
        }
        if (l > out.hi || u < out.lo) {
            out.conflict = true;
            let end = select(out.lo, out.hi, l > out.hi);
            out.lo = end;
            out.hi = end;
            continue;
        }
        // A way's slope may be a retaining wall; a cover never is.
        if (l > out.lo) {
            out.lo = l;
            out.fill = b == CONES && cone_lo_road && !ramp;
            out.fill_x = cone_lo_x;
        }
        if (u < out.hi) {
            out.hi = u;
            out.cut = b == CONES && cone_hi_road && !ramp;
            out.cut_x = cone_hi_x;
        }
    }
    return out;
}
