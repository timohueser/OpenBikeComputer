// #include ../ground/look.wgsl

// Mottling and narrower rain streaks in world metres. Level formwork joints belong
// on upright walls. Decks follow their grade and a passage has its own panels.
fn cast_tone(p: vec3f, nz: f32, pixel: f32, joints: bool) -> f32 {
    var tone = 0.88 + 0.24 * noise(p.xy / 1.3 + p.z * vec2f(0.7, -0.5));
    let fine = 1.0 - smoothstep(0.04, 0.22, pixel);
    if (fine > 0.0) {
        let runoff = noise(p.xy / 0.18 + p.z * 0.06);
        tone -= fine * 0.18 * runoff * runoff;
        if (joints) {
            let joint = abs(fract(p.z / 0.6 + 0.5) - 0.5) * 0.6;
            tone -= fine * 0.12 * (1.0 - abs(nz)) * (1.0 - smoothstep(0.0, 0.012 + pixel, joint));
        }
    }
    return tone * mix(0.82, 1.0, smoothstep(-0.9, -0.2, nz));
}
