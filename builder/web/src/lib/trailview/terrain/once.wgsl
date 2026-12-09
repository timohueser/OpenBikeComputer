// The terrain's colour: one pixel shader run per pixel that the terrain's mesh covers (visible_main of terrain.wgsl),
// with the ground's look. The mesh's own pixel shader would run it several times per pixel on the small triangles of a
// near wall; it colours only the debug views and the frames before these pipelines compile.
//
// A depth test picks each step's pixels, not a discard: a GPU that colours pixels in blocks gives a discarded pixel its
// place in the block all the same, so ground scattered among trees would cost as much as ground that fills the screen.
// #include view.wgsl
// #include ../ground/look.wgsl

@group(0) @binding(9) var seen: texture_2d<u32>;

// As terrain.wgsl writes them.
const SEEN_DETAIL: u32 = 0x100u;

// The marks of a pixel, as depths: of a node that draws the detail of the look, of another node, and 0 off the terrain.
const MARK_DETAIL: f32 = 0.75;
const MARK_FAR: f32 = 0.25;

// The whole screen at the depth of its pipeline's mark.
@vertex
fn screen_vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), select(MARK_FAR, MARK_DETAIL, DETAIL), 1.0);
}

// The mark of each pixel, into the depth that `once_main` tests for its own.
@fragment
fn mark_main(@builtin(position) pixel: vec4f) -> @builtin(frag_depth) f32 {
    let a = textureLoad(seen, vec2i(pixel.xy), 0).a;
    return select(select(MARK_FAR, MARK_DETAIL, (a & SEEN_DETAIL) != 0u), 0.0, a == 0u);
}

// The place in render space of the terrain at a pixel: its point in LOD space and its height about the eye.
fn place_of(data: vec4u) -> vec3f {
    let at = bitcast<vec3f>(data.rgb);
    return vec3f(to_render(at.xy), at.z);
}

// How the place changes from the pixel `here` at `p` to the next along one axis of the screen, as dpdx and dpdy give it
// on a triangle: by the neighbour before or after, the nearer one, which lies on the pixel's own surface where the
// other lies past an edge. Of a pixel alone, nothing.
fn step_of(p: vec3f, here: vec2i, axis: vec2i) -> vec3f {
    let after = textureLoad(seen, here + axis, 0);
    let before = textureLoad(seen, here - axis, 0);
    let a = place_of(after) - p;
    let b = p - place_of(before);
    let la = select(1e30, dot(a, a), after.a != 0u);
    let lb = select(1e30, dot(b, b), before.a != 0u);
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
fn once_main(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let here = vec2i(pixel.xy);
    let data = textureLoad(seen, here, 0);
    let s = bitcast<vec2f>(data.rg);
    let p = place_of(data);
    // How the place changes from one pixel to the next: on one surface, the screen's own differences, as on a triangle.
    var d = mat2x3f(dpdx(p), dpdy(p));
    let known = f32(data.a != 0u);
    let edge = abs(dpdx(known)) + abs(dpdy(known));
    if (edge > 0.0 || max(dot(d[0], d[0]), dot(d[1], d[1])) > pow(OFF_SURFACE * frame.pixel, 2.0) * dot(p, p)) {
        d = mat2x3f(step_of(p, here, vec2i(1, 0)), step_of(p, here, vec2i(0, 1)));
        if (dot(d[0], d[0]) == 0.0 || dot(d[1], d[1]) == 0.0) {
            d = mat2x3f(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0));
        }
    }
    let altitude = p.z + frame.eye + frame.curvature * dot(p.xy, p.xy);
    return vec4f(ground_colour(s, p, d, altitude, data.a & 0xffu, pixel.xy, band_road(0.0), drawn_relief(s)), 1.0);
}
