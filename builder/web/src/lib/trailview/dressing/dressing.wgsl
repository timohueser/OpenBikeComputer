// The dressing of the ground: herds and rocks placed by the ground's material on the GPU each frame,
// with no stored position. A place comes from hashes of whole world cells, so an animal or a rock
// stands at the same place at every distance and on every load.
//
// Herds: one workgroup per herd cell of HERD_SHIFT. A cell holds the groups of each herd of the region
// at its middle, as many per area as the pack's groups per eye's circle of 400 m; a group stands where
// its middle's material is one that the herd grazes, its animals about it on such material too.
// Rocks: one thread per point of the grid of rocks.wgsl. Stones: one thread per point of a finer grid about the eye.
// #include ../terrain/drawn-mesh.wgsl
// #include rocks.wgsl
// #include ../ground/look.wgsl
// #include ../instances/emit.wgsl

struct Dressing {
    // The window of herd cells and of rock points: the first, in cells of the world, and a side.
    herd_origin: vec2i,
    herd_side: u32,
    rock_side: u32,
    rock_origin: vec2i,
    // The first of the rock models: SLABS slabs, then as many boulders.
    rock_model: u32,
    // The window of stone points: a side, and the first in points of the world.
    stone_side: u32,
    // Herds stand within this many metres.
    herd_reach: f32,
    unused2: f32,
    stone_origin: vec2i,
    // The showroom of dressing.ts, which stands its animals and trees in place of the herds: its middle in world
    // units, its models, and the first of their entries in `herds`.
    show_origin: vec2i,
    show_count: u32,
    show_first: u32,
}

// A herd of a region, as dressing.ts writes it: its first model, its coats (low 16 bits) and poses (high 16 bits),
// its groups per eye's circle, its breed's height, its animals per group, and the materials that it grazes as bits of
// their codes. Its models are each coat in each pose. A showroom entry holds its model, its yaw in `groups` and its
// offset from the showroom's middle in metres east and north in `size`.
struct Herd {
    model: u32,
    looks: u32,
    groups: f32,
    height: f32,
    size: vec2f,
    grazes: vec2u,
}

@group(0) @binding(8) var<uniform> dressing: Dressing;
@group(0) @binding(9) var<storage, read> herds: array<Herd>;

// Units along a herd cell edge: about 420 m at 47° N.
const HERD_SHIFT: u32 = 14u;
// Herds per region, groups of a herd per cell at most, and the area of an eye's circle of 400 m.
const HERDS: u32 = 4u;
const GROUPS: u32 = 3u;
const CIRCLE_M2: f32 = 502655.0;
// A group of 8 spreads over SPREAD_M; nothing stands within CLEAR_M of the eye.
const SPREAD_M: f32 = 14.0;
const CLEAR_M: f32 = 6.0;
// Rocks: their kinds.
const SLABS: u32 = 3u;
// Things keep this far off a road, a path or a track.
const ROAD_CLEAR_M: f32 = 1.0;

var<workgroup> cell_region: u32;

@compute @workgroup_size(64)
fn herds_of(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) lane: u32) {
    if (dressing.show_count > 0u) {
        if (all(group.xy == vec2u(0u))) {
            for (var i = lane; i < dressing.show_count; i += 64u) {
                let h = herds[dressing.show_first + i];
                let at = dressing.show_origin + vec2i(round(vec2f(h.size.x, -h.size.y) / surface.unit));
                let s = lod_space(vec2f(at - surface.anchor));
                let ground = stand_height(s, at);
                if (known(ground)) {
                    emit(h.model, s, ground, h.height, h.groups, 1.0, 1.0, 1.0);
                }
            }
        }
        return;
    }
    let cell = dressing.herd_origin + vec2i(group.xy);
    let size = 1 << HERD_SHIFT;
    let corner = cell << vec2u(HERD_SHIFT);
    if (lane == 0u) {
        cell_region = finest_cell(lod_space(vec2f(corner - surface.anchor) + 0.5 * f32(size))).b;
    }
    let region = workgroupUniformLoad(&cell_region);
    if (region == NO_CELL.b) {
        return;
    }
    let area = f32(size) * f32(size) * surface.unit * surface.unit;
    for (var k = 0u; k < HERDS; k++) {
        let herd = herds[region * HERDS + k];
        if (herd.groups <= 0.0) {
            break;
        }
        let expected = herd.groups * area / CIRCLE_M2;
        for (var g = 0u; g < GROUPS; g++) {
            let h = mix_bits3(cell.x, cell.y, 16u * k + g);
            if (unit_float(h) >= expected - f32(g)) {
                break;
            }
            let middle = corner + vec2i(vec2f(unit_float(mix_bits(h + 1u)), unit_float(mix_bits(h + 2u))) * f32(size));
            let centre = lod_space(vec2f(middle - surface.anchor));
            if (length(centre) > dressing.herd_reach || !holds(herd.grazes, finest_cell(centre).r)) {
                continue;
            }
            let count = u32(herd.size.x + unit_float(mix_bits(h + 3u)) * (herd.size.y - herd.size.x + 1.0));
            let spread = SPREAD_M * sqrt(max(f32(count), 8.0) / 8.0) / surface.unit;
            for (var i = lane; i < count; i += 64u) {
                let a = mix_bits(h ^ (i * 2654435761u));
                let at = middle + vec2i((vec2f(unit_float(mix_bits(a + 5u)), unit_float(mix_bits(a + 6u))) - 0.5) * spread);
                let s = lod_space(vec2f(at - surface.anchor));
                if (length(s) < CLEAR_M || !holds(herd.grazes, finest_cell(s).r) || kept_off(s, ROAD_CLEAR_M)) {
                    continue;
                }
                let ground = stand_height(s, at);
                if (!known(ground)) {
                    continue;
                }
                // Most of a group wears the breed's first coat; the poses come about as often each.
                let coats = herd.looks & 0xffffu;
                let poses = herd.looks >> 16u;
                let coat = select(1u + mix_bits(a + 7u) % max(coats - 1u, 1u), 0u, unit_float(mix_bits(a + 8u)) < 0.6 || coats == 1u);
                let pose = mix_bits(a + 12u) % poses;
                emit(herd.model + coat * poses + pose, s, ground, herd.height * (0.85 + 0.3 * unit_float(mix_bits(a + 9u))),
                    6.2831853 * unit_float(mix_bits(a + 10u)), 1.0, 0.92 + 0.16 * unit_float(mix_bits(a + 11u)), 1.0);
            }
        }
    }
}

@compute @workgroup_size(8, 8)
fn rocks_of(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= vec2u(dressing.rock_side))) {
        return;
    }
    let point = dressing.rock_origin + vec2i(id.xy);
    let h = rock_hash(point);
    let at = rock_at(point, h);
    let s = lod_space(vec2f(at - surface.anchor));
    let d = length(s);
    if (d > ROCK_REACH_M || d < CLEAR_M) {
        return;
    }
    // The cheap tests first: the view on the level's ground, then the ground's rules, then the slope.
    let coarse = units_height(at, u32(ceil(lod(s))));
    if (!known(coarse) || !visible(render_at(s, coarse), 2.0 * ROCK_HEIGHT_M.y)) {
        return;
    }
    let cell = cell_at(s, u32(ceil(lod(s))));
    let pick = rock_pick(h, rock_side(point.y));
    if (rock_kept(pick, rock_densities(cell, -1.0)) <= 0.0) {
        return;
    }
    let n = drawn_normal(s);
    let slope = sqrt(max(1.0 - n.z * n.z, 0.0)) / max(n.z, 0.1);
    let scale = rock_kept(pick, rock_densities(cell, slope));
    // Snow covers the loose stones as it does the low plants; the outcrop rocks stand out of it.
    if (scale <= 0.0 || (scale < 1.0 && unit_float(mix_bits(h + 11u)) < snow_at(s))) {
        return;
    }
    let ground = stand_height(s, at);
    if (!known(ground)) {
        return;
    }
    // The distance and the end of the instances' tier (tier_end of emit.wgsl), the same in the eye's
    // view and the sun's. A rock under half a pixel tall shows nothing, yet takes a slot of the pool and
    // shimmers.
    let far = length(render_at(s, ground));
    let tall = rock_height(h) * scale;
    if (far > rock_end(ROCK_REACH_M * params.detail, h) || tall < 0.5 * frame.pixel * far) {
        return;
    }
    let shape = select(SLABS + mix_bits(h + 4u) % SLABS, mix_bits(h + 5u) % SLABS, rock_slab(h));
    stand_rock(shape, s, cell, ground, ROAD_CLEAR_M, tall, rock_yaw(h), 0.85 + 0.3 * unit_float(mix_bits(h + 9u)));
}

// Emits a rock model of `shape` (SLABS slabs, then boulders) on ground of `cell` (cell_at at the level of `s`), tied
// to the colour of the ground under it (rock_colour) in the same page as `cell`.
fn stand_rock(shape: u32, s: vec2f, cell: vec4u, z: f32, clear: f32, tall: f32, yaw: f32, tint: f32) {
    let model = model_slot(dressing.rock_model + shape);
    if (model == NO_SLOT || kept_off(s, max(clear, models[model].spread * tall))) {
        return;
    }
    let colour = rock_colour(cell, albedo_held(held_at(s, u32(ceil(lod(s))))));
    emit_tree(model, s, z, tall, yaw, 1.0, tint, 1.0, 0.0, 0.0, pick_of(yaw, tall), 0.0, colour, 0.0);
}

// Stones: a point of a grid of STONE_SHIFT keeps a stone by the stones share of its material, in stretches of more and
// fewer stones. Most are pebbles: the number of stones taller than t falls with t³, from STONE_MIN_M to STONE_MAX_M,
// one in four a flat stone. A stone stands within STONE_SIGHT times its height of the eye and STONE_REACH_M at most,
// as dressing.ts sizes the window, and shrinks away over the outer quarter of that.
const STONE_SHIFT: u32 = 3u;
const STONE_REACH_M: f32 = 45.0;
const STONE_SIGHT: f32 = 150.0;
const STONE_MIN_M: f32 = 0.028;
const STONE_MAX_M: f32 = 0.35;
// Stones per square metre at the stones share 1.
const STONES_M2: f32 = 22.0;
// The ground steeper than this normal holds no stones.
const STONE_STEEPEST_Z: f32 = 0.76;

@compute @workgroup_size(8, 8)
fn stones_of(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= vec2u(dressing.stone_side))) {
        return;
    }
    let point = dressing.stone_origin + vec2i(id.xy);
    let h = mix_bits3(point.x, point.y, 91u);
    let tall = min(STONE_MIN_M * pow(max(1.0 - unit_float(mix_bits(h + 7u)), 1e-4), -1.0 / 3.0), STONE_MAX_M);
    let at = (point << vec2u(STONE_SHIFT)) + vec2i(vec2f(unit_float(mix_bits(h + 1u)), unit_float(mix_bits(h + 2u))) * f32(1 << STONE_SHIFT));
    let s = lod_space(vec2f(at - surface.anchor));
    let d = length(s);
    let end = min(STONE_REACH_M, STONE_SIGHT * tall) * params.detail;
    if (d > end || d < 0.4) {
        return;
    }
    let cell = cell_at(s, u32(ceil(lod(s))));
    // A stone point's cell, as rock_side gives a rock point's.
    let side = rock_side(point.y >> (ROCK_SHIFT - STONE_SHIFT)) / f32(1 << (ROCK_SHIFT - STONE_SHIFT));
    let share = rule(cell.b, slot_traits() + i32(cell.r)).a * (0.45 + 1.1 * stone_stretch(s)) * STONES_M2 * side * side;
    if (unit_float(mix_bits(h + 3u)) > share || unit_float(mix_bits(h + 11u)) < snow_at(s)) {
        return;
    }
    let coarse = units_height(at, u32(ceil(lod(s))));
    if (!known(coarse) || !visible(render_at(s, coarse), 1.0) || drawn_normal(s).z < STONE_STEEPEST_Z) {
        return;
    }
    let ground = stand_height(s, at);
    if (!known(ground)) {
        return;
    }
    let slab = unit_float(mix_bits(h + 6u)) < 0.25;
    let shape = select(SLABS + mix_bits(h + 4u) % SLABS, mix_bits(h + 5u) % SLABS, slab);
    let size = tall * smoothstep(end, 0.75 * end, d) * select(1.0, 0.45, slab);
    stand_rock(shape, s, cell, ground, 0.3, size, rock_yaw(h), 0.75 + 0.5 * unit_float(mix_bits(h + 9u)));
}

// Stretches of more and fewer stones about 2^11 units across (52 m at 47° N), 0 to 1: the bilinear of hashes of whole
// cells, the same from every level.
fn stone_stretch(s: vec2f) -> f32 {
    let a = units_of(s) + vec2f(surface.anchor & vec2i(2047));
    let cell = (surface.anchor >> vec2u(11u)) + vec2i(floor(a / 2048.0));
    let f = fract(a / 2048.0);
    let w = f * f * (3.0 - 2.0 * f);
    let c = vec4f(unit_float(mix_bits3(cell.x, cell.y, 55u)), unit_float(mix_bits3(cell.x + 1, cell.y, 55u)),
        unit_float(mix_bits3(cell.x, cell.y + 1, 55u)), unit_float(mix_bits3(cell.x + 1, cell.y + 1, 55u)));
    return mix(mix(c.x, c.y, w.x), mix(c.z, c.w, w.x), w.y);
}
