// The stamp pass: each page that arrives or is synthesized gets its node's stamps before the mesh,
// drawnHeight and the normals read it. A stored page keeps its raw heights for the syntheses below
// it and draws a stamped copy; a synthesized page reads the raw stored pages only, so no level ever
// upsamples a stamped parent. Near pages get the feature mask. The records of the cells shape and
// paint the ways; the stamps of stamp-core.wgsl hold the water and the structures. The pass is two
// pipelines over the same jobs: `stamp` looks up the records (model_at) and writes the mask and the
// paint, `stamp_heights` writes the heights (height_at). The iPhone refuses a compute pipeline whose
// entry point reaches both. A stroke page reads its tile of the stroke atlas (strokes.wgsl) in both.
// #include drawn-height.wgsl
// #include relief.wgsl
// #include stamp-core.wgsl
// #include mask-walk.wgsl
// #include model.wgsl

struct StampJob {
    // The node's first texel at its level.
    first: vec2i,
    level: u32,
    // The node's stamp data in `stamp_data`, or NO_DATA.
    data: u32,
    // The page in `out` that receives the heights, and that holds the synthesized base.
    out: u32,
    // The raw stored page that is the base, or SYNTHESIZED for the base in `out`; for a mask alone,
    // the drawn page, or SYNTHESIZED for a page synthesized in the frame: its layer gets the heights in
    // `out` only after the stamps.
    base: u32,
    mode: u32,
    mask: u32,
}

@group(0) @binding(0) var<storage, read> stamp_jobs: array<StampJob>;
// Per job, one page of float32 height bits.
@group(0) @binding(2) var<storage, read_write> out: array<u32>;
// Per job, the least and the greatest height as ordered bits, for the offset and the scale of its page.
@group(0) @binding(3) var<storage, read_write> extent: array<atomic<u32>>;
// The feature mask, as features.wgsl reads it.
@group(0) @binding(5) var mask_out: texture_storage_2d_array<rgba8unorm, write>;
// The pass after: the mask that the stamp wrote, and the snap of each mesh vertex of its page, as
// features.wgsl reads it.
@group(0) @binding(6) var mask_in: texture_2d_array<f32>;
@group(0) @binding(7) var snaps: texture_storage_2d_array<r32uint, write>;
// Per mask texel: the paint of the paved label (paint_texel) and how far the heights moved
// the ground, four texels of a row in one texel, as features.wgsl reads them.
@group(0) @binding(9) var paint_out: texture_storage_2d_array<rgba8unorm, write>;
@group(0) @binding(10) var moved_out: texture_storage_2d_array<rgba8unorm, write>;
// Two words per texel of each job, by its index in stamp_jobs: the label and the first word of the
// height lists of the point, from `stamp` for `stamp_heights`.
@group(0) @binding(11) var<storage, read_write> lookups: array<u32>;
// The stroke atlas, a page-sized tile per stroke job (strokes.wgsl): the owner line with its part, its surface and
// frame, the least distances, the fills, the cuts; and the far block of each tile, its first word in model_words.
@group(0) @binding(12) var stroke_owner: texture_2d<u32>;
@group(0) @binding(13) var stroke_frame: texture_2d<f32>;
@group(0) @binding(14) var stroke_dist: texture_2d<f32>;
@group(0) @binding(15) var stroke_lower: texture_2d<f32>;
@group(0) @binding(16) var stroke_upper: texture_2d<f32>;
@group(0) @binding(17) var<uniform> stroke_tiles: array<vec4u, 4>;
var<workgroup> moved_share: array<f32, 64>;

const SYNTHESIZED: u32 = 0xffffffffu;
// The float32 bits of an unknown height in `out`, as in pages.wgsl.
const UNKNOWN32: u32 = 0xffffffffu;
// Modes: stamp the heights, look up the records, write the mask, read the strokes of the tile in the bits from
// TILE_SHIFT on (MODE of pages.ts).
const HEIGHTS: u32 = 1u;
const LOOKUP: u32 = 2u;
const MASK: u32 = 4u;
const STROKED: u32 = 8u;
const TILE_SHIFT: u32 = 8u;
// The mask holds the distance to a road's edge within ±MASK_RANGE metres on an asinh scale with its knee
// at MASK_KNEE: its steps of 1.5 cm at the edge, where a kerb is 18 cm wide, grow to 0.4 m at MASK_RANGE.
// It holds the metres from a road's middle in 0.1 m steps, and a track's within ±TRACK_RANGE in 2.5 cm
// steps for its rails; else the byte of mask-walk.wgsl.
const MASK_RANGE: f32 = 12.75;
const MASK_KNEE: f32 = 0.5;
const TRACK_RANGE: f32 = 3.2;
// Mask flags, as features.wgsl reads them.
const CONFLICT_FLAG: u32 = 2u;
const TAKEN_FLAG: u32 = 8u;
const WET_FLAG: u32 = 4u;
// A mesh vertex moves onto a road edge within this many texels of its level: 3/4 of a mesh cell, so
// that on every level with masks each triangle along an edge has a vertex on it.
const SNAP_TEXELS: f32 = 3.0;
// A vertex outside an edge moves from this far, under a mesh cell: past 3 texels a
// triangle from it reaches the far edge of a path, and rises over its tread.
const SNAP_OUT_TEXELS: f32 = 3.75;
// How far past a way's edge the snap compares the ground.
const UPHILL_TEXELS: f32 = 3.0;
// As MOVED_RANGE_M of features.wgsl.
const MOVED_RANGE_M: f32 = 0.5;
// The paint finds the paved label across a change this many texels away.
const PAINT_TEXELS: f32 = 2.0;

// As in pages.wgsl: the ordered bits of a height, so that unsigned atomics take the least and the greatest.
fn ordered(h: f32) -> u32 {
    let b = bitcast<u32>(h);
    return select(b | 0x80000000u, ~b, (b & 0x80000000u) != 0u);
}

fn distance_code(d: f32) -> f32 {
    return 0.5 + 0.5 * asinh(clamp(d, -MASK_RANGE, MASK_RANGE) / MASK_KNEE) / asinh(MASK_RANGE / MASK_KNEE);
}

// As mask_metres of features.wgsl.
fn code_distance(code: f32) -> f32 {
    return MASK_KNEE * sinh((2.0 * code - 1.0) * asinh(MASK_RANGE / MASK_KNEE));
}

@compute @workgroup_size(8, 8)
fn stamp(@builtin(global_invocation_id) id: vec3u) {
    let job = stamp_jobs[id.z];
    let t = job.first + vec2i(id.xy);
    let p = texel_point(job.level, t);
    let s = stamp_at(job.level, job.first, job.data, p);
    let reach = PAINT_TEXELS * unit_metres(p.y) * f32(1 << (22u - job.level));
    var mp = ModelPoint(0u, vec2i(0), M_NONE, M_NONE, M_FAR, M_FAR, M_FAR, 0.0, 0.0, 0u, M_NONE);
    if ((job.mode & LOOKUP) != 0u) {
        mp = model_at(p, reach);
    }
    let w = lookup_at(id);
    lookups[w] = mp.label;
    lookups[w + 1u] = mp.heights;
    if ((job.mode & MASK) != 0u) {
        var mask: vec4f;
        var paint: vec4f;
        if ((job.mode & STROKED) != 0u) {
            let sp = stroke_point(job, id, reach);
            let finish = m_line_finish(sp.block, sp.painted);
            mask = mask_texel(true, false, sp.core, sp.across, sp.half, finish, s);
            let across = select(sp.paint, sp.across, sp.painted == M_NONE || (finish & M_RAIL) != 0u);
            paint = paint_of(sp.painted != M_NONE, finish, sp.d_paved, across, sp.paint);
            // A trodden path has no sidewalk. Its paint carries the stroke normal in the width bits.
            if ((finish & 0xffu) == 6u) {
                paint.y += f32(sp.normal) / 255.0;
            }
        } else {
            mask = model_mask(mp, s);
            paint = paint_texel(mp);
        }
        textureStore(mask_out, in_layer(job.mask, t), job.mask >> 6u, mask);
        textureStore(paint_out, in_layer(job.mask, t), job.mask >> 6u, paint);
    }
}

// After `stamp`: the heights of the records over the jobs of `stamp`, from the words that it looked up,
// and how far they moved the ground.
@compute @workgroup_size(8, 8)
fn stamp_heights(@builtin(global_invocation_id) id: vec3u, @builtin(local_invocation_id) lane: vec3u) {
    let job = stamp_jobs[id.z];
    let t = job.first + vec2i(id.xy);
    let p = texel_point(job.level, t);
    let s = stamp_at(job.level, job.first, job.data, p);
    var h = NONE;
    // The ground that the ways shape: the plain terrain after the water and the structures.
    var ground = NONE;
    if ((job.mode & HEIGHTS) != 0u) {
        ground = heights_ground(job, id, t, s);
        if ((job.mode & STROKED) != 0u) {
            h = stroke_height(stroke_point(job, id, 0.0), ground, s);
        } else {
            // As model_at: a job that looks up nothing holds no block.
            var block = 0u;
            if ((job.mode & LOOKUP) != 0u) {
                block = model_block(p);
            }
            let w = lookup_at(id);
            h = model_height(block, (p & vec2i(16383)) * 16, lookups[w], lookups[w + 1u], ground, s);
        }
        store_height(job, id, h);
    } else if ((job.mode & MASK) != 0u) {
        h = page_height(job, t);
        // A late mask: the plain terrain is the ground that made the page.
        let plain = plain_ground(p, job.level, job.level);
        ground = select(NONE, stamped_ground(plain, s), known(plain));
    }
    moved_share[lane.y * 8u + lane.x] = select(0.0, clamp(abs(h - ground) / MOVED_RANGE_M, 0.0, 1.0), known(h) && known(ground));
    workgroupBarrier();
    if ((job.mode & MASK) != 0u && (lane.x & 3u) == 0u) {
        let k = lane.y * 8u + lane.x;
        let at = in_layer(job.mask, t);
        textureStore(moved_out, vec2i(at.x >> 2u, at.y), job.mask >> 6u, vec4f(moved_share[k], moved_share[k + 1u], moved_share[k + 2u], moved_share[k + 3u]));
    }
}

// The world point at the centre of texel t of a level.
fn texel_point(level: u32, t: vec2i) -> vec2i {
    let shift = 22u - level;
    return (t << vec2u(shift)) + vec2i(1 << (shift - 1u));
}

// The first of the two words in `lookups` of a texel of a job.
fn lookup_at(id: vec3u) -> u32 {
    return 2u * (id.z * 65536u + id.y * 256u + id.x);
}

// The ground of a heights job at a texel: its base, shaped by the water and the structures.
fn heights_ground(job: StampJob, id: vec3u, t: vec2i, s: Stamp) -> f32 {
    var base = NONE;
    if (job.base == SYNTHESIZED) {
        let raw = out[job.out * 65536u + id.y * 256u + id.x];
        base = select(bitcast<f32>(raw), NONE, raw == UNKNOWN32);
    } else {
        base = slot_height(job.base, t);
    }
    return select(NONE, stamped_ground(base, s), known(base));
}

// Writes a height to the job's page in `out` and widens the page's extent.
fn store_height(job: StampJob, id: vec3u, h: f32) {
    out[job.out * 65536u + id.y * 256u + id.x] = select(UNKNOWN32, bitcast<u32>(h), known(h));
    if (known(h)) {
        atomicMin(&extent[2u * job.out], ordered(h));
        atomicMax(&extent[2u * job.out + 1u], ordered(h));
    }
}

// The height of the records at a texel of a block (0 for none) at point q over the ground that the water
// and the structures shaped. A water's core and, off the paved area, a bore's cover and a deck's
// underside bound it, so a road runs on onto its deck.
fn model_height(block: u32, q: vec2i, label: u32, heights: u32, ground: f32, s: Stamp) -> f32 {
    if (block == 0u || !known(ground)) {
        return ground;
    }
    let hk = height_at(block, vec2f(q), label, ground, heights);
    return stamp_bounded(hk.x, hk.y == H_PAVED, s);
}

// The finish of the painted label; in a stop arm's mouth, the arm's own.
fn painted_finish(mp: ModelPoint) -> u32 {
    return select(model_finish(mp.block, mp.painted), m_line_finish(mp.block, mp.mouth), mp.mouth != M_NONE);
}

// The feature mask of a texel from the records: the distance to the core's outline, which every reader
// takes for a way's edge; the metres across of the way whose core it is, so that |across| less the
// distance is its half-width; a way of the records counts as surface code 1. The water and the
// structures keep their flags, and the records' water face takes the texel, so no plant stands in it.
fn model_mask(mp: ModelPoint, s: Stamp) -> vec4f {
    let water = mp.block != 0u && mp.label != M_NONE && m_surface(mp.block, mp.label) == M_SURFACE_WATER;
    return mask_texel(mp.block != 0u, water, mp.core, mp.across, mp.half, painted_finish(mp), s);
}

// The feature mask of a texel of a way's core `core` metres away (with `ways`), `across_m` metres across from the
// middle of the way of half-width `half_m` and finish `finish` (M_FAR across for none), in water of the records with
// `water`.
fn mask_texel(ways: bool, water: bool, core: f32, across_m: f32, half_m: f32, finish: u32, s: Stamp) -> vec4f {
    let road = ways && core < MASK_RANGE;
    let wet = water || s.water > -1e30;
    let flags = select(0u, CONFLICT_FLAG, s.conflict) | select(0u, TAKEN_FLAG, s.taken || wet) | select(0u, WET_FLAG, wet);
    let side = select(1.0, sign(across_m), across_m != M_FAR && across_m != 0.0);
    let half = select(half_m, 0.0, across_m == M_FAR);
    let across = clamp(side * min(max(core, 0.0) + half, MASK_RANGE) / (2.0 * MASK_RANGE) + 0.5, 0.0, 1.0);
    let walk = f32(walk_byte(0.0, false, (finish & 0xffu) == 6u, false)) / 255.0;
    return vec4f(distance_code(core), walk, across, f32(select(0u, 1u, road) | (flags << 4u)) / 255.0);
}

// The paint of a texel in the mask's format, read by mask_in of features.wgsl: the distance to the paved
// outline, the walk byte (or a track's sleepers), the metres across from the host's middle (a road's on the
// distance's asinh scale), and the finish code of the painted label (0 none) in the low 4 bits of a byte with
// its top's material (sections::Material, at most 15) above them. A road of a lesser class paints in the main road's asphalt.
fn paint_texel(mp: ModelPoint) -> vec4f {
    return paint_of(mp.block != 0u && mp.painted != M_NONE, painted_finish(mp), mp.d_paved, mp.across, mp.along);
}

// The paint of a texel of a painted way (with `painted`) of finish `finish`, `d_paved` metres from the paved outline,
// `across_m` metres across from its host's middle (M_FAR for none) and `along` metres along it.
fn paint_of(painted: bool, finish: u32, d_paved: f32, across_m: f32, along: f32) -> vec4f {
    var code = select(finish & 0xffu, 1u, (finish & 0xffu) == 2u);
    if (!painted || d_paved >= MASK_RANGE) {
        code = 0u;
    }
    let track = code >= TRACK_CODE;
    let metres = select(across_m, MASK_RANGE, across_m == M_FAR);
    let across = select(distance_code(metres), clamp(metres / (2.0 * TRACK_RANGE) + 0.5, 0.0, 1.0), track);
    // Lines on the asphalt of a way that wears them (the records' flag); a soil path is trodden.
    let marked = (finish & M_MARKED) != 0u;
    let walk = f32(walk_byte(0.0, false, code == 6u, marked)) / 255.0;
    let material = select(0u, (finish >> M_MATERIAL_SHIFT) & 15u, code != 0u);
    return vec4f(distance_code(d_paved), select(walk, fract(along / SLEEPER_M), track), across, f32(code | (material << 4u)) / 255.0);
}

// A texel of a stroke job's tile: the far block, the owner line where the paint reaches the texel (M_NONE for
// none), the owner's surface where its carriageway or shoulder holds the texel (else NONE), the distances, the frame
// of the owner, and the greatest fill and least cut.
struct StrokePoint {
    normal: u32,
    block: u32,
    painted: u32,
    paved: f32,
    d_paved: f32,
    core: f32,
    // Metres inside the slope band's outer edge, 0 outside every band.
    band: f32,
    across: f32,
    // Signed metres across the line for paint, or metres along the track for sleepers.
    paint: f32,
    half: f32,
    lower: f32,
    upper: f32,
}

fn stroke_point(job: StampJob, id: vec3u, reach: f32) -> StrokePoint {
    let tile = job.mode >> TILE_SHIFT;
    let side = textureDimensions(stroke_owner).x / 256u;
    let at = vec2i(id.xy) + 256 * vec2i(vec2u(tile % side, tile / side));
    var sp: StrokePoint;
    sp.block = stroke_tiles[tile / 4u][tile % 4u];
    let owner = textureLoad(stroke_owner, at, 0).x;
    let frame = textureLoad(stroke_frame, at, 0);
    let dist = textureLoad(stroke_dist, at, 0);
    let some = owner != M_NONE;
    sp.d_paved = dist.x;
    sp.core = min(dist.y, dist.x);
    sp.band = max(-dist.z, 0.0);
    sp.painted = select(M_NONE, owner & 0xffffu, some && dist.x < reach);
    sp.paved = select(NONE, frame.x, some && ((owner >> 16u) & 3u) < 2u);
    sp.normal = owner >> 18u;
    sp.across = select(M_FAR, frame.y, some);
    sp.paint = frame.z;
    sp.half = frame.w;
    sp.lower = textureLoad(stroke_lower, at, 0).x;
    sp.upper = textureLoad(stroke_upper, at, 0).x;
    return sp;
}

// The height of the strokes at a texel: the owner's surface on its carriageway and shoulder, else the ground between
// the greatest fill and the least cut, faded to the ground at the slope band's outer edge (band_fade of the rules).
fn stroke_height(sp: StrokePoint, ground: f32, s: Stamp) -> f32 {
    if (!known(ground)) {
        return ground;
    }
    if (known(sp.paved)) {
        return stamp_bounded(sp.paved, true, s);
    }
    let slope = min(sp.upper, max(ground, sp.lower));
    return stamp_bounded(ground + h_smooth(sp.band / mf(sp.block + H_RULES_AT + H_BAND_FADE)) * (slope - ground), false, s);
}

// The rise per metre of a value at the four texels about a vertex's corner.
fn rise_of(c: array<f32, 4>, metres: f32) -> vec2f {
    return vec2f(c[1] + c[3] - c[0] - c[2], c[2] + c[3] - c[0] - c[1]) * 0.5 / metres;
}

// The value at the corner, `past` metres from the middle of the four texels.
fn corner_value(c: array<f32, 4>, rise: vec2f, past: vec2f) -> f32 {
    return 0.25 * (c[0] + c[1] + c[2] + c[3]) + dot(rise, past);
}

// The height that a job's page holds at a texel, inside the page.
fn page_height(job: StampJob, t: vec2i) -> f32 {
    let p = clamp(t, job.first, job.first + vec2i(255));
    if ((job.mode & HEIGHTS) == 0u && job.base != SYNTHESIZED) {
        return slot_height(job.base, p);
    }
    let v = vec2u(p - job.first);
    let raw = out[job.out * 65536u + v.y * 256u + v.x];
    return select(bitcast<f32>(raw), NONE, raw == UNKNOWN32);
}

// The byte of mask-walk.wgsl at a mask texel. A track holds its sleepers there.
fn walk_code(texel: vec4f) -> u32 {
    return select(u32(round(texel.y * 255.0)), 0u, (u32(round(texel.w * 255.0)) & 15u) >= TRACK_CODE);
}

// The sign of the metres across on the side of a way where the ground stands higher, `reach` metres from its middle.
// A vertex lies `middle` metres across at `corner`.
fn higher_side(job: StampJob, corner: vec2i, rise: vec2f, middle: f32, reach: f32, metres: f32) -> f32 {
    let unit = normalize(rise) / metres;
    let left = page_height(job, corner + vec2i(round(unit * (reach - middle))));
    let right = page_height(job, corner - vec2i(round(unit * (reach + middle))));
    return select(-1.0, 1.0, left >= right);
}

// A snap from inside the road can leave the vertex over the shoulder but still interpolate
// a steep bank into its height. Across the dominant axis of the edge normal, keep the inner
// row of the bilinear footprint if both samples are on the road and the bank rises over 1:1.
fn bank_snap(job: StampJob, corner: vec2i, moved: vec2i, g: vec2f, metres: f32) -> vec2i {
    let shift = 22u - job.level;
    let half = 1 << (shift - 1u);
    let lo = corner + ((moved - vec2i(half)) >> vec2u(shift));
    if (any(lo < job.first) || any(lo >= job.first + vec2i(255))) {
        return moved;
    }
    let axis = select(vec2i(0, 1), vec2i(1, 0), abs(g.x) >= abs(g.y));
    let outward = axis * vec2i(sign(g));
    let inner = lo - min(outward, vec2i(0));
    var steep = false;
    for (var i = 0; i < 2; i++) {
        let a = inner + i * axis.yx;
        let b = a + outward;
        if (textureLoad(mask_in, in_layer(job.mask, a), job.mask >> 6u, 0).x >= 0.5) {
            return moved;
        }
        let h = page_height(job, a);
        let outside = textureLoad(mask_in, in_layer(job.mask, b), job.mask >> 6u, 0).x > 0.5;
        if (outside && known(h) && page_height(job, b) - h > metres) {
            steep = true;
        }
    }
    if (steep) {
        let centre = ((inner - corner) << vec2u(shift)) + vec2i(half);
        return select(moved, centre, axis != vec2i(0));
    }
    return moved;
}

// The move of a mesh vertex of a mask's page onto the outer edge of a carriageway's shoulder, or of its
// sidewalk where it has one, in whole units: from the distance to the edge at the four texels about its corner, a quarter
// texel inside or farther beside a steep bank. The ground is flat across a sidewalk or a
// shoulder, so its outer edge is the ground's only crease there. None where a texel holds no road. A vertex on the
// lower or the left edge of the page reads the four texels beside it inside the page, so that no page
// reads another. A vertex on an edge of its node moves only along it: every border between two
// levels lies on an edge of the coarser node, so each node draws exactly its own area.
@compute @workgroup_size(8, 8)
fn snap(@builtin(global_invocation_id) id: vec3u) {
    let job = stamp_jobs[id.z];
    if ((job.mode & MASK) == 0u) {
        return;
    }
    let v = vec2i(id.xy);
    let corner = job.first + 4 * v;
    let low = max(corner - vec2i(1), job.first);
    var d: array<f32, 4>;
    var across: array<f32, 4>;
    var road = true;
    var walk = 0.0;
    var shoulder = 0.0;
    for (var i = 0; i < 4; i++) {
        let texel = textureLoad(mask_in, in_layer(job.mask, low + vec2i(i % 2, i / 2)), job.mask >> 6u, 0);
        let surface = u32(round(texel.w * 255.0)) & 15u;
        road = road && surface != 0u;
        d[i] = code_distance(texel.x);
        across[i] = (texel.z - 0.5) * 2.0 * select(MASK_RANGE, TRACK_RANGE, surface >= TRACK_CODE);
        let wide = walk_code(texel);
        walk = max(walk, walk_metres(wide));
        shoulder = max(shoulder, select(0.0, shoulder_of(surface), holds_shoulder(wide)));
    }
    let shift = 22u - job.level;
    let unit = unit_metres(corner.y << shift);
    let metres = unit * f32(1 << shift);
    // The gradient of the distance per metre, and the distance at the corner.
    let past = vec2f(corner - low - vec2i(1)) * metres;
    var g = rise_of(d, metres);
    var to_edge = corner_value(d, g, past);
    let outer = select(shoulder, walk, walk > 0.0);
    // A cell's fixed diagonal can join a vertex inside a way to one past its edge, and a way narrower than that diagonal
    // cannot hold a vertex on each edge. On the higher edge such a triangle would rise over the face, so a vertex that the
    // distance sends elsewhere, or that lies on the distance's ridge on the way's middle, goes there if it can. Only the
    // metres across go on through that ridge, but their 0.1 m steps miss an edge that the distance finds to 1.5 cm, so
    // only such a vertex takes them. Under a lower edge the triangle stays hidden. `walk` is the width on the vertex's
    // side, so a way whose far side differs keeps the distance.
    let rise = rise_of(across, metres);
    let near = dot(g, g);
    if (road && to_edge < outer && dot(rise, rise) >= 0.25 && dot(rise, rise) <= 4.0) {
        let middle = corner_value(across, rise, past);
        let half = abs(across[0]) - d[0];
        let side = higher_side(job, corner, rise, middle, half + outer + UPHILL_TEXELS * metres, metres);
        let toward = side * middle;
        if ((toward < 0.0 || near < 0.25 || near > 4.0) && toward - half - outer >= -SNAP_TEXELS * metres) {
            let far = corner + vec2i(round(normalize(rise) * (side * (half - 0.5 * metres) - middle) / metres));
            let far_texel = textureLoad(mask_in, in_layer(job.mask, clamp(far, job.first, job.first + vec2i(255))), job.mask >> 6u, 0);
            if (walk_metres(walk_code(far_texel)) == walk) {
                g = side * rise;
                to_edge = toward - half;
            }
        }
    }
    let at = to_edge - outer;
    let g2 = dot(g, g);
    let reach_m = select(SNAP_TEXELS, SNAP_OUT_TEXELS, at > 0.0) * metres;
    var moved = vec2i(0);
    // Off the ridges of the distance, where it turns from one edge to another.
    if (road && g2 >= 0.25 && g2 <= 4.0 && abs(at) <= reach_m) {
        // A distance grows by a metre per metre, so the step takes only the direction of the quantized
        // gradient: a step scaled by the gradient's length overshoots or falls short, and the triangles
        // fold on the edge.
        let shift_m = -(at + 0.25 * metres) * g / sqrt(g2);
        moved = vec2i(round(shift_m * min(1.0, reach_m / length(shift_m)) / unit));
        if (job.level < 18u && at < 0.0) {
            moved = bank_snap(job, corner, moved, g, metres);
        }
        moved = select(moved, vec2i(0), v == vec2i(0));
    }
    textureStore(snaps, v, job.mask, vec4u((bitcast<u32>(moved.x) & 0xffffu) | (bitcast<u32>(moved.y) << 16u)));
}
