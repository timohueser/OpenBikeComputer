// Shows the last frame's picture again as a moved camera sees it, so that a moving view needs no drawn scene for each
// frame that it shows. The world stands still, so the depth and the camera of the last frame say where it showed a point.
// #include ../light/shade.wgsl
// #include picture.wgsl

struct Show {
    // The last frame's view projection, without its jitter.
    last_view_proj: mat4x4f,
    // The view rays of this frame and of the last one: that of clip point (x, y) is rays * (x, y, 1), one metre along the view.
    rays: mat3x3f,
    last_rays: mat3x3f,
    // xyz: the eye minus the last frame's eye, in metres. w: the near plane in metres.
    moved: vec4f,
    // x: the sharpening. yzw: unused.
    look: vec4f,
}

@group(0) @binding(0) var<uniform> show: Show;
// The nearest of the last frame's depths in each tile of TILE x TILE pixels.
@group(0) @binding(1) var nearest: texture_2d<f32>;

const TILE: i32 = 32;
// Reversed Z: a depth this much larger belongs to something in front.
const FRONT: f32 = 1.1;
// The rounds in which a pixel finds its place in the last frame, and the most steps of the search for something in front.
const ROUNDS: i32 = 3;
const STEPS: i32 = 8;
// The pixels between two steps of the search.
const STRIDE: f32 = 2.0;

@vertex
fn show_vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn nearest_fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let base = floor(at.xy) * f32(TILE) + 1.0;
    let size = vec2f(textureDimensions(last_depth));
    var most = 0.0;
    for (var y = 0; y < TILE; y += 2) {
        for (var x = 0; x < TILE; x += 2) {
            let four = textureGather(0, last_depth, nearest_texel, (base + vec2f(f32(x), f32(y))) / size);
            most = max(most, max(max(four.x, four.y), max(four.z, four.w)));
        }
    }
    return vec4f(most);
}

fn depth_at(uv: vec2f) -> f32 {
    return textureSampleLevel(last_depth, nearest_texel, uv, 0.0).r / DEPTH_SCALE;
}

fn screen(clip: vec4f) -> vec2f {
    let n = clip.xy / max(clip.w, 1e-9);
    return vec2f(0.5 + 0.5 * n.x, 0.5 - 0.5 * n.y);
}

// The point of this frame's `ray` at 1 / `inverse` metres along the view, in the last frame: its place and its depth.
fn last_at(ray: vec3f, inverse: f32) -> vec3f {
    let clip = show.last_view_proj * vec4f(ray + show.moved.xyz * inverse, inverse);
    return vec3f(screen(clip), show.moved.w * inverse / max(clip.w, 1e-9));
}

// How far along this frame's view the surface lies that the last frame showed at `uv` at `depth`: one over the metres.
// The curvature of the Earth moves nothing in the time of a few frames.
fn inverse_of(uv: vec2f, depth: f32) -> f32 {
    let along = dot(show.last_rays * vec3f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0), show.rays[2]) * show.moved.w - dot(show.moved.xyz, show.rays[2]) * depth;
    return depth / max(along, 1e-9);
}

@fragment
fn show_fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let output = vec2f(textureDimensions(history));
    let ray = show.rays * vec3f(at.x / output.x * 2.0 - 1.0, 1.0 - at.y / output.y * 2.0, 1.0);
    // The surface along the pixel's ray is the one that the last frame showed at the place that this surface gives: a few
    // rounds find it.
    var uv = at.xy / output;
    var depth = depth_at(uv);
    var inverse = inverse_of(uv, depth);
    for (var i = 0; i < ROUNDS; i++) {
        let next = last_at(ray, inverse).xy;
        let found = depth_at(next);
        // Something in front covered the point in the last frame. What stands beside it there fills in.
        if (i == ROUNDS - 1 && found > FRONT * depth) {
            break;
        }
        uv = next;
        depth = found;
        inverse = inverse_of(uv, depth);
    }
    // Something in front, near the pixel in the last frame, may cover it now: a search along the places that the ray had
    // there, from the nearest thing about the pixel down to the surface found.
    let tiles = textureGather(0, nearest, nearest_texel, at.xy / f32(TILE) / vec2f(textureDimensions(nearest))) / DEPTH_SCALE;
    let front = max(max(tiles.x, tiles.y), max(tiles.z, tiles.w));
    if (front > FRONT * depth) {
        let start = inverse_of(uv, front);
        let way = length((last_at(ray, start).xy - uv) * output);
        let steps = min(i32(ceil(way / STRIDE)), STEPS);
        for (var i = 0; i < steps; i++) {
            let there = last_at(ray, mix(start, inverse, f32(i) / f32(steps)));
            let found = depth_at(there.xy);
            if (found > FRONT * depth && found > 0.98 * there.z) {
                let place = last_at(ray, inverse_of(there.xy, found)).xy;
                if (depth_at(place) > found / FRONT) {
                    uv = place;
                    break;
                }
            }
        }
    }
    let colour = sharpened(history_at(uv), uv, show.look.x);
    // Half a step of the 8-bit canvas, as the resolve.
    return vec4f(finish(expand(colour)) + (dither(at.xy) - 0.5) / 255.0, 1.0);
}
