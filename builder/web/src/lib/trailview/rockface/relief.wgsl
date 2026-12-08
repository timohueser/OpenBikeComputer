// The rock faces' relief: how far the rock stands out of its ground at a point of the map. The faces' mesh moves its
// vertices by it (draw.wgsl), and a producer of plants stands a plant on the rock by it (on_face).
// The rock breaks into beds at fixed altitudes and each bed into blocks on the map. A bed rises upright from its foot,
// and falls back to the bed above in a ledge; each block stands out by its own amount. The blocks come in octaves
// that double. Every form is a slope of a bounded steepness on the map, never a step: a mesh draws a slope as it is
// at any density of vertices, and a step folds into pleats between them. Every amount comes from hashes of whole world
// cells and of the altitude: the rock stands the same on every load.
// #include faces.wgsl
// #include ../terrain/view.wgsl
// #include ../terrain/drawn-mesh.wgsl
// #include ../ground/look.wgsl
// #include ../instances/hash.wgsl

// The levels between the ground that a vertex stands on and the ground that says which way its face looks.
const BROAD: u32 = 3u;
// The level of the ground that says how high a wall is: its texels are 50 m wide, so a crag of a house's height counts as low.
const TALL_LEVEL: u32 = 11u;
// A face keeps this far off a way's edge, and no rock stands out farther than this: a road farther off along the
// push is not known.
const WAY_CLEAR_M: f32 = 1.0;
const MOST_M: f32 = 15.0;
// Beside a way, rock stands out by this share of its distance from the way at most: a cutting keeps its slope.
const BESIDE: f32 = 0.5;
// The metres from the eye where the relief begins and where it is whole.
const NEAR_M: vec2f = vec2f(3.0, 10.0);
// The share of its most that an octave stands out where the mesh cannot form it: the mean of its beds and blocks.
const MEAN: f32 = 0.25;
// Patches keep this far off a road, a path or a track, past their own half width.
const ROAD_CLEAR_M: f32 = 1.0;
// The least share of a block's width, to each side of a joint, over which two blocks meet.
const JOINT_LEAST: f32 = 0.05;
// A rock face is at least this wide on the map, down its fall line.
const FOOT_M: f32 = 1.5;
// A plant on a face stands no taller than this: a tree that roots in a wall is a stunted one.
const FACE_PLANT_M: f32 = 3.0;
// The coarsest octave: blocks of 2^6 times the finest, 26 m at 48° N.
const TOP_OCTAVE: u32 = 6u;
// A bed's thickness in widths of its blocks, and the span about its place within which a bed begins, in beds: 0 for
// beds of one thickness, and below 1, so that the beds keep their order (bed_at).
const BED: f32 = 0.64;
const UNEVEN: f32 = 0.7;
// How far a bed stands upright: 1 for a wall with a ledge on top.
const TERRACE: f32 = 0.12;
// How far a block stands out at most, in widths.
const STAND: f32 = 0.3;
// How far the face stands off the ground under it, in widths of the finest block that draws.
const STAND_OFF: f32 = 0.15;
// How far a joint between two blocks stands past its place at most, in widths, and the share of a block's width,
// to each side of a joint, over which two blocks meet in a slope, at the most: RAGGED and twice BEVEL are at most 1.
const RAGGED: f32 = 0.3;
const BEVEL: f32 = 0.2;
// The rows of vertices up a bed from which the bed forms; it is whole at twice as many.
const ROWS: f32 = 4.0;
// How steep a block's face rises from the foot of its bed, as a share of upright: past 1 it hangs over.
const LEAN: f32 = 1.0;
// How fast a bed's ledge falls back to the bed above: the metres that the rock stands out less per metre of the map.
const TREAD: f32 = 2.0;
// The share of its distance from the eye that rock stands out at most.
const CLEAR_SHARE: f32 = 0.4;
// The rise per metre of the ground at TALL_LEVEL from which a block of the first wide octave forms; a block twice as
// wide needs ground 2^TALLER times as steep.
const TALL: f32 = 0.3;
const TALLER: f32 = 0.85;
// How far the rock's strata rise and fall along a wall, in metres (dip).
const WAVY_M: f32 = 7.0;

// The ground at whole units at a level: its height and its rise per metre east and north.
fn ground_rise(u: vec2i, top: u32) -> vec3f {
    for (var level = top; level >= COARSEST; level--) {
        let g = bilinear_rise(level, texel_of_units(u, level));
        if (known(g.x)) {
            let metres = f32(1 << (22u - level)) * surface.unit;
            return vec3f(g.x, g.y / metres, -g.z / metres);
        }
    }
    return vec3f(NONE, 0.0, 0.0);
}

// The height at whole units at a level and how far it changes over `step` units east and south: between the
// same points as the mesh, so each changes without a jump from one vertex to the next.
fn stepped(u: vec2i, step: i32, top: u32) -> vec3f {
    let h = vec3f(units_height(u, top), units_height(u + vec2i(step, 0), top), units_height(u + vec2i(0, step), top));
    return vec3f(h.x, select(vec2f(0.0), h.yz - h.x, known(h.x) && known(h.y) && known(h.z)));
}

// As `stepped`, of the drawn ground at LOD `lambda`: a level goes to the coarser one by its morph, as the terrain.
fn stepped_drawn(u: vec2i, step: i32, lambda: f32) -> vec3f {
    let level = u32(ceil(lambda));
    let g = stepped(u, step, level);
    let morph = f32(level) - lambda;
    if (morph > 0.0 && level > COARSEST) {
        let coarser = stepped(u, step, level - 1u);
        if (known(g.x) && known(coarser.x)) {
            return mix(g, coarser, morph);
        }
    }
    return g;
}

// The height of the drawn ground at whole units at LOD `lambda`, as `stepped_drawn`.
fn drawn_at(u: vec2i, lambda: f32) -> f32 {
    let level = u32(ceil(lambda));
    let h = units_height(u, level);
    let morph = f32(level) - lambda;
    if (morph > 0.0 && level > COARSEST) {
        let coarser = units_height(u, level - 1u);
        if (known(h) && known(coarser)) {
            return mix(h, coarser, morph);
        }
    }
    return h;
}

// Where bed `i` of an octave begins, in beds: each begins a little off its place, so the beds differ in thickness.
fn bed_from(i: f32, j: u32) -> f32 {
    return i + UNEVEN * (unit_float(mix_bits(bitcast<u32>(i32(i)) * 0x9e3779b9u + j)) - 0.5);
}

// The hash of a cell of a lattice with a salt that is itself a hash.
fn cell_bits(c: vec2i, salt: u32) -> u32 {
    return mix_bits(u32(c.x) ^ mix_bits(u32(c.y) ^ salt));
}

// The octave whose beds have ROWS vertices up them, where the altitude changes `rise` metres from one
// vertex to the next: a steep wall has few vertices up a bed.
fn octave_ahead(rise: f32) -> f32 {
    return log2(BED * f32(1 << faces.shift) * surface.unit / (ROWS * max(rise, 1e-4)));
}

// The rock's strata rise and fall along a wall, as folded beds do: how far they lie below their level places at whole
// units, in metres (z), and how that changes per metre of LOD space (xy). Two waves of 130 m and 180 m, of whole
// units, so the strata lie the same at every distance; they dip by up to 0.04 per metre of WAVY_M.
fn dip(u: vec2i) -> vec3f {
    let turn = 6.2831853 / 16384.0;
    let a = f32(u32(3 * u.x + u.y) & 16383u) * turn;
    let b = f32(u32(2 * u.y - u.x) & 16383u) * turn + 1.3;
    let per = 0.5 * WAVY_M * turn / surface.unit;
    return vec3f(per * (cos(a) * vec2f(3.0, -1.0) + cos(b) * vec2f(-1.0, -2.0)), 0.5 * WAVY_M * (sin(a) + sin(b)));
}

// One axis of a bed's lattice of blocks, for a point at `f` (0 to 1) of cell `i` of `cells` that repeat: its block,
// the side of the joint that it lies near (0 away from both) and the share of its own block there. A joint stands up
// to RAGGED past its place; within `bevel` of a joint, a share of the block's width, the two blocks meet in a slope.
struct Span {
    cell: i32,
    side: i32,
    own: f32,
}

fn span_of(i: i32, f: f32, salt: u32, cells: i32, bevel: f32) -> Span {
    let joint = RAGGED * unit_float(mix_bits(u32(i) ^ salt));
    let wide = 2.0 * bevel;
    if (f < joint) {
        return Span((i + cells - 1) % cells, 1, min(0.5 + (joint - f) / wide, 1.0));
    }
    if (f - joint < bevel) {
        return Span(i, -1, 0.5 + (f - joint) / wide);
    }
    if (1.0 - f < bevel) {
        let next = RAGGED * unit_float(mix_bits(u32((i + 1) % cells) ^ salt));
        return Span(i, 1, min(0.5 + (1.0 - f + next) / wide, 1.0));
    }
    return Span(i, 0, 1.0);
}

// A block of a bed, 0 to 1. x: how far it stands out: most stand out little, a few far. y: how far the bed's ledge
// forms over it, the same over four blocks each way: a ledge runs along a wall for a stretch and ends.
fn block_stand(c: vec2i, salt: u32) -> vec2f {
    let v = unit_float(cell_bits(c, salt));
    return vec2f(v * v, smoothstep(0.2, 0.55, unit_float(cell_bits(c >> vec2u(2u), salt ^ 0x51ed270bu))));
}

// The block (block_stand) at `foot`, a point of a bed's foot in whole units: the bed breaks into blocks on
// its own lattice of the map, `h` its hash and `shift` its octave's width in units as a shift. The blocks of one bed
// are 0.8 to 1.7 widths wide, of another bed otherwise: the joints of a wall form no grid. The lattice repeats after
// 256 widths, so its arithmetic is whole. Two blocks meet within `bevel` of their joint (span_of).
fn block_at(foot: vec2i, shift: u32, h: u32, bevel: f32) -> vec2f {
    let salt = mix_bits(h ^ 0x68bc21ebu);
    let cells = 154u + salt % 154u;
    let period = shift + 8u;
    let mask = (1u << period) - 1u;
    let p = ((vec2u(foot) + vec2u(h, h >> 16u)) & vec2u(mask)) * cells;
    let c = vec2i(p >> vec2u(period));
    let f = vec2f(p & vec2u(mask)) / f32(mask + 1u);
    let n = i32(cells);
    let x = span_of(c.x, f.x, salt ^ 0x02e5be93u, n, bevel);
    let y = span_of(c.y, f.y, salt ^ 0x7feb352du, n, bevel);
    let beside = vec2i((x.cell + x.side + n) % n, (y.cell + y.side + n) % n);
    var stand = block_stand(vec2i(x.cell, y.cell), salt);
    if (x.own < 1.0) {
        stand = mix(block_stand(vec2i(beside.x, y.cell), salt), stand, x.own);
    }
    if (y.own < 1.0) {
        var other = block_stand(vec2i(x.cell, beside.y), salt);
        if (x.own < 1.0) {
            other = mix(block_stand(beside, salt), other, x.own);
        }
        stand = mix(other, stand, y.own);
    }
    return stand;
}

// An octave of the relief for a kind of rock: the width of its blocks, the thickness of its beds and the most that
// a block stands out, in metres; how far a bed stands upright; its beds' thickness as a share of BED.
struct Octave {
    width: f32,
    thick: f32,
    out: f32,
    terrace: f32,
    beds: f32,
}

fn octave_of(j: u32, habit: Habit) -> Octave {
    let width = f32(1 << (faces.shift + j)) * surface.unit;
    let beds = select(habit.beds.x, habit.beds.y, j >= WIDE_OCTAVE);
    return Octave(width, BED * beds * width, STAND * habit.stand * exp2(habit.slant * (f32(j) - 3.0)) * width,
        TERRACE * select(habit.terraces.x, habit.terraces.y, j >= WIDE_OCTAVE), beds);
}

// How far octave j forms at a point. x: the share of its relief there. An octave comes in as the mesh grows fine
// enough for its blocks (`octave`); a block forms where it lies farther off than twice its width, whole from four
// times, so no block looms over the eye; a wide octave forms only on a wall that is high enough for its blocks, where
// the ground is steep at their own scale, by `tall`, the rise per metre of the ground at TALL_LEVEL (TALL). y and z: how far
// the mesh can form its beds and its blocks, where the rest is the octave's mean: its beds have rows of vertices
// enough up the face (octave j from -`ahead` for beds of BED), and its blocks are some vertices wide, from 0 to 1 of z.
fn forms(j: u32, o: Octave, octave: f32, ahead: f32, tall: f32, far: f32) -> vec3f {
    var high = 1.0;
    if (j >= WIDE_OCTAVE) {
        let need = TALL * exp2(TALLER * f32(j - WIDE_OCTAVE));
        high = smoothstep(need, 1.7 * need, tall);
    }
    let seen = smoothstep(2.0 * o.width, 4.0 * o.width, far);
    return vec3f(high * seen * clamp(f32(j) + 1.0 - octave, 0.0, 1.0), clamp(f32(j) + ahead + log2(o.beds), 0.0, 1.0), f32(j) - octave);
}

// The bed of an octave at a point, along the point's fall line: the metres on the map from the bed's foot to the
// point and from the point to the bed's top; how far the bed's block stands out there, in metres, and how much more
// the bed stands out per metre from its foot.
struct Bed {
    above: f32,
    below: f32,
    block: f32,
    rise: f32,
}

// The bed of octave j at whole units and an altitude of the strata (dip), on a face that looks along `way` and rises
// `steep` per metre. Its blocks form by `blocks` (forms), and its ledge's stretches of four blocks two octaves sooner; the
// rest of each is its mean. Its blocks meet within `bevel` of a joint.
fn bed_at(u: vec2i, z: f32, steep: f32, way: vec2f, j: u32, o: Octave, blocks: f32, bevel: f32) -> Bed {
    let bed = z / o.thick;
    // A bed begins up to half of UNEVEN off its place: the point lies in the bed of its place, in the one below, which
    // ends late, or in the one above, which begins early.
    var n = floor(bed);
    var low = bed_from(n, j);
    var high = bed_from(n + 1.0, j);
    if (bed < low) {
        n -= 1.0;
        high = low;
        low = bed_from(n, j);
    } else if (bed >= high) {
        n += 1.0;
        low = high;
        high = bed_from(n + 1.0, j);
    }
    let above = (bed - low) * o.thick / steep;
    // One bed is sheer and broken, the next is neither.
    let h = mix_bits(bitcast<u32>(i32(n)) * 0x85ebca6bu + 7u * j);
    let sheer = f32((h >> 10u) & 63u) / 32.0;
    let broken = 0.4 + 1.2 * f32(h >> 26u) / 64.0;
    // A block is where the point's fall line meets the foot of its bed: a joint runs straight down the face of its
    // bed, whichever way the face looks.
    let foot = u + vec2i(round(vec2f(way.x, -way.y) * (above / surface.unit)));
    let block = mix(vec2f(MEAN, 0.5), block_at(foot, faces.shift + j, h, bevel), clamp(vec2f(blocks, blocks + 2.0), vec2f(0.0), vec2f(1.0)));
    return Bed(above, (high - bed) * o.thick / steep, o.out * broken * block.x, o.terrace * sheer * block.y);
}

// How far a bed stands out at its point. It rises from its foot no steeper than LEAN of upright, so no block hangs
// over the bed below, and falls back to the foot of the bed above by TREAD per metre: its ledge.
fn bed_stands(b: Bed) -> f32 {
    return min(min(b.rise * b.above + b.block, LEAN * b.above), TREAD * b.below);
}

// How far the rock stands out of the ground at whole units and an altitude of the strata, in metres along `way`, the way the face
// looks, which rises `steep` per metre: the octaves from the finest that the mesh can show (`octave`), by `forms`.
// The rock's `habit` says how thick the beds of an octave are, how far they stand upright and how far their blocks
// stand out.
fn relief(u: vec2i, z: f32, steep: f32, way: vec2f, octave: f32, ahead: f32, habit: Habit, tall: f32, far: f32) -> f32 {
    var push = 0.0;
    for (var j = u32(max(floor(octave), 0.0)); j <= TOP_OCTAVE; j++) {
        let o = octave_of(j, habit);
        let f = forms(j, o, octave, ahead, tall, far);
        if (f.x <= 0.0) {
            continue;
        }
        var stood = MEAN * (o.terrace * o.thick / steep + o.out);
        if (f.y > 0.0) {
            // A joint is as steep as the mesh can draw it: two of its steps wide at the least, so the blocks of a wide
            // octave have edges, and those of the finest meet in a slope.
            let bevel = clamp(exp2(octave - f32(j) - 2.0), JOINT_LEAST, BEVEL);
            stood = mix(stood, bed_stands(bed_at(u, z, steep, way, j, o, f.z, bevel)), f.y);
        }
        push += f.x * stood;
    }
    return push;
}

// A point of a face: the way that it stands out of its ground, a unit vector of LOD space, and how far in metres;
// the point of the ground that it stands out of, in LOD space, and that point's altitude.
struct Out {
    way: vec2f,
    push: f32,
    s: vec2f,
    z: f32,
}

// How far the rock stands out at whole units `u`, the point `s` of LOD space `d` metres from the eye: on the ground
// `g` (stepped) of a mesh whose vertices lie `metres` apart, drawn at the LOD `lambda`. `weight` is how far the
// relief shapes the point, and `size` the size of the mesh's patch: a coarser size stands a little behind a finer one.
// A vertex of the mesh gives `band`, the most that the altitude changes along a side of a triangle there. It moves
// along its fall line onto the nearest of the strata's altitudes a power of two apart that lie at least `band` apart,
// so every triangle of the mesh lies between two such altitudes that follow one another. A bed's form is one of the
// strata's altitude, so the mesh draws it the same all along a wall: the rim of a ledge is straight. On vertices at
// any altitude the rim would pass between them, and show as teeth. A plant gives 0, and stays at its place.
fn stood_out(u: vec2i, s: vec2f, g: vec3f, metres: f32, lambda: f32, d: f32, weight: f32, size: f32, band: f32) -> Out {
    if (weight <= 0.0 || !known(g.x)) {
        return Out(vec2f(1.0, 0.0), 0.0, s, g.x);
    }
    let level = u32(ceil(lambda));
    // The way the face looks, from ground some levels coarser: the fine ground turns from one vertex to the next,
    // and the blocks of a bed stand out along one line. How steep it is, of the vertex's own ground: a wall is
    // far steeper than the ground about it, and a block's joint runs down the wall itself.
    let broad = ground_rise(u, max(level, COARSEST + BROAD) - BROAD).yz;
    let own = vec2f(g.y, -g.z) / metres;
    let lean = select(own, broad, dot(broad, broad) > 1e-4);
    let way = -lean / max(length(lean), 1e-4);
    let steep = max(length(own), FACE_SLOPES.x);
    let tall = length(ground_rise(u, TALL_LEVEL).yz);
    let octave = log2(d / faces.reach) + 1.0;
    // The altitude changes by g.yz along a triangle's sides.
    let ahead = octave_ahead(abs(g.y) + abs(g.z));
    let habit = habit_at(s, level);
    var at = u;
    var here = s;
    var z = g.x;
    // The altitude of the strata at the point: of a vertex its rung, which all the vertices on it share.
    let strata = dip(u);
    var bedded = z + strata.z;
    if (band > 0.0) {
        let rung = exp2(ceil(log2(max(band, 1e-3))));
        let level_z = round(bedded / rung) * rung;
        // The strata's altitude rises by `rise` per metre of LOD space.
        let rise = own + strata.xy;
        let slide = rise * ((level_z - bedded) / max(dot(rise, rise), 1e-4));
        let to = u + vec2i(round(vec2f(slide.x, -slide.y) / surface.unit));
        // The ground's own height there: across an edge of the ground, the plane of the vertex's triangle lies
        // metres off it, and the vertex would stand out of the wall as a spike.
        let ground = drawn_at(to, lambda);
        if (known(ground)) {
            at = to;
            here = s + slide;
            z = ground;
            bedded = level_z;
        }
    }
    var push = weight * (relief(at, bedded, steep, way, octave, ahead, habit, tall, d)
        + STAND_OFF * d / faces.reach * f32(1 << faces.shift) * surface.unit * (1.0 - 0.15 * size));
    // Rock stands out only over a wall: where the ground that it would stand over is scree, a beach or the sea, the
    // face keeps to its ground, and no block's ledge lies on the scree as a shelf. Neither does a bank narrower than
    // FOOT_M: its few blocks would stand out of it as teeth.
    let below = ground_rise(at + vec2i(round(vec2f(way.x, -way.y) * (max(max(push, metres), FOOT_M) / surface.unit))), level);
    push *= smoothstep(FACE_SLOPES.x, FACE_SLOPES.y, length(below.yz));
    // No rock stands out farther than a share of its distance from the eye: the eye never stands inside a block.
    push = min(min(push, CLEAR_SHARE * d), MOST_M);
    // No rock stands over a road or a path. Beside a way the ground is as built: a cutting or a bank stands out by a
    // share of its distance from the way. The mask's pages reach farther than the ground draws at their level.
    let masked = max(level, MASK_LEVEL);
    let beside = mask_at(here, masked, true);
    if (beside.level != 0u && beside.kind.x != 0u) {
        let edge = select(beside.edge - beside.walk, abs(beside.across) - TREAD_CLEAR_M + TREAD_GRACE_M, beside.trodden);
        push = min(push, BESIDE * max(edge - WAY_CLEAR_M, 0.0));
    }
    // The mask knows a way's edge within CORE_REACH_M of a point, so points along the push ask it, each for the ways
    // about it; a point that the push cannot reach asks nothing, and neither do the two points within MASK_M of a
    // point that has no way that near.
    for (var k = select(0u, 2u, beside.level == 0u); k < 3u; k++) {
        let along = 2.5 + 5.0 * f32(k);
        if (push <= along - CORE_REACH_M - WAY_CLEAR_M) {
            break;
        }
        let mask = mask_at(here + way * along, masked, true);
        if (mask.level != 0u && mask.kind.x != 0u) {
            let edge = select(mask.edge - mask.walk, abs(mask.across) - TREAD_CLEAR_M + TREAD_GRACE_M, mask.trodden);
            if (abs(edge) < CORE_REACH_M) {
                push = min(push, max(along - abs(edge) - WAY_CLEAR_M, 0.0));
            }
        }
    }
    return Out(way, push, here, z);
}

// Whether a cell of a size is steep bare rock at its middle, as the ground draws it: by the ground's own bare slope,
// and none under trees. Of the cell alone, so that a cell and its neighbours agree.
fn rocky(cell: vec2i, shift: u32) -> bool {
    let size = 1 << shift;
    let half = size / 2;
    let centre = (cell << vec2u(shift)) + vec2i(half);
    let s = lod_space(vec2f(centre - surface.anchor));
    let top = u32(ceil(lod(s)));
    let east = units_height(centre + vec2i(half, 0), top);
    let west = units_height(centre - vec2i(half, 0), top);
    let north = units_height(centre - vec2i(0, half), top);
    let south = units_height(centre + vec2i(0, half), top);
    if (!(known(east) && known(west) && known(north) && known(south))) {
        return false;
    }
    let span = f32(size) * surface.unit;
    let slope = length(vec2f(east - west, north - south)) / span;
    if (slope < FACE_SLOPES.x) {
        return false;
    }
    // The texel of the ground page, unfiltered: ground_at reads the noise table, which a compute pass cannot.
    let held = held_at(s, top);
    if (held.page < 0) {
        return false;
    }
    let texel = in_page(held.page, (held.t.whole + vec2i(held.t.part >= vec2f(0.5))) & vec2i(255));
    let layer = page_layer(held.page);
    let traits = textureLoad(cache, texel, layer * CACHE_PLANES + 2, 0);
    var g: Ground;
    g.bare_from = traits.r;
    g.banded = traits.a;
    let bare = bare_rock(g, 1.0 / sqrt(1.0 + slope * slope)) * (1.0 - textureLoad(cache, texel, layer * CACHE_PLANES + 1, 0).r);
    return bare >= 0.5 && !kept_off(s, 0.7 * span + ROAD_CLEAR_M);
}

// The rock face at whole units `u`, the point `s` of LOD space: the drawn ground there, its step in metres, its LOD,
// its distance, the share of the face (0 off a face) and the size of the mesh that draws it.
struct Face {
    g: vec3f,
    metres: f32,
    lambda: f32,
    d: f32,
    weight: f32,
    size: f32,
}

fn face_at(s: vec2f, u: vec2i) -> Face {
    var face: Face;
    if (faces.sizes == 0u) {
        return face;
    }
    face.lambda = lod(s);
    let here = units_height(u, u32(ceil(face.lambda)));
    if (!known(here)) {
        return face;
    }
    // The eye's own distance, also in the sun's view.
    face.d = max(length(vec3f(to_render(s), here - look.haze.w)), 1.0);
    // The size of the mesh that draws at this distance.
    let k = u32(max(ceil(log2(face.d / faces.reach)), 0.0));
    if (k >= faces.sizes) {
        return face;
    }
    let shift = faces.shift + k + 1u;
    let step = 1 << (shift - LOG_N);
    face.g = stepped_drawn(u, step, face.lambda);
    face.metres = f32(step) * surface.unit;
    face.size = f32(k);
    let weight = smoothstep(FACE_SLOPES.x, FACE_SLOPES.y, length(face.g.yz) / face.metres) * smoothstep(NEAR_M.x, NEAR_M.y, face.d);
    if (weight > 0.0 && rocky(u >> vec2u(shift), shift)) {
        face.weight = weight;
    }
    return face;
}

// Where a plant on the ground at whole units `u`, the point `s` of LOD space, stands on a rock face: in xy the way
// from its place on the ground to its place on the rock, in metres of LOD space, and in z the share of the face
// there, 0 off a face. In a cell of rock the mesh's relief is whole (place.wgsl), so the plant stands on the mesh;
// beside the rock it stays on the ground.
fn on_face(s: vec2f, u: vec2i) -> vec3f {
    let face = face_at(s, u);
    if (face.weight <= 0.0) {
        return vec3f(0.0);
    }
    let out = stood_out(u, s, face.g, face.metres, face.lambda, face.d, face.weight, face.size, 0.0);
    return vec3f(out.way * out.push, face.weight);
}

// The height of a plant of `height` metres on the share `face` of a rock face (on_face).
fn face_height(height: f32, face: f32) -> f32 {
    return min(height, mix(height, FACE_PLANT_M, face));
}
