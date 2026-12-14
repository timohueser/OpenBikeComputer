// The feature mask of near pages, by the page that draws a texel, in group 3. Include it after
// drawn-height.wgsl with `// #include features.wgsl`.
// #include drawn-height.wgsl
// #include mask-walk.wgsl

// Metres from the eye that the mask pool holds the near pages to, and per page layer the mask layer + 1, 0 for none.
struct Masks {
    reach: f32,
    layer: array<u32>,
}
@group(3) @binding(0) var<storage, read> masks: Masks;
// Per texel: the distance to the edge of the painted road's carriageway (negative inside), ±MASK_M metres
// as 0..1 on the asinh scale of stamp.wgsl, filtered; the fraction of a track's sleepers from its start
// there, or else the byte of mask-walk.wgsl, unfiltered; the metres from the middle of that road (signed by side) within ±MASK_M, or ±TRACK_M for
// a track, filtered; then the road surface code
// (0 none) in the low 4 bits of a byte and the flags above them, unfiltered.
@group(3) @binding(1) var mask_texels: texture_2d_array<f32>;
// Per mesh vertex of a mask's page (64 × 64, every fourth texel corner), in the mask's layer: the
// vertex's move onto the nearest road edge in units, x and y as 16-bit signed halves. The stamp pass
// writes it.
@group(3) @binding(2) var snaps: texture_2d_array<u32>;
// Per mask texel: the paint of the records' paved labels in the mask's format (the distance
// to the paved outline, the walk byte, the metres across the host, the finish code with the material of the top in
// place of the flags), and how far their heights moved the ground from the plain terrain, 0 to MOVED_RANGE_M as
// 0..1, four texels of a row in one texel. The stamp pass writes them.
@group(3) @binding(3) var paint_texels: texture_2d_array<f32>;
@group(3) @binding(4) var moved_texels: texture_2d_array<f32>;

const CONFLICT: u32 = 2u;
// In water or in a building, a deck or a tunnel part; WET with it in water.
const TAKEN: u32 = 8u;
const WET: u32 = 4u;
// The coarsest level with masks, as NEAR of bins.ts.
const MASK_LEVEL: u32 = 16u;
// As MASK_RANGE and MASK_KNEE of stamp.wgsl.
const MASK_M: f32 = 12.75;
const MASK_KNEE: f32 = 0.5;
const MOVED_RANGE_M: f32 = 0.5;
// Plants and stones keep this far off a trodden way's middle, and a little less off its tread (trail_look of
// roads/looks.wgsl), which keeps within this reach.
const TREAD_CLEAR_M: f32 = 0.7;
const TREAD_GRACE_M: f32 = 0.25;
// As M_MARGIN of records.wgsl: a bin of the records lists the edges within this of its square, so the mask holds the
// distance to a way's core exactly only this near the core. Past it the distance depends on the bin and decides nothing.
const CORE_REACH_M: f32 = 3.0;
// As RAIL_CODE and SLEEPER_M of bins.ts: the tracks from this surface code on, and the spacing of their
// sleepers; the code of `paving` in SURFACES of bins.ts.
const RAIL_CODE: u32 = 9u;
const PAVING_CODE: u32 = 8u;
const SLEEPER_SPACING_M: f32 = 0.6;
// As TRACK_RANGE of stamp.wgsl: a track's paint lies this near its middle, so its rails take finer steps.
const TRACK_M: f32 = 3.2;
// As SURFACES of bins.ts: the half-widths of a standard and a narrow track, whose codes alternate from RAIL_CODE on.
const RAIL_HALF_M: f32 = 1.9;
const NARROW_HALF_M: f32 = 1.5;

// Metres from a code of the mask's shapes.
fn mask_metres(code: f32) -> f32 {
    return MASK_KNEE * sinh((2.0 * code - 1.0) * asinh(MASK_M / MASK_KNEE));
}

// The mask layer + 1 of the page that draws a texel, 0 for none.
fn mask_of(level: u32, t: vec2i) -> u32 {
    let page = entry(level, t) & 0xffffu;
    return select(0u, masks.layer[max(page, 1u) - 1u], page != 0u);
}

fn shape_at(page: u32, t: vec2i) -> vec4f {
    return textureLoad(mask_texels, in_layer(page, t), page >> 6u, 0);
}

// The byte of the surface code and the flags of a texel.
fn mask_byte(page: u32, t: vec2i) -> u32 {
    return u32(round(shape_at(page, t).w * 255.0));
}

fn mask_flags(page: u32, t: vec2i) -> u32 {
    return mask_byte(page, t) >> 4u;
}

struct Mask {
    // The metres to the painted road's edge, filtered as metres: the asinh codes bend between texels.
    edge: f32,
    // The surface code and the flags. A paint mask holds the material of the way's top in place of the flags, so
    // its `kind.y` holds no flags: no reader takes flags from a paint mask.
    kind: vec2u,
    // The level of the page that holds it; 0 where no page within reach has a mask.
    level: u32,
    // The direction in LOD space away from the nearest road edge, from the filtered distance; zero
    // where the four texels do not tell it.
    away: vec2f,
    // The half-width of the nearest road, filtered from each texel's: the filtered distances miss it
    // by up to half a texel on the road's middle, where the distance to the edge turns.
    half: f32,
    // A track's sleepers from its start, in its fraction.
    sleepers: f32,
    // The metres from the middle of the nearest road, signed by side, filtered.
    across: f32,
    // The unit direction in LOD space across the nearest road, from the rise of `across`, which has no
    // ridge on the road's middle as the distance to its edge has; `away` where it does not tell it.
    axis: vec2f,
    // The width of the sidewalk of the nearest texel's road on its side: the paint reaches this far past the
    // edge.
    walk: f32,
    // Whether the nearest texel's way is trodden: only its tread is bare, and plants grow over its margin.
    trodden: bool,
    // Whether the nearest texel's road wears lines.
    marked: bool,
    // The mask layer of the page that holds the nearest texel.
    page: u32,
}

// Metres across a texel of a level in texel row `row`, as unit_metres of stamp-core.wgsl.
fn texel_metres(level: u32, row: i32) -> f32 {
    let shift = 22u - level;
    return 2.0 * 3.14159265 * 6371000.0 / 1073741824.0 / cosh(3.14159265 * (1.0 - f32(row << shift) / 536870912.0)) * f32(1 << shift);
}

// The metres from the middle of a texel's road. The paint texture holds a road's on the asinh scale of the
// distance, so a centre line keeps the steps of an edge.
fn across_metres(texel: vec4f, paint: bool) -> f32 {
    let track = (u32(round(texel.w * 255.0)) & 15u) >= RAIL_CODE;
    return select((texel.z - 0.5) * 2.0 * select(MASK_M, TRACK_M, track), mask_metres(texel.z), paint && !track);
}

// The half-width of the road that a texel's distances belong to; a track's from its code, as `across`
// stops at ±TRACK_M.
fn half_width(texel: vec4f, paint: bool) -> f32 {
    let code = u32(round(texel.w * 255.0)) & 15u;
    let track = select(RAIL_HALF_M, NARROW_HALF_M, ((code - RAIL_CODE) & 1u) == 1u);
    return select(abs(across_metres(texel, paint)) - mask_metres(texel.x), track, code >= RAIL_CODE);
}

// The mask at a point, from the finest page at or above `top` that has a mask: the shapes and the
// faces filtered between the four texels around the point at that level, so that an edge is
// smooth below a texel; the kinds of the nearest texel.
// With `roads`, none where the nearest texel holds no road within MASK_M and is not taken: one texel read decides.
fn mask_at(s: vec2f, top: u32, roads: bool) -> Mask {
    for (var level = top; level >= MASK_LEVEL; level--) {
        let t = texel_of(s, level);
        let whole = t.whole + vec2i(round(t.part));
        let slot = mask_of(level, whole);
        if (slot != 0u) {
            let byte = mask_byte(slot - 1u, whole);
            if (roads && (byte & 15u) == 0u && ((byte >> 4u) & TAKEN) == 0u) {
                break;
            }
            return mask_in(mask_texels, s, level, slot - 1u, false);
        }
    }
    return Mask(0.0, vec2u(0u), 0u, vec2f(0.0), 0.0, 0.0, 0.0, vec2f(0.0), 0.0, false, false, 0u);
}

// Both sides of a page boundary interpolate the same quad. Clamp only taps whose neighbour has no mask.
fn mask_quad(texels: texture_2d_array<f32>, level: u32, page: u32, whole: vec2i, a: vec2i) -> array<vec4f, 4> {
    if (in_one_page(a)) {
        return array(texel_in(texels, page, a), texel_in(texels, page, a + vec2i(1, 0)),
            texel_in(texels, page, a + vec2i(0, 1)), texel_in(texels, page, a + vec2i(1)));
    }
    let first = whole & vec2i(-256);
    var quad: array<vec4f, 4>;
    for (var i = 0; i < 4; i++) {
        let at = a + vec2i(i % 2, i / 2);
        let local = clamp(at, first, first + vec2i(255));
        let slot = mask_of(level, at);
        quad[i] = texel_in(texels, select(page, slot - 1u, slot != 0u), select(local, at, slot != 0u));
    }
    return quad;
}

// A narrow tread can fall between samples on opposite sides. Its signed distance stays linear
// across the middle. At joins keep the outline if the four samples disagree on the frame.
fn path_edge(m: vec4f, span: f32, across: f32, half: f32, outline: f32, normals: vec4u) -> f32 {
    let top = m[1] - m[0];
    let bottom = m[3] - m[2];
    let vertical = max(abs(m[2] - m[0]), abs(m[3] - m[1]));
    // A metre across per metre at most, with room for quantization, and similar slopes on opposite edges.
    let same_frame = max(vertical, max(abs(top), abs(bottom))) < 1.1 * span && abs(top - bottom) < 0.5 * span;
    // Between parallel paths the signed distances can look linear but run backwards.
    for (var i = 0; i < 4; i++) {
        let slope = select(top + bottom, m[2] - m[0] + m[3] - m[1], normals[i] > 2u);
        if (normals[i] == 0u || select(-slope, slope, (normals[i] & 1u) != 0u) <= span) {
            return outline;
        }
    }
    return select(outline, abs(across) - half, same_frame);
}

// The mask at a point of the page in layer `page` of `texels` (a texture in the mask's format, or with `paint`
// the paint texture's) at `level`.
fn mask_in(texels: texture_2d_array<f32>, s: vec2f, level: u32, page: u32, paint: bool) -> Mask {
    let t = texel_of(s, level);
    let offset = vec2i(round(t.part));
    let whole = t.whole + offset;
    let ab = mask_quad(texels, level, page, whole, t.whole);
    let nearest = ab[offset.x + 2 * offset.y];
    let byte = u32(round(nearest.w * 255.0));
    // The paving of a footway takes the texels past a sidewalk. The distances of the two
    // are to different edges, and a mix of them reads as a road: a texel of the other kind counts as the nearest.
    let paving = (byte & 15u) == PAVING_CODE;
    var same_kind = true;
    var e = array(mask_metres(ab[0].x), mask_metres(ab[1].x), mask_metres(ab[2].x), mask_metres(ab[3].x));
    for (var i = 0; i < 4; i++) {
        let code = u32(round(ab[i].w * 255.0)) & 15u;
        same_kind = same_kind && code == (byte & 15u);
        if ((code == PAVING_CODE) != paving) {
            e[i] = mask_metres(nearest.x);
        }
    }
    var edge = mix(mix(e[0], e[1], t.part.x), mix(e[2], e[3], t.part.x), t.part.y);
    // Texel rows run along -y of LOD space.
    let rise = vec2f(mix(e[1] - e[0], e[3] - e[2], t.part.y), -mix(e[2] - e[0], e[3] - e[1], t.part.x));
    let away = select(vec2f(0.0), normalize(rise), dot(rise, rise) > 0.0);
    let half = mix(mix(half_width(ab[0], paint), half_width(ab[1], paint), t.part.x), mix(half_width(ab[2], paint), half_width(ab[3], paint), t.part.x), t.part.y);
    // The sleepers of the nearest texel, carried on along the track: across the rise of the metres
    // from its middle, which grow to the track's left. A fraction cannot be filtered across its wrap.
    let m = vec4f(across_metres(ab[0], paint), across_metres(ab[1], paint), across_metres(ab[2], paint), across_metres(ab[3], paint));
    let across = mix(mix(m[0], m[1], t.part.x), mix(m[2], m[3], t.part.x), t.part.y);
    let middle = vec2f(mix(m[1] - m[0], m[3] - m[2], t.part.y), mix(m[2] - m[0], m[3] - m[1], t.part.x));
    let ahead = select(vec2f(0.0), normalize(vec2f(middle.y, -middle.x)), dot(middle, middle) > 0.0);
    let axis = select(away, normalize(vec2f(middle.x, -middle.y)), dot(middle, middle) > 0.0);
    let y = nearest.y;
    let span = texel_metres(level, whole.y);
    let sleepers = y + dot(t.part - vec2f(offset), ahead) * span / SLEEPER_SPACING_M;
    var past = select(u32(round(y * 255.0)), 0u, (byte & 15u) >= RAIL_CODE);
    if (paint && is_trodden(past)) {
        if (level == MASK_LEVEL && same_kind) {
            let normals = vec4u(round(vec4f(ab[0].y, ab[1].y, ab[2].y, ab[3].y) * 255.0)) & vec4u(MARKED_BIT - 1u);
            edge = path_edge(m, span, across, half, edge, normals);
        }
        past &= ~(MARKED_BIT - 1u);
    }
    return Mask(edge, vec2u(byte & 15u, byte >> 4u), level, away, half, sleepers, across, axis, walk_metres(past), is_trodden(past), is_marked(past), page);
}

fn texel_in(texels: texture_2d_array<f32>, page: u32, t: vec2i) -> vec4f {
    return textureLoad(texels, in_layer(page, t), page >> 6u, 0);
}

fn moved_texel(page: u32, t: vec2i) -> f32 {
    let at = in_layer(page, t);
    return textureLoad(moved_texels, vec2i(at.x >> 2u, at.y), page >> 6u, 0)[at.x & 3] * MOVED_RANGE_M;
}

// The metres that the records' heights moved the ground at a point, from the finest page at or above `top`
// that has a mask, filtered between the four texels about it in that page; 0 where no page has one.
fn moved_at(s: vec2f, top: u32) -> f32 {
    for (var level = top; level >= MASK_LEVEL; level--) {
        let t = texel_of(s, level);
        let whole = t.whole + vec2i(round(t.part));
        let slot = mask_of(level, whole);
        if (slot != 0u) {
            let first = (whole >> vec2u(8u)) << vec2u(8u);
            let a = clamp(t.whole, first, first + vec2i(255));
            let b = clamp(t.whole + vec2i(1), first, first + vec2i(255));
            let top_row = mix(moved_texel(slot - 1u, a), moved_texel(slot - 1u, vec2i(b.x, a.y)), t.part.x);
            return mix(top_row, mix(moved_texel(slot - 1u, vec2i(a.x, b.y)), moved_texel(slot - 1u, b), t.part.x), t.part.y);
        }
    }
    return 0.0;
}

// The metres from a point to the records' paved outline (negative inside), from the paint of the finest page at
// or above `top` that has a mask; MASK_M where none has one.
fn paved_edge(s: vec2f, top: u32) -> f32 {
    for (var level = top; level >= MASK_LEVEL; level--) {
        let t = texel_of(s, level);
        let slot = mask_of(level, t.whole + vec2i(round(t.part)));
        if (slot != 0u) {
            return mask_in(paint_texels, s, level, slot - 1u, true).edge;
        }
    }
    return MASK_M;
}

// Whether the mask keeps a thing off a point: in water or in a building, on a road, its sidewalk, a path or
// a track, or nearer to their outer edge than `clear` metres where that edge lies within CORE_REACH_M.
fn kept_off(s: vec2f, clear: f32) -> bool {
    return kept_at(s, clear, u32(ceil(lod(s))));
}

// As kept_off, from the mask of the finest page at or above level `top`.
fn kept_at(s: vec2f, clear: f32, top: u32) -> bool {
    let mask = mask_at(s, top, true);
    let edge = select(mask.edge - mask.walk, abs(mask.across) - TREAD_CLEAR_M + TREAD_GRACE_M, mask.trodden);
    return mask.level != 0u && ((mask.kind.y & TAKEN) != 0u || (mask.kind.x != 0u && mask.edge < CORE_REACH_M && edge < clear));
}

// Whether the mask keeps a crown off a point: as `kept_off` with its reach, and where what it takes on dry land (a
// building, a deck, a tunnel part) lies within the reach to any of four sides. A crown may hang over water.
fn crown_off(s: vec2f, reach: f32) -> bool {
    return kept_off(s, reach) || built_at(s + vec2f(reach, 0.0)) || built_at(s - vec2f(reach, 0.0))
        || built_at(s + vec2f(0.0, reach)) || built_at(s - vec2f(0.0, reach));
}

// Whether the texel of the finest mask that holds a point is taken on dry land: the texel that `mask_at` reads.
fn built_at(s: vec2f) -> bool {
    for (var level = u32(ceil(lod(s))); level >= MASK_LEVEL; level--) {
        let t = texel_of(s, level);
        let whole = t.whole + vec2i(round(t.part));
        let slot = mask_of(level, whole);
        if (slot != 0u) {
            return (mask_flags(slot - 1u, whole) & (TAKEN | WET)) == TAKEN;
        }
    }
    return false;
}
