// Per-page compute: the heights of synthesized pages.
// #include drawn-height.wgsl
// #include relief.wgsl

struct Job {
    // The node's first texel at its level.
    texel: vec2i,
    level: u32,
    // Synthesis: the level of the deepest stored ancestor.
    stored: u32,
    slot: u32,
    // 1 when the stamp pass takes the page next: it writes the extent of the stamped heights.
    stamped: u32,
}

@group(0) @binding(0) var<storage, read> jobs: array<Job>;
// Per job, one page: float32 bits of the heights before their 16-bit codes.
@group(0) @binding(1) var<storage, read_write> out: array<u32>;
// Per job, the least and the greatest height as ordered bits, for the offset and the scale of its page.
@group(0) @binding(2) var<storage, read_write> extent: array<atomic<u32>>;
@group(0) @binding(3) var<uniform> beddings: Beddings;

// The boxes of the regions that name a bedding, smallest first: world units west, north, east and south, then the
// normal of the bedding plane (east, north, up) and the units over which it fades in from a box's edge.
struct Bedding {
    box: vec4i,
    normal: vec4f,
}
struct Beddings {
    count: u32,
    boxes: array<Bedding, MAX_BEDDINGS>,
}
// As MAX_BEDDINGS of terrain.ts.
const MAX_BEDDINGS: u32 = 8u;

// The float32 bits of an unknown height in `out`, before its 16-bit codes.
const UNKNOWN32: u32 = 0xffffffffu;

// The ordered bits of a height, so that unsigned atomics take the least and the greatest.
fn ordered(h: f32) -> u32 {
    let b = bitcast<u32>(h);
    return select(b | 0x80000000u, ~b, (b & 0x80000000u) != 0u);
}

// The bedding at world units `u`: the normal of the smallest box that holds it, and its weight; a weight of 0 for none.
fn bedding_at(u: vec2i) -> vec4f {
    for (var i = 0u; i < beddings.count; i++) {
        let b = beddings.boxes[i];
        let inside = min(u - b.box.xy, b.box.zw - u);
        if (min(inside.x, inside.y) >= 0) {
            return vec4f(b.normal.xyz, clamp(f32(min(inside.x, inside.y)) / b.normal.w, 0.0, 1.0));
        }
    }
    return vec4f(0.0);
}

// A synthesized page: the plain ground from the stored ancestor, never from a synthesized level.
@compute @workgroup_size(8, 8)
fn synthesize(@builtin(global_invocation_id) id: vec3u) {
    let job = jobs[id.z];
    let shift = 22u - job.level;
    let u = ((job.texel + vec2i(id.xy)) << vec2u(shift)) + vec2i(1 << (shift - 1u));
    let h = plain_ground(u, job.stored, job.level, bedding_at(u));
    let at = id.z * 65536u + id.y * 256u + id.x;
    if (!known(h)) {
        out[at] = UNKNOWN32;
        return;
    }
    out[at] = bitcast<u32>(h);
    if (job.stamped == 0u) {
        atomicMin(&extent[2u * id.z], ordered(h));
        atomicMax(&extent[2u * id.z + 1u], ordered(h));
    }
}
