// Ground plants and shrubs about the eye, placed on the GPU each frame from the ground and the packs,
// as the prototype's nearfield.ts placed them: ground plants on a jittered grid of about 0.8 m within
// GROUND_M, all of them within FULL_M and a share of them farther, larger; shrubs on a jittered grid of
// about 6.5 m within SHRUB_M on shrub land, and a third as many on bare land. The grids are world
// cells, so a plant stays where it stands as the eye moves. A plant reads the finest ground pages
// only, so a page that arrives adds plants but changes none. Each plant comes and goes by its own
// hash and shrinks away over a short way rather than pops, so a still view draws each plant whole.
// #include ../terrain/drawn-mesh.wgsl
// #include ../ground/look.wgsl
// #include ../instances/emit.wgsl
// #include clearing.wgsl

struct Plants {
    // Per grid the first world cell of its window and its cells a side (0: no dispatch): the ground
    // plants and the shrubs.
    ground: vec4i,
    shrubs: vec4i,
    // The eye's height above the ground in metres.
    above: f32,
}

// Per material code (4 to a vec4) its cover, as COVER_ORDER of ground/rules.ts, and at bit 16 the
// share of its cover's shrubs that stand on it in 255ths.
// Then per region REGION_WORDS vec4: its ground plants, two vec4 each, then its shrubs.
// A ground plant: the first of its SEEDS models; CLUMPED and the salt of its stands at bit 16; its
// share (bits of an f32); its heights in metres (f16 pair); then the materials that it grows on as bits
// of their codes. A shrub: its model; its elevation band (f16 pair); its weight (bits of an f32); its
// heights (f16 pair). A model of NO_PLANT ends a list.
struct Data {
    covers: array<vec4u, 16>,
    regions: array<vec4u>,
}

@group(0) @binding(8) var<storage, read> data: Data;
@group(0) @binding(9) var<uniform> plants: Plants;

// Units along a cell of the ground plants' grid and the shrubs' grid: 0.8 m and 6.5 m at 47° N.
const GROUND_UNITS: i32 = 32;
const SHRUB_UNITS: i32 = 256;
// The reaches, and the ways over which the ground plants and the shrubs thin out before them.
const GROUND_M: f32 = 60.0;
const GROUND_EDGE_M: f32 = 10.0;
const SHRUB_M: f32 = 500.0;
const SHRUB_EDGE_M: f32 = 60.0;
const FULL_M: f32 = 20.0;
// A plant grows from nothing over this share of its keep (grown).
const GROW: f32 = 0.15;
// The eye stands clear of each ground plant by CLEAR_M plus up to CLEAR_SPREAD_M by its hash; shrubs
// keep their crowns clear of it as the forest's trees (clearing.wgsl).
const CLEAR_M: f32 = 0.8;
const CLEAR_SPREAD_M: f32 = 1.0;
// The share of the shrub land's grid points that take a shrub.
const SHRUB_SHARE: f32 = 0.5;
// A shrub on a wall of rock stands no taller than this: one that roots in a wall is a stunted one.
const WALL_PLANT_M: f32 = 3.0;
// The shapes of a ground plant, as PLANT_SEEDS of the prototype.
const SEEDS: u32 = 3u;
const SLOTS: u32 = 16u;
const REGION_WORDS: u32 = 3u * SLOTS;
const CLUMPED: u32 = 1u;
const NO_PLANT: u32 = 0xffffu;

fn plant_hash(cell: vec2i, salt: u32) -> f32 {
    return unit_float(mix_bits3(cell.x, cell.y, salt));
}

fn cover_of(material: u32) -> u32 {
    return data.covers[material / 4u][material % 4u];
}

// The share 0 to 1 of its size that a plant takes, which stands where its hash `h` lies below `keep`:
// it grows from nothing over GROW of the keep, and at a keep of 1 every plant stands whole.
fn grown(keep: f32, h: f32) -> f32 {
    return clamp((keep * (1.0 + GROW) - h) / GROW, 0.0, 1.0);
}

// Wavy patches 0 to 1, a few tens of metres across, other ones per salt: the prototype's patchAt.
fn stand_of(u: vec2i, salt: f32) -> f32 {
    let p = vec2f(u & vec2i(0xfffff)) * surface.unit;
    return 0.5 + 0.25 * (sin(p.x / 13.0 + salt) * sin(p.y / 17.0 - 1.7 * salt) + sin((p.x + p.y) / 23.0 + 2.3 * salt) * sin((p.x - p.y) / 19.0 + salt));
}

// Whether a point may show, before its ground is known: about the ground under the eye, within a
// slope of 35° from it.
fn roughly_visible(s: vec2f, d: f32) -> bool {
    return visible(render_at(s, frame.eye - surface.above), 0.7 * d + 10.0);
}

// The point of a grid cell: its corner and a jitter of up to the cell.
fn grid_point(cell: vec2i, units: i32) -> vec2i {
    return cell * units + vec2i(vec2f(plant_hash(cell, 1u), plant_hash(cell, 2u)) * f32(units));
}

// Neighbours sometimes draw from the same seed, keeping the pack's odds for each species.
// Spread the edges of a six-cell patch over three cells with the plant's own jitter.
fn patch_cell(u: vec2i, units: i32) -> vec2i {
    let jitter = u & vec2i(units - 1);
    return (u + 3 * jitter) / (6 * units);
}

// Metres from the eye to a point of LOD space on the ground about the eye's own.
fn reach_of(s: vec2f) -> f32 {
    return length(vec3f(s, plants.above));
}

@compute @workgroup_size(8, 8)
fn ground_plants(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= vec2u(u32(plants.ground.z)))) {
        return;
    }
    let cell = plants.ground.xy + vec2i(id.xy);
    let u = grid_point(cell, GROUND_UNITS);
    let s = lod_space(vec2f(u - surface.anchor));
    let d = reach_of(s);
    if (d > GROUND_M || d < CLEAR_M + CLEAR_SPREAD_M * plant_hash(cell, 8u) || !roughly_visible(s, length(s))) {
        return;
    }
    // Past FULL_M a share of the plants stands, a little larger: from afar the count shows less than the cost.
    let thin = select(max(0.3, FULL_M / d), 1.0, d < FULL_M);
    let size = grown(thin * smoothstep(GROUND_M, GROUND_M - GROUND_EDGE_M, d), plant_hash(cell, 3u));
    if (size <= 0.0) {
        return;
    }
    let t = finest_texel(s);
    if (t.z < 0) {
        return;
    }
    let ground = cell_codes(t.xy, t.z);
    if ((ground.b + 1u) * REGION_WORDS > arrayLength(&data.regions)) {
        return;
    }
    let region = ground.b * REGION_WORDS;
    let neighbours = patch_cell(u, GROUND_UNITS);
    let source = select(cell, neighbours, plant_hash(cell, 26u) < 0.45);
    // The rarer plants come first in the list, so the common one does not take every spot.
    var pick = NO_PLANT;
    var plant = vec4u(0u);
    for (var k = 0u; k < SLOTS; k++) {
        let p = data.regions[region + 2u * k];
        if ((p.x & 0xffffu) == NO_PLANT) {
            break;
        }
        let grows = holds(data.regions[region + 2u * k + 1u].xy, ground.r);
        let share = bitcast<f32>(p.z) * select(1.0, 2.5 * smoothstep(0.55, 0.7, stand_of(u, f32(p.y >> 16u))), (p.y & CLUMPED) != 0u);
        if (grows && plant_hash(source, 10u + k) < share) {
            pick = p.x & 0xffffu;
            plant = p;
            break;
        }
    }
    // Snow covers the share of the ground plants that it lies on.
    if (pick == NO_PLANT || plant_hash(cell, 7u) < snow_at(s)) {
        return;
    }
    let heights = unpack2x16float(plant.w);
    let vigour = plant_hash(neighbours, 27u);
    let growth = mix(plant_hash(cell, 4u), vigour, 0.6);
    let height = mix(heights.x, heights.y, growth) / sqrt(sqrt(thin)) * size;
    let seed = mix_bits3(source.x, source.y, 28u) % SEEDS;
    let model = model_slot(pick + seed);
    if (model == NO_SLOT || kept_off(s, max(0.3, models[model].spread * height))) {
        return;
    }
    let stood = stand_ground(s, u);
    let h = stood.x;
    if (!known(h)) {
        return;
    }
    // A wall of rock holds no ground plants.
    if (plant_hash(cell, 9u) < wall_share(t, stood.y)) {
        return;
    }
    let yaw = 6.2831853 * plant_hash(cell, 5u);
    let tint = 0.8 + 0.2 * (vigour + plant_hash(cell, 6u));
    // Bury the downhill edge of the tuft's foot on sloping ground.
    let root = h - height * 0.1 * min(stood.y, 1.0);
    emit_tree(model, s, root, height, yaw, 1.0, tint, 1.0, 0.0, 0.0, pick_of(yaw, height), 0.0, ground_albedo(t), h);
}

@compute @workgroup_size(8, 8)
fn shrubs(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= vec2u(u32(plants.shrubs.z)))) {
        return;
    }
    let cell = plants.shrubs.xy + vec2i(id.xy);
    let u = grid_point(cell, SHRUB_UNITS);
    let s = lod_space(vec2f(u - surface.anchor));
    let d = reach_of(s);
    if (d > SHRUB_M || !roughly_visible(s, length(s))) {
        return;
    }
    let t = finest_texel(s);
    if (t.z < 0) {
        return;
    }
    let ground = cell_codes(t.xy, t.z);
    if ((ground.b + 1u) * REGION_WORDS > arrayLength(&data.regions)) {
        return;
    }
    let material = cover_of(ground.r);
    let cover = material & 255u;
    // Bare ground is mostly "bare or sparse vegetation": scattered shrubs, a third as dense.
    let share = select(select(0.0, SHRUB_SHARE / 3.0, cover == COVER_BARE), SHRUB_SHARE, cover == COVER_SHRUB) * f32((material >> 16u) & 255u) / 255.0;
    let size = grown(smoothstep(SHRUB_M, SHRUB_M - SHRUB_EDGE_M, d), plant_hash(cell, 9u));
    if (plant_hash(cell, 3u) > share || size <= 0.0) {
        return;
    }
    let stood = stand_ground(s, u);
    let h = stood.x;
    if (!known(h)) {
        return;
    }
    // Shrubs keep to their elevation band, where any shrub fits there; then by weight.
    let region = ground.b * REGION_WORDS + 2u * SLOTS;
    var total = vec2f(0.0);
    for (var k = 0u; k < SLOTS; k++) {
        let p = data.regions[region + k];
        if ((p.x & 0xffffu) == NO_PLANT) {
            break;
        }
        let band = unpack2x16float(p.y);
        total += bitcast<f32>(p.z) * vec2f(f32(h >= band.x && h <= band.y), 1.0);
    }
    let banded = total.x > 0.0;
    let source = select(cell, patch_cell(u, SHRUB_UNITS), plant_hash(cell, 26u) < 0.55);
    var left = plant_hash(source, 7u) * select(total.y, total.x, banded);
    var pick = vec4u(NO_PLANT);
    for (var k = 0u; k < SLOTS; k++) {
        let p = data.regions[region + k];
        if ((p.x & 0xffffu) == NO_PLANT) {
            break;
        }
        let band = unpack2x16float(p.y);
        if (!banded || (h >= band.x && h <= band.y)) {
            pick = p;
            left -= bitcast<f32>(p.z);
            if (left < 0.0) {
                break;
            }
        }
    }
    let model = model_slot(pick.x & 0xffffu);
    if (model == NO_SLOT) {
        return;
    }
    // A shrub that roots in a wall of rock is a stunted one.
    let heights = unpack2x16float(pick.w);
    let tall = mix(heights.x, heights.y, plant_hash(cell, 4u));
    let height = min(tall, mix(tall, WALL_PLANT_M, wall_share(t, stood.y))) * size;
    let m = models[model];
    let low = h + height * max(m.crown, 0.0);
    if (crown_off(s, m.spread * height) || crown_distance(s, low, h + height, m.spread * height) < EYE_CLEAR_M + EYE_CLEAR_SPREAD_M * plant_hash(cell, 8u)) {
        return;
    }
    let yaw = 6.2831853 * plant_hash(cell, 5u);
    // The pick comes from the cell, not from the height, which shrinks near the reach: a tree's phase stays.
    emit_tree(model, s, h, height, yaw, 1.0, 0.88 + 0.24 * plant_hash(cell, 6u), 1.0, 0.0, stood.y, plant_hash(cell, 10u), snow_at(s), ground_albedo(t), h);
}
