diagnostic(off, derivative_uniformity);
// The ground plan's mesh of a cell (pieces.ts), drawn before the terrain, and the fragment stage that its
// details share (details.wgsl, without PIECE): its triangles at the corners' heights from corners.wgsl, and its step slots, two triangles each
// on the slot's four corners; and the meshes of its storeys over the ground, their slots all plain concrete. A terrain vertex of the strip is the terrain's own
// vertex at its level-18 grid point, made by the same code, so the strip meets the terrain without a crack.
// #include ../ground/look.wgsl
// #include ../terrain/drawn-mesh.wgsl
// #include ../roads/looks.wgsl
// #include piece-in.wgsl
// #include ../terrain/water-look.wgsl
// #include ../terrain/portal-box.wgsl
// #include cells.wgsl

// As Frame of terrain.wgsl, which shares its buffer.
struct Frame {
    view_proj: mat4x4f,
    sun: vec4f,
    eye: f32,
    curvature: f32,
    debug: u32,
    pixel: f32,
}

@group(0) @binding(0) var<uniform> frame: Frame;
// The debug view `owned` of DEBUG_VIEWS (view.ts).
const OWNED_VIEW: u32 = 11u;

// The fields of a corner's words, as corners.wgsl and look-codes.wgsl pack them.
const ACROSS_STEP_M: f32 = 0.0078163;
const ALONG_STEP: f32 = 0.015625;
const MAT_BITS: u32 = 127u;
const CODE_SHIFT: u32 = 7u;
const FLAGS_SHIFT: u32 = 11u;
const FLAGS_BITS: u32 = 31u;
const PRIO_SHIFT: u32 = 16u;
const HALF_SHIFT: u32 = 19u;
const HALF_BITS: u32 = 511u;
const FINE_SHIFT: u32 = 28u;
// A piece's water face, and a step slot whose upper side is water: the
// water's look (water-look.wgsl).
const MAT_GROUND: u32 = 1u;
const MAT_WATER: u32 = 50u;
// In a piece's wall's word, the code bit (1 << CODE_SHIFT) that its look does not read: its road stands on its higher
// side (plan/piece.wgsl).
const WALL_FILL: u32 = 128u;
// In a piece's concrete word, the next code bit, which its look does not read: the dark inside of a culvert's mouth
// (plan/piece.wgsl), this colour.
const CULVERT_DARK: u32 = 256u;
// The fine offset's top bit distinguishes a deck from the ground in the slab shader.
const STOREY_TOP: u32 = 2147483648u;
const CULVERT_INSIDE: vec3f = vec3f(0.018, 0.02, 0.018);

// A piece of the ground plan's mesh, lit by its own normal; without it, a track or step detail (plan/details.wgsl).
override PIECE: bool = false;
// A stop arm's junction faces of the ground plan's mesh (plan/pieces.ts): their pixels find the mouth (corridor_in).
override MOUTH: bool = false;
// A piece that reaches past the level-18 plateau of the LOD fades out by a dither across the band where the
// terrain morphs to level 17, and the terrain's far look shows through: the frames resolve the two. A piece's
// triangles near a box draw with it too, and drop their pixels in a box (`corridor_dropped`).
override CUT: bool = false;
// A piece's edge looks (lines, fray, grass) lie within this of its frame's edge. Its edge opens by how much farther
// the paved area goes on past the frame's edge, from the first to the second.
const EDGE_LOOK_M: f32 = 0.6;
const OPEN_FROM_M: f32 = 0.15;
const OPEN_TO_M: f32 = 0.35;
// Moves the dither of a detail's fade off the paint's.
const DETAIL_DITHER: vec2f = vec2f(61.0, 7.0);

fn across_of(place: u32) -> f32 {
    return f32(bitcast<i32>(place << 20u) >> 20u) * ACROSS_STEP_M;
}

fn half_of(word: u32) -> f32 {
    return f32((word >> HALF_SHIFT) & HALF_BITS) * HALF_STEP_M;
}

// The ground at a pixel of a detail, which reads no mask. A piece's ground is the terrain's: the
// pages' normal and the texels of how far the heights moved the ground, which the stamp made from the same
// heights, so it shades as the terrain beside it does. A slope's daylight line runs through the mesh's
// triangles, whose vertices would draw it as a sawtooth. Its nearest way is its corners': a ground corner
// holds the metres past that way's edge and its half-width (plan/corners.wgsl), a paved face's pixel its own
// way's. The mask's texels give no half-width far from a way's middle. A wall that stands as rock gives `rock` its face's
// normal and 1 in w (wall_rock); other ground gives 0.
fn corridor_ground(in: PieceOut, su: vec2f, d: mat2x3f, rock: vec4f) -> PieceGround {
    if (PIECE) {
        var n = vec4f(rock.xyz, 0.0);
        if (rock.w == 0.0) {
            // A step's bank: its level normal, as long as its share of the light (slot_vertex of plan/piece.wgsl).
            n = drawn_relief(su);
            let share = length(in.normal);
            if (abs(in.normal.z) < 0.01 && share > 0.0) {
                n = vec4f(normalize(mix(n.xyz, in.normal / share, min(share, 1.0))), n.w);
            }
        }
        return piece_ground(in, su, d, n, rock.w);
    }
    return PieceGround(u32(ceil(lod(su))), band_road(select(0.0, 1.0, in.road.y < PATH_HALF_M)), drawn_relief(su));
}

// What ground_colour takes of a pixel's ground besides its place: the level, the band and the normal.
struct PieceGround {
    level: u32,
    band: Road,
    drawn: vec4f,
}

// A piece's ground at a pixel, lit and looked by the normal `n` in LOD-space axes and its turn per texel in w
// (ground_colour); `wall` 1 for a wall that stands as rock (wall_rock), which ground_colour draws all rock.
fn piece_ground(in: PieceOut, su: vec2f, d: mat2x3f, n: vec4f, wall: f32) -> PieceGround {
    let level = lod(su);
    let ground = (in.word & MAT_BITS) == MAT_GROUND;
    let edge = select(abs(in.road.x) - in.road.y, in.road.x, ground);
    let reach = model_reach(level, length(in.relative.xy));
    let g = reach * ground_terms(moved_at(su, u32(ceil(level))), edge, in.road.y);
    // The ground's `along` holds the metres past the nearest asphalt road's edge (nearest_way of plan/corners.wgsl); a
    // bank's lies past VERGE_FAR_M (slot_vertex). An asphalt face that gives way to ground inside its edge (a narrow road)
    // fades the same verge in over its last 0.3 m, so the ground beyond goes on with no line. Only a road's face
    // (WALL_SIDE) does: an asphalt path or track keeps no verge (asphalt_road of plan/corners.wgsl).
    let mat = in.word & MAT_BITS;
    let asphalt = (in.word & WALL_SIDE) != 0u && (mat == LOOK_ASPHALT || mat == LOOK_MAIN || mat == LOOK_MOTORWAY);
    let far = select(edge, in.along, ground);
    var v = vec4f(0.0);
    if ((ground || asphalt) && wall == 0.0 && far < VERGE_FAR_M) {
        let flat = smoothstep(0.4, 0.7, n.z) * select(smoothstep(-0.3, 0.0, far), 1.0, ground);
        if (flat > 0.0) {
            let pw = max(length(d[0]), length(d[1])) * look.screen.z;
            v = verge(far, look.place.xy + in.relative.xy, cell_at(su, u32(ceil(level))).b, pw);
            v.a *= flat;
        }
    }
    return PieceGround(u32(ceil(level)), Road(v.rgb, reach * v.a, 0.0, max(g.x, wall), g.y, g.z), n);
}

// The verge beside an asphalt road: a narrow dusting of fine gravel and dirt that fades from its edge into the ground,
// light, soft and uneven, so the road lies in the ground rather than on it. It reads only the metres past the nearest
// asphalt road's edge or its junction's paved outline (nearest_way of plan/corners.wgsl), so it runs on through
// junctions and round their corner fills, with no line or corner of a face. A track, a path and a gravel, dirt or grass
// way have none. Its reach wanders along the way between half and 1.35 times VERGE_M, its fade frays by up to
// VERGE_FRAY_M, and gravel lies nearer the edge, dirt farther out.
const VERGE_M: f32 = 0.35;
const VERGE_FRAY_M: f32 = 0.1;
// Past this no verge reaches: VERGE_M at its widest and its fray.
const VERGE_FAR_M: f32 = 1.35 * VERGE_M + VERGE_FRAY_M;
// The verge's cover at the edge: a light dusting, never a surface of its own.
const VERGE_COVER: f32 = 0.4;
fn verge(edge: f32, p: vec2f, region: u32, pw: f32) -> vec4f {
    let reach = VERGE_M * (0.5 + 0.85 * noise(p / 1.38));
    var frayed = max(edge, 0.0) + 0.12 * (noise(p / 0.27) - 0.5);
    let fine = seen(0.12, pw);
    if (fine > 0.0) {
        frayed += 0.08 * fine * (noise(p / 0.12 + 7.0) - 0.5);
    }
    let fade = 1.0 - smoothstep(0.0, reach, frayed);
    if (fade <= 0.0) {
        return vec4f(0.0);
    }
    let peb = pebbles(p, 0.035, pw);
    let gravel = surface_colour(region, CODE_GRAVEL) * (1.0 + 0.4 * peb.x) * mix(0.75, 1.0, peb.y);
    let dirt = surface_colour(region, CODE_DIRT) * (0.9 + 0.2 * noise(p / 0.18 + 3.0));
    let colour = mix(dirt, gravel, smoothstep(0.35, 0.65, noise(p / 0.48 + 5.0) + 0.3 - 0.6 * frayed / VERGE_M));
    return vec4f(colour, VERGE_COVER * fade * (0.55 + 0.45 * noise(p / 0.15 + 9.0)));
}

// The face beside a piece's wall at a point of the wall, on the side `out` (a unit vector of LOD space from the wall
// into it): x its rise per metre from one to three texels from the wall, of the finest level up to `top` that knows both
// points, and y the metres that the heights moved it WALL_MOVED_M out, from the masks of `level`. A nearer texel would
// hold the wall's own step; over two texels the read passes the round at the face's foot (`round_m`, 0.5 m).
fn side_read(s: vec2f, out: vec2f, top: u32, level: u32) -> vec2f {
    for (var k = top; k >= COARSEST; k--) {
        let t = f32(1 << (22u - k)) * surface.unit;
        let a = bilinear_rise(k, texel_of(s + t * out, k)).x;
        let b = bilinear_rise(k, texel_of(s + 3.0 * t * out, k)).x;
        if (known(a) && known(b)) {
            return vec2f((b - a) / (2.0 * t), moved_at(s + WALL_MOVED_M * out, level));
        }
    }
    return vec2f(0.0);
}

// A wall reads how far the heights moved its face this far out, in metres so that levels 17 and 18 read the same ground.
const WALL_MOVED_M: f32 = 1.0;

// A wall reads its face at knots this far apart along the world axis nearer to the wall, and between two knots its rock
// share and its light run linearly: they change along a wall over metres, never at each bump of the ground or at each
// edge of a cut face, and the knots stay where they are as the eye moves. (Three reads a knot gave the same walls and
// cost 0.12 to 0.18 ms more on the portal flights.)
const WALL_KNOT_M: f32 = 8.0;

// What a wall needs of its face that rock_share does not read from the wall's own ground: the wall's ground `g`, the z
// of its coarse normal, the reach of the one road model there and the half-width of its word.
struct WallGround {
    g: Ground,
    coarse_z: f32,
    reach: f32,
    half: f32,
}

// The face beside a piece's wall at `s` (`world` its world metres), on the side `out`, `along` the wall's direction: x
// the rock share that rock_share gives it and y its rise per metre, from the knots about it on the world axis nearer to
// the wall (y, x, or both cross-faded within about 6° of 45°, so the share does not seam where the wall turns).
fn wall_side(s: vec2f, world: vec2f, out: vec2f, along: vec2f, top: u32, level: u32, w: WallGround) -> vec2f {
    let north = smoothstep(-0.1, 0.1, (abs(along.y) - abs(along.x)) / (abs(along.x) + abs(along.y) + 1e-6));
    var face = vec2f(0.0);
    if (north < 1.0) {
        face = knot_face(s, world.x, along.x, out, along, top, level, w);
    }
    if (north > 0.0) {
        face = mix(face, knot_face(s, world.y, along.y, out, along, top, level, w), north);
    }
    return face;
}

// wall_side between the two knots about `u` (the world axis's metres at s), `du` the axis's share of `along`: the rock
// share of each knot from its own read, blended linearly, so the share changes over metres whatever thresholds lie in
// rock_share; and the rise, blended alike.
fn knot_face(s: vec2f, u: f32, du: f32, out: vec2f, along: vec2f, top: u32, level: u32, w: WallGround) -> vec2f {
    let u0 = floor(u / WALL_KNOT_M) * WALL_KNOT_M;
    let step = along / select(du, 1e-3, abs(du) < 1e-3);
    let a = side_read(s + (u0 - u) * step, out, top, level);
    let b = side_read(s + (u0 + WALL_KNOT_M - u) * step, out, top, level);
    let f = (u - u0) / WALL_KNOT_M;
    return vec2f(mix(knot_rock(a, out, w), knot_rock(b, out, w), f), mix(a.x, b.x, f));
}

// The rock share of a knot's read (side_read) as rock_share.
fn knot_rock(read: vec2f, out: vec2f, w: WallGround) -> f32 {
    let z = render_normal(normalize(vec3f(-read.x * out, 1.0))).z;
    return rock_share(w.g, z, w.coarse_z, w.reach * ground_terms(read.y, 0.0, w.half).y);
}

// A piece's wall continues the face beside it away from its road: below a wall that holds its road up, above a wall
// that its road cuts. It stands as rock where rock_share draws that face partly as rock, so a vertical face beside rock
// holds no soil and no wall is half of masonry. The share is taken at each knot from that knot's own read (the moved
// ground WALL_MOVED_M out) and blended between the knots, so it changes along a wall only over metres. A rock wall is
// lit by that face's normal. Under trees and between the legs of a hairpin a wall stays masonry. Only on steep land:
// elsewhere the wall reads one texel of the coarse relief.
struct WallRock {
    share: f32,
    face: vec3f,
}

fn wall_rock(in: PieceOut, su: vec2f) -> WallRock {
    var out = WallRock(0.0, vec3f(0.0, 0.0, 1.0));
    let lambda = lod(su);
    let level = u32(ceil(lambda));
    let coarse_z = coarse_z_at(level, su);
    if (coarse_steep_of(coarse_z) <= 0.0) {
        return out;
    }
    let top = min(surface.finest, 18u);
    let lower = normalize(in.normal.xy + vec2f(1e-9, 0.0));
    let side = select(-lower, lower, (in.word & WALL_FILL) != 0u);
    let world = look.place.xy + in.relative.xy;
    let w = WallGround(ground_at(level, su, world, 1e9), coarse_z, model_reach(lambda, length(in.relative.xy)), in.road.y);
    let face = wall_side(su, world, side, vec2f(-lower.y, lower.x), top, level, w);
    out.face = normalize(vec3f(-face.y * side, 1.0));
    out.share = smoothstep(0.1, 0.4, face.x);
    return out;
}

@fragment
fn piece_fragment(raw: PieceOut) -> @location(0) vec4f {
    if (PIECE && CUT && corridor_dropped(raw)) {
        discard;
    }
    var in = raw;
    if (PIECE) {
        in = corridor_in(raw);
    }
    // Whole two level-17 cells past where the terrain sinks (level 18's morph start), as far as its sunk
    // corners' triangles reach and the terrain takes no snap (PLAN_TRIANGLE_UNITS of cells.wgsl); gone
    // where level 18 ends. In metres, so the same at the finest level 17.
    if (PIECE && CUT) {
        let sink = surface.range * exp2(-18.0 - surface.morph);
        let d = length(vec3f(lod_space(in.u), surface.above));
        if (dither(in.clip.xy + DETAIL_DITHER) >= 1.0 - smoothstep(sink + 256.0 * surface.unit, surface.range * exp2(-18.0), d)) {
            discard;
        }
    }
    let mat = in.word & MAT_BITS;
    if (!PIECE && mat >= LOOK_TREAD && mat <= LOOK_LOG && dither(in.clip.xy + DETAIL_DITHER) < detail_fade(length(in.relative.xy))) {
        discard;
    }
    let su = lod_space(in.u);
    let d = mat2x3f(dpdx(in.relative), dpdy(in.relative));
    // The owned view: a piece in green.
    if (PIECE && frame.debug == OWNED_VIEW) {
        return vec4f(0.0, 0.5, 0.0, 1.0);
    }
    // The crack view: a piece in grey, as the terrain.
    if (PIECE && frame.debug == 3u) {
        return vec4f(vec3f(0.25 + 0.5 * (max(dot(render_normal(select(normalize(in.normal), drawn_normal(su), (in.word & MAT_BITS) == MAT_GROUND)), frame.sun.xyz), 0.0) * frame.sun.w + 0.3) / 1.3), 1.0);
    }
    if (PIECE && (in.word & (MAT_BITS | CULVERT_DARK)) == (MAT_CAP | CULVERT_DARK)) {
        return vec4f(atmosphere(CULVERT_INSIDE, in.relative, in.altitude), 1.0);
    }
    // The ground once, after the look's branches: a call site inlines the whole ground look, and a stage that holds it
    // more than once is too large for Intel's compiler (tools/check_height_shaders.mjs).
    let shown = piece_look(in, su, d);
    var colour = shown.colour;
    if (shown.share > 0.0) {
        let g = corridor_ground(in, su, d, shown.rock);
        colour = mix(colour, ground_colour(su, in.relative, d, in.altitude, g.level, in.clip.xy, g.band, g.drawn), shown.share);
    }
    return vec4f(colour, 1.0);
}

// A piece's pixel before its ground: its own colour, the ground's share over it, and the rock of a wall that stands as
// rock for that ground (corridor_ground).
struct PieceLook {
    colour: vec3f,
    share: f32,
    rock: vec4f,
}

fn piece_look(in: PieceOut, su: vec2f, d: mat2x3f) -> PieceLook {
    let mat = in.word & MAT_BITS;
    // Require all corners, allowing for interpolation roundoff. One covered corner cannot open a long tail.
    let joined = PIECE && in.covered > 0.99999;
    // At a staggered end the shoulder or the strip under the rail is inside the adjoining road.
    let band = joined && (mat == MAT_GROUND || mat == MAT_DECK || mat == MAT_TIMBER || mat == MAT_STEEL || abs(in.road.x) > in.road.y);
    if (mat == MAT_GROUND && !band) {
        return PieceLook(vec3f(0.0), 1.0, vec4f(0.0));
    }
    // The fall of a piece's water is the slope of its surface, which is level across its line: a step's
    // slot stands upright, so it foams.
    if (PIECE && mat == MAT_WATER) {
        let wn = normalize(in.normal);
        let fall = length(wn.xy) / max(wn.z, 1e-3);
        return PieceLook(atmosphere(water_look(in.relative, su, fall, false, water_surface(in.relative, frame.pixel, frame.curvature), held_at(su, u32(ceil(lod(su)))), vec4f(0.0), NO_SHORE, frame.pixel), in.relative, in.altitude), 0.0, vec4f(0.0));
    }
    // A piece's wall in a cliff is a rock cut (wall_rock).
    var rock = WallRock(0.0, vec3f(0.0, 0.0, 1.0));
    if (PIECE && mat == MAT_WALL) {
        rock = wall_rock(in, su);
        if (rock.share >= 1.0) {
            return PieceLook(vec3f(0.0), 1.0, vec4f(rock.face, 1.0));
        }
    }
    var n = normalize(cross(d[0], d[1]));
    n *= -sign(dot(n, in.relative));
    if (PIECE) {
        n = render_normal(normalize(in.normal));
    }
    let p = look.place.xy + in.relative.xy;
    let pw = max(length(d[0]), length(d[1])) * look.screen.z;
    let cw = max(length(vec2f(dpdx(in.road.x), dpdy(in.road.x))), 1e-4);
    let aw = max(length(vec2f(dpdx(in.along), dpdy(in.along))), 1e-4);
    // A piece's carriageway keeps its pixels within the half-width (PIECE_INSIDE of plan/corners.wgsl). A pixel past
    // it lies where the face goes on past its frame's edge, as in a junction's mouth: that edge opens there.
    let past = PIECE && ((in.word >> PRIO_SHIFT) & 1u) == 1u && abs(in.road.x) > in.road.y;
    let across = select(in.road.x, clamp(in.road.x, -in.road.y, in.road.y), past);
    // A face edge between two paved faces, as a way's toward a junction's mouth, lies inside the paved area: a piece
    // draws its edge only where the frame's edge is the paved outline's, which the far look draws too (the paint).
    var open = 0.0;
    let inside = in.road.y - abs(in.road.x);
    // The paint mask only describes ground roads. A crossing underneath cannot open a deck edge.
    if (mat == LOOK_TRAIL) {
        open = select(0.0, in.along, PIECE && (in.word & STOREY_TOP) == 0u);
    } else if (PIECE && (in.word & STOREY_TOP) == 0u && inside < EDGE_LOOK_M) {
        open = smoothstep(OPEN_FROM_M, OPEN_TO_M, -paved_edge(su, u32(ceil(lod(su)))) - inside);
    }
    let way = WayPixel(p, across, in.road.y, in.along, pw, cw, aw, select(open, 1.0, joined));
    let code = (in.word >> CODE_SHIFT) & 15u;
    let flags = ((in.word >> FLAGS_SHIFT) & FLAGS_BITS) | select(0u, CF_NO_LEFT_LINE | CF_NO_RIGHT_LINE, past);
    let region = region_at(su);
    var l: WayLook;
    if (band) {
        l.albedo = asphalt(CODE_MAIN, region, p, pw);
    } else {
        l = way_look(mat, code, region, su, way, flags, n.z, in.altitude, PIECE);
    }
    if (PIECE && l.ground >= 1.0) {
        return PieceLook(vec3f(0.0), 1.0, vec4f(0.0));
    }
    if (l.ground >= 1.0) {
        discard;
    }
    if (l.ground > 0.0) {
        return PieceLook(margin_lit(l, n, su, in.relative, in.altitude), l.ground, vec4f(0.0));
    }
    if (mat == LOOK_LOG) {
        return PieceLook(log_lit(l, n, su, in.relative, in.altitude), 0.0, vec4f(0.0));
    }
    return PieceLook(way_lit(l, n, su, in.relative, in.altitude), rock.share, vec4f(rock.face, 1.0));
}

// As Piece of corners.wgsl.
struct Piece {
    origin: vec2i,
    corners: u32,
    slots: u32,
    out: u32,
    faces: u32,
    block: u32,
    first: u32,
    culverts: u32,
    offsets: u32,
    tris: u32,
    top: u32,
    // A storey mesh's first triangle of its railings and posts, and of its piers (mesh/shell.rs's PARTS).
    railings: u32,
    piers: u32,
    // The first triangle of storey 0's guard rails and of its delineators.
    rails: u32,
    delineators: u32,
    // The first word of the detail rings and their items (plan/details.wgsl).
    rings: u32,
    items: u32,
}

@group(0) @binding(1) var<storage, read> piece: array<u32>;
@group(0) @binding(2) var<uniform> params: Piece;
// The terrain's portal boxes, relative to the anchor. The first word gives the count.
@group(0) @binding(4) var<storage, read> boxes: array<vec4f>;

// As NO_LABEL of corners.wgsl: the plain terrain.
const NO_LABEL: u32 = 33554431u;
// As `cracks` in DEBUG_VIEWS of view.ts.
const CRACKS_VIEW: u32 = 3u;
// A step beside a paved face this high is a stone wall.
const WALL_STEP_M: f32 = 0.5;
// A bank this high or lower shades as the ground beside it, this high or higher as a face of its own.
const BANK_LOW_M: f32 = 0.05;
const BANK_HIGH_M: f32 = 0.5;

struct PieceVertex {
    u: vec2f,
    s: vec2f,
    h: f32,
}

fn corner_label(k: u32) -> u32 {
    return (piece[2u * k] >> 19u) | (((piece[2u * k + 1u] >> 19u) & 0xfffu) << 13u);
}

// Only a labelled corner can open into another carriageway. On an unlabelled corner this is the terrain bit.
fn covered(k: u32) -> f32 {
    return select(0.0, 1.0, (piece[2u * k + 1u] >> 31u) != 0u && corner_label(k) != NO_LABEL);
}

// A corner's place and height: a terrain vertex as the terrain's vertex_main makes it, any other at its stored height.
fn corner_at(k: u32) -> PieceVertex {
    let w0 = piece[2u * k];
    let w1 = piece[2u * k + 1u];
    let q = vec2u(w0 & 0x7ffffu, w1 & 0x7ffffu);
    if ((w1 >> 31u) == 1u && corner_label(k) == NO_LABEL) {
        let u = params.origin - surface.anchor + vec2i(q / 16u);
        // At the finest level 17 the mesh lies over level-17 nodes: the vertex is the terrain's level-17 vertex at
        // the even point that it slides to, by the same code, so that it lands where the terrain's does (the strip
        // at morph 1). The mesh's range lies within level 18's, so at the finest level 18 its nodes are level 18.
        // Its `u` is the point where it draws, which the snap and the morph move off its grid point: the box test reads it.
        if (surface.finest < 18u) {
            let even = u - ((surface.anchor + u) & vec2i(64));
            let v = grid_vertex_by(even, 17u, !plan_near(even), true);
            return PieceVertex(units_of(v.s), v.s, v.h);
        }
        let v = grid_vertex_by(u, 18u, !plan_near(u), true);
        return PieceVertex(units_of(v.s), v.s, v.h);
    }
    let u = vec2f(params.origin - surface.anchor) + vec2f(q) / 16.0;
    return PieceVertex(u, lod_space(u), bitcast<f32>(piece[params.out + 4u * k]));
}

// As vertex_main of terrain.wgsl, so that a terrain vertex lands bit for bit where the terrain's does: render space about the eye.
fn corner_point(v: PieceVertex) -> vec3f {
    var p = vec3f(to_render(v.s), select(-surface.above, v.h - frame.eye, known(v.h)));
    p.z -= frame.curvature * dot(p.xy, p.xy);
    return p;
}

fn octahedral(e: vec2f) -> vec3f {
    var n = vec3f(e, 1.0 - abs(e.x) - abs(e.y));
    if (n.z < 0.0) {
        n = vec3f((1.0 - abs(n.yx)) * select(vec2f(-1.0), vec2f(1.0), n.xy >= vec2f(0.0)), n.z);
    }
    return normalize(n);
}

// A corner's look word marks a wall class's road surface (LOOK_WALL_SIDE of plan/corners.wgsl) in the bit of the
// fine offset, which pieces do not read.
const WALL_SIDE: u32 = 1u << FINE_SHIFT;

// Whether corner k lies on the road surface of a wall class.
fn on_road(k: u32) -> bool {
    return (piece[params.out + 4u * k + 1u] & WALL_SIDE) != 0u;
}

// The next bit: on a bridge's ground stretch, whose wall is concrete (LOOK_BRIDGE_SIDE of plan/corners.wgsl). A
// storey's corner holds its deck's build and planks in the bits from DECK_SHIFT, as corners.wgsl's.
const BRIDGE_SIDE: u32 = 2u << FINE_SHIFT;
const DECK_SHIFT: u32 = 29u;

fn on_bridge(k: u32) -> bool {
    return (piece[params.out + 4u * k + 1u] & BRIDGE_SIDE) != 0u;
}

fn corner_material(k: u32) -> u32 {
    return piece[params.out + 4u * k + 1u] & MAT_BITS;
}

fn hard_surface(mat: u32) -> bool {
    return mat >= LOOK_ASPHALT && mat <= LOOK_PAVERS;
}

// A corner's metres across and half-width, and its metres along, from its look and place words.
struct CornerPlace {
    road: vec2f,
    along: f32,
}

fn place_at(k: u32) -> CornerPlace {
    let o = params.out + 4u * k;
    return CornerPlace(vec2f(across_of(piece[o + 2u]), half_of(piece[o + 1u])), f32(piece[o + 2u] >> 12u) * ALONG_STEP);
}

// A corner's place in a ground corner's terms (corridor_ground): a paved corner lies on its way.
fn ground_place(k: u32) -> CornerPlace {
    let p = place_at(k);
    if (corner_material(k) == MAT_GROUND) {
        return p;
    }
    return CornerPlace(vec2f(abs(p.road.x) - p.road.y, p.road.y), p.along);
}

fn piece_out(v: PieceVertex, word: u32, place: CornerPlace, normal: vec3f) -> PieceOut {
    var out: PieceOut;
    let p = corner_point(v);
    out.clip = frame.view_proj * vec4f(p, 1.0);
    // The debug views show the terrain alone; the crack and owned views show the meshes too.
    if (frame.debug != 0u && frame.debug != CRACKS_VIEW && frame.debug != OWNED_VIEW) {
        out.clip = vec4f(0.0, 0.0, 2.0, 1.0);
    }
    out.u = v.u;
    out.relative = p;
    out.altitude = v.h;
    out.word = word;
    out.road = place.road;
    out.along = place.along;
    out.normal = normal;
    return out;
}

@vertex
fn piece_vertex(@builtin(vertex_index) k: u32, @builtin(instance_index) tail: u32) -> PieceOut {
    let o = params.out + 4u * k;
    var out = piece_out(corner_at(k), piece[o + 1u], place_at(k), octahedral(unpack2x16snorm(piece[o + 3u])));
    out.covered = covered(k);
    corridor_tail(&out, tail);
    if (MOUTH) {
        // The corner's label, as corners.wgsl reads it.
        let label = corner_label(k);
        corridor_label(&out, select(label, 0xffffffffu, label == NO_LABEL));
    }
    return out;
}

// Six vertices per step slot a_p, a_q, b_q, b_p: a lies right of p → q from above, b left. The slot faces its
// lower side. Its two triangles take only its four corners, so every edge it shares with a face or a
// neighbour slot is that edge exactly and no pixel falls between them at any heights. Where the step turns,
// the diagonal joins the lower corners at p and q: the fold then hangs below both faces, hidden.
@vertex
fn slot_vertex(@builtin(vertex_index) index: u32, @builtin(instance_index) tail: u32) -> PieceOut {
    let w = params.slots + 4u * (index / 6u);
    var c = array(corner_at(piece[w]), corner_at(piece[w + 1u]), corner_at(piece[w + 2u]), corner_at(piece[w + 3u]));
    let dp = c[0].h - c[3].h;
    let dq = c[1].h - c[2].h;
    let turns = dp * dq < 0.0;
    // The diagonal a_p, b_q, or a_q, b_p where a stands higher at p and lower at q.
    var order = array(0u, 1u, 2u, 0u, 2u, 3u);
    if (turns && dp > 0.0) {
        order = array(0u, 1u, 3u, 1u, 2u, 3u);
    }
    let at = order[index % 6u];
    let v = c[at];
    var place = ground_place(piece[w + at]);
    let end = select(dq, dp, at == 0u || at == 3u);
    // The rise of a over b: of the slot, or where it turns, of the triangle's visible lobe: the first
    // triangle holds the lobe where a stands higher, the second the one where b does.
    let rise = select(dp + dq, select(min(dp, dq), max(dp, dq), index % 6u < 3u), turns);
    let step = abs(end);
    // Toward b, the left of p → q, where a stands higher.
    let along = c[1].s - c[0].s;
    let left = normalize(vec2f(-along.y, along.x) + vec2f(1e-9, 0.0));
    // An end face (the mesh's last slots, on a deck end line) is plain concrete at any height. A step whose upper
    // side is water falls as water (its look foams on the upright slot). A step beside a wall class's road surface
    // that stands as high as a wall is a wall, of concrete beside a bridge's ground stretch. At a sidewalk
    // or between two hard surfaces the exposed edge has a kerb finish. Else it is a bank of the ground.
    let upper = select(vec2u(piece[w + 2u], piece[w + 3u]), vec2u(piece[w], piece[w + 1u]), rise > 0.0);
    let wall = (on_road(piece[w]) || on_road(piece[w + 3u])) && max(abs(dp), abs(dq)) >= WALL_STEP_M;
    var mat = select(MAT_GROUND, select(MAT_WALL, MAT_ABUTMENT, on_bridge(piece[w]) || on_bridge(piece[w + 3u])), wall);
    let ma = corner_material(piece[w]);
    let mb = corner_material(piece[w + 3u]);
    if (!wall && (ma == MAT_SIDEWALK || mb == MAT_SIDEWALK || (hard_surface(ma) && hard_surface(mb)))) {
        mat = MAT_KERB;
    }
    if (corner_material(upper.x) == MAT_WATER || corner_material(upper.y) == MAT_WATER) {
        mat = MAT_WATER;
    }
    mat = select(mat, MAT_ABUTMENT, index / 6u >= params.faces);
    // A bank's level normal is as long as its share of the light: a step of millimetres shades as the ground
    // beside it, a real one as a face of its own (corridor_ground).
    let share = select(smoothstep(BANK_LOW_M, BANK_HIGH_M, step), 1.0, mat != MAT_GROUND);
    let normal = vec3f(select(-left, left, rise > 0.0) * share, 0.0);
    // A wall whose road stands on its higher side holds the road up, and the face that it continues lies below it; else
    // that face lies above it (wall_rock).
    let fill = select(on_road(piece[w + 3u]), on_road(piece[w]), rise > 0.0);
    let word = mat | (480u << HALF_SHIFT) | select(0u, WALL_FILL, mat == MAT_WALL && fill);
    // A wall's `across` is its height above its foot at its end of the slot.
    if (mat == MAT_WALL || mat == MAT_ABUTMENT) {
        let foot = select(min(c[1].h, c[2].h), min(c[0].h, c[3].h), at == 0u || at == 3u);
        place = CornerPlace(vec2f(v.h - foot, half_of(word)), length(v.s - c[0].s));
    }
    // A bank's upright face takes no verge, however low: its `along` lies past the verge's reach (piece_ground).
    if (mat == MAT_GROUND) {
        place.along = 2.0 * VERGE_FAR_M;
    }
    var out = piece_out(v, word, place, normal);
    corridor_tail(&out, tail);
    return out;
}

// A culvert's mouth (the mesh's mouths, 4 words each: its corner on the water and its corner in the zone, the zone
// outline's direction and the water's half-width): the end of a concrete pipe as wide as the water, which stands
// MOUTH_FRONT_M out of the way's bank, its shell MOUTH_SHELL_M thick and its inside dark at the bank. Its frame: x
// along the outline, y into the zone, z up from the water. The pipe's middle lies under the water, so the water runs
// into it, and it runs along the water. A mouth lower than MOUTH_LOW_M draws no model. The pipe is as wide as the
// water (`faces::CulvertMouth`): at a crossing and a ford at most `culvert_width_m`, at a mapped culvert and a
// tunnel's start at most twice `HALF_MAX_M`.
const MOUTH_SIDES: u32 = 12u;
const MOUTH_QUADS: u32 = 4u * MOUTH_SIDES;
const MOUTH_FRONT_M: f32 = 0.25;
const MOUTH_SHELL_M: f32 = 0.1;
const MOUTH_LOW_M: f32 = 0.15;

struct MouthFrame {
    // The opening's half-width along x, its half-height and its middle's z.
    rx: f32,
    rz: f32,
    zc: f32,
    // The water's direction in the frame (x, y): the pipe runs along it.
    d: vec2f,
}

// A point of an ellipse about the opening's middle, `grow` metres out of the opening's rim, at angle t, at y.
fn mouth_rim(f: MouthFrame, t: f32, grow: f32, y: f32) -> vec3f {
    return vec3f((f.rx + grow) * cos(t), y, f.zc + (f.rz + grow) * sin(t));
}

// The point of the pipe at y behind the rim's point p of its front, along the water.
fn mouth_back(f: MouthFrame, p: vec3f, y: f32) -> vec3f {
    return vec3f(p.x + (y - p.y) / f.d.y * f.d.x, y, p.z);
}

// The rim's point at the pipe's dark end, just in front of the zone.
fn mouth_end(f: MouthFrame, p: vec3f) -> vec3f {
    return mouth_back(f, p, -0.02);
}

@vertex
fn culvert_vertex(@builtin(vertex_index) index: u32) -> PieceOut {
    let w = params.culverts + 4u * (index / (6u * MOUTH_QUADS));
    let cw = corner_at(piece[w]);
    let cz = corner_at(piece[w + 1u]);
    let e2 = unpack2x16snorm(piece[w + 2u]);
    let half = bitcast<f32>(piece[w + 3u]);
    // The frame in render space's metres (y north): x along the outline, y into the zone.
    let ex = normalize(vec2f(e2.x, -e2.y) + vec2f(1e-9, 0.0));
    let water = normalize(cz.s - cw.s + vec2f(1e-9, 0.0));
    var ey = vec2f(-ex.y, ex.x);
    ey *= select(-1.0, 1.0, dot(ey, water) >= 0.0);
    var f: MouthFrame;
    f.d = vec2f(dot(water, ex), max(dot(water, ey), 0.5));
    // The pipe as wide as the water across its line, so as wide as the water's cut through the outline along it; as
    // high as the bank leaves room for the shell.
    let rise = cz.h - cw.h;
    let r = max(1.03 * half, 0.3);
    f.rx = r / f.d.y;
    f.zc = -0.2 * r;
    f.rz = clamp(rise - MOUTH_SHELL_M - f.zc, 0.15, r);
    // The quad and its corner, MOUTH_SIDES of each part about the opening: the pipe's front ring, its outside into
    // the bank, its inside, and its dark end (a triangle each, one corner twice).
    let q = (index / 6u) % MOUTH_QUADS;
    let corner = array(0u, 1u, 2u, 0u, 2u, 3u)[index % 6u];
    let t0 = 6.2831853 * f32(q % MOUTH_SIDES) / f32(MOUTH_SIDES);
    let t1 = 6.2831853 * f32(q % MOUTH_SIDES + 1u) / f32(MOUTH_SIDES);
    let tm = 0.5 * (t0 + t1);
    let y0 = -MOUTH_FRONT_M;
    let shell = MOUTH_SHELL_M;
    var p: array<vec3f, 4>;
    var n = vec3f(0.0, -1.0, 0.0);
    var word = MAT_CAP | (480u << HALF_SHIFT);
    switch (q / MOUTH_SIDES) {
        case 0u: {
            p = array(mouth_rim(f, t0, 0.0, y0), mouth_rim(f, t0, shell, y0), mouth_rim(f, t1, shell, y0), mouth_rim(f, t1, 0.0, y0));
        }
        case 1u: {
            let a = mouth_rim(f, t0, shell, y0);
            let b = mouth_rim(f, t1, shell, y0);
            p = array(a, mouth_back(f, a, 0.1), mouth_back(f, b, 0.1), b);
            n = normalize(vec3f(f.rz * cos(tm), 0.0, f.rx * sin(tm)));
        }
        case 2u: {
            let a = mouth_rim(f, t0, 0.0, y0);
            let b = mouth_rim(f, t1, 0.0, y0);
            p = array(a, mouth_end(f, a), mouth_end(f, b), b);
            n = normalize(vec3f(-f.rz * cos(tm), 0.0, -f.rx * sin(tm)));
        }
        default: {
            let mid = mouth_end(f, vec3f(0.0, y0, f.zc));
            p = array(mid, mouth_end(f, mouth_rim(f, t0, 0.0, y0)), mouth_end(f, mouth_rim(f, t1, 0.0, y0)), mid);
            word |= CULVERT_DARK;
        }
    }
    let l = select(p[corner], vec3f(0.0), rise < MOUTH_LOW_M);
    let s = 0.5 * (cw.s + cz.s) + l.x * ex + l.y * ey;
    let v = PieceVertex(surface.part + vec2f(s.x, -s.y) / surface.unit, s, cw.h + l.z);
    let place = CornerPlace(vec2f(l.z - f.zc, half_of(word)), l.x);
    return piece_out(v, word, place, vec3f(n.x * ex + n.y * ey, n.z));
}

// A storey mesh's triangle corner (three corners a triangle from `tris`): its top takes its corners' looks and
// normals, or planks; its shell (underside, edges, parapets, railings, posts, piers) is flat, of its deck's build
// (DECK_SHIFT of plan/corners.wgsl, its first corner's): the slab and its edge feature of concrete, dark timber or
// steel, a railing of wood on timber and else of steel, the piers concrete.
@vertex
fn storey_vertex(@builtin(vertex_index) index: u32) -> PieceOut {
    let i = index / 3u;
    let t = params.tris + 3u * i;
    let k = piece[t + index % 3u];
    let v = corner_at(k);
    let a = corner_at(piece[t]);
    let b = corner_at(piece[t + 1u]);
    let c = corner_at(piece[t + 2u]);
    let deck = piece[params.out + 4u * piece[t] + 1u] >> DECK_SHIFT;
    let build = select(select(MAT_DECK, MAT_STEEL, (deck & 3u) == 2u), MAT_TIMBER, (deck & 3u) == 1u);
    var out: PieceOut;
    if (i < params.top) {
        let o = params.out + 4u * k;
        var word = (piece[o + 1u] & ~(7u << DECK_SHIFT)) | STOREY_TOP;
        if ((deck & 4u) != 0u) {
            word = (word & ~MAT_BITS) | MAT_PLANKS;
        } else if ((word & MAT_BITS) == MAT_GROUND) {
            // The unpaved band under a railing is the deck's exposed edge.
            word = (word & ~MAT_BITS) | build;
        }
        out = piece_out(v, word, place_at(k), octahedral(unpack2x16snorm(piece[o + 3u])));
        out.covered = covered(k);
    } else {
        // Counter-clockwise from outside in lod space (east, north, up): the normal points out.
        let n = normalize(cross(vec3f(b.s - a.s, b.h - a.h), vec3f(c.s - a.s, c.h - a.h)) + vec3f(0.0, 0.0, 1e-9));
        var mat = select(build, select(MAT_STEEL, MAT_WOOD, build == MAT_TIMBER), i >= params.railings);
        mat = select(mat, MAT_PIER, i >= params.piers);
        mat = select(mat, MAT_RAIL, i >= params.rails);
        // A delineator's band: a triangle whose corners' offsets lie between 0.74 and 0.9 m (DELI_UP_M of mesh/edges.rs).
        let up = bitcast<f32>(piece[params.offsets + piece[t]]) + bitcast<f32>(piece[params.offsets + piece[t + 1u]]) + bitcast<f32>(piece[params.offsets + piece[t + 2u]]);
        mat = select(mat, select(MAT_DELI, MAT_DELI_BAND, up > 3.0 * 0.74 && up < 3.0 * 0.9), i >= params.delineators);
        let word = mat | (480u << HALF_SHIFT);
        // Height relative to the deck. A pier's upright faces interpolate from 0 at the buried
        // foot to 1 under the slab, independent of the deck's thickness and the ground label.
        var height = bitcast<f32>(piece[params.offsets + k]);
        if (mat == MAT_PIER) {
            let mid = 0.5 * (min(a.h, min(b.h, c.h)) + max(a.h, max(b.h, c.h)));
            height = select(0.0, 1.0, v.h > mid);
        }
        out = piece_out(v, word, CornerPlace(vec2f(height, half_of(word)), v.s.x + v.s.y), n);
    }
    // Guard rails and delineators stand on the ground and share its tunnel cuts. The deck above keeps its surface.
    corridor_tail(&out, u32(i >= params.rails));
    // A storey stands on no terrain vertex: a triangle with a corner of no height yet draws nothing.
    if (!known(a.h) || !known(b.h) || !known(c.h)) {
        out.clip = vec4f(0.0, 0.0, 2.0, 1.0);
    }
    return out;
}

// A storey mesh's corner height, NONE before the corners pass.
fn storey_height(k: u32) -> f32 {
    return bitcast<f32>(piece[params.out + 4u * k]);
}

// A storey mesh's triangle corner in the sun's frame, as a caster of the shadow map: at its stored height.
@vertex
fn storey_caster(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let t = params.tris + 3u * (index / 3u);
    let k = piece[t + index % 3u];
    let q = vec2u(piece[2u * k] & 0x7ffffu, piece[2u * k + 1u] & 0x7ffffu);
    let u = vec2f(params.origin - surface.anchor) + vec2f(q) / 16.0;
    let all = known(storey_height(piece[t])) && known(storey_height(piece[t + 1u])) && known(storey_height(piece[t + 2u]));
    return select(vec4f(0.0, 0.0, 2.0, 1.0), frame.view_proj * vec4f(corner_point(PieceVertex(u, lod_space(u), storey_height(k))), 1.0), all);
}

// Only a tail tests its drawn point against the portal boxes, at the height of the drawn corners.
fn in_box(u: vec2f, h: f32) -> bool {
    for (var i = 0u; i < u32(boxes[0].x); i++) {
        if (box_holds(boxes[1u + 4u * i], boxes[2u + 4u * i], boxes[3u + 4u * i], boxes[4u + 4u * i], u, h)) {
            return true;
        }
    }
    return false;
}
