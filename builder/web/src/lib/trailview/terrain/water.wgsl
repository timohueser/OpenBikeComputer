// #include water-cut.wgsl
// The water: the meshes of water-mesh.ts, hidden where the terrain stands above them. Each drawn node
// draws the mesh of the node whose page it draws and keeps the part over its own square. A lake lies
// at its level, a river area on the mesh (water_ground). A river or a stream is a
// ribbon on it at its width, at least RIBBON_PIXELS wide, and fades with its share of that width. The
// shading is the prototype's: a still body, dark from above and a mirror of the sky toward the
// horizon, with a sun glint; white where a ribbon runs down a steep bed. The sea's body is the deep
// colour of the regions about the eye. The haze is that of the ground, from the look in group 2; a ribbon
// blends in linear light. A ribbon passes under a way on the ground: it stops at the way's mask, which a bridge
// and a tunnel past its ends leave out. Where a ground plan mesh draws whole, its water
// faces are the water, and a ribbon draws only for a stream narrower on screen than THIN_PIXELS.
// #include drawn-mesh.wgsl
// #include stamp-core.wgsl
// #include ../ground/look.wgsl
// #include water-look.wgsl
// #include ../plan/cells.wgsl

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

// PROTOTYPE (#4054): the last frame's picture and its depths, for the mirror image of the land.
struct Mirror {
    // The last frame's view projection, without its jitter.
    last_view_proj: mat4x4f,
    // xyz: the eye minus the last frame's eye, in metres. w: metres of drop per square metre of distance.
    moved: vec4f,
    // x: 1 when the last picture shows this view. y: the distance along the view of a stored depth of 1.
    params: vec4f,
}
@group(0) @binding(5) var<uniform> mirror: Mirror;
// The accumulated colour of resolve.wgsl, compressed and encoded, and the nearest depth about each pixel.
@group(0) @binding(6) var last_picture: texture_2d<f32>;
@group(0) @binding(7) var last_depth: texture_2d<f32>;
@group(0) @binding(8) var mirror_sampler: sampler;

struct WaterIn {
    @location(0) at: vec2i,
    @location(1) level: f32,
    // A ribbon's direction across its line, with the length of a mitre, in world axes; 0 for a lake.
    @location(2) across: vec2f,
    // A ribbon's half-width in metres, negative on its right side; 0 for a lake.
    @location(3) half: f32,
}

// The draw of the sea.
override SEA_DRAW: bool = false;
// A lake or the sea: the terrain under it is its bed (stamp-core.wgsl).
override BED_DRAW: bool = false;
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
    // The page that the node draws, found at the middle of its square.
    let middle = texel_of(lod_space(low + 0.5 * (high - low)), drawn.y).whole;
    let e = entry(drawn.y, middle) & 0xffffu;
    out.bed_page = vec2u(e, drawn.y);
    out.bed_scale = scales[max(e, 1u) - 1u];
    out.bed_origin = middle & vec2i(~255);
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

// A point about this frame's eye in the last frame's clip space, as resolve.wgsl carries it.
fn last_clip(p: vec3f) -> vec4f {
    let xy = p.xy + mirror.moved.xy;
    let z = p.z + mirror.moved.z + mirror.moved.w * (dot(p.xy, p.xy) - dot(xy, xy));
    return mirror.last_view_proj * vec4f(xy, z, 1.0);
}

fn picture_uv(clip: vec4f) -> vec2f {
    let n = clip.xy / max(clip.w, 1e-9);
    return vec2f(0.5 + 0.5 * n.x, 0.5 - 0.5 * n.y);
}

// The distance along the view of what the last picture shows at uv; 1e30 for the sky.
fn picture_depth(uv: vec2f) -> f32 {
    let size = vec2f(textureDimensions(last_depth));
    let stored = textureLoad(last_depth, vec2i(clamp(uv * size, vec2f(0.0), size - 1.0)), 0).r;
    return select(1e30, mirror.params.y / stored, stored > 0.0);
}

// How far the picture knows a point: 1 inside it, falling to 0 half a picture past its edge.
fn inside_picture(uv: vec2f) -> f32 {
    let past = max(max(-uv.x, uv.x - 1.0), max(-uv.y, uv.y - 1.0));
    return 1.0 - smoothstep(0.0, 0.5, past);
}

// The last picture's colour at uv in linear light.
fn picture_colour(uv: vec2f) -> vec3f {
    let stored = textureSampleLevel(last_picture, mirror_sampler, uv, 0.0).rgb;
    let colour = 2.0 * stored * stored;
    return colour / max(1.0 - dot(colour, vec3f(0.2126, 0.7152, 0.0722)), 1e-4);
}

// The mirror image along the ray from p toward r: the far image, at the ray's direction in the last picture, moved
// once to the ray's own place at the depth found there. Past the picture's edge the image carries on with the
// picture turned over (the sampler mirrors it) where the edge shows land, and thins out. With WATER_MARCH, four near
// points of the ray first, for things that stand close to the water.
fn mirror_at(p: vec3f, r: vec3f) -> Seen {
    var out = Seen(vec3f(0.0), 0.0, 0.0);
    if (mirror.params.x < 0.5 || !water_has(WATER_MIRROR)) {
        return out;
    }
    let start = last_clip(p);
    let toward = mirror.last_view_proj * vec4f(r, 0.0);
    if (toward.w <= 1e-4) {
        return out;
    }
    if (water_has(WATER_MARCH)) {
        for (var i = 0; i < 4; i++) {
            // 5, 16, 50 and 160 m along the ray.
            var clip = start + toward * (5.0 * pow(3.2, f32(i)));
            var uv = picture_uv(clip);
            if (clip.w <= 0.0 || inside_picture(uv) < 1.0) {
                continue;
            }
            // The picture shows something nearer than the ray's point there: the ray may have met it. Its place
            // on the ray by that depth; a hit where the picture's depth there agrees.
            var scene = picture_depth(uv);
            if (scene > clip.w * 1.02) {
                continue;
            }
            clip = start + toward * max((scene - start.w) / toward.w, 0.0);
            uv = picture_uv(clip);
            scene = picture_depth(uv);
            if (abs(scene - clip.w) < 0.08 * clip.w + 0.5) {
                return Seen(picture_colour(uv), 1.0, 1.0);
            }
        }
    }
    let far = picture_uv(toward);
    out.known = inside_picture(far);
    let scene = picture_depth(far);
    if (scene > 1e29) {
        return out;
    }
    let t = (scene - start.w) / toward.w;
    let moved = picture_uv(start + toward * max(t, 0.0));
    out.colour = picture_colour(select(far, moved, out.known >= 1.0));
    out.hit = out.known;
    return out;
}

// Metres of water over the bed at a point of a lake or the sea; 1e6 where no page holds the bed.
fn water_depth(in: WaterFragment) -> f32 {
    if (!BED_DRAW || !water_has(WATER_SHORE) || shore_near(in.relative, in.lod, frame.pixel, SEA_DRAW) <= 0.0) {
        return 1e6;
    }
    if (in.bed_page.x == 0u) {
        return 1e6;
    }
    // One read of the four texels about the point, in the page that the vertex stage found.
    let page = in.bed_page.x - 1u;
    let t = texel_of(in.lod, in.bed_page.y);
    let local = t.whole - in.bed_origin;
    let held = clamp(local, vec2i(0), vec2i(254));
    let part = select(select(t.part, vec2f(1.0), local > held), vec2f(0.0), local < held);
    let q = textureGather(0, heights, quad_sampler, quad_at(page, held), page >> 6u);
    if (any(q == vec4u(UNKNOWN16))) {
        return 1e6;
    }
    let h = in.bed_scale.x + vec4f(q) * in.bed_scale.y;
    let bed = mix(mix(h.w, h.z, part.x), mix(h.x, h.y, part.x), part.y);
    return max(in.altitude - in.lift - bed, 0.0);
}

fn water_colour(in: WaterFragment) -> vec3f {
    let at = water_surface(in.relative, frame.pixel, frame.curvature);
    let seen = mirror_at(in.relative, reflect(normalize(in.relative), at.up));
    return water_look(in.relative, in.lod, in.fall, SEA_DRAW, at, seen, water_depth(in), frame.pixel);
}
