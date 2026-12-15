// The routes: a ribbon LIFT_M above the drawn surface through the points of route.ts, drawn after
// the terrain. Near, it lies on the ground BODY_M to each side, its edges draped on the surface; where
// lying would show it thinner than BODY_PIXELS it turns to face the eye. A pale casing and dark seam
// keep each colour legible on both light and dark terrain. Its depth moves toward the eye by
// PULL_M and PULL_PIXELS, so that the ground between two points does not hide it. It is not lit.
// One triangle strip holds all routes: a break point between two routes has no width, so no ribbon joins
// them. The first and the last point of a route are its caps: copies of its ends that move half the
// width beyond them along the line, so that the fragment stage cuts a round end from the quad between.
// At a bend, each side moves out to where the edges of the two legs meet, at most MITRE half-widths and no further
// along a leg than the next bend, so that the line holds its width and has a sharp outer corner, and a bend between
// short legs grows no shard. route.ts ends the line and starts it again at a sharper bend, whose round ends make its
// outer corner. A bend held at a limit, or that the eye sees sharper than MITRE allows, narrows. Within the limits
// each vertex lies on the edges of both legs, so that `side` stays the distance from the middle of each triangle's
// leg; where an inner vertex passes its neighbour, the strip folds and the later leg draws over the earlier.
// The bold route draws in a second instance of the strip, BOLD times as wide, on top of the others.
// A pin stands on a stem over a ring on the ground, all of a constant size on the screen: on top, a badge that
// faces the eye, or a sphere in the sun. It shows faintly through what hides it.
// #include ../terrain/drawn-mesh.wgsl

// As Frame of terrain.wgsl, which shares its buffer.
struct Frame {
    view_proj: mat4x4f,
    sun: vec4f,
    eye: f32,
    curvature: f32,
    debug: u32,
    pixel: f32,
}

// As POINT_WORDS of route.ts.
struct Point {
    at: vec2i,
    // sRGB bytes, red lowest.
    colour: u32,
    // The number of the route from 1, or 0 for a break point.
    route: u32,
}

// As PIN_WORDS of route.ts.
struct Pin {
    at: vec2i,
    // sRGB bytes, red lowest.
    colour: u32,
    // The layer of the badge plus one, 0 for a sphere, −1 for the profile marker.
    badge: i32,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<storage, read> points: array<Point>;
@group(0) @binding(2) var<storage, read> pins: array<Pin>;
@group(0) @binding(3) var badges: texture_2d_array<f32>;
@group(0) @binding(4) var badge_sampler: sampler;
// The number of the bold route, or 0 for none.
@group(0) @binding(5) var<uniform> bold: u32;

const LIFT_M: f32 = 0.3;
// A narrow ribbon on the ground, with a constant screen-space casing even in the distance.
const BODY_M: f32 = 1.0;
const BODY_PIXELS: f32 = 2.0;
const CASING_PIXELS: f32 = 1.75;
const OPACITY: f32 = 0.95;
// The body of the bold route over that of the others, in metres and in pixels.
const BOLD: f32 = 2.5;
// As MITRE of route.ts.
const MITRE: f32 = 3.0;
// The route fades in from FADE_NEAR_M to FADE_FAR_M from the eye, so that it does not cover the road under a walking eye.
const FADE_NEAR_M: f32 = 2.0;
const FADE_FAR_M: f32 = 12.0;
const PULL_M: f32 = 0.5;
const PULL_PIXELS: f32 = 4.0;
const PIN_PULL_M: f32 = 2.0;
// A pin in output pixels: the radius of its sphere, of its badge (half BADGE_SIZE of route/badge.ts) and of its ring,
// the height of its stem and the stem's half-width.
const MARKER_PIXELS: f32 = 20.0;
const SPHERE_PIXELS: f32 = 11.0;
const BADGE_PIXELS: f32 = 16.0;
const RING_PIXELS: f32 = 16.0;
const STEM_PIXELS: f32 = 34.0;
const STEM_WIDTH_PIXELS: f32 = 1.75;
// The share of its light that a pin shows where something hides it: route.ts draws the pins again behind what is drawn.
override SHOWN: f32 = 1.0;

struct RouteOut {
    @builtin(position) clip: vec4f,
    // The side from −1 to 1, and the share of it that the body fills.
    @location(0) side: f32,
    @location(1) body: f32,
    @location(2) colour: vec3f,
    // 1 where the surface under the vertex is known.
    @location(3) kept: f32,
    @location(4) fade: f32,
    // Along the line beyond its end, from 0 at the end to 1 at the tip of the cap.
    @location(5) beyond: f32,
}

fn centre(i: u32) -> vec2f {
    return lod_space(vec2f(points[i].at - surface.anchor));
}

// The ground under a point of LOD space.
fn ground(s: vec2f) -> f32 {
    return stand_height(s, surface.anchor + vec2i(round(units_of(s))));
}

fn direction(d: vec2f, fallback: vec2f) -> vec2f {
    return select(fallback, normalize(d), dot(d, d) > 1e-12);
}

// Across the direction d as the eye at c sees it, on the side of its left; a direction that runs straight at the eye turns flat.
fn across_eye(d: vec2f, c: vec3f) -> vec3f {
    let facing = cross(vec3f(d, 0.0), c) * select(1.0, -1.0, c.z > 0.0);
    return select(vec3f(-d.y, d.x, 0.0), normalize(facing), dot(facing, facing) > 1e-6 * dot(c, c));
}

// The length from s to point j, unbounded where the line runs straight on through j to point k: a step point of route.ts.
fn leg(s: vec2f, j: u32, k: u32) -> f32 {
    let to = centre(j) - s;
    let on = centre(k) - centre(j);
    let straight = points[k].route == points[j].route && dot(to, on) > 0.999 * length(to) * length(on);
    return select(length(to), 1e9, straight);
}

// The side of a bend whose legs have the unit normals a and b: 1 from both legs, 1 / cos of half the turn from the
// point, at most MITRE and reaching along the legs at most reach, but at least 1. Legs that turn back give the fallback.
fn mitre(a: vec3f, b: vec3f, fallback: vec3f, reach: f32) -> vec3f {
    let sum = a + b;
    let l = length(sum);
    // A side of length m reaches m × sin of half the turn along the legs.
    let longest = clamp(reach / max(sqrt(max(1.0 - 0.25 * l * l, 0.0)), 1e-6), 1.0, MITRE);
    return select(fallback, sum / max(0.5 * l * l, l / longest), l > 1e-3);
}

// The body of point i in an instance of the strip, over that of a route: the first instance draws every
// route but the bold one, the second only the bold one. A break point draws in neither.
fn width(i: u32, instance: u32) -> f32 {
    let route = points[i].route;
    if (route == 0u) {
        return 0.0;
    }
    if (instance == 1u) {
        return select(0.0, BOLD, route == bold);
    }
    return select(1.0, 0.0, route == bold);
}

// sRGB squared as linear light, as the colours of the terrain.
fn linear(srgb: vec3f) -> vec3f {
    return srgb * srgb;
}

// Moves p toward the eye by metres and pixels, keeping at least half its distance; its screen position stays.
fn pulled(p: vec3f, metres: f32, pixels: f32) -> vec3f {
    let reach = max(length(p), 1e-6);
    return p * max(reach - metres - pixels * frame.pixel * reach, 0.5 * reach) / reach;
}

fn eye_space(s: vec2f, h: f32) -> vec3f {
    let r = to_render(s);
    return vec3f(r, h + LIFT_M - frame.eye - frame.curvature * dot(r, r));
}

@vertex
fn route_vertex(@builtin(vertex_index) v: u32, @builtin(instance_index) instance: u32) -> RouteOut {
    let n = arrayLength(&points);
    let i = v >> 1u;
    let side = f32(v & 1u) * 2.0 - 1.0;
    let s = centre(i);
    // A neighbour of another route gives no direction: the point stands in for it. A cap looks past the end
    // that it copies, and the start cap takes the direction to the point after that end.
    let route = points[i].route;
    let starts = i == 0u || points[i - 1u].route != route;
    let ends = i + 1u >= n || points[i + 1u].route != route;
    let back_reach = select(1u, 2u, ends);
    let ahead_reach = select(1u, 2u, starts);
    let before = select(i, i - back_reach, i >= back_reach && points[i - back_reach].route == route);
    let after = select(i, i + ahead_reach, i + ahead_reach < n && points[i + ahead_reach].route == route);
    let back = direction(s - centre(before), direction(centre(after) - s, vec2f(0.0, 1.0)));
    let ahead = direction(centre(after) - s, back);
    let tangent = direction(back + ahead, back);
    let left = vec3f(-tangent.y, tangent.x, 0.0);
    let h = ground(s);
    let c = eye_space(s, select(frame.eye - LIFT_M - surface.above, h, known(h)));
    let distance = max(length(c), 1e-6);
    // Metres of one output pixel at the point.
    let metre = frame.pixel * distance;
    // With no width, both vertices of the point stand at its centre.
    let wide = width(i, instance);
    let body = max(BODY_M, BODY_PIXELS * metre) * wide;
    let half = body + CASING_PIXELS * metre * min(wide, 1.0);
    // The half-width in pixels that the body shows when it lies on the ground.
    let lying_pixels = BODY_M * length(cross(left, c)) / (distance * metre);
    let lying = 1.0 - smoothstep(1.0, 2.0, BODY_PIXELS / max(lying_pixels, 1e-6));
    let beyond = select(0.0, 1.0, ends) - select(0.0, 1.0, starts);
    let reach = min(leg(s, before, select(before, before - 1u, before > 0u)), leg(s, after, min(after + 1u, n - 1u))) / max(half, 1e-6);
    let lie_side = mitre(vec3f(-back.y, back.x, 0.0), vec3f(-ahead.y, ahead.x, 0.0), left, reach);
    let foot = s + (lie_side.xy * side + tangent * beyond) * half;
    let foot_h = ground(foot);
    let lie = eye_space(foot, select(h, foot_h, known(foot_h)));
    let across = across_eye(tangent, c);
    // The bend as the eye sees it, which turns more or less than on the ground.
    let stand_side = mitre(across_eye(back, c), across_eye(ahead, c), across, reach);
    // Along the line as the eye sees it, so that a standing cap shows its full length.
    let onward_eye = cross(c, across);
    let onward = select(vec3f(tangent, 0.0), normalize(onward_eye) * select(-1.0, 1.0, dot(onward_eye.xy, tangent) >= 0.0),
        dot(onward_eye, onward_eye) > 1e-6 * distance * distance);
    let p = pulled(mix(c + (stand_side * side + onward * beyond) * half, lie, lying), PULL_M, PULL_PIXELS);
    var out: RouteOut;
    out.clip = frame.view_proj * vec4f(p, 1.0);
    out.side = side;
    // A point with no width (a break point) keeps its strip triangles to a cap beyond the round end, where they draw nothing.
    out.beyond = select(abs(beyond), 1.0, wide == 0.0);
    out.body = body / max(half, 1e-6);
    out.colour = linear(unpack4x8unorm(points[i].colour).rgb);
    out.fade = smoothstep(FADE_NEAR_M, FADE_FAR_M, distance);
    // The crack and surface views show the terrain alone.
    out.kept = select(0.0, 1.0, known(h) && frame.debug != 3u && frame.debug != 4u);
    return out;
}

// A pale edge separates the line from shadows. A darker seam keeps light grades legible against snow.
@fragment
fn route_fragment(in: RouteOut) -> @location(0) vec4f {
    let t = length(vec2f(in.side, in.beyond));
    let aa = max(fwidth(t), 1e-6);
    if (in.kept < 0.999) {
        discard;
    }
    let cover = clamp((in.body - t) / aa + 0.5, 0.0, 1.0);
    let edge = clamp((1.0 - t) / aa, 0.0, 1.0);
    let seam = smoothstep(0.0, aa, in.body - t);
    let ribbon = in.colour * mix(0.55, 1.0, seam);
    let colour = mix(vec3f(0.92), ribbon, cover);
    return vec4f(colour, 1.0) * (edge * OPACITY * in.fade);
}

struct PinOut {
    @builtin(position) clip: vec4f,
    // −1 to 1 across the part.
    @location(0) uv: vec2f,
    // 0 the ring, 1 the stem, 2 the head.
    @location(1) @interpolate(flat) part: u32,
    @location(2) @interpolate(flat) pin: u32,
    // The axes of the head's image: right and up on the screen, and toward the eye.
    @location(3) @interpolate(flat) right: vec3f,
    @location(4) @interpolate(flat) up: vec3f,
    @location(5) @interpolate(flat) toward: vec3f,
    @location(6) kept: f32,
}

@vertex
fn pin_vertex(@builtin(vertex_index) v: u32, @builtin(instance_index) k: u32) -> PinOut {
    let corner = v % 6u;
    let uv = vec2f(f32((0x32u >> corner) & 1u), f32((0x2cu >> corner) & 1u)) * 2.0 - 1.0;
    let part = v / 6u;
    let s = lod_space(vec2f(pins[k].at - surface.anchor));
    let h = ground(s);
    let foot = eye_space(s, h);
    var out: PinOut;
    out.uv = uv;
    out.part = part;
    out.pin = k;
    out.kept = select(0.0, 1.0, known(h) && frame.debug != 3u && frame.debug != 4u);
    if (pins[k].badge < 0) {
        // A screen-facing disc centred on the ribbon. Collapse the stem and head quads in a batch with night pins.
        let m = transpose(frame.view_proj);
        let scale = vec2f(length(m[0].xyz), length(m[1].xyz)) * frame.pixel;
        let centre = frame.view_proj * vec4f(pulled(foot, PIN_PULL_M, MARKER_PIXELS), 1.0);
        out.clip = centre + vec4f(uv * scale * centre.w * select(0.0, MARKER_PIXELS, part == 0u), 0.0, 0.0);
        return out;
    }
    let distance = max(length(foot), 1e-6);
    let metre = frame.pixel * distance;
    let right = vec3f(direction(vec2f(foot.y, -foot.x), vec2f(1.0, 0.0)), 0.0);
    let up = normalize(cross(right, foot));
    let head = select(SPHERE_PIXELS, BADGE_PIXELS, pins[k].badge > 0);
    var p = foot + vec3f(uv, 0.0) * RING_PIXELS * metre;
    if (part == 1u) {
        p = foot + right * uv.x * STEM_WIDTH_PIXELS * metre + vec3f(0.0, 0.0, (uv.y * 0.5 + 0.5) * STEM_PIXELS * metre);
    } else if (part == 2u) {
        p = foot + vec3f(0.0, 0.0, (STEM_PIXELS + head) * metre) + (right * uv.x + up * uv.y) * head * metre;
    }
    out.clip = frame.view_proj * vec4f(pulled(p, PIN_PULL_M, PULL_PIXELS), 1.0);
    out.right = right;
    out.up = up;
    out.toward = -foot / distance;
    return out;
}

// Premultiplied, as the route.
@fragment
fn pin_fragment(in: PinOut) -> @location(0) vec4f {
    let pin = pins[in.pin];
    let colour = linear(unpack4x8unorm(pin.colour).rgb);
    let r = length(in.uv);
    // From the middle to the edge: of the head and the ring by the radius, of the stem across it.
    let x = select(abs(in.uv.x), r, in.part != 1u);
    let aa = max(fwidth(x), 1e-4);
    let texel = textureSample(badges, badge_sampler, in.uv * vec2f(0.5, -0.5) + 0.5, max(pin.badge, 1) - 1);
    if (in.kept < 0.999) {
        discard;
    }
    if (pin.badge < 0) {
        // A route-coloured centre, a white rim and a fine dark edge on snow.
        let d = r * MARKER_PIXELS;
        let feather = aa * MARKER_PIXELS;
        let edge = clamp((vec3f(7.5, 11.0, 13.0) - d) / feather + 0.5, vec3f(0.0), vec3f(1.0));
        let ink = mix(vec3f(0.015), vec3f(1.0), edge.y);
        let halo = 0.3 * (1.0 - smoothstep(13.0, MARKER_PIXELS, d));
        let alpha = mix(halo, 1.0, edge.z);
        return vec4f(mix(colour, mix(ink, colour, edge.x), edge.z) * alpha, alpha) * SHOWN;
    }
    if (in.part == 0u) {
        // A shadow that darkens the ground under a ring in the pin's colour.
        let shadow = 0.35 * (1.0 - smoothstep(0.0, 1.0, r));
        let ring = clamp((0.12 - abs(r - 0.82)) / aa + 0.5, 0.0, 1.0);
        return vec4f(colour * ring, max(shadow, ring)) * SHOWN;
    }
    if (in.part == 2u && pin.badge > 0) {
        return vec4f(linear(texel.rgb / max(texel.a, 1e-6)) * texel.a, texel.a) * SHOWN;
    }
    // The stem and the sphere take the sun on their round sides; the sphere's edge turns from the eye and darkens.
    let across = select(vec2f(in.uv.x, 0.0), in.uv, in.part == 2u);
    let n = normalize(in.right * across.x + in.up * across.y + in.toward * sqrt(max(1.0 - x * x, 0.0)));
    let sun = max(dot(n, frame.sun.xyz), 0.0) * frame.sun.w;
    let shine = pow(max(dot(reflect(-frame.sun.xyz, n), in.toward), 0.0), 20.0) * frame.sun.w;
    let base = select(vec3f(0.85), colour, in.part == 2u);
    let rim = mix(0.7, 1.0, dot(n, in.toward));
    let cover = clamp((1.0 - x) / aa + 0.5, 0.0, 1.0);
    return vec4f((base * (sun + 0.5) * rim + shine) * cover, cover) * SHOWN;
}
