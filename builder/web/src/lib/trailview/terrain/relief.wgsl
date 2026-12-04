// The relief of steep rock, in the heights. The ground data holds a wall as a smooth ramp, so a pattern on it would be
// paint on a flat mesh. Here gullies are cut into the ramp itself: the mesh, its normals and all that stands on the
// ground read real form.
// #include drawn-height.wgsl

// The coarsest level whose pages hold relief. The stored pages end below it, so no stored page changes.
const RELIEF_FROM: u32 = 15u;
// The units over which the slope and the bend of the stored ground are read, to each side: 26 m at 47° N. One reach on
// every ground model, so a wall has one form whatever its data.
const RELIEF_REACH: i32 = 1024;
// The slopes (rise per metre) where the relief starts and where it is whole: 39° and 48°.
const RELIEF_SLOPES = vec2f(0.8, 1.1);
// The bends where the relief starts to fade and where it is gone.
const RELIEF_BENDS = vec2f(0.3, 1.0);
// The depth of a gully as a share of its lattice, per unit of slope: a gully is as deep into the wall on every slope.
// Past the steepest slope it grows no more. As `reliefCut` of pages.ts.
const RELIEF_DEPTH: f32 = 0.14;
const RELIEF_STEEPEST: f32 = 3.0;
// The noise reads the height this many times as coarse as the map, so a high wall breaks into shorter gullies and not
// into ribs from top to bottom. At 1 the gullies lie in level bands.
const RELIEF_TALL: f32 = 4.0;

// Value noise of world units on a lattice of 2^k units, 0 to 1. Whole units: the same at a point from every level, on
// every visit. One loop over the four corners, so the hash is inlined once.
fn relief_noise(u: vec2i, k: u32, seed: i32) -> f32 {
    let c = u >> vec2u(k);
    let f = vec2f(u & vec2i((1 << k) - 1)) / f32(1 << k);
    let s = f * f * (3.0 - 2.0 * f);
    var corners: array<f32, 4>;
    for (var i = 0; i < 4; i++) {
        var h = (bitcast<u32>(c.x + (i & 1)) * 0x9e3779b1u) ^ (bitcast<u32>(c.y + (i >> 1)) * 0x85ebca77u) ^ (bitcast<u32>(seed) * 0xc2b2ae3du);
        h ^= h >> 15u;
        h *= 0x2c1b3c6du;
        h ^= h >> 12u;
        h *= 0x297a2d39u;
        h ^= h >> 15u;
        corners[i] = f32(h >> 8u) / 16777216.0;
    }
    return mix(mix(corners[0], corners[1], s.x), mix(corners[2], corners[3], s.x), s.y);
}

// The ground at world units `u` as a page of `level` holds it before the stamps: the bicubic of the stored pages from
// `top` down and, on steep ground, the gullies of each level from RELIEF_FROM to `level`. A level's gullies lie on a
// lattice of 16 of its texels, the size that its mesh can draw, so a finer page adds a size and keeps the coarser ones.
// A gully only cuts: the rib between two is the stored ground, and no height rises above it. The gullies fade where
// the ground bends over a crest, a summit or a brink, which keep their outline.
fn plain_ground(u: vec2i, top: u32, level: u32) -> f32 {
    // The point, then east, west, north and south of it, through one call of stored_base: a phone's compiler inlines
    // every call, and the height shaders have a budget (tools/check_height_shaders.mjs).
    var around: array<f32, 5>;
    let count = select(1, 5, level >= RELIEF_FROM);
    for (var i = 0; i < count; i++) {
        let step = vec2i(i32(i == 1) - i32(i == 2), i32(i == 4) - i32(i == 3)) * RELIEF_REACH;
        around[i] = stored_base(u + step, top);
        if (!known(around[i])) {
            return around[0];
        }
    }
    let h = around[0];
    if (count == 1) {
        return h;
    }
    let e = around[1];
    let w = around[2];
    let n = around[3];
    let s = around[4];
    let span = f32(RELIEF_REACH) * surface.unit;
    let slope = length(vec2f(e - w, s - n)) / (2.0 * span);
    // The bend: how far the ground stands above the mean of its four neighbours, per metre of reach. A face has none.
    let bend = (4.0 * h - e - w - n - s) / span;
    let rock = smoothstep(RELIEF_SLOPES.x, RELIEF_SLOPES.y, slope) * (1.0 - smoothstep(RELIEF_BENDS.x, RELIEF_BENDS.y, bend));
    if (rock <= 0.0) {
        return h;
    }
    var out = h;
    for (var m = RELIEF_FROM; m <= level; m++) {
        let k = 26u - m;
        let size = f32(1u << k);
        let z = i32(round(out / surface.unit / RELIEF_TALL));
        // Four noises through one call. The first two bend the lattice by up to half a cell, so no gully runs along
        // an axis; the last two are the layers of height below and above the point.
        var bent = u;
        var layers: array<f32, 2>;
        for (var i = 0; i < 4; i++) {
            let bends = i < 2;
            let v = relief_noise(select(bent, u, bends), select(k, k + 1u, bends), select(200 + i32(m) + ((z >> k) + i - 2) * 7919, 300 + 100 * i + i32(m), bends));
            if (bends) {
                bent[i] += i32(round((v - 0.5) * size));
            } else {
                layers[i - 2] = v;
            }
        }
        let f = f32(z & ((1 << k) - 1)) / size;
        let v = mix(layers[0], layers[1], f * f * (3.0 - 2.0 * f));
        // Ridged: 1 along the line of a gully, 0 on a rib, with straight sides between.
        let line = 1.0 - abs(2.0 * clamp(0.5 + 1.3 * (v - 0.5), 0.0, 1.0) - 1.0);
        out -= RELIEF_DEPTH * size * surface.unit * min(slope, RELIEF_STEEPEST) * rock * line;
    }
    return out;
}
