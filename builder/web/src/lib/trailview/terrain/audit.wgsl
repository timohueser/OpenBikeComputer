// The invariant audit: drawnHeight at samples along the features near the eye, checked against what
// the stamps promise at the level that draws each sample, and the stamps of neighbouring nodes at
// the texels on both sides of their border.
// #include drawn-mesh.wgsl
// #include stamp-core.wgsl

struct Sample {
    at: vec2i,
    // The check in the low byte, the profile of a road above it.
    kind: u32,
    // The road height at `at`, or the lake level.
    expected: f32,
    // The half-width of the road or river, 0 for a lake.
    half: f32,
    // Metres from the shore; for a river, from its middle.
    shore: f32,
    // Metres to the nearest junction, and its widest half-width.
    junction: f32,
    junction_half: f32,
    // The other edge of a cross-fall pair, and the road height there; for a river, its grade.
    other: vec2i,
    other_expected: f32,
    // The level of the node that the sample comes from: its feature tile has the sample's shapes.
    level: u32,
}

// Two nodes of a level side by side: B lies east of A (axis 0) or south of it (axis 1).
struct Pair {
    first_a: vec2i,
    first_b: vec2i,
    level: u32,
    data_a: u32,
    data_b: u32,
    axis: u32,
}

@group(0) @binding(0) var<storage, read> samples: array<Sample>;
@group(0) @binding(2) var<storage, read_write> counts: array<atomic<u32>>;
// The first violations: per entry the point in LOD space, drawnHeight, the expected height; then the kind, the level, the shore distance.
@group(0) @binding(3) var<storage, read_write> found: array<vec4f>;
@group(0) @binding(5) var<storage, read> pairs: array<Pair>;
// `stamp_data` starts with a table: per level, MAP × MAP nodes about the eye as the LOD map has
// them, the offset + 1 of each node's stamp data, 0 for none.

const CROSS_FALL: u32 = 1u;
const ROAD_HEIGHT: u32 = 2u;
const IN_WATER: u32 = 3u;
const ON_BANK: u32 = 4u;
const SHORE_SIDE: u32 = 5u;
const UNDER_DECK: u32 = 6u;
// counts: per kind 1 to 6 at 6 × kind the checked samples, the violations, the conflicts, the misses
// within the reach of a junction, the largest error elsewhere and the largest at a junction in
// micrometres; 42 apron texels compared, 43 apron texels that differ; 44 the violations found.
const SLOTS: u32 = 6u;
const APRON_CHECKS: u32 = 42u;
const FOUND: u32 = 44u;
const FOUND_MAX: u32 = 64u;
// Cross-fall on a carriageway, as the epic sets it, and a kink of the grade across one mesh cell: the
// mesh draws a straight line between its vertices, 4 texels apart, so a bend or a change of grade of
// the profile between them is lost. A road height may leave its profile by the core tolerance and the
// kink, and a river level by its grade, which the samples carry.
const CROSS_FALL_MAX: f32 = 0.05;
const ROAD_KINK: f32 = 0.03;
// The float32 rounding of a height of some 1000 m, and of the mesh position about the eye.
const ROUNDING: f32 = 0.002;
// A point of the mesh reads the texels within 13 texels of it, through its triangle, the four texels of
// each vertex and the slide of a morphing vertex: a conflict there may move it.
const CONFLICT_TEXELS: i32 = 13;
// A miss within the reach of a junction counts apart: there the simple profiles of its roads meet.
const JUNCTION_CAP: f32 = 15.0;

// Half the reach of a junction, with the widest half-width of its roads; at most JUNCTION_CAP.
fn junction_reach(h: f32, texel: f32) -> f32 {
    return min(min(JUNCTION_CAP, 2.0 * h), reach_limit(texel) * 0.5);
}

// Counts a checked sample with its error and what it may leave: a miss near a junction, where the
// simple profiles of its roads meet, a conflict, or a violation.
fn check(kind: u32, e: f32, limit: f32, junction: bool, s: vec2f, level: u32, drawn: f32, expected: f32, detail: f32) {
    let at = SLOTS * kind;
    atomicAdd(&counts[at], 1u);
    atomicMax(&counts[at + select(4u, 5u, junction)], u32(clamp(e, 0.0, 4000.0) * 1e6));
    if (e <= limit) {
        return;
    }
    if (junction) {
        atomicAdd(&counts[at + 3u], 1u);
        return;
    }
    if (conflict_near(s, level)) {
        atomicAdd(&counts[at + 2u], 1u);
        return;
    }
    atomicAdd(&counts[at + 1u], 1u);
    let n = atomicAdd(&counts[FOUND], 1u);
    if (n < FOUND_MAX) {
        found[2u * n] = vec4f(s, drawn, expected);
        found[2u * n + 1u] = vec4f(f32(kind), f32(level), detail, 0.0);
    }
}

// The stamp data of the node of a level that holds a world point, from the node table, NO_DATA for none.
fn node_data(at: vec2i, level: u32) -> u32 {
    let slot = (at >> vec2u(30u - level)) - surface.levels[level].xy;
    if (any(slot < vec2i(0)) || any(slot >= vec2i(MAP))) {
        return NO_DATA;
    }
    let data = stamp_data[(i32(level) * MAP + slot.y) * MAP + slot.x];
    return select(NO_DATA, data - 1u, data != 0u);
}

// Whether a texel of a level within the reach of a point's mesh has a conflict in its stamps: there
// the higher bucket won, and the mask flags it. A page with a mask holds the flag; another page stamps the texel again.
fn conflict_near(s: vec2f, level: u32) -> bool {
    let t = texel_of(s, level).whole;
    let reach = CONFLICT_TEXELS;
    let shift = 22u - level;
    for (var j = -reach; j <= reach + 1; j++) {
        for (var i = -reach; i <= reach + 1; i++) {
            let whole = t + vec2i(i, j);
            let mask = mask_of(level, whole);
            if (mask != 0u) {
                if ((mask_flags(mask - 1u, whole) & CONFLICT) != 0u) {
                    return true;
                }
                continue;
            }
            let p = (whole << vec2u(shift)) + vec2i(1 << (shift - 1u));
            let data = node_data(p, level);
            if (data != NO_DATA && stamp_at(level, (whole >> vec2u(8u)) << vec2u(8u), data, p).conflict) {
                return true;
            }
        }
    }
    return false;
}

// Whether a vertex within two mesh cells of a point morphs toward the coarser level.
fn morphs_near(s: vec2f, level: u32) -> bool {
    let reach = 2.0 * surface.unit * f32(1 << (24u - level));
    for (var i = 0; i < 9; i++) {
        if (lod(s + reach * vec2f(f32(i % 3 - 1), f32(i / 3 - 1))) < f32(level)) {
            return true;
        }
    }
    return false;
}

fn texel_m(at: vec2i, level: u32) -> f32 {
    return unit_metres(at.y) * f32(1 << (22u - level));
}

@compute @workgroup_size(64)
fn audit(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= arrayLength(&samples)) {
        return;
    }
    let q = samples[id.x];
    let kind = q.kind & 0xffu;
    let s = lod_space(vec2f(q.at - surface.anchor));
    let level = drawn_level(s);
    // In or near the morph band the vertices blend toward the coarser level, so it has to show the feature too.
    let coarse = select(level, level - 1u, morphs_near(s, level));
    let fine = texel_m(q.at, level);
    let wide = texel_m(q.at, coarse);
    // The mesh shows what the stamps hold this far about a point: its triangle's vertices within a
    // mesh cell, and their texels, of the coarser level in a morph band.
    let read = (MESH_TEXELS + 1.0) * wide;
    let kink = ROAD_KINK * MESH_TEXELS * wide;
    if (kind == SHORE_SIDE) {
        // The stamps of the sample's own node put a point more than a texel from a lake shore on its side.
        let data = node_data(q.at, q.level);
        if (abs(q.shore) < texel_m(q.at, q.level) || data == NO_DATA) {
            return;
        }
        let stamp = stamp_at(q.level, (q.at >> vec2u(30u - q.level)) << vec2u(8u), data, q.at);
        check(SHORE_SIDE, select(0.0, abs(q.shore), (stamp.lake < 0.0) != (q.shore < 0.0)), 0.0, false, s, q.level, stamp.lake, q.shore, q.shore);
        return;
    }
    let drawn = drawn_height(s);
    if (!known(drawn)) {
        return;
    }
    if (kind == CROSS_FALL || kind == ROAD_HEIGHT) {
        // The mesh shows a carriageway over its middle only, a read inside its edges.
        let rule = stamp_rules.profiles[q.kind >> 8u];
        let inner = q.half - read;
        if (!road_shows(q.half, rule, level) || !road_shows(q.half, rule, coarse) || inner <= 0.0) {
            return;
        }
        let junction = q.junction < 2.0 * junction_reach(q.junction_half, fine) + q.half;
        if (kind == CROSS_FALL) {
            // The pair lies at 0.98 of the half-width: move both ends inward to `inner`.
            let a = vec2f(q.at - surface.anchor);
            let b = vec2f(q.other - surface.anchor);
            let f = inner / (0.98 * q.half);
            let middle = 0.5 * (a + b);
            let sa = lod_space(middle + (a - middle) * f);
            let sb = lod_space(middle + (b - middle) * f);
            let ha = drawn_height(sa);
            let hb = drawn_height(sb);
            if (!known(ha) || !known(hb) || drawn_level(sa) != level || drawn_level(sb) != level) {
                return;
            }
            let expected = (q.other_expected - q.expected) * f;
            check(CROSS_FALL, abs((hb - ha) - expected), CROSS_FALL_MAX + kink, junction, 0.5 * (sa + sb), level, hb - ha, expected, q.junction);
        } else {
            check(ROAD_HEIGHT, abs(drawn - q.expected), rule.tol + kink + ROUNDING, junction, s, level, drawn, q.expected, q.junction);
        }
        return;
    }
    // Under a deck, past its abutments as far as a read: no ground above its underside, on the levels that
    // show it with a trough wider than a read.
    if (kind == UNDER_DECK) {
        let rule = stamp_rules.profiles[q.kind >> 8u];
        if (road_shows(q.half, rule, level) && road_shows(q.half, rule, coarse) && q.half + TROUGH_M > read && q.shore >= ABUTMENT_CELLS * MESH_TEXELS * wide + read) {
            check(UNDER_DECK, drawn - q.expected, ROUNDING, false, s, level, drawn, q.expected, q.shore);
        }
        return;
    }
    if (q.half > 0.0) {
        // A river holds its level over its middle, a read inside its edges, on the levels that show it.
        let rule = stamp_rules.profiles[q.kind >> 8u];
        if (!road_shows(q.half, rule, level) || !road_shows(q.half, rule, coarse) || q.half <= read) {
            return;
        }
        let along = max(ROAD_KINK, q.other_expected) * MESH_TEXELS * wide;
        check(IN_WATER, abs(drawn - q.expected), rule.tol + along + ROUNDING, false, s, level, drawn, q.expected, q.shore);
        return;
    }
    // A sea sample counts where both levels cut the sea, and only past the start of the bed's slope.
    if ((q.kind >> 8u) == SEA && !(sea_shows(level) && sea_shows(coarse) && q.shore >= read)) {
        return;
    }
    if (kind == IN_WATER && q.shore >= read) {
        // Half the bed's depth is the promise: a 16-bit page over an alpine range rounds by centimetres.
        check(IN_WATER, drawn - (q.expected - 0.5 * bed_depth(q.shore - read, (q.kind >> 8u) != SEA)), ROUNDING, false, s, level, drawn, q.expected, q.shore);
    } else if (kind == IN_WATER && shore_shows(level) && shore_shows(coarse)) {
        // Nearer the shore the mesh reads the bank's ramp: the terrain stays under the water's surface.
        check(IN_WATER, drawn - (q.expected + water_lift(fine)), ROUNDING, false, s, level, drawn, q.expected, q.shore);
    }
    // The mesh at a shore point reads the texels a read nearer the shore, under the ramp of either level.
    if (kind == ON_BANK && shore_shows(level) && shore_shows(coarse)) {
        let cap = max(shore_cap(q.shore + read, fine), shore_cap(q.shore + read, wide));
        check(ON_BANK, drawn - (q.expected + cap), ROUNDING, false, s, level, drawn, q.expected, q.shore);
    }
}

// The stamps of the two nodes of a pair at a texel of each side of their border: equal intervals and
// equal bounds to round give equal heights from any base.
@compute @workgroup_size(64)
fn apron(@builtin(global_invocation_id) id: vec3u) {
    let pair = pairs[id.y];
    let along = i32(id.x % 256u);
    let side = i32(id.x / 256u);
    let shift = 22u - pair.level;
    // The last texel column (row) of A, then the first of B.
    var t = pair.first_b + select(vec2i(side - 1, along), vec2i(along, side - 1), pair.axis == 1u);
    let p = (t << vec2u(shift)) + vec2i(1 << (shift - 1u));
    let a = stamp_at(pair.level, pair.first_a, pair.data_a, p);
    let b = stamp_at(pair.level, pair.first_b, pair.data_b, p);
    atomicAdd(&counts[APRON_CHECKS], 1u);
    let rounds = a.cut != b.cut || a.fill != b.fill || (a.cut && bitcast<u32>(a.cut_x) != bitcast<u32>(b.cut_x)) || (a.fill && bitcast<u32>(a.fill_x) != bitcast<u32>(b.fill_x));
    if (bitcast<u32>(a.lo) != bitcast<u32>(b.lo) || bitcast<u32>(a.hi) != bitcast<u32>(b.hi) || a.conflict != b.conflict || bitcast<u32>(a.water) != bitcast<u32>(b.water) || any(bitcast<vec2u>(a.sea) != bitcast<vec2u>(b.sea)) || rounds) {
        atomicAdd(&counts[APRON_CHECKS + 1u], 1u);
        let n = atomicAdd(&counts[FOUND], 1u);
        if (n < FOUND_MAX) {
            found[2u * n] = vec4f(vec2f(t), a.lo - b.lo, a.hi - b.hi);
            found[2u * n + 1u] = vec4f(6.0, f32(pair.level), a.water - b.water, 0.0);
        }
    }
}
