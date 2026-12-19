// The cells whose ground-plan mesh draws (pieces.ts), as the terrain's vertices and the pieces' read them: a
// window of PLAN_WINDOW × PLAN_WINDOW cells (zoom 16) from the cell in words 0 and 1, each with the slot + 1 of
// its sunk points (0 where no mesh draws), then from PLAN_HEAD per slot the cell's level-18 grid points that
// lie strictly inside its mesh's owned region, one bit each, row by row from the north-west, both borders
// included.
// #include ../terrain/drawn-mesh.wgsl
// #include cells-buffer.wgsl

// As WINDOW, HEAD, SIDE and SUNK_WORDS of pieces.ts.
const PLAN_WINDOW: i32 = 7;
const PLAN_HEAD: u32 = 64u;
const PLAN_SIDE: u32 = 257u;
const PLAN_SUNK_WORDS: u32 = 2065u;

// The slot + 1 of world cell `c`, 0 where no mesh draws.
fn plan_slot(c: vec2i) -> u32 {
    let k = c - vec2i(bitcast<i32>(plan_cells[0]), bitcast<i32>(plan_cells[1]));
    if (any(k < vec2i(0)) || any(k >= vec2i(PLAN_WINDOW))) {
        return 0u;
    }
    return plan_cells[2u + u32(k.y * PLAN_WINDOW + k.x)];
}

// The LOD distance (m) where level 18 starts to morph. Nearer, a mesh draws whole and the terrain sinks
// under it, over level-18 nodes and, at a lower quality, over level-17 nodes: level 17 morphs only
// twice as far out.
fn plan_sink_m() -> f32 {
    return surface.range * exp2(-18.0 - surface.morph);
}

// Units past plan_sink_m to which a mesh draws whole (piece.wgsl): two level-17 cells, the reach of a
// terrain triangle with a sunk corner. Level 17 starts to morph only at twice plan_sink_m, farther out.
const PLAN_TRIANGLE_UNITS: f32 = 256.0;

// Fade to the page over one level-17 grid step beside a missing mesh.
const PLAN_EDGE: f32 = 128.0;

// Keep two grid steps under the mesh beyond the fade, as at the LOD boundary.
// A triangle with a sunk vertex must stay covered even across a step in height.
fn plan_overlap() -> f32 {
    return PLAN_EDGE + f32(2 << (24u - min(surface.finest, 18u)));
}

// Distance on the grid to the closest missing cell, capped at the end of the overlap.
// Only the closest side on each axis and their shared corner can lie this near.
fn plan_edge(u: vec2f) -> f32 {
    let w = surface.anchor + vec2i(floor(u));
    let c = w >> vec2u(14u);
    if (plan_slot(c) == 0u) {
        return 0.0;
    }
    let at = vec2f(w & vec2i(16383)) + fract(u);
    let step = select(vec2i(-1), vec2i(1), at >= vec2f(8192.0));
    let d = min(at, vec2f(16384.0) - at);
    var edge = plan_overlap();
    if (d.x < edge && plan_slot(c + vec2i(step.x, 0)) == 0u) {
        edge = d.x;
    }
    if (d.y < edge && plan_slot(c + vec2i(0, step.y)) == 0u) {
        edge = d.y;
    }
    if (max(d.x, d.y) < edge && plan_slot(c + step) == 0u) {
        edge = max(d.x, d.y);
    }
    return edge;
}

// Whether a grid point lies nearer than `m` metres in the LOD metric.
fn plan_within(u: vec2i, m: f32) -> bool {
    return length(vec3f(lod_space(vec2f(u)), surface.above)) < m;
}

// The dither of a cut piece and its fallback is offset from the paint's.
const PLAN_DITHER: vec2f = vec2f(61.0, 7.0);

fn plan_range_share(u: vec2f) -> f32 {
    let d = length(vec3f(lod_space(u), surface.above));
    return 1.0 - smoothstep(plan_sink_m() + PLAN_TRIANGLE_UNITS * surface.unit, surface.range * exp2(-18.0), d);
}

// Bridge faces yield to the storeys of a drawn cell all the way to its edge.
fn plan_share(u: vec2f) -> f32 {
    if (plan_slot((surface.anchor + vec2i(floor(u))) >> vec2u(14u)) == 0u) {
        return 0.0;
    }
    return plan_range_share(u);
}

// Whether a mesh draws a grid point whole: its cell has one, and the point lies before the band where the
// mesh fades into the far look. A level-18 or level-17 vertex there takes no snap of its own: the mesh
// draws the ways, and the snap would move a strip vertex across the strip's triangles. Farther out a
// vertex takes the snap, as the coarser node beside it does.
fn plan_near(u: vec2i) -> bool {
    return plan_within(u, plan_sink_m() + PLAN_TRIANGLE_UNITS * surface.unit) && plan_edge(vec2f(u)) >= PLAN_EDGE;
}

// The sunk bit of the level-18 grid point at `u` of the cell that holds it, false where no mesh draws.
fn plan_bit(u: vec2i) -> bool {
    let w = surface.anchor + u;
    let slot = plan_slot(w >> vec2u(14u));
    if (slot == 0u) {
        return false;
    }
    let g = vec2u((w & vec2i(16383)) >> vec2u(6u));
    let bit = g.y * PLAN_SIDE + g.x;
    return ((plan_cells[PLAN_HEAD + (slot - 1u) * PLAN_SUNK_WORDS + bit / 32u] >> (bit % 32u)) & 1u) == 1u;
}

// Only sink a vertex where the mesh draws every pixel of each triangle that touches it.
fn plan_sunk(u: vec2i) -> bool {
    return plan_within(u, plan_sink_m()) && plan_bit(u) && plan_edge(vec2f(u)) >= plan_overlap();
}

// The debug view `owned`: whether the mesh draws a point of LOD space drawn by a terrain node of `level`, by
// the strip's rule. The point lies in R of a cell whose mesh draws (the middle of its region cell is sunk),
// clear of the overlap and nearer than plan_sink_m less two level-17 cells, where each terrain triangle has its corners
// sunk or on ∂R; and not in what the strip leaves to the terrain: at level 18 an ear, at level 17 a half,
// with all three corners on ∂R.
fn plan_owns(s: vec2f, level: u32) -> bool {
    if (length(vec3f(s, surface.above)) >= plan_sink_m() - PLAN_TRIANGLE_UNITS * surface.unit) {
        return false;
    }
    let at = units_of(s);
    if (plan_edge(at) < plan_overlap()) {
        return false;
    }
    let o = (((surface.anchor + vec2i(floor(at))) >> vec2u(7u)) << vec2u(7u)) - surface.anchor;
    if (!plan_bit(o + vec2i(64))) {
        return false;
    }
    let q = (at - vec2f(o)) / 64.0;
    var corners: array<vec2i, 3>;
    if (level >= 18u) {
        if (q.x + q.y < 1.0) {
            corners = array<vec2i, 3>(vec2i(0, 0), vec2i(0, 1), vec2i(1, 0));
        } else if (q.x >= 1.0 && q.y >= 1.0 && q.x + q.y > 3.0) {
            corners = array<vec2i, 3>(vec2i(2, 1), vec2i(1, 2), vec2i(2, 2));
        } else {
            return true;
        }
    } else if (q.x + q.y < 2.0) {
        corners = array<vec2i, 3>(vec2i(0, 0), vec2i(0, 2), vec2i(2, 0));
    } else {
        corners = array<vec2i, 3>(vec2i(2, 0), vec2i(0, 2), vec2i(2, 2));
    }
    for (var k = 0; k < 3; k++) {
        if (plan_bit(o + corners[k] * 64)) {
            return true;
        }
    }
    return false;
}
