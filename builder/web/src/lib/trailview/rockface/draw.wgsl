// The rock faces' draw: a fine mesh over each patch of steep bare rock, in the ground's colours and light. The
// ground data holds a cliff as a smooth ramp, and the terrain's mesh moves only up and down, so it has too few
// samples across a face to shape it. This mesh moves sideways, out of the face, by the rock's relief (relief.wgsl).
// place.wgsl finds where each vertex stands, on the frames that find the patches; this draw only reads it.
// #include patch.wgsl
// #include ../terrain/view.wgsl

@group(0) @binding(9) var<storage, read> patches: array<Patch>;
@group(0) @binding(12) var<storage, read> shapes: array<Shape>;

struct FaceOut {
    @builtin(position) clip: vec4f,
    @location(0) relative: vec3f,
    // The way to the vertex from the point of the ground that it stands out of, in metres of LOD space.
    @location(1) stood: vec2f,
    // How far the relief shapes the point: 0 where the mesh lies on the ground.
    @location(2) weight: f32,
    // 1 on known ground, far under 0 on unknown ground. Straight across the screen: the least share of a vertex of
    // unknown ground drops the pixel.
    @location(3) @interpolate(linear) known: f32,
    // The z of the normal of the ground's own mesh at the point.
    @location(4) flat: f32,
}

@vertex
fn face_vertex(@builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32) -> FaceOut {
    let piece = patches[instance];
    let shape = shapes[instance * VERTICES + index];
    let grid = vec2i(vec2u(index % (N + 1u), index / (N + 1u)));
    let u = piece.origin + grid * (1 << ((piece.word & 255u) - LOG_N));
    // The vertex keeps to the world: the eye may have moved since place.wgsl shaped it. A vertex of unknown ground
    // stands at the eye's height: far below, the near plane would cut its triangles where `known` says nothing.
    let found = known(shape.z);
    let p = render_at(lod_space(vec2f(u - surface.anchor)) + unpack2x16float(shape.moved), select(frame.eye, shape.z, found));
    var result: FaceOut;
    result.clip = frame.view_proj * vec4f(p, 1.0);
    result.relative = p;
    result.stood = unpack2x16float(shape.stood);
    result.weight = f32(shape.word & 0xffffu) / 65535.0;
    result.flat = f32(shape.word >> 16u) / 65535.0;
    result.known = select(-1e6, 1.0, found);
    return result;
}

// What shade.wgsl needs of a pixel of a face: its place about the eye, and in one word how far it stands out of its
// ground (4 cm steps, 10 bits), which way (10 bits) and how far the relief shapes it (4 bits), with a bit that marks
// a face and the z of the normal of the ground's own mesh under it (6 bits). A pixel shader may run several times per
// pixel on triangles this small: this one is cheap, and shade.wgsl colours each pixel once.
@fragment
fn face_fragment(in: FaceOut) -> @location(0) vec4u {
    if (in.known < 0.99 || in.weight <= 0.0) {
        discard;
    }
    let far = u32(clamp(length(in.stood) / 0.04, 0.0, 1023.0));
    let turn = u32(round(atan2(in.stood.y, in.stood.x) / 6.2831853 * 1024.0 + 1024.0)) & 1023u;
    let share = u32(round(15.0 * min(in.weight, 1.0)));
    return vec4u(bitcast<vec3u>(in.relative), far | (turn << 10u) | (share << 20u) | (1u << 24u) | (u32(round(63.0 * clamp(in.flat, 0.0, 1.0))) << 25u));
}
