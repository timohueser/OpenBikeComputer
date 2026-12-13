// The terrain's colour: one pixel shader run per pixel that the terrain's mesh covers (visible_main of terrain.wgsl),
// with the ground's look. The mesh's own pixel shader would run it several times per pixel on the small triangles of a
// near wall; it colours only the debug views and the frames before these pipelines compile.
//
// A depth test picks each step's pixels, not a discard: a GPU that colours pixels in blocks gives a discarded pixel its
// place in the block all the same, so ground scattered among trees would cost as much as ground that fills the screen.
// #include view.wgsl
// #include ../ground/look.wgsl

@group(0) @binding(9) var seen: texture_2d<u32>;
@group(0) @binding(10) var depth: texture_depth_2d;

// As terrain.wgsl writes them.
const SEEN_DETAIL: u32 = 0x40u;
const LEVEL: u32 = 0x3fu;

// The marks of a pixel, as depths: of a node that draws the detail of the look, of another node, and 0 off the terrain.
// Exact multiples of the depth16unorm step, so the two passes can compare for equality.
const MARK_DETAIL: f32 = 43690.0 / 65535.0;
const MARK_FAR: f32 = 21845.0 / 65535.0;

struct Screen {
    @builtin(position) position: vec4f,
    // The pixel's place on the screen: -1 to 1 across the viewport, left to right and bottom to top.
    @location(0) @interpolate(linear) ndc: vec2f,
}

// The whole screen at the depth of its pipeline's mark.
@vertex
fn screen_vertex(@builtin(vertex_index) i: u32) -> Screen {
    let ndc = vec2f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1));
    return Screen(vec4f(ndc, select(MARK_FAR, MARK_DETAIL, DETAIL), 1.0), ndc);
}

// The mark of each pixel, into the depth that `once_main` tests for its own.
@fragment
fn mark_main(@builtin(position) pixel: vec4f) -> @builtin(frag_depth) f32 {
    let a = textureLoad(seen, vec2i(pixel.xy), 0).r;
    return select(select(MARK_FAR, MARK_DETAIL, (a & SEEN_DETAIL) != 0u), 0.0, a == 0u);
}

// The place in render space of what the pixel `at` at `ndc` shows, by the frame's depth there: on the pixel's ray from
// the eye, at the distance along the view whose depth that is (reversed Z, an infinite far plane: depth = near / w).
// The eye is where rows 0, 1 and 3 give 0: up the z axis by the lift that clamp_eye (probe.wgsl) puts into the last
// column, else the origin.
fn place_of(ndc: vec2f, at: vec2i) -> vec3f {
    let row = transpose(frame.view_proj);
    let ray = cross(row[0].xyz - ndc.x * row[3].xyz, row[1].xyz - ndc.y * row[3].xyz);
    let up = vec3f(row[0].z, row[1].z, row[3].z);
    let lift = -dot(vec3f(row[0].w, row[1].w, row[3].w), up) / dot(up, up);
    return vec3f(0.0, 0.0, lift) + ray * (row[2].w / (textureLoad(depth, at, 0) * dot(row[3].xyz, ray)));
}

// The point of LOD space that to_render takes to `r`: steps by the inverse of the cubic's linear part. Each shrinks the
// error by the share of the cubic's bend in its slope: three leave millimetres at 30 km and under a pixel farther.
fn from_render(r: vec2f) -> vec2f {
    let linear = mat2x2f(coefficient(1u), coefficient(11u), coefficient(2u), coefficient(12u));
    let inverse = mat2x2f(linear[1].y, -linear[0].y, -linear[1].x, linear[0].x) * (1.0 / determinant(linear));
    var s = inverse * (r - vec2f(coefficient(0u), coefficient(10u)));
    for (var i = 0u; i < 2u; i++) {
        s -= inverse * (to_render(s) - r);
    }
    return s;
}

// Whether the pixel `at` shows the terrain. Off the texture, no: a load there may return any texel.
fn on_terrain(at: vec2i) -> bool {
    return all(vec2u(at) < textureDimensions(seen)) && textureLoad(seen, at, 0).r != 0u;
}

// How the place changes from the pixel `here` at `p` to the next along one axis of the screen, as dpdx and dpdy give it
// on a triangle: by the neighbour before or after, the nearer one, which lies on the pixel's own surface where the
// other lies past an edge. Of a pixel alone, nothing. `ndc` is the pixel's place on the screen, `step` one pixel's.
fn step_of(p: vec3f, here: vec2i, ndc: vec2f, axis: vec2i, step: vec2f) -> vec3f {
    let off = vec2f(axis) * step;
    let a = place_of(ndc + off, here + axis) - p;
    let b = p - place_of(ndc - off, here - axis);
    let la = select(1e30, dot(a, a), on_terrain(here + axis));
    let lb = select(1e30, dot(b, b), on_terrain(here - axis));
    if (min(la, lb) > 1e29) {
        return vec3f(0.0);
    }
    return select(b, a, la <= lb);
}

// The steps of a pixel past which its neighbours on the screen count as off its surface, in pixels as wide as a
// surface that faces the eye shows them there: a surface seen at under 14° is that long too, and takes the same care.
const OFF_SURFACE: f32 = 4.0;

// A pixel off its pipeline's mark runs only beside one on it, for the differences, and writes nothing.
@fragment
fn once_main(in: Screen) -> @location(0) vec4f {
    let here = vec2i(in.position.xy);
    let a = textureLoad(seen, here, 0).r;
    // Off the terrain, the depth may be the sky's 0, whose place lies at infinity: the look's own differences of
    // place and height would then be NaN beside the horizon.
    let p = select(vec3f(0.0), place_of(in.ndc, here), a != 0u);
    let step = vec2f(dpdx(in.ndc).x, dpdy(in.ndc).y);
    // How the place changes from one pixel to the next: on one surface, the screen's own differences, as on a triangle.
    var d = mat2x3f(dpdx(p), dpdy(p));
    let known = f32(a != 0u);
    let edge = abs(dpdx(known)) + abs(dpdy(known));
    if (edge > 0.0 || max(dot(d[0], d[0]), dot(d[1], d[1])) > pow(OFF_SURFACE * frame.pixel, 2.0) * dot(p, p)) {
        d = mat2x3f(step_of(p, here, in.ndc, vec2i(1, 0), step), step_of(p, here, in.ndc, vec2i(0, 1), step));
        if (dot(d[0], d[0]) == 0.0 || dot(d[1], d[1]) == 0.0) {
            d = mat2x3f(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0));
        }
    }
    let s = from_render(p.xy);
    let altitude = p.z + frame.eye + frame.curvature * dot(p.xy, p.xy);
    return vec4f(ground_colour(s, p, d, altitude, a & LEVEL, in.position.xy, band_road(0.0), drawn_relief(s)), 1.0);
}
