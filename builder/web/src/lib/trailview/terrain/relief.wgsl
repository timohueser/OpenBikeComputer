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

// The blocks along the rock layers of a region that names its bedding: joints across the beds, along the strike and
// down the dip. The coarsest level whose pages hold them: beds of 2^10 units, 26 m at 47° N.
const BLOCKS_FROM: u32 = 16u;
// The units over which the blocks read the slope and the bend of the stored ground, to each side: 6.5 m at 47° N, so
// they reach close to a brink.
const BLOCK_REACH: i32 = 256;
// The slopes where the blocks start and where they are whole: 48° and 56°.
const BLOCK_SLOPES = vec2f(1.1, 1.5);
// How far back a block full back sits, as a share of its bed per unit of slope; past the steepest slope it sits no
// farther. As `reliefCut` of pages.ts.
const BLOCK_DEPTH: f32 = 0.5;
const BLOCK_STEEPEST: f32 = 2.0;
// The half width of the scarp between two blocks, in texels of the page: as sharp as its mesh can draw.
const BLOCK_JOINT: f32 = 3.0;

// A hash of three integers, 0 to 1.
fn relief_hash(x: i32, y: i32, seed: i32) -> f32 {
    var h = (bitcast<u32>(x) * 0x9e3779b1u) ^ (bitcast<u32>(y) * 0x85ebca77u) ^ (bitcast<u32>(seed) * 0xc2b2ae3du);
    h ^= h >> 15u;
    h *= 0x2c1b3c6du;
    h ^= h >> 12u;
    h *= 0x297a2d39u;
    h ^= h >> 15u;
    return f32(h >> 8u) / 16777216.0;
}

// Value noise of world units on a lattice of 2^k units, 0 to 1. Whole units: the same at a point from every level, on
// every visit.
fn relief_noise(u: vec2i, k: u32, seed: i32) -> f32 {
    let c = u >> vec2u(k);
    let f = vec2f(u & vec2i((1 << k) - 1)) / f32(1 << k);
    let s = f * f * (3.0 - 2.0 * f);
    var corners: array<f32, 4>;
    for (var i = 0; i < 4; i++) {
        corners[i] = relief_hash(c.x + (i & 1), c.y + (i >> 1), seed);
    }
    return mix(mix(corners[0], corners[1], s.x), mix(corners[2], corners[3], s.x), s.y);
}

// The slope and the bend of the stored ground from the heights about a point: at it, then east, west, north and south.
// The bend is how far the ground stands above the mean of its four neighbours, per metre of reach: a face has none.
fn relief_stencil(h: f32, e: f32, w: f32, n: f32, s: f32, reach: i32) -> vec2f {
    let span = f32(reach) * surface.unit;
    return vec2f(length(vec2f(e - w, s - n)) / (2.0 * span), (4.0 * h - e - w - n - s) / span);
}

// How far the blocks of the levels from BLOCKS_FROM to `level` sit back at world units `u`, in units of thickness,
// for a bedding plane with the unit normal `bed` (east, north, up) and the stored height `base`. A bed is 2^(26 − m)
// units thick at level m, a block two beds long along the strike and down the dip. A block stands flush, half back or
// full back, so neighbours often share a face, and two meet in a short scarp.
fn relief_blocks(u: vec2i, base: f32, bed: vec3f, level: u32) -> f32 {
    // Across the beds, along the strike and down the dip, in 64ths of a unit: the map part is whole, so it wraps
    // without a seam, and the height adds its part.
    let flat = max(length(bed.xy), 1e-3);
    let toward = bed.xy / flat;
    let across = dot(u, vec2i(round(vec2f(bed.x, -bed.y) * 64.0)));
    let along = dot(u, vec2i(round(-toward.yx * 64.0)));
    let down = dot(u, vec2i(round(vec2f(toward.x, -toward.y) * bed.z * 64.0)));
    let up = base / surface.unit * 64.0;
    var back = 0.0;
    for (var m = BLOCKS_FROM; m <= level; m++) {
        let k = 32u - m;
        let period = f32(1u << k);
        let joint = clamp(BLOCK_JOINT * f32(1u << (28u - level)) / period, 0.02, 0.35);
        let t = (f32(across & ((1 << k) - 1)) + up * bed.z) / period - 0.5;
        let first = i32(floor(t)) + (across >> k);
        var beds: array<f32, 2>;
        for (var j = 0; j < 2; j++) {
            let layer = first + j;
            // Each bed starts its blocks elsewhere.
            var start: array<i32, 2>;
            for (var q = 0; q < 2; q++) {
                start[q] = i32(relief_hash(layer, 17 + 12 * q, i32(m)) * 2.0 * period);
            }
            let s = along + start[0];
            let d = down + start[1];
            let f = vec2f(f32(s & ((2 << k) - 1)), f32(d & ((2 << k) - 1)) - up * flat) / (2.0 * period) - 0.5;
            let block = vec2i(s >> (k + 1u), d >> (k + 1u)) + vec2i(floor(f));
            var corners: array<f32, 4>;
            for (var q = 0; q < 4; q++) {
                let v = relief_hash(layer + (block.y + (q >> 1)) * 7919, block.x + (q & 1), 900 + i32(m));
                corners[q] = floor(v * v * 3.0) * 0.5;
            }
            let w = smoothstep(vec2f(0.5 - 0.5 * joint), vec2f(0.5 + 0.5 * joint), fract(f));
            beds[j] = mix(mix(corners[0], corners[1], w.x), mix(corners[2], corners[3], w.x), w.y);
        }
        back += f32(1u << (26u - m)) * mix(beds[0], beds[1], smoothstep(0.5 - joint, 0.5 + joint, fract(t)));
    }
    return back;
}

// The ground at world units `u` as a page of `level` holds it before the stamps: the bicubic of the stored pages from
// `top` down and, on steep ground, the blocks of the bedding `bed` (normal, then its weight) and the gullies of each
// level from RELIEF_FROM to `level`. A level's gullies lie on a lattice of 16 of its texels, the size that its mesh can
// draw, so a finer page adds a size and keeps the coarser ones. Both only cut: no height rises above the stored ground.
// They fade where the ground bends over a crest, a summit or a brink, which keep their outline.
fn plain_ground(u: vec2i, top: u32, level: u32, bed: vec4f) -> f32 {
    // The point, then east, west, north and south of it at the reach of the gullies and at that of the blocks, through
    // one call of stored_base.
    var around: array<f32, 9>;
    let count = select(select(5, 9, level >= BLOCKS_FROM && bed.w > 0.0), 1, level < RELIEF_FROM);
    for (var i = 0; i < count; i++) {
        let side = (i + 3) % 4;
        let step = vec2i(i32(side == 0) - i32(side == 1), i32(side == 3) - i32(side == 2)) * select(RELIEF_REACH, BLOCK_REACH, i > 4) * i32(i > 0);
        around[i] = stored_base(u + step, top);
        if (!known(around[i])) {
            return around[0];
        }
    }
    let h = around[0];
    var out = h;
    if (count == 9) {
        let g = relief_stencil(h, around[5], around[6], around[7], around[8], BLOCK_REACH);
        let share = smoothstep(BLOCK_SLOPES.x, BLOCK_SLOPES.y, g.x) * (1.0 - smoothstep(RELIEF_BENDS.x, RELIEF_BENDS.y, g.y)) * bed.w;
        if (share > 0.0) {
            out -= BLOCK_DEPTH * surface.unit * min(g.x, BLOCK_STEEPEST) * share * relief_blocks(u, h, bed.xyz, level);
        }
    }
    if (count == 1) {
        return out;
    }
    let g = relief_stencil(h, around[1], around[2], around[3], around[4], RELIEF_REACH);
    let slope = g.x;
    let rock = smoothstep(RELIEF_SLOPES.x, RELIEF_SLOPES.y, slope) * (1.0 - smoothstep(RELIEF_BENDS.x, RELIEF_BENDS.y, g.y));
    if (rock <= 0.0) {
        return out;
    }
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
