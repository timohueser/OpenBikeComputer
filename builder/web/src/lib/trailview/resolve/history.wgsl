// How the history pictures hold a frame: the resolve (resolve.wgsl) writes them, and the water's mirror
// (terrain/water.wgsl) reads them.

// Keeps a far depth (reversed Z: near / distance) in the normal range of a half float.
const DEPTH_SCALE: f32 = 1e4;

fn luminance(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

fn compress(c: vec3f) -> vec3f {
    return c / (1.0 + luminance(c));
}

fn expand(c: vec3f) -> vec3f {
    return c / max(1.0 - luminance(c), 1e-4);
}

// A compressed colour for the 10 bits of the history: halved, so channels up to 2 fit, and square-rooted
// for the steps of dark tones. The Catmull-Rom filters the history in this form.
fn to_history(c: vec3f) -> vec3f {
    return sqrt(0.5 * c);
}

fn from_history(e: vec3f) -> vec3f {
    return 2.0 * e * e;
}
