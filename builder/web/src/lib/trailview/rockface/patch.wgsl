// A patch of the rock faces' mesh, as the placement (place.wgsl) leaves it for the draw (draw.wgsl).

// One patch: its north-west corner in whole world units; its side in units as a shift in the low byte, then the
// four corners where its relief is whole (bits 8 to 11) and its size (bits 16 to 23).
struct Patch {
    origin: vec2i,
    word: u32,
    unused: u32,
}

// The patches that a frame draws at most. Their buffer holds, after them, the blocks of cells that place.wgsl found:
// a block as a patch with its first cell as the origin and its size as the word.
const PATCHES: u32 = 8192u;
// The cells along a patch, as a shift: a patch of a size spans two blocks of the size's finest octave.
const LOG_N: u32 = 3u;
const N: u32 = 8u;
const VERTICES: u32 = (N + 1u) * (N + 1u);

// Where a vertex of a patch stands. `moved` and `stood` hold two half floats each, in metres of LOD space: the way
// from the vertex's grid point to its place on the map, and of that the way out of its ground. `z` is the altitude
// of its ground, NONE where no page knows it. `word` holds how far the relief shapes the vertex in its low half and
// the z of the normal of the ground's own mesh in its high half, each 0 to 65535.
struct Shape {
    moved: u32,
    stood: u32,
    z: f32,
    word: u32,
}
