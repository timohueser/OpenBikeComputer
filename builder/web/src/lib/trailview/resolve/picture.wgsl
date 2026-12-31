// The last frame's picture, as the resolve (resolve.wgsl) and the pass that shows it again (show.wgsl) bind and read it.
// #include history.wgsl

// The accumulated colour, compressed and encoded (`encode`).
@group(0) @binding(3) var history: texture_2d<f32>;
@group(0) @binding(4) var bilinear: sampler;
@group(0) @binding(5) var nearest_texel: sampler;
// The nearest depth about each pixel of the last frame, times DEPTH_SCALE.
@group(0) @binding(6) var last_depth: texture_2d<f32>;

// The history at a point, tone-mapped: Catmull-Rom in five bilinear reads, so a moving view stays sharp.
fn history_at(uv: vec2f) -> vec3f {
    let size = vec2f(textureDimensions(history));
    let p = uv * size;
    let t1 = floor(p - 0.5) + 0.5;
    let f = p - t1;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let t0 = (t1 - 1.0) / size;
    let t3 = (t1 + 2.0) / size;
    let t12 = (t1 + w2 / w12) / size;
    let c = textureSampleLevel(history, bilinear, vec2f(t12.x, t0.y), 0.0).rgb * (w12.x * w0.y)
        + textureSampleLevel(history, bilinear, vec2f(t0.x, t12.y), 0.0).rgb * (w0.x * w12.y)
        + textureSampleLevel(history, bilinear, t12, 0.0).rgb * (w12.x * w12.y)
        + textureSampleLevel(history, bilinear, vec2f(t3.x, t12.y), 0.0).rgb * (w3.x * w12.y)
        + textureSampleLevel(history, bilinear, vec2f(t12.x, t3.y), 0.0).rgb * (w12.x * w3.y);
    let total = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    return from_history(max(c / total, vec3f(0.0)));
}

// The canvas sharpens a colour at a point by `share` against the picture about the point, within their range so that no
// edge rings.
fn sharpened(colour: vec3f, uv: vec2f, share: f32) -> vec3f {
    let texel = 1.0 / vec2f(textureDimensions(history));
    let a = from_history(textureSampleLevel(history, bilinear, uv + vec2f(texel.x, 0.0), 0.0).rgb);
    let b = from_history(textureSampleLevel(history, bilinear, uv - vec2f(texel.x, 0.0), 0.0).rgb);
    let e = from_history(textureSampleLevel(history, bilinear, uv + vec2f(0.0, texel.y), 0.0).rgb);
    let f = from_history(textureSampleLevel(history, bilinear, uv - vec2f(0.0, texel.y), 0.0).rgb);
    let low = min(colour, min(min(a, b), min(e, f)));
    let high = max(colour, max(max(a, b), max(e, f)));
    return clamp(colour + share * (colour - 0.25 * (a + b + e + f)), low, high);
}
