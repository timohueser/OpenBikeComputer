// The relief of steep rock, in the heights. The ground data holds a wall as a ramp on its grid of 6.5 m, whose texels
// would show as ribs: here the wall is smoothed across that grid and eroded, subtly, with gullies down its fall line.
// The mesh, its normals and all that stands on the ground read the same form.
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
// Past the steepest slope a gully grows no deeper.
const RELIEF_STEEPEST: f32 = 3.0;

// The ground at world units `u` as a page of `level` holds it before the stamps: the bicubic of the stored pages from
// `top` down, smoothed across their grid as far as the ground is a wall, and on steep rock eroded (eroded). The
// erosion fades where the ground bends over a crest, a summit or a brink, which keep their outline.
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
    for (var i = select(0, 4, level >= RELIEF_FROM); i >= 0; i--) {
        let step = vec2i(i32(i == 1) - i32(i == 2), i32(i == 4) - i32(i == 3)) * RELIEF_REACH;
        if (i == 0 && whole) {
            grad = vec2f(around[1] - around[2], around[4] - around[3]) / (2.0 * span);
            steep = smoothstep(RELIEF_SLOPES.x, RELIEF_SLOPES.y, length(grad));
        }
        around[i] = stored_base(u + step, top, steep);
        whole = whole && known(around[i]);
    }
    let h = around[0];
    // The bend: how far the ground stands above the mean of its four neighbours, per metre of reach. A face has none.
    let bend = (4.0 * h - around[1] - around[2] - around[3] - around[4]) / span;
    let rock = steep * (1.0 - smoothstep(RELIEF_BENDS.x, RELIEF_BENDS.y, bend));
    if (!whole || rock <= 0.0) {
        return h;
    }
    return eroded(u, h, grad, rock, level);
}

// The erosion, after the idea of Rune Skovbo Johansen's erosion filter: gullies as stripes down the fall line, in
// sizes that each read the slope of the ones before. Own code.
//
// The depth of a gully as a share of its spacing, per unit of slope; how far a size's own slope turns the fall line of
// the next; how round a rib's crest and a gully's floor are (0: straight sides).
const ERODE_DEPTH: f32 = 0.07;
const ERODE_BRANCH: f32 = 2.0;
const ERODE_ROUND: f32 = 0.3;
// The finest level that draws.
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

// The stored ground `h` at world units `u`, eroded by the gullies of each size from RELIEF_FROM to `level`. `grad` is
// the ground's rise per metre east and south, `rock` how far the ground is steep rock. A size's gullies are spaced 16
// texels of its level, as far as its mesh can draw; each is one thing in the world, the same from every level that
// holds it. A size cuts its gullies as far below the stored ground as its ribs stand above it, so the wall keeps its
// place, and a coarser page that lacks the size holds its mean. A size moves the ground at most half its depth on the
// steepest slope up or down: `reliefReach` of pages.ts widens a page's range of heights by that (EROSION holds the
// constants).
fn eroded(u: vec2i, h: f32, grad: vec2f, rock: f32, level: u32) -> f32 {
    let steep = min(length(grad), RELIEF_STEEPEST);
    // The depth of a gully as a share of its spacing here.
    let deep = ERODE_DEPTH * steep * rock;
    var g = grad;
    var out = h;
    for (var m = RELIEF_FROM; m <= min(level, ERODE_FINEST); m++) {
        let k = 26u - m;
        // Cells of two spacings in the world, each with a stripe pattern of its own phase about its corner: the stripes
        // of the four corners about a point blend, so a turn of the fall line shears no stripe far from its corner.
        let kc = k + 1u;
        let f = vec2f(u & vec2i((1 << kc) - 1)) / f32(1u << kc);
        let w = f * f * (3.0 - 2.0 * f);
        let across = vec2f(-g.y, g.x) / max(length(g), 1e-6);
        var v = vec2f(0.0);
        for (var i = 0; i < 4; i++) {
            let o = vec2i(i & 1, i >> 1);
            let share = abs(vec2f(1 - o) - w);
            let phase = 6.2831853 * (dot(f - vec2f(o), across) * 2.0 + erode_hash((u >> vec2u(kc)) + o, m));
            v += share.x * share.y * vec2f(cos(phase), sin(phase));
        }
        // Stripes that disagree cancel: past half strength the blend counts as whole, below it the gullies end or fork.
        let whole = min(2.0 * length(v), 1.0);
        let c = v.x / max(length(v), 1e-6);
        // From the crest of a rib to the floor of a gully, with straight sides (the angle) or rounded ones (the cosine):
        // as far above the stored ground as below it.
        out -= deep * f32(1u << k) * surface.unit * whole * (mix(acos(clamp(c, -1.0, 1.0)) / 3.14159265, 0.5 - 0.5 * c, ERODE_ROUND) - 0.5);
        // The slope of this size's gullies across the fall line turns the fall line of the finer sizes into them. By the
        // side of the gully alone, so a finer gully runs straight into it.
        g -= across * (ERODE_BRANCH * 2.0 * deep * whole * sign(v.y));
    }
    return out;
}
