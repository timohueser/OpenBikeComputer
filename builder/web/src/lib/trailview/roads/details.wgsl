// The looks of what stands beside a road (details.ts): galvanised rails on posts, delineators and masonry walls.
// way_look of looks.wgsl calls it.
// #include ../ground/look.wgsl
// #include looks.wgsl
// #include ../structures/concrete.wgsl

// As MAT of section.ts.
const MAT_RAIL: u32 = 40u;
const MAT_RAIL_POST: u32 = 41u;
const MAT_RAIL_BLOCK: u32 = 42u;
const MAT_DELI: u32 = 44u;
const MAT_DELI_BAND: u32 = 45u;
const MAT_REFLECTOR: u32 = 46u;
const MAT_WALL: u32 = 48u;
const MAT_CAP: u32 = 49u;
// A storey's shell of dark timber or of steel, a deck's top of planks across it and a railing of wood (plan/piece.wgsl):
// the colours of the decks of structures/bridges.ts, squared as structures.wgsl squares them.
const MAT_TIMBER: u32 = 51u;
const MAT_STEEL: u32 = 52u;
const MAT_PLANKS: u32 = 53u;
const MAT_WOOD: u32 = 54u;
const MAT_DECK: u32 = 55u;
const MAT_PIER: u32 = 56u;
const MAT_ABUTMENT: u32 = 57u;
const TIMBER: vec3f = vec3f(0.133, 0.071, 0.035);
const STEEL: vec3f = vec3f(0.084, 0.091, 0.098);
const PLANK: vec3f = vec3f(0.24, 0.13, 0.057);
// A plank's width along the deck, and the share of it that the gap to the next one takes.
const PLANK_M: f32 = 0.2;
const PLANK_GAP: f32 = 0.06;
// A stone of a wall: its cell along the ground and up. Stones lie flat.
const STONE_LONG_M: f32 = 0.267;
const STONE_HIGH_M: f32 = 0.125;
// The share of a stone that a pixel spans along the wall where its length starts to double: seen along a wall, stones
// merge along it long before they merge up it. Single stones flicker sooner than 2 pixels, measured on a walk beside the wall.
const STONE_FROM: f32 = 0.25;
// The share of a stone that a pixel spans up the wall where the stones start to fade, and where they have gone, by 1.5
// pixels. Chosen on `main-road-eye`: an earlier fade leaves a tall stretch of plain wall that reads as a second look.
const FADE_FROM: f32 = 0.4;
const FADE_TO: f32 = 0.67;
// The mean colour of the stones, the size of the patches of tone that stay past them, along the ground and up, and the
// width of the streaks that water leaves down a wall.
const RUBBLE_MEAN: vec3f = vec3f(0.33, 0.32, 0.30);
const RUBBLE_PATCH: vec2f = vec2f(5.0, 1.3);
const RUBBLE_STREAK_M: f32 = 0.9;
// The tilt of a stone's face against the wall's, and the fall of its face to its joints.
const STONE_TILT: f32 = 0.3;
const STONE_FALL: f32 = 0.7;
// The height of the damp foot of a wall.
const FOOT_M: f32 = 0.4;
// The turn of the stones' cells against the map: a wall along x or y then cuts them at many depths, with no rows of
// like stones.
const STONE_TURN: mat2x2f = mat2x2f(0.857, 0.515, -0.515, 0.857);

// Dave Hoskins' hash of a cell of space.
fn hash3(q: vec3f) -> vec3f {
    var p = fract(q * vec3f(0.1031, 0.1030, 0.0973));
    p += dot(p, p.yxz + 33.33);
    return fract((p.xxy + p.yxx) * p.zyx);
}

// The stone of rubble masonry at q (cell units): its hash, the gap to its edge and the way from its middle to the
// point (cell units). The stones fill space and a wall cuts them, so they go on around any bend of a wall, and the cut
// shows them large and small. A stone's middle keeps STONE_EDGE from its cell's faces: the eight cells about q then hold
// the two nearest middles wherever a joint shows, but for rare stones, and cost a third of the 27 that hold them always.
const STONE_EDGE: f32 = 0.2;

struct Stone {
    hash: vec3f,
    gap: f32,
    off: vec3f,
}

fn rubble_stone(q: vec3f) -> Stone {
    let i = floor(q - 0.5);
    // The squares of the two least distances.
    var d1 = 64.0;
    var d2 = 64.0;
    var id = i;
    var to = vec3f(0.0);
    for (var k = 0u; k < 8u; k++) {
        let cell = i + vec3f(vec3u(k, k >> 1u, k >> 2u) & vec3u(1u));
        let r = cell + STONE_EDGE + (1.0 - 2.0 * STONE_EDGE) * hash3(cell) - q;
        let d = dot(r, r);
        if (d < d1) {
            d2 = d1;
            d1 = d;
            id = cell;
            to = r;
        } else if (d < d2) {
            d2 = d;
        }
    }
    return Stone(hash3(id + 3.7), 0.5 * (sqrt(d2) - sqrt(d1)), -to);
}

// A wall's colour without its light, and the bump of its normal.
struct Rubble {
    colour: vec3f,
    bump: vec3f,
}

// Stones each of its own tone between a cool and a warm grey, each face tilted its own way and falling to its joints,
// which are dark and recessed and widen with `pixel`, the larger cells that a pixel spans: a thin joint would flicker,
// and so would a face that a pixel spans.
fn rubble_stones(q: vec3f, pixel: f32) -> Rubble {
    let c = rubble_stone(q);
    let tone = mix(vec3f(0.35, 0.345, 0.335), vec3f(0.45, 0.42, 0.37), c.hash.y) * (0.8 + 0.4 * c.hash.x);
    let rust = mix(vec3f(1.0), vec3f(1.1, 0.94, 0.78), step(0.88, c.hash.z));
    let joint = mix(0.35, 1.0, smoothstep(0.015 - pixel, 0.06 + pixel, c.gap));
    let bump = STONE_TILT * (c.hash - 0.5) + STONE_FALL * c.off * (1.0 - smoothstep(0.0, 0.18, c.gap));
    return Rubble(tone * rust * joint * (0.92 + 0.16 * noise(q.xz * 6.0 + q.y)), bump * (1.0 - smoothstep(0.1, 0.3, pixel)));
}

// Rubble masonry at p (world metres) by a pixel's two reaches on the wall, `foot` metres above the wall's foot. A wall
// seen along its length compresses one way only, so a stone lengthens by whole doublings, which hold what a pixel shows
// still as the eye moves, and keeps its height and its shape on the screen. Where a stone spans too few pixels up, it
// fades to the mean, and its bump goes with it: a bump that a pixel spans would flicker in the bands of the sunlight. The
// weather stays at any distance: patches of tone, streaks and a damp foot. Its noise is read by the map, which changes
// along a wall of any bearing: a streak runs straight down where the tone is light, and fades where a pixel spans it
// along the wall; a patch's place moves with the height.
fn rubble(p: vec3f, aw: f32, vw: f32, foot: f32) -> Rubble {
    let tone = noise(p.xy / RUBBLE_PATCH.x + vec2f(p.z, -p.z) / RUBBLE_PATCH.y) - 0.5;
    let streak = (noise(p.xy / RUBBLE_STREAK_M) - 0.5) * smoothstep(-0.2, 0.3, tone) * (1.0 - smoothstep(0.25, 0.5, aw / RUBBLE_STREAK_M));
    let damp = 1.0 - smoothstep(0.0, FOOT_M, foot + 0.3 * streak);
    let weather = (1.0 + 0.3 * tone) * (1.0 + 0.25 * streak) * (1.0 - 0.22 * damp);
    let up = vw / STONE_HIGH_M;
    let shown = 1.0 - smoothstep(FADE_FROM, FADE_TO, up);
    if (shown <= 0.0) {
        return Rubble(RUBBLE_MEAN * weather, vec3f(0.0));
    }
    let steps = log2(max(aw / (STONE_LONG_M * STONE_FROM), 1.0));
    let long = STONE_LONG_M * pow(2.0, floor(steps));
    let q = vec3f(STONE_TURN * p.xy / long, p.z / STONE_HIGH_M);
    var stones = rubble_stones(q, 0.5 * max(aw / long, up));
    let next = smoothstep(0.5, 1.0, steps - floor(steps));
    if (next > 0.0) {
        let far = rubble_stones(q * vec3f(0.5, 0.5, 1.0), 0.5 * max(0.5 * aw / long, up));
        stones = Rubble(mix(stones.colour, far.colour, next), mix(stones.bump, far.bump, next));
    }
    // The bump leaves the cells' axes for the world's.
    return Rubble(mix(RUBBLE_MEAN, stones.colour, shown) * weather, vec3f(transpose(STONE_TURN) * stones.bump.xy, stones.bump.z) * shown);
}

// The look of a face of a detail, of material `mat`.
fn detail_look(mat: u32, su: vec2f, w: WayPixel, altitude: f32, nz: f32) -> WayLook {
    var out = WayLook(vec3f(0.5), vec3f(0.0), 0.0, 0.0, 0.0);
    let p = w.p;
    switch mat {
        case MAT_RAIL, MAT_RAIL_POST, MAT_RAIL_BLOCK: {
            // Galvanised steel: pale grey, mottled with spangle and dull patches.
            out.albedo = vec3f(0.34, 0.355, 0.365) * (0.86 + 0.1 * noise(p / 0.6) + 0.06 * noise(p / 0.07)) * select(0.8, 1.0, mat == MAT_RAIL);
            out.spec = 0.35;
        }
        case MAT_DELI: {
            out.albedo = vec3f(0.78, 0.78, 0.76);
            out.spec = 0.1;
        }
        case MAT_DELI_BAND: {
            out.albedo = vec3f(0.025);
            out.spec = 0.1;
        }
        case MAT_REFLECTOR: {
            out.albedo = vec3f(1.0, 0.47, 0.06);
        }
        case MAT_TIMBER: {
            out.albedo = TIMBER * (0.85 + 0.3 * noise(p / 0.4));
        }
        case MAT_WOOD: {
            out.albedo = PLANK * (0.9 + 0.2 * noise(p / 0.4));
        }
        case MAT_STEEL: {
            out.albedo = STEEL;
            out.spec = 0.3;
        }
        case MAT_PLANKS: {
            // Each plank its own tone; the gaps fade into the mean tone once a pixel spans a plank.
            let n = w.along / PLANK_M;
            let gap = 1.0 - smoothstep(PLANK_GAP - w.aw / PLANK_M, PLANK_GAP + w.aw / PLANK_M, fract(n));
            let tone = 0.85 + 0.3 * hash(vec2f(floor(n), 0.0));
            let shown = 1.0 - smoothstep(0.3, 1.0, w.aw / PLANK_M);
            out.albedo = PLANK * mix(1.0, tone * (1.0 - 0.6 * gap), shown) * (0.9 + 0.2 * noise(p / 0.5));
        }
        case MAT_ABUTMENT, MAT_DECK, MAT_PIER: {
            // Concrete at an abutment's foot, the joint between slab and parapet, or under the slab on a pier.
            var contact = smoothstep(0.0, 0.55, w.across);
            if (mat == MAT_DECK) {
                contact = select(smoothstep(0.0, 0.16, abs(w.across)), 1.0, nz > 0.9);
            } else if (mat == MAT_PIER) {
                contact = smoothstep(0.0, 0.2, 1.0 - w.across) * smoothstep(0.18, 0.55, w.across);
            }
            let tone = cast_tone(vec3f(p, altitude), nz, w.pw, mat != MAT_DECK);
            out.albedo = vec3f(0.31, 0.30, 0.275) * tone * mix(0.57, 1.0, contact);
        }
        default: {
            // The local rock's brightness and a hint of its hue.
            let cell = cell_at(su, u32(ceil(lod(su))));
            let rock = clamp(rule(cell.b, slot_lithologies() + i32(cell.g)).rgb / vec3f(0.3101, 0.3189, 0.2929), vec3f(0.6), vec3f(1.4));
            let tint = mix(vec3f(dot(rock, vec3f(0.333))), rock, 0.35);
            if (mat == MAT_WALL) {
                // A wall's `across` is its height above its foot (slot_vertex of plan/piece.wgsl).
                let r = rubble(vec3f(p, altitude), w.aw, max(length(vec2f(dpdx(altitude), dpdy(altitude))), 1e-4), w.across);
                out.albedo = tint * r.colour;
                out.bump = r.bump;
            } else {
                out.albedo = tint * vec3f(0.5, 0.49, 0.46) * (0.9 + 0.1 * noise(p / 0.3));
            }
        }
    }
    return out;
}
