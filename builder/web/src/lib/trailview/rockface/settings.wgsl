// The rock faces' settings (settings.ts): what their placement (place.wgsl), their relief (relief.wgsl), their colour
// (shade.wgsl) and the ground's own rock (ground/look.wgsl) share.

struct Faces {
    // The patches along the window of each size, and the sizes.
    side: u32,
    sizes: u32,
    // Units along a block of the finest octave, as a shift; the coarsest octave.
    shift: u32,
    top: u32,
    // The distance in metres where the finest octave ends: an octave ends twice as far as the one before it.
    reach: f32,
    // A bed's thickness in widths of its blocks.
    bed: f32,
    // How far a bed stands upright, 1 for a wall with a ledge on top; how far a block stands out at most, in widths.
    terrace: f32,
    stand: f32,
    // The slopes (rise per metre) where the relief begins and where it is whole.
    slopes: vec2f,
    // How far the face stands off the ground under it, in widths of the finest block that draws.
    off: f32,
    // How far a bed begins off its place, in beds: 0 for beds of one thickness.
    uneven: f32,
    // How soon an octave's beds and blocks come in: 1 as soon as it draws, 0 once a block is eight vertices wide.
    crisp: f32,
    // How far a joint between two blocks stands past its place at most, in widths: the blocks of a bed differ in width.
    ragged: f32,
    // The rows of vertices up a bed from which the bed forms; it is whole at twice as many.
    rows: f32,
    // The prototype's switch: 1 draws the faces in one colour, without the ground's look.
    debug: f32,
    // The fine detail (shade.wgsl): how far its slopes turn the light, how dark its hollows are, how far its tones
    // differ, and the pixels across a texel of its finer picture.
    grain: f32,
    hollows: f32,
    tones: f32,
    fine: f32,
    // How fast the blocks of a wider octave stand out less: an octave's blocks stand out by 2^-fall of the one below.
    fall: f32,
    // The share of the fine detail that a far face keeps.
    far: f32,
    // The prototype's switch for the habits: -1 for each rock's own, else the habit of all rock.
    habit: f32,
    // How steep a block's face rises from the foot of its bed, as a share of upright: past 1 it hangs over. The share
    // of its distance from the eye that rock stands out at most.
    lean: f32,
    clear: f32,
    // The rise per metre of the ground at 50 m from which a block of 6 m forms; a wider block needs more (`taller`).
    tall: f32,
    // How fast a bed's ledge falls back to the bed above: the metres that the rock stands out less per metre of the map.
    tread: f32,
    // The share of a block's width, to each side of a joint, over which two blocks meet in a slope, at the most.
    bevel: f32,
    // How far the rock's strata rise and fall along a wall, in metres (dip of relief.wgsl).
    wavy: f32,
    // How much steeper the ground at 50 m must be for a block twice as wide, as a power of two.
    taller: f32,
    // 1 where the mesh's vertices move onto shared altitudes (stood_out of relief.wgsl).
    snaps: f32,
    // How far bare rock and scree of the ground show the fine detail (ground_colour of ground/look.wgsl), 0 for none.
    rough: f32,
}

// With the ground's look (gpu/layouts.ts): the mesh, its colour and the producers of plants read the same settings.
// `sizes` is 0 where the faces are off.
@group(2) @binding(13) var<uniform> faces: Faces;

// How a kind of rock breaks on a face: what it does to the relief (draw.wgsl) and to the fine detail (shade.wgsl).
struct Habit {
    // A bed's thickness as a share of `bed`, and how far a bed stands upright as a share of `terrace`: x of the
    // octaves below WIDE_OCTAVE, y of the wide ones.
    beds: vec2f,
    terraces: vec2f,
    // How far a block stands out as a share of `stand`, and how much more with each wider octave, in powers of two.
    stand: f32,
    slant: f32,
    // The fine detail: its strength, the height of its picture in widths, and 1 where the picture stands on its side.
    grain: f32,
    lay: f32,
    upright: f32,
}

// The first of the wide octaves: blocks of 6 m and more.
const WIDE_OCTAVE: u32 = 4u;

// The habits, as rockface/habits.ts numbers them.
const HABITS = array<Habit, 6>(
    // Bedded, as limestone and sandstone: ledges and blocks of every size.
    Habit(vec2f(1.0, 1.0), vec2f(1.0, 1.0), 1.0, 0.0, 1.0, 1.0, 0.0),
    // Massive, as granite: big blocks taller than wide, few ledges, calm faces.
    Habit(vec2f(1.6, 1.6), vec2f(0.5, 0.7), 0.9, 0.1, 0.7, 2.0, 0.0),
    // Flaky, as schist and slate: thin beds, many small ledges.
    Habit(vec2f(0.5, 0.6), vec2f(1.2, 1.0), 0.7, 0.0, 1.2, 0.6, 0.0),
    // Columnar, as lava: thick flows with ledges between, each broken into columns.
    Habit(vec2f(4.5, 0.8), vec2f(0.3, 1.0), 1.1, 0.0, 1.0, 1.0, 1.0),
    // Soft, as marl, tuff and ash: ribs and gullies down the face, no ledges, a smooth surface.
    Habit(vec2f(3.0, 3.0), vec2f(0.0, 0.0), 0.4, 0.0, 0.3, 1.0, 1.0),
    // Chalk: sheer smooth faces in tall buttresses, with thin level lines.
    Habit(vec2f(0.6, 3.0), vec2f(0.4, 0.0), 0.5, 0.15, 0.5, 0.5, 0.0),
);
