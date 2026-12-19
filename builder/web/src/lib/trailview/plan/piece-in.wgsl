// The varyings and the hooks of a piece of the ground plan's mesh (plan/mouth-in.wgsl takes its place in a stop arm's
// junction, pieces.ts). A slab's pixel near its kerb reads its kerb distance (plan/slab-in.wgsl).
// #include slab-in.wgsl

struct PieceOut {
    @builtin(position) @invariant clip: vec4f,
    // Units about the anchor.
    @location(0) u: vec2f,
    @location(1) relative: vec3f,
    @location(2) altitude: f32,
    @location(3) @interpolate(flat) word: u32,
    // Metres across and the half-width.
    @location(4) road: vec2f,
    @location(5) along: f32,
    // A piece's normal in LOD-space axes; zero on a detail.
    @location(6) normal: vec3f,
    @location(8) @interpolate(flat) tail: u32,
    @location(9) covered: f32,
}

fn corridor_in(in: PieceOut) -> PieceOut {
    var out = in;
    out.road.x = slab_across(in.u, in.word, in.road.x, slab_pixel(in));
    return out;
}

// A piece corner's label in its cell's records: here none is kept.
fn corridor_label(out: ptr<function, PieceOut>, label: u32) {}

// A piece's triangle or slot of its tail, near a box (pieces.ts): 1 from its draw's first instance. Its pixel drops
// where it lies in a box (in_box of plan/piece.wgsl).
fn corridor_tail(out: ptr<function, PieceOut>, tail: u32) {
    (*out).tail = tail;
}

fn corridor_dropped(in: PieceOut) -> bool {
    return in.tail == 1u && in_box(in.u, in.altitude);
}
