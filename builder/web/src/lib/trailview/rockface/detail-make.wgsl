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

// The prototype's pictures (ROCK_MODE 2), one per habit of rockface/habits.ts in the layers from 2 on, as the rock
// stands in a wall: x runs level and y up. Rock breaks into faces: each face is a plane with a lean and a depth of its
// own, and the light changes from face to face. The faces come in two sizes, the small a third of the large. Some of
// the breaks between faces are open cracks. Bedded rock also lies in beds that stand out and back.
struct Rock {
    // The count of large faces across and up the picture, and the texels that the lattice of the faces bends.
    cells: vec2f,
    warp: f32,
    // The slope of a face across its short side, the texels that a face stands out, and the texels over which two
    // faces round into each other.
    tilt: f32,
    stand: f32,
    bevel: f32,
    // The depth of an open crack in texels, and the share of the small faces.
    crack: f32,
    fine: f32,
    // The count of beds up the picture, and the texels that a bed stands out.
    beds: f32,
    bed: f32,
    // The roughness of a face in texels, and the texels that the faces rise per texel along them: a multiple of
    // 1 / cells.y.
    rough: f32,
    dip: f32,
}

const ROCKS = array<Rock, 6>(
    // Bedded, as limestone and sandstone: slabs in beds.
    Rock(vec2f(5.0, 12.0), 12.0, 0.3, 4.0, 2.0, 2.0, 0.5, 5.0, 6.0, 0.8, 0.0),
    // Massive, as granite: large round blocks, rough faces.
    Rock(vec2f(4.0, 4.0), 26.0, 0.22, 4.0, 6.0, 2.5, 0.35, 0.0, 0.0, 1.4, 0.0),
    // Flaky, as schist and slate: thin plates that dip.
    Rock(vec2f(4.0, 24.0), 8.0, 0.3, 2.0, 1.5, 1.2, 0.6, 0.0, 0.0, 0.5, 0.25),
    // Columnar, as lava: upright blocks.
    Rock(vec2f(8.0, 4.0), 9.0, 0.3, 4.0, 2.0, 2.5, 0.45, 0.0, 0.0, 0.8, 0.0),
    // Soft, as marl and ash: round ribs down the wall, no cracks.
    Rock(vec2f(6.0, 2.0), 18.0, 0.18, 3.0, 12.0, 0.0, 0.2, 0.0, 0.0, 0.4, 0.0),
    // Chalk: smooth, in thick beds.
    Rock(vec2f(3.0, 6.0), 10.0, 0.08, 1.5, 3.0, 1.0, 0.4, 4.0, 2.0, 0.3, 0.0),
);

struct Faces {
    // The height in texels, the texels to the nearest break, whether that break is an open crack, and a number of the
    // face's own.
    h: f32,
    edge: f32,
    open: f32,
    mark: f32,
}

// The faces of one size at the point `p` in texels: `cells` faces across and up the picture, each about a point of
// its own in its cell of the lattice. The picture repeats.
fn faces(p: vec2f, cells: vec2i, tilt: f32, stand: f32, bevel: f32, salt: u32) -> Faces {
    let size = f32(SIDE) / vec2f(cells);
    let short = min(size.x, size.y);
    let g = p / size;
    let base = vec2i(floor(g));
    var near = vec2f(1e9);
    var planes = vec2f(0.0);
    var marks = vec2f(0.0);
    for (var k = 0; k < 25; k++) {
        let c = base + vec2i(k % 5, k / 5) - 2;
        let w = wrapped(c, cells);
        // Two cells in five hold no face: the faces about them grow into the room, so the faces differ in size.
        if (hashed(w, salt + 6u) < 0.4) {
            continue;
        }
        let v = g - (vec2f(c) + 0.15 + 0.7 * vec2f(hashed(w, salt), hashed(w, salt + 1u)));
        let d = dot(v, v);
        // A face leans as much over its long side as over its short side.
        let lean = tilt * short * (2.0 * vec2f(hashed(w, salt + 2u), hashed(w, salt + 3u)) - 1.0);
        let plane = stand * (hashed(w, salt + 4u) - 0.5) + dot(lean, v);
        let mark = hashed(w, salt + 5u);
        if (d < near.x) {
            near = vec2f(d, near.x);
            planes = vec2f(plane, planes.x);
            marks = vec2f(mark, marks.x);
        } else if (d < near.y) {
            near.y = d;
            planes.y = plane;
            marks.y = mark;
        }
    }
    let edge = 0.5 * (sqrt(near.y) - sqrt(near.x)) * short;
    // A high step between two faces is worn into a ramp as wide as it is high: a narrow one would shine as a ribbon.
    let h = mix(0.5 * (planes.x + planes.y), planes.x, smoothstep(0.0, max(bevel, 1.2 * abs(planes.x - planes.y)), edge));
    return Faces(h, edge, smoothstep(0.8, 1.15, marks.x + marks.y), marks.x);
}

// Smooth noise along the picture's x alone, 0 to 1, on a line of its own per `line`: it repeats with the picture.
fn along_at(x: i32, line: i32, cells: i32, salt: u32) -> f32 {
    return smooth_at(vec2i(x, (line * 53 + 11) & (SIDE - 1)), cells, salt);
}

// Where the plane under the bed `i` of `count` lies, in beds: the beds differ in thickness.
fn bed_plane(i: i32, count: i32, salt: u32) -> f32 {
    return f32(i) + 0.6 * (hashed(vec2i(((i % count) + count) % count, 3), salt) - 0.5);
}

fn rock_surface(at: vec2i, habit: u32) -> vec2f {
    let rock = ROCKS[min(habit, 5u)];
    let salt = 40u * habit + 100u;
    var p = vec2f(at) + rock.warp * (vec2f(smooth_at(at, 5, salt), smooth_at(at, 5, salt + 1u)) - 0.5)
        + 0.3 * rock.warp * (vec2f(smooth_at(at, 17, salt + 2u), smooth_at(at, 17, salt + 3u)) - 0.5);
    p.y += rock.dip * p.x;
    let cells = vec2i(rock.cells);
    let big = faces(p, cells, rock.tilt, rock.stand, rock.bevel, salt + 10u);
    let small = faces(p, 3 * cells, rock.tilt, rock.stand / 3.0, max(rock.bevel / 3.0, 1.0), salt + 20u);
    // Rock is whole in places and broken in others: there the small faces are stronger and more breaks are open.
    let broken = smoothstep(0.3, 0.7, 0.7 * smooth_at(at, 3, salt + 40u) + 0.3 * smooth_at(at, 9, salt + 41u));
    var h = big.h + rock.fine * mix(0.4, 1.4, broken) * small.h;
    // A crack is as wide and as deep as its two faces make it.
    let wide = 0.6 + 1.6 * fract(7.0 * (big.mark + small.mark));
    h -= rock.crack * mix(0.25, 1.0, broken) * max(big.open * (1.0 - smoothstep(0.0, 1.8 * wide, big.edge)), 0.5 * small.open * (1.0 - smoothstep(0.0, 1.2 * wide, small.edge)));
    var tone = 0.5 + 0.3 * (big.mark - 0.5) + 0.12 * (small.mark - 0.5);
    if (rock.beds > 0.0) {
        let count = i32(rock.beds);
        let y = (p.y + 4.0 * rock.warp * (smooth_at(at, 2, salt + 4u) - 0.5) + 1.5 * rock.warp * (smooth_at(at, 7, salt + 42u) - 0.5)) * rock.beds / f32(SIDE);
        var i = i32(floor(y));
        if (y < bed_plane(i, count, salt + 30u)) {
            i -= 1;
        }
        let thick = f32(SIDE) / rock.beds;
        let below = (y - bed_plane(i, count, salt + 30u)) * thick;
        let above = (bed_plane(i + 1, count, salt + 30u) - y) * thick;
        let bed = ((i % count) + count) % count;
        let over = (bed + 1) % count;
        // A bed stands out by an amount that changes along it; the plane between two beds is open along some
        // stretches and shut along others.
        h += rock.bed * ((hashed(vec2i(bed, 7), salt + 31u) - 0.5) + 0.6 * (along_at(at.x, bed, 4, salt + 32u) - 0.5));
        h -= 1.5 * rock.crack * max(smoothstep(0.45, 0.7, along_at(at.x, bed, 5, salt + 33u)) * (1.0 - smoothstep(0.0, 2.5, below)),
            smoothstep(0.45, 0.7, along_at(at.x, over, 5, salt + 33u)) * (1.0 - smoothstep(0.0, 2.5, above)));
        tone += 0.25 * (hashed(vec2i(bed, 9), salt + 34u) - 0.5);
    }
    // The faces are rough at every size down to the texel.
    h += rock.rough * ((smooth_at(at, 24, salt + 5u) - 0.5) + (smooth_at(at, 64, salt + 6u) - 0.5) + 0.7 * (smooth_at(at, 128, salt + 7u) - 0.5)
        + 0.5 * (smooth_at(at, 256, salt + 8u) - 0.5));
    // Stains a few faces wide.
    tone += 0.35 * (smooth_at(at, 7, salt + 9u) - 0.5) + 0.2 * (smooth_at(at, 40, salt + 35u) - 0.5);
    return vec2f(h, tone);
}

@compute @workgroup_size(8, 8, 1)
fn make_surface(@builtin(global_invocation_id) id: vec3u) {
    var made = vec2f(0.0);
    if (id.z < 2u) {
        made = surface(vec2i(id.xy), id.z);
    } else {
        made = rock_surface(vec2i(id.xy), id.z - 2u);
    }
    textureStore(surface_out, vec2i(id.xy), i32(id.z), vec4f(made, 0.0, 0.0));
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
