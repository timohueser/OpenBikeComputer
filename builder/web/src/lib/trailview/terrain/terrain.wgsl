// #include unknown.wgsl
// The terrain mesh: one grid of 64 × 64 cells, instanced per node. A vertex morphs toward the next
// coarser grid by its node's level − LOD, as `grid_vertex_by` gives it, and drops with the curvature.
// #include drawn-mesh.wgsl
// #include portal-box.wgsl
// #include ../ground/look.wgsl
// #include ../plan/cells.wgsl

struct Frame {
    // Camera-relative world (x east, y north, z up) to clip space; reversed Z, infinite far plane.
    view_proj: mat4x4f,
    // xyz: the direction to the sun. w: the sunlight.
    sun: vec4f,
    // The eye's height above sea level.
    eye: f32,
    // Metres of drop per square metre of distance: Earth curvature with refraction.
    curvature: f32,
    // The index of the debug view: 0 off, 1 normals, 2 LOD, 3 cracks, 4 surface, MASK_VIEW mask, OWNED_VIEW owned; look.wgsl draws the others.
    debug: u32,
}

struct Node {
    // The node's north-west corner in whole units about the anchor.
    origin: vec2i,
    level: u32,
    unused: u32,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<storage, read> nodes: array<Node>;
// The boxes of the tunnels' portals and parts near the eye: x the count; then per box its words, as portal-box.wgsl reads them.
@group(0) @binding(2) var<storage, read> holes: array<vec4f>;

// The nodes with a tunnel's portal draw no terrain in its box between its floor and its roof: the bore
// shows through. Only their pipeline discards: a discard turns off the hidden-surface removal of
// tile-based GPUs such as Apple's.
override HOLES: bool = false;

// Metres from a point of the terrain, `u` units about the anchor at height `h`, to the nearest box, negative
// inside; with `footprint`, to the nearest box's footprint, whatever the height.
fn hole_distance(u: vec2f, h: f32, footprint: bool) -> f32 {
    var d = 1e6;
    for (var i = 0u; i < u32(holes[0].x); i++) {
        let b = holes[2u + 4u * i];
        let c = holes[3u + 4u * i];
        let q = box_point(holes[1u + 4u * i], b, c, u, h);
        let foot = box_plan(b, c, q);
        d = min(d, select(max(foot, max(box_wall(b, c, holes[4u + 4u * i], q), b.w - q.z)), foot, footprint));
    }
    return d;
}

// A drawn triangle spans less than this many mesh cells of its node, with its morph and its snap.
const TRIANGLE_CELLS: f32 = 8.0;

const CELLS = 64u;

@vertex
fn vertex_main(@builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32) -> Varyings {
    let node = nodes[instance];
    let grid = vec2i(vec2u(index % (CELLS + 1u), index / (CELLS + 1u)));
    let u = node.origin + grid * (1 << (24u - node.level));
    // The meshes lie over the nodes of the finest level, 18 or 17 (pieces.ts): a vertex there takes no snap of its own where a
    // mesh draws whole, and its triangles go inside the mesh's owned region.
    let meshed = node.level == min(surface.finest, 18u);
    let v = grid_vertex_by(u, node.level, !meshed || !plan_near(u), true);
    // A sunk vertex under a mesh drops each triangle that has one, as an unknown height does: the mesh draws there.
    let sunk = meshed && plan_sunk(u);
    // A vertex of unknown height stands on the ground under the eye; `mark_known` drops each triangle that has one.
    var p = vec3f(to_render(v.s), select(-surface.above, v.h - frame.eye, known(v.h)));
    p.z -= frame.curvature * dot(p.xy, p.xy);
    var out: Varyings;
    out.clip = frame.view_proj * vec4f(p, 1.0);
    out.s = v.s;
    out.relative = p;
    mark_known(&out, known(v.h) && !sunk);
    out.near = 1e6;
    if (HOLES) {
        out.near = hole_distance(units_of(v.s), 0.0, true);
    }
    out.h = v.h;
    out.level = node.level;
    return out;
}

// The debug views of the mask and of the ground plan's owned region, as `mask` and `owned` in DEBUG_VIEWS of view.ts.
const MASK_VIEW: u32 = 10u;
const OWNED_VIEW: u32 = 11u;

// The road surfaces of the mask, by code: main, road, gravel, dirt, grass, path, oneway, paving, then the
// tracks in purple: standard and narrow gauge, each without and with a rack.
const SURFACE_COLOURS = array<vec3f, 12>(vec3f(0.2, 0.2, 0.22), vec3f(0.35, 0.35, 0.37), vec3f(0.62, 0.55, 0.42),
    vec3f(0.5, 0.36, 0.22), vec3f(0.45, 0.6, 0.3), vec3f(0.85, 0.75, 0.55), vec3f(0.16, 0.22, 0.34), vec3f(0.75, 0.74, 0.7),
    vec3f(0.45, 0.2, 0.55), vec3f(0.62, 0.35, 0.75), vec3f(0.3, 0.1, 0.4), vec3f(0.5, 0.25, 0.6));

// The decoded features, flat on grey terrain: roads by surface, sidewalks as paving, conflicts red.
fn mask_view(s: vec2f, grey: vec3f) -> vec3f {
    let mask = mask_at(s, u32(ceil(lod(s))), false);
    var colour = grey;
    if (mask.level == 0u) {
        return colour;
    }
    if (mask.kind.x != 0u && mask.edge < 0.0) {
        colour = SURFACE_COLOURS[mask.kind.x - 1u];
    } else if (mask.kind.x != 0u && mask.edge < mask.walk) {
        colour = SURFACE_COLOURS[PAVING_CODE - 1u];
    }
    if ((mask.kind.y & CONFLICT) != 0u) {
        colour = vec3f(0.9, 0.1, 0.1);
    }
    return colour;
}

fn hue(level: f32) -> vec3f {
    let h = fract(level * 0.29 + vec3f(0.0, 2.0 / 3.0, 1.0 / 3.0));
    return clamp(abs(h * 6.0 - 3.0) - 1.0, vec3f(0.0), vec3f(1.0));
}

// The rock prototype (ROCK_MODE 2) colours the terrain once per pixel. What once.wgsl needs of a pixel for that: its
// point in LOD space, its height about the eye in render space, and in one word its node's level, whether its node
// draws with the detail of the look, and a mark. A pixel shader runs several times per pixel on triangles as small
// as a near node's: this one is cheap.
const SEEN_DETAIL: u32 = 0x100u;
const SEEN: u32 = 0x10000u;

@fragment
fn visible_main(in: Fragment) -> @location(0) vec4u {
    drop_unknown(in);
    if (HOLES && in.near < TRIANGLE_CELLS * f32(1u << (24u - in.level)) * surface.unit && hole_distance(units_of(in.s), in.h, false) < 0.0) {
        discard;
    }
    return vec4u(bitcast<vec3u>(vec3f(in.s, in.relative.z)), in.level | select(0u, SEEN_DETAIL, DETAIL) | SEEN);
}

@fragment
fn fragment_main(in: Fragment) -> @location(0) vec4f {
    drop_unknown(in);
    // Per fragment, the cut is exact: `s` and `h` are linear on the drawn triangle. The distance to a
    // footprint changes by at most a metre per metre, so where a point of a triangle lies in a box, `near`
    // stays under the triangle's span: the test runs only there.
    if (HOLES && in.near < TRIANGLE_CELLS * f32(1u << (24u - in.level)) * surface.unit && hole_distance(units_of(in.s), in.h, false) < 0.0) {
        discard;
    }
    if (frame.debug == OWNED_VIEW) {
        // Blue where the mesh draws the point by the strip's rule: the terrain should sink or lie behind the
        // mesh there, so a blue pixel is a fault from any view. Red elsewhere.
        return select(vec4f(0.25, 0.0, 0.0, 1.0), vec4f(0.0, 0.0, 0.5, 1.0), plan_owns(in.s, in.level));
    }
    if (frame.debug == 0u || (frame.debug > 4u && frame.debug != MASK_VIEW)) {
        return vec4f(ground_colour(in.s, in.relative, mat2x3f(dpdx(in.relative), dpdy(in.relative)), in.h, in.level, in.clip.xy, band_road(0.0), drawn_relief(in.s)), 1.0);
    }
    let n = render_normal(drawn_normal(in.s));
    let light = max(dot(n, frame.sun.xyz), 0.0) * frame.sun.w + 0.3;
    if (frame.debug == 1u) {
        return vec4f(n * 0.5 + 0.5, 1.0);
    }
    if (frame.debug == 2u) {
        // A hue per level, darker through the morph band toward the next coarser level.
        let lambda = lod(in.s);
        return vec4f(hue(ceil(lambda)) * (1.0 - 0.6 * (ceil(lambda) - lambda)) * (0.5 + 0.5 * light), 1.0);
    }
    if (frame.debug == 3u) {
        // Grey only: the red clear colour shows through a crack, and through a hole in the ground plan's meshes,
        // and nowhere else.
        return vec4f(vec3f(0.25 + 0.5 * light / 1.3), 1.0);
    }
    if (frame.debug == 4u) {
        // Red where drawnHeight leaves the drawn picture by 5 cm, grey elsewhere. At the edge of a fold of the
        // snapped mesh a ray at a slant meets a lower layer first: a pixel under drawnHeight is grey where the
        // ray toward the eye, at the height of drawnHeight, has left the layer of drawnHeight. The rounding of the
        // float32 position about the eye grows with the distance, so a far pixel on a steep slope can show red.
        var h = vec2f(0.0);
        var at = in.s;
        for (var i = 0; i < 2; i++) {
            h[i] = drawn_height(at);
            at = in.s * (1.0 - (h[0] - in.h) / (frame.eye - in.h));
        }
        let above = h[0] - in.h;
        let fault = !(abs(above) < 0.05) && !(above > 0.0 && frame.eye > h[0] && h[1] < h[0] - 0.05);
        return select(vec4f(vec3f(0.25 + 0.5 * light / 1.3), 1.0), vec4f(1.0, 0.0, 0.0, 1.0), fault);
    }
    return vec4f(mask_view(in.s, vec3f(0.25 + 0.5 * light / 1.3)), 1.0);
}
