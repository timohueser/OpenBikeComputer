// #include water-cut.wgsl
// The water: the meshes of water-mesh.ts, hidden where the terrain stands above them. Each drawn node
// draws the mesh of the node whose page it draws and keeps the part over its own square. A lake lies
// at its level, a river area at the level of its channel or on the mesh (water_ground). A river or a stream is a
// ribbon on it at its width, at least RIBBON_PIXELS wide, and fades with its share of that width. The
// shading is water-look.wgsl's. The water mirrors the land from the last frame's picture (mirror_at), and a
// lake shows its shore by the depth of the water over its bed (water_shore). The sea's body is the deep
// colour of the regions about the eye. The haze is that of the ground, from the look in group 2; a ribbon
// blends in linear light. A ribbon passes under a way on the ground: it stops at the way's mask, which a bridge
// and a tunnel past its ends leave out. Where a ground plan mesh draws whole, its water
// faces are the water, and a ribbon draws only for a stream narrower on screen than THIN_PIXELS.
// #include drawn-mesh.wgsl
// #include stamp-core.wgsl
// #include ../ground/look.wgsl
// #include water-look.wgsl
// #include ../plan/cells.wgsl
// #include ../resolve/history.wgsl

// As Frame and Node of terrain.wgsl, which share their buffers.
struct Frame {
    view_proj: mat4x4f,
    sun: vec4f,
    eye: f32,
    curvature: f32,
    debug: u32,
    // Metres of a pixel per metre of distance.
    pixel: f32,
}

struct Node {
    origin: vec2i,
    level: u32,
    unused: u32,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(2) var<storage, read> nodes: array<Node>;
// Per instance, the index of its node in `nodes` and the level of the node that the mesh belongs to.
@group(0) @binding(4) var<storage, read> water_nodes: array<vec2u>;

// The last frame that drew, for the mirror image of the land.
struct Mirror {
    // Its view projection, without its jitter.
    last_view_proj: mat4x4f,
    // The eye minus its eye, in metres.
    moved: vec3f,
    // 1 when its picture shows this view.
    valid: f32,
    // The near plane in metres.
    near: f32,
}
@group(0) @binding(5) var<uniform> mirror: Mirror;
// The picture of resolve.wgsl, compressed and encoded, and the nearest depth about each of its pixels.
@group(0) @binding(6) var last_picture: texture_2d<f32>;
@group(0) @binding(7) var last_depth: texture_2d<f32>;
// Linear.
@group(0) @binding(8) var mirror_sampler: sampler;

struct WaterIn {
    @location(0) at: vec2i,
    @location(1) level: f32,
    // A ribbon's direction across its line, with the length of a mitre, in world axes; 0 for a lake.
    @location(2) across: vec2f,
    // A ribbon's half-width in metres, negative on its right side; 0 for a lake.
    @location(3) half: f32,
}

// The draw of the sea, and the draw of the ribbons.
override SEA_DRAW: bool = false;
override RIBBON_DRAW: bool = false;
// The sea lies at this share of the lift of water over the terrain: under a lake at sea level. A river
// area or a ribbon in the sea lies on its bed, under it, on the levels that cut the sea.
const SEA_LIFT: f32 = 0.5;
const RIBBON_PIXELS: f32 = 1.5;
// Over a ground plan mesh, a ribbon draws for a stream narrower on screen than this, whole at a pixel less.
const THIN_PIXELS: f32 = 2.0 * RIBBON_PIXELS;
// A ribbon stops this far past a way's edge or its sidewalk: past a guard rail's posts. So a stream that crosses a way
// ends at each side of it.
const GIVE_WAY_M: f32 = 0.8;
// A ribbon runs to the edge of a way this narrow, a trail or a cycle way: a stop short of it would leave a block of water.
const FOOT_HALF_M: f32 = 1.6;
// The level of a vertex that lies on the drawn surface, as DRAPED of water-mesh.ts.
const DRAPED: f32 = -1e30;

// Water near a road and near the eye lies on the drawn mesh, which its snap moves. plain_height reads a
// ninth of the vertices, so the rest of the water lies on it.
const SNAPPED_M: f32 = 8.0;
const SNAPPED_RANGE_M: f32 = 200.0;
// The shore moves visibly between the two heights, so the last metres of the range blend them.
const SNAPPED_BLEND_M: f32 = 20.0;

fn water_ground(s: vec2f) -> f32 {
    let share = 1.0 - smoothstep(SNAPPED_RANGE_M - SNAPPED_BLEND_M, SNAPPED_RANGE_M, length(to_render(s)));
    if (share > 0.0) {
        let m = mask_at(s, u32(ceil(lod(s))), true);
        if (m.level != 0u && m.kind.x != 0u && m.edge < SNAPPED_M) {
            let drawn = drawn_height(s);
            let plain = plain_height(s);
            return select(drawn, mix(plain, drawn, share), known(drawn) && known(plain));
        }
    }
    return plain_height(s);
}

@vertex
fn water_vertex(v: WaterIn, @builtin(instance_index) instance: u32) -> WaterOut {
    let drawn = water_nodes[instance];
    let node = nodes[drawn.x];
    let metres = unit_metres(v.at.y);
    var u = vec2f(v.at - surface.anchor);
    // The lift of the texel at the point's own LOD, which runs on across a node's edge: one of the mesh's level would
    // step there, and the far side's water, a level coarser and higher, shows the bed through a line. Never less than
    // the mesh's own, where the node draws a coarser page's mesh.
    let lift = max(water_lift(metres * exp2(22.0 - lod(lod_space(u)))), water_lift(metres * f32(1 << (22u - drawn.y))));
    var out: WaterOut;
    out.share = 1.0;
    out.pixels = 1e6;
    if (v.half != 0.0) {
        let centre = vec3f(to_render(lod_space(u)), v.level - frame.eye);
        let pixel = frame.pixel * length(centre);
        let half = max(abs(v.half), 0.5 * RIBBON_PIXELS * pixel);
        u += v.across * half / metres;
        out.side = sign(v.half);
        out.share = abs(v.half) / half;
        out.pixels = half / pixel;
    }
    var z = v.level;
    if (v.half != 0.0 || v.level <= DRAPED) {
        z = water_ground(lod_space(u));
    }
    if (v.half != 0.0) {
        // At the middle of the ribbon, along the flow: across it, turned a right angle, in LOD space axes (y north).
        let n = drawn_normal(lod_space(vec2f(v.at - surface.anchor)));
        let flow = normalize(vec2f(v.across.y, v.across.x) + 1e-9);
        out.fall = abs(dot(n.xy, flow)) / n.z;
        // A waterway's line runs downstream, and its left side has the positive half-width.
        out.flow = river_flow(flow * sign(v.half) * out.fall);
    }
    // A vertex of unknown height stands on the ground under the eye, as the terrain's does, and its
    // triangle draws nothing; nor does any water in the crack and surface views, which show the terrain alone.
    let low = vec2f(node.origin);
    let high = low + f32(1 << (30u - node.level));
    mark_cut(&out, vec4f(u - low, high - u), known(z) && frame.debug != 3u && frame.debug != 4u);
    z = select(frame.eye - surface.above, z, known(z)) + lift * select(1.0, SEA_LIFT, SEA_DRAW);
    out.lod = lod_space(u);
    out.u = u;
    var p = vec3f(to_render(out.lod), z - frame.eye);
    p.z -= frame.curvature * dot(p.xy, p.xy);
    out.clip = frame.view_proj * vec4f(p, 1.0);
    out.relative = p;
    out.altitude = z;
    out.lift = lift * select(1.0, SEA_LIFT, SEA_DRAW);
    if (BED_DRAW) {
        // The page that the node draws, found at the middle of its square.
        let middle = texel_of(lod_space(0.5 * (low + high)), drawn.y).whole;
        let e = entry(drawn.y, middle) & 0xffffu;
        out.bed_page = vec2u(e, drawn.y);
        out.bed_scale = scales[max(e, 1u) - 1u];
        out.bed_origin = middle & vec2i(~255);
    }
    return out;
}

@fragment
fn water_fragment(in: WaterFragment) -> @location(0) vec4f {
    drop_cut(in);
    return vec4f(atmosphere(water_colour(in), in.relative, in.altitude), 1.0);
}

@fragment
fn ribbon_fragment(in: WaterFragment) -> @location(0) vec4f {
    // The ribbon's width on screen, across it: `side` runs from -1 to 1 over it.
    let across = 2.0 / max(fwidth(in.side), 1e-6);
    drop_cut(in);
    let edge = clamp((1.0 - abs(in.side)) * in.pixels + 0.5, 0.0, 1.0);
    let m = mask_at(in.lod, u32(ceil(lod(in.lod))), true);
    var open = 1.0;
    if (m.level != 0u && m.kind.x != 0u) {
        open = clamp((m.edge - m.walk - select(GIVE_WAY_M, 0.0, m.half < FOOT_HALF_M)) / (frame.pixel * length(in.relative)) + 0.5, 0.0, 1.0);
    }
    // Over a ground plan mesh, a stream narrower on screen than THIN_PIXELS keeps its ribbon on top: at a
    // grazing view its own bank hides its face. The ribbon fades in as the stream narrows.
    let thin = 1.0 - smoothstep(THIN_PIXELS - 1.0, THIN_PIXELS, across);
    let drawn = select(1.0, thin, plan_near(vec2i(floor(in.u))));
    return vec4f(atmosphere(water_colour(in), in.relative, in.altitude), in.share * edge * open * drawn);
}

// A point about this frame's eye in the clip space of the last frame, as resolve.wgsl carries it.
fn last_clip(p: vec3f) -> vec4f {
    let xy = p.xy + mirror.moved.xy;
    let z = p.z + mirror.moved.z + frame.curvature * (dot(p.xy, p.xy) - dot(xy, xy));
    return mirror.last_view_proj * vec4f(xy, z, 1.0);
}

// The share of the picture at its edge that the mirror image repeats past the edge. Over as much of a ray's way past
// the edge, the image's outline goes from the picture's to the horizon's.
const RIM: f32 = 0.08;
// Radians above the terrain's horizon over which the land's image past the picture's edge thins out: the trees on
// the horizon, and its spread between its bearings.
const OUTLINE: f32 = 0.04;

fn picture_uv(clip: vec4f) -> vec2f {
    let n = clip.xy / max(clip.w, 1e-9);
    return vec2f(0.5 + 0.5 * n.x, 0.5 - 0.5 * n.y);
}

// The mirror image of the land along the ray from p toward r, and in `a` how far it covers the sky. The ray's
// direction gives the place in the last picture of what lies far along it. The depth there, one texel with no
// filter so that the sky and the land never mix at an outline, moves the place once to the ray's own point at that
// depth. Where that depth is nearer than the water, as in the last rows under a far shore, the place stays the
// water's own. The sky gives no image. A place past the picture's edge folds back into its rim, so the image has no
// seam and no streak there. A ray that leaves the picture reads the depth of the edge, and the land has an image
// where the ray passes under the terrain's horizon in `held`, the ground page at the water: the horizon gives the
// outline that the picture lacks.
fn mirror_at(p: vec3f, r: vec3f, held: Held) -> vec4f {
    let start = last_clip(p);
    let toward = mirror.last_view_proj * vec4f(r, 0.0);
    if (mirror.valid < 0.5 || toward.w <= 1e-4) {
        return vec4f(0.0);
    }
    let far = picture_uv(toward);
    let size = vec2f(textureDimensions(last_depth));
    let stored = textureLoad(last_depth, vec2i(clamp(far * size, vec2f(0.0), size - 1.0)), 0).r;
    if (stored <= 0.0) {
        return vec4f(0.0);
    }
    let along = max((mirror.near * DEPTH_SCALE / stored - start.w) / toward.w, 0.0);
    // No farther than a picture past the edge: a float loses the fold of a place far out.
    let place = clamp(picture_uv(start + toward * along), vec2f(-1.0), vec2f(2.0));
    let out = max(max(-place, place - 1.0), vec2f(0.0));
    let folded = clamp(place, vec2f(0.0), vec2f(1.0)) + (RIM - abs(out % (2.0 * RIM) - RIM)) * sign(0.5 - place);
    let e = textureSampleLevel(last_picture, mirror_sampler, folded, 0.0).rgb;
    let past = max(max(-far.x, far.x - 1.0), max(-far.y, far.y - 1.0));
    var cover = 1.0;
    if (past > 0.0) {
        var under = -1.0;
        if (held.page >= 0) {
            under = horizon_held(held, fract(atan2(r.x, r.y) / 6.2831853)) - asin(clamp(r.z, -1.0, 1.0));
        }
        cover = mix(1.0, smoothstep(-OUTLINE, 0.0, under), smoothstep(0.0, RIM, past));
    }
    return vec4f(expand(from_history(e)), cover);
}

// Metres from a lake's shore at a point, by the depth of the water over its bed, which is the same on every level:
// the water's altitude, less its lift, less the bed between the four texels about the point. One read takes them
// from the page that the vertex stage found. In the last half texel at the page's edge the bed is the edge texel's
// height: the next page is not read. NO_SHORE where the point shows no shore, no page holds the bed or a texel is
// unknown.
fn water_shore(in: WaterFragment) -> f32 {
    if (!BED_DRAW || in.bed_page.x == 0u || shore_near(in.relative, in.lod, frame.pixel) <= 0.0) {
        return NO_SHORE;
    }
    let page = in.bed_page.x - 1u;
    let t = texel_of(in.lod, in.bed_page.y);
    let local = t.whole - in.bed_origin;
    let held = clamp(local, vec2i(0), vec2i(254));
    let part = select(select(t.part, vec2f(1.0), local > held), vec2f(0.0), local < held);
    let q = textureGather(0, heights, quad_sampler, quad_at(page, held), page >> 6u);
    if (any(q == vec4u(UNKNOWN16))) {
        return NO_SHORE;
    }
    let h = in.bed_scale.x + vec4f(q) * in.bed_scale.y;
    return bed_shore(max(in.altitude - in.lift - mix(mix(h.w, h.z, part.x), mix(h.x, h.y, part.x), part.y), 0.0));
}

fn water_colour(in: WaterFragment) -> vec3f {
    let at = water_surface(in.relative, frame.pixel, frame.curvature, RIBBON_DRAW, in.flow, in.fall);
    let held = held_at(in.lod, u32(ceil(lod(in.lod))));
    let seen = mirror_at(in.relative, reflect(normalize(in.relative), at.up), held);
    return water_look(in.relative, in.lod, in.fall, SEA_DRAW, at, held, seen, water_shore(in), frame.pixel);
}
