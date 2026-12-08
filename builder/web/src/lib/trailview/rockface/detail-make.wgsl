// The picture of the rock's fine detail, made once (detail.ts): small flat faces, each tilted and set back a little
// differently from the next, with some of them joined into calm slabs, as rock breaks into pieces of many sizes. Layer
// 0 holds beds, faces wider than high, for the upright planes of a rock face; layer 1 holds faces as wide as high,
// for rock that lies as the ground does. The mesh of the rock faces gives every form that is more than a few pixels
// wide; this picture gives the ones below that, so it holds no form wider than a slab.
//
// A texel holds the slope of the surface along the picture's x and y (red and green: 0.5 is level, the ends are SLOPE
// texels per texel), how far it sees out of its hollow (blue: 1 sees all) and the tone of its face (alpha: 0.5 is
// the mean).

// The picture's side in texels, as DETAIL_SIDE of detail.ts, a power of two; the steepest slope it holds.
const SIDE: i32 = 512;
const SLOPE: f32 = 2.0;
// The faces along a slab, and the share of the picture in slabs: a slab is one calm face in place of SLAB × SLAB.
const SLAB: i32 = 3;
const SLABS: f32 = 0.45;

// A layer: the faces along the picture each way; how far their outlines bend along x and y, in texels, in wide
// bends (xy) and in fine ones (zw), so no line of their grid shows; how far a face tilts along x and y, in texels
// per texel: a bed tilts more up and down than sideways, as ledges do.
struct Layer {
    faces: vec2i,
    bend: vec4f,
    tilt: vec2f,
}

const LAYERS = array<Layer, 2>(
    Layer(vec2i(43, 171), vec4f(8.0, 4.0, 3.0, 1.5), vec2f(0.5, 2.0)),
    Layer(vec2i(64, 64), vec4f(6.0, 6.0, 2.0, 2.0), vec2f(1.0, 1.0)),
);

fn hashed(at: vec2i, salt: u32) -> f32 {
    var h = (u32(at.x) * 0x9e3779b1u) ^ (u32(at.y) * 0x85ebca6bu) ^ (salt * 0xc2b2ae35u);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    return f32(h ^ (h >> 15u)) / 4294967296.0;
}

// A cell of a lattice of `count` cells each way that repeats with the picture.
fn wrapped(cell: vec2i, count: vec2i) -> vec2i {
    return ((cell % count) + count) % count;
}

// Smooth noise that repeats with the picture, 0 to 1, with `cells` cells along it.
fn smooth_at(at: vec2i, cells: i32, salt: u32) -> f32 {
    let f = vec2f(at) * f32(cells) / f32(SIDE);
    let cell = vec2i(floor(f));
    let t = f - floor(f);
    let s = t * t * (3.0 - 2.0 * t);
    let n = vec2i(cells);
    return mix(mix(hashed(wrapped(cell, n), salt), hashed(wrapped(cell + vec2i(1, 0), n), salt), s.x),
        mix(hashed(wrapped(cell + vec2i(0, 1), n), salt), hashed(wrapped(cell + vec2i(1, 1), n), salt), s.x), s.y);
}

// The height of the surface in texels (x) and the tone of its face (y) at a texel of a layer.
fn surface(at: vec2i, layer: u32) -> vec2f {
    let lay = LAYERS[layer];
    let size = f32(SIDE) / vec2f(lay.faces);
    let p = vec2f(at) + lay.bend.xy * (vec2f(smooth_at(at, 12, 1u), smooth_at(at, 8, 3u)) - 0.5)
        + lay.bend.zw * (vec2f(smooth_at(at, 40, 2u), smooth_at(at, 40, 4u)) - 0.5);
    let cell = vec2i(floor(p / size));
    // The face whose point lies nearest, of the nine about the texel.
    var best = 1e30;
    var face = vec2i(0);
    var d = vec2f(0.0);
    for (var k = 0; k < 9; k++) {
        let g = cell + vec2i(k % 3, k / 3) - 1;
        let w = wrapped(g, lay.faces);
        let to = (vec2f(g) + 0.1 + 0.8 * vec2f(hashed(w, 5u), hashed(w, 6u))) * size - p;
        if (dot(to, to) < best) {
            best = dot(to, to);
            face = w;
            d = -to;
        }
    }
    // The faces of a slab are one face, about the slab's middle, and tilt less.
    var calm = 1.0;
    let slab = face / SLAB;
    if (hashed(slab, 13u) < SLABS) {
        d += (vec2f(face - slab * SLAB) - 0.5 * f32(SLAB) + 0.5) * size;
        face = slab + vec2i(4096, 0);
        calm = 0.3;
    }
    // A face stands back by up to 2 texels.
    let tilt = lay.tilt * calm * (vec2f(hashed(face, 7u), hashed(face, 8u)) - 0.5);
    return vec2f(2.0 * hashed(face, 9u) + dot(tilt, d) + 0.5 * (smooth_at(at, 170, 10u) - 0.5),
        0.5 + 0.7 * (hashed(face, 11u) - 0.5) + 0.5 * (smooth_at(at, 20, 12u) - 0.5));
}

@group(0) @binding(0) var surface_out: texture_storage_2d_array<rg32float, write>;

@compute @workgroup_size(8, 8, 1)
fn make_surface(@builtin(global_invocation_id) id: vec3u) {
    textureStore(surface_out, vec2i(id.xy), i32(id.z), vec4f(surface(vec2i(id.xy), id.z), 0.0, 0.0));
}

@group(0) @binding(1) var surfaces: texture_2d_array<f32>;
@group(0) @binding(2) var picture_out: texture_storage_2d_array<rgba8unorm, write>;

fn height_at(at: vec2i, layer: i32) -> f32 {
    return textureLoad(surfaces, at & vec2i(SIDE - 1), layer, 0).x;
}

@compute @workgroup_size(8, 8, 1)
fn make_picture(@builtin(global_invocation_id) id: vec3u) {
    let at = vec2i(id.xy);
    let layer = i32(id.z);
    let here = textureLoad(surfaces, at, layer, 0).xy;
    // A texel below the mean height of the 11 × 11 texels about it lies in a hollow.
    var mean = 0.0;
    for (var k = 0; k < 121; k++) {
        mean += height_at(at + vec2i(k % 11, k / 11) - 5, layer);
    }
    let slope = vec2f(height_at(at + vec2i(1, 0), layer) - height_at(at - vec2i(1, 0), layer),
        height_at(at + vec2i(0, 1), layer) - height_at(at - vec2i(0, 1), layer)) / (2.0 * SLOPE);
    let hollow = clamp(1.0 - 0.3 * max(0.0, mean / 121.0 - here.x), 0.25, 1.0);
    textureStore(picture_out, at, layer, vec4f(0.5 + 0.5 * slope, hollow, here.y));
}

@group(0) @binding(3) var finer: texture_2d_array<f32>;
@group(0) @binding(4) var coarser: texture_storage_2d_array<rgba8unorm, write>;

// A level of the picture from the one before it: each texel the mean of four.
@compute @workgroup_size(8, 8, 1)
fn halve(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= textureDimensions(coarser))) {
        return;
    }
    let at = 2 * vec2i(id.xy);
    let layer = i32(id.z);
    textureStore(coarser, vec2i(id.xy), layer, 0.25 * (textureLoad(finer, at, layer, 0) + textureLoad(finer, at + vec2i(1, 0), layer, 0)
        + textureLoad(finer, at + vec2i(0, 1), layer, 0) + textureLoad(finer, at + vec2i(1, 1), layer, 0)));
}
