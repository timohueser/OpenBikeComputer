// The rock faces' settings (settings.ts): what their placement (place.wgsl), their relief (relief.wgsl), their colour
// (shade.wgsl) and the ground's own rock (ground/look.wgsl) share.

struct Faces {
    // The patches along the window of each size, and the sizes: 0 where the faces are off.
    side: u32,
    sizes: u32,
    // Units along a block of the finest octave, as a shift.
    shift: u32,
    // The distance in metres where the finest octave ends: an octave ends twice as far as the one before it. Less
    // where more patches are in view than a frame draws (rockface.ts).
    reach: f32,
}

// With the ground's look (gpu/layouts.ts): the mesh, its colour, the ground's look and the producers of plants read
// the same settings.
@group(2) @binding(13) var<uniform> faces: Faces;

// The slopes (rise per metre) where the relief begins and where it is whole.
const FACE_SLOPES: vec2f = vec2f(0.9, 1.3);

// How a kind of rock breaks on a face: what it does to the relief (relief.wgsl) and to the fine detail (shade.wgsl).
struct Habit {
    // A bed's thickness as a share of BED, and how far a bed stands upright as a share of TERRACE: x of the
    // octaves below WIDE_OCTAVE, y of the wide ones.
    beds: vec2f,
    terraces: vec2f,
    // How far a block stands out as a share of STAND, and how much more with each wider octave, in powers of two.
    stand: f32,
    slant: f32,
    // The fine detail: its strength, the height of its picture in widths, and 1 where the picture stands on its side.
    grain: f32,
    lay: f32,
    upright: f32,
}

// The first of the wide octaves: blocks of 6 m and more.
const WIDE_OCTAVE: u32 = 4u;

// The habit that a lithology's rule names (ground/rules.ts).
fn habit_of(code: f32) -> Habit {
    return HABITS[min(u32(code + 0.5), 5u)];
}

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
