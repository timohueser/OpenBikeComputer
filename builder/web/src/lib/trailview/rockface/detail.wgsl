// The fine detail of rock: a picture of small flat faces that repeats (detail-make.wgsl). A rock face lays its beds
// on its upright planes (shade.wgsl); bare ground lays its flat faces in the plane of the map (ground/look.wgsl).
// #include settings.wgsl

// With the ground's look (gpu/layouts.ts). Layer 0: beds. Layer 1: faces as wide as high.
@group(2) @binding(14) var rock_detail: texture_2d_array<f32>;
@group(2) @binding(15) var rock_detail_sampler: sampler;

// The steepest slope that the picture holds, as detail-make.wgsl stores it, and the mean of each layer's hollows:
// the picture's coarsest level holds them, and a change of detail-make.wgsl changes them.
const DETAIL_SLOPE: f32 = 2.0;
const DETAIL_HOLLOWS: vec2f = vec2f(0.898, 0.912);
// The metres that the picture spans at the least.
const DETAIL_FINEST_M: f32 = 8.0;
// The render pixels across a texel of the finer of the two pictures that a pixel reads, at its finest.
const DETAIL_PIXELS: f32 = 0.75;
// The share of the detail that rock a few kilometres off keeps: the air between softens what stands a pixel out.
const DETAIL_FAR: f32 = 0.4;
// The detail's light: how far its slopes turn the rock's normal, how dark its hollows are (0 to 1) and how far the
// tones of its faces differ (0 to 1).
const GRAIN: f32 = 0.6;
const HOLLOW_SHADE: f32 = 0.5;
const TONES: f32 = 0.25;

// The picture of rock that lies as the ground does, `size` metres wide: xy the slope of the detail east and north,
// z its hollow about 0, w its tone about 0.
fn detail_flat_of(origin: vec2f, q: vec2f, dq: mat2x2f, size: f32) -> vec4f {
    let t = textureSampleGrad(rock_detail, rock_detail_sampler, fract(origin / size) + q / size, 1, dq[0] / size, dq[1] / size);
    return vec4f((t.xy - 0.5) * 2.0 * DETAIL_SLOPE, t.z / DETAIL_HOLLOWS.y - 1.0, t.w - 0.5);
}

// The share of an octave of distance over which the picture gives way to the one twice as wide: most pixels read one.
const DETAIL_FADE: f32 = 0.25;

// The fine detail of rock that lies as the ground does, in the plane of the map: at `q`, the point in metres east
// and north of `origin`, which changes by `dq` from one pixel to the next. The picture doubles its width with the
// distance, so a face of the detail stays a few pixels wide. Flat ground lies at a low angle to the eye, so the
// sampler reads along the pixel's long side (its anisotropy).
fn detail_flat(origin: vec2f, q: vec2f, dq: mat2x2f) -> vec4f {
    let wide = min(length(dq[0]), length(dq[1]));
    let k = max(log2(max(wide * DETAIL_PIXELS * 512.0, 1e-3)), log2(DETAIL_FINEST_M));
    let near = exp2(floor(k));
    let share = smoothstep(1.0 - DETAIL_FADE, 1.0, fract(k));
    var sum = detail_flat_of(origin, q, dq, near);
    if (share > 0.0) {
        sum = mix(sum, detail_flat_of(origin, q, dq, 2.0 * near), share);
    }
    // Far rock keeps a share of its detail, as a far face does.
    return mix(1.0, DETAIL_FAR, smoothstep(7.5, 10.5, k)) * sum;
}
