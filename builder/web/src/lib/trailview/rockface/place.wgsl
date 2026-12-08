// The rock faces' placement: the patches of steep bare rock in the eye's view, found on the GPU while the eye moves, in
// three steps: the blocks of cells in view of each size's grid about the eye, then their cells, then where each
// vertex of a cell's patch stands. draw.wgsl draws a patch as a fine mesh.
// #include relief.wgsl
// #include ../instances/emit.wgsl

// The draw's arguments (drawIndexedIndirect): the threads count the patches in `count`. After them the same count
// again, as the workgroups of shape_of (dispatchWorkgroupsIndirect).
struct Args {
    indices: u32,
    count: atomic<u32>,
    first: u32,
    base: u32,
    start: u32,
    shaped: atomic<u32>,
    y: u32,
    z: u32,
}

@group(0) @binding(9) var<storage, read_write> patches: array<Patch>;
@group(0) @binding(10) var<storage, read_write> args: Args;
@group(0) @binding(12) var<storage, read_write> shapes: array<Shape>;

// The search finds the patches of two frames (rockface.ts): it reaches past the view's edge by this share of a
// patch's distance, about 2°, for the turn of the eye from one frame to the next.
const TURN: f32 = 0.035;

// Whether a point of the map may lie in view at any height, with all that lies within `radius` of it: the view
// lies in a cone about its axis, and the cone covers a wedge of the map. It reads no height.
fn in_wedge(s: vec2f, radius: f32) -> bool {
    let row = transpose(frame.view_proj);
    let ahead = normalize(row[3].xyz);
    // The cone holds the corners of the view, and a little more for the jitter.
    let tan2 = 1.15 * dot(row[3].xyz, row[3].xyz) * (1.0 / dot(row[0].xyz, row[0].xyz) + 1.0 / dot(row[1].xyz, row[1].xyz));
    let level = 1.0 - ahead.z * ahead.z;
    let inside = 1.0 / (1.0 + tan2) - ahead.z * ahead.z;
    let p = to_render(s);
    let far = length(p);
    // A cone that holds the vertical covers the whole map.
    if (inside <= 0.0 || far <= radius) {
        return true;
    }
    let half = acos(sqrt(inside / level)) + asin(radius / far);
    return dot(p, ahead.xy) >= far * sqrt(level) * cos(min(half, 3.14159265));
}

// The patch of a cell of a size in view; `about` holds which of the nine cells about it are rock, a bit each.
fn place(cell: vec2i, k: u32, about: u32) {
    let shift = faces.shift + k + 1u;
    let size = 1 << shift;
    let centre = (cell << vec2u(shift)) + vec2i(size / 2);
    let s = lod_space(vec2f(centre - surface.anchor));
    let span = f32(size) * surface.unit;
    let far_end = faces.reach * f32(1u << k);
    if (length(s) > far_end + 2.0 * span) {
        return;
    }
    let hc = units_height(centre, u32(ceil(lod(s))));
    if (!known(hc)) {
        return;
    }
    let p = render_at(s, hc);
    let d = length(p);
    // A size draws from the end of the size before it to its own end, and a patch past each: the sizes overlap, and
    // the finer one draws in front (draw.wgsl).
    if (d > far_end + 1.5 * span || (k > 0u && d < 0.5 * far_end - 1.5 * span)) {
        return;
    }
    let radius = 2.5 * span + min(reach(), CLEAR_SHARE * (d + 2.5 * span));
    if (!visible(p, radius + TURN * d) || hidden(p, radius)) {
        return;
    }
    // The relief is whole at a corner that touches rock, and fades across a patch beside the rock to its far
    // corners: the face closes onto the ground there.
    var corners = 0u;
    for (var c = 0u; c < 4u; c++) {
        // The four cells about corner c, of the nine.
        let first = (c & 1u) + 3u * (c >> 1u);
        if ((about & (27u << first)) != 0u) {
            corners |= 1u << c;
        }
    }
    // The buffers hold PATCHES: a patch past them gives its place back, so the counts never pass them.
    let i = atomicAdd(&args.count, 1u);
    if (i >= PATCHES) {
        atomicSub(&args.count, 1u);
        return;
    }
    atomicAdd(&args.shaped, 1u);
    patches[i] = Patch(cell << vec2u(shift), shift | (corners << 8u) | (k << 16u), 0u);
}

// How far a face stands out of its ground at most, in metres: the rock whose blocks stand out most (Habit). Near the
// eye it stands out by CLEAR_SHARE of its distance at most (stood_out of relief.wgsl).
fn reach() -> f32 {
    return 1.5 * STAND * f32(1 << (faces.shift + TOP_OCTAVE)) * surface.unit;
}

// The blocks of 8 × 8 cells that may hold patches, and their count as the workgroups of faces_of (dispatchWorkgroupsIndirect).
struct Found {
    count: atomic<u32>,
    y: u32,
    z: u32,
}

@group(0) @binding(11) var<storage, read_write> found: Found;

// One thread per block of 8 × 8 cells of each size's grid about the eye: a block out of the size's reach or out of
// view ends here, with five heights read. The blocks keep to the world, as the cells.
@compute @workgroup_size(8, 8, 1)
fn blocks_of(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy > vec2u(faces.side / 8u)) || id.z >= faces.sizes) {
        return;
    }
    let k = id.z;
    let shift = faces.shift + k + 1u;
    let size = 1 << shift;
    let first = (((surface.anchor >> vec2u(shift)) - vec2i(i32(faces.side / 2u))) & vec2i(-8)) + 8 * vec2i(id.xy);
    let centre = (first << vec2u(shift)) + vec2i(4 * size);
    let s = lod_space(vec2f(centre - surface.anchor));
    let span = f32(size) * surface.unit;
    let far_end = faces.reach * f32(1u << k);
    if (length(s) > far_end + 8.0 * span || !in_wedge(s, 8.5 * span + reach())) {
        return;
    }
    let top = u32(ceil(lod(s)));
    var low = 1e30;
    var high = -1e30;
    for (var i = 0u; i < 5u; i++) {
        let corner = select(vec2i(vec2u(i & 1u, i >> 1u)) * 2 - 1, vec2i(0), i == 4u);
        let h = units_height(centre + corner * (4 * size), top);
        if (known(h)) {
            low = min(low, h);
            high = max(high, h);
        }
    }
    if (low > high) {
        return;
    }
    let p = render_at(s, 0.5 * (low + high));
    let around = 8.5 * span + 0.5 * (high - low);
    let radius = around + min(reach(), CLEAR_SHARE * (length(p) + around));
    // The block lies nearer than the size draws: the size before it holds its ground.
    if (k > 0u && length(p) + radius < 0.5 * far_end - 1.5 * span) {
        return;
    }
    if (!visible(p, radius + TURN * length(p)) || hidden(p, radius)) {
        return;
    }
    let i = atomicAdd(&found.count, 1u);
    if (PATCHES + i < arrayLength(&patches)) {
        patches[PATCHES + i] = Patch(first, k, 0u);
    }
}

// Which cells of a block and of the ring of cells about it are rock, a bit each: 10 cells a row.
var<workgroup> rock: array<atomic<u32>, 4>;

// One workgroup per block that blocks_of found, one thread per cell of the block and of the ring about it: each
// says once whether its cell is rock, then a cell of the block that is rock or beside rock places its patch.
@compute @workgroup_size(10, 10, 1)
fn faces_of(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_id) local: vec3u) {
    let live = PATCHES + group.x < arrayLength(&patches);
    var block = Patch(vec2i(0), 0u, 0u);
    if (live) {
        block = patches[PATCHES + group.x];
    }
    let cell = block.origin + vec2i(local.xy) - 1;
    let i = local.x + 10u * local.y;
    // A cell that no patch in view lies beside reads no ground.
    let shift = faces.shift + block.word + 1u;
    let span = f32(1 << shift) * surface.unit;
    let s = lod_space(vec2f((cell << vec2u(shift)) + vec2i(1 << (shift - 1u)) - surface.anchor));
    let near = length(s) <= faces.reach * f32(1u << block.word) + 3.5 * span && in_wedge(s, 4.0 * span + reach());
    if (live && near && rocky(cell, shift)) {
        atomicOr(&rock[i >> 5u], 1u << (i & 31u));
    }
    workgroupBarrier();
    if (!live || any(local.xy < vec2u(1u)) || any(local.xy > vec2u(8u))) {
        return;
    }
    var about = 0u;
    for (var n = 0u; n < 9u; n++) {
        let at = i + n % 3u + 10u * (n / 3u) - 11u;
        about |= ((atomicLoad(&rock[at >> 5u]) >> (at & 31u)) & 1u) << n;
    }
    if (about != 0u) {
        place(cell, block.word, about);
    }
}

// One workgroup per patch that faces_of placed, one thread per vertex of its mesh: where the vertex stands. A point
// draws the octaves of blocks that its mesh can show, and the finest fades with the distance, so the sizes of
// patches meet. The patches of a search draw for two frames, and so do their vertices: the relief changes with the
// distance, far less in a frame than shows.
@compute @workgroup_size(9, 9, 1)
fn shape_of(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_id) local: vec3u) {
    let piece = patches[group.x];
    let shift = piece.word & 255u;
    let step = 1 << (shift - LOG_N);
    let u = piece.origin + vec2i(local.xy) * step;
    let s = lod_space(vec2f(u - surface.anchor));
    let lambda = lod(s);
    let g = stepped_drawn(u, step, lambda);
    let metres = f32(step) * surface.unit;
    let slope = length(g.yz) / metres;
    let f = vec2f(local.xy) / f32(N);
    let whole = vec4f((vec4u(piece.word) >> vec4u(8u, 9u, 10u, 11u)) & vec4u(1u));
    let far = length(render_at(s, g.x));
    // The relief ends a few metres before the eye: at arm's length the mesh would show its triangles, and the ground
    // is the ground there.
    let weight = mix(mix(whole.x, whole.y, f.x), mix(whole.z, whole.w, f.x), f.y) * smoothstep(FACE_SLOPES.x, FACE_SLOPES.y, slope)
        * smoothstep(NEAR_M.x, NEAR_M.y, far);
    // The most that the altitude changes along a side of a triangle: along a diagonal.
    let band = abs(g.y) + abs(g.z);
    let out = stood_out(u, s, g, metres, lambda, max(far, 1.0), weight, f32((piece.word >> 16u) & 255u), band);
    let stood = out.way * out.push;
    // A weight above 0 stays above 0: the draw leaves out a triangle whose vertices all have none.
    shapes[group.x * VERTICES + local.x + (N + 1u) * local.y] = Shape(pack2x16float(out.s - s + stood), pack2x16float(stood), out.z,
        u32(ceil(65535.0 * clamp(weight, 0.0, 1.0))) | (u32(round(65535.0 * inverseSqrt(1.0 + slope * slope))) << 16u));
}
