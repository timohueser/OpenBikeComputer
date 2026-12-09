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
    // South, north, west and east of the point, then the point, through one call of stored_base: a phone's compiler
    // inlines every call, and the height shaders have a budget (tools/check_height_shaders.mjs). The point comes last:
    // its weights smooth as far as the slope that its neighbours show is a wall's.
    var around: array<f32, 5>;
    let span = f32(RELIEF_REACH) * surface.unit;
    // The rise per metre east and south, and how far that is a wall's.
    var grad = vec2f(0.0);
    var steep = 0.0;
    var whole = true;
    for (var i = select(0, 4, level >= RELIEF_FROM && ROCK_MODE != 0u); i >= 0; i--) {
        let step = vec2i(i32(i == 1) - i32(i == 2), i32(i == 4) - i32(i == 3)) * RELIEF_REACH;
        if (i == 0 && whole) {
            grad = vec2f(around[1] - around[2], around[4] - around[3]) / (2.0 * span);
            steep = smoothstep(RELIEF_SLOPES.x, RELIEF_SLOPES.y, length(grad));
        }
        around[i] = stored_base(u + step, top, RP_SMOOTH * steep);
        whole = whole && known(around[i]);
    }
    let h = around[0];
    // The bend: how far the ground stands above the mean of its four neighbours, per metre of reach. A face has none.
    let bend = (4.0 * h - around[1] - around[2] - around[3] - around[4]) / span;
    let rock = steep * (1.0 - smoothstep(RELIEF_BENDS.x, RELIEF_BENDS.y, bend));
    if (!whole || rock <= 0.0) {
        return h;
    }
    //-cut{ develop's gullies: not in a real version.
    if (ROCK_MODE != 2u) {
        let slope = length(grad);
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
    //-cut}
    return eroded(u, h, grad, rock, level);
}

// The prototype's erosion (ROCK_MODE 2), after the idea of Rune Skovbo Johansen's erosion filter: gullies as stripes down
// the fall line, in sizes that each read the slope of the ones before. Own code.
//
// The settings, which `rp=name:value,…` in the address replaces (gpu/rock-mode.ts). The depth of a gully as a share of its
// spacing, per unit of slope; how far a size's own slope turns the fall line of the next; how round a rib's crest and a
// gully's floor are (0: straight sides); the side of a cell in spacings, as a power of two.
const RP_DEPTH: f32 = 0.07;
// How far a wall's heights are smoothed across the stored grid, 0 to 1. Only the prototype smooths: gpu/rock-mode.ts
// writes 0 in the other modes.
const RP_SMOOTH: f32 = 1.0;
const RP_BRANCH: f32 = 2.0;
const RP_ROUND: f32 = 0.3;
const RP_CELL: f32 = 1.0;
// The strength of the ledges, from 0 (none) to about 0.5.
const RP_LEDGE: f32 = 0.0;
// The finest level that draws. A size cuts its gullies as far below the stored ground as its ribs stand above it, so
// the wall keeps its place, and a coarser page that lacks the size holds its mean.
const ERODE_FINEST: u32 = 18u;

fn erode_hash(c: vec2i, seed: u32) -> f32 {
    var h = (bitcast<u32>(c.x) * 0x9e3779b1u) ^ (bitcast<u32>(c.y) * 0x85ebca77u) ^ (seed * 0xc2b2ae3du);
    h ^= h >> 15u;
    h *= 0x2c1b3c6du;
    h ^= h >> 12u;
    h *= 0x297a2d39u;
    h ^= h >> 15u;
    return f32(h >> 8u) / 16777216.0;
}

// The stored ground `h` at world units `u`, cut by the gullies of each size from RELIEF_FROM to `level`. `grad` is the
// ground's rise per metre east and south, `rock` how far the ground is steep rock. A size's gullies are spaced 16 texels
// of its level, as far as its mesh can draw; each is one thing in the world, the same from every level that holds it.
// A gully only cuts: the crest of a rib is the stored ground.
fn eroded(u: vec2i, h: f32, grad: vec2f, rock: f32, level: u32) -> f32 {
    let steep = min(length(grad), RELIEF_STEEPEST);
    // The depth of a gully as a share of its spacing here.
    let deep = RP_DEPTH * steep * rock;
    var g = grad;
    var out = h;
    for (var m = RELIEF_FROM; m <= min(level, ERODE_FINEST); m++) {
        let k = 26u - m;
        // Cells of a lattice in the world, each with a stripe pattern of its own phase about its corner: the stripes of the
        // four corners about a point blend, so a turn of the fall line shears no stripe far from its corner.
        let kc = k + u32(RP_CELL);
        let f = vec2f(u & vec2i((1 << kc) - 1)) / f32(1u << kc);
        let w = f * f * (3.0 - 2.0 * f);
        let across = vec2f(-g.y, g.x) / max(length(g), 1e-6);
        var v = vec2f(0.0);
        for (var i = 0; i < 4; i++) {
            let o = vec2i(i & 1, i >> 1);
            let share = abs(vec2f(1 - o) - w);
            let phase = 6.2831853 * (dot(f - vec2f(o), across) * f32(1u << u32(RP_CELL)) + erode_hash((u >> vec2u(kc)) + o, m));
            v += share.x * share.y * vec2f(cos(phase), sin(phase));
        }
        // Stripes that disagree cancel: past half strength the blend counts as whole, below it the gullies end or fork.
        let whole = min(2.0 * length(v), 1.0);
        let c = v.x / max(length(v), 1e-6);
        // From the crest of a rib to the floor of a gully, with straight sides (the angle) or rounded ones (the cosine):
        // as far above the stored ground as below it.
        out -= deep * f32(1u << k) * surface.unit * whole * (mix(acos(clamp(c, -1.0, 1.0)) / 3.14159265, 0.5 - 0.5 * c, RP_ROUND) - 0.5);
        // The slope of this size's gullies across the fall line turns the fall line of the finer sizes into them. By the
        // side of the gully alone, so a finer gully runs straight into it.
        g -= across * (RP_BRANCH * 2.0 * deep * whole * sign(v.y));
        //-cut{ a rough idea, not in a real version.
        // Ledges, an option: the wall in beds, each a band of height that stands a little flatter in its middle and
        // steeper between, as beds of differing hardness wear. A band is as high as the wall rises over this size's
        // spacing, so the mesh can draw it; noise bends the bands, and each has a strength of its own.
        if (RP_LEDGE > 0.0) {
            let band = f32(1u << k) * surface.unit * max(steep, 1.0);
            let z = out / band + 1.5 * (relief_noise(u, k + 3u, 900 + i32(m)) - 0.5);
            let part = z - floor(z);
            out += RP_LEDGE * band * rock * erode_hash(vec2i(i32(floor(z)), 7), m) * (part - smoothstep(0.25, 0.75, part));
        }
        //-cut}
    }
    return out;
}
