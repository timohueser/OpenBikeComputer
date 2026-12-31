// The cars of a ride, as cars.ts places them. A car draws before the terrain, as the plants do. After the frame, each
// near car draws the back faces of a box about its shadow; a pixel finds its point from the depth, as in light-pools.wgsl,
// and loses the light that the car keeps from it: the sun, where the way toward it crosses the car's two blocks (the body and
// the cab), and much of the sky under the car.
// #include ../terrain/drawn-mesh.wgsl
// #include ../terrain/view.wgsl
// #include ../ground/look.wgsl

// As CAR_WORDS of cars.ts.
struct Car {
    // Its middle on the ground in world units, and the rest of a unit.
    at: vec2i,
    part: vec2f,
    // The ways to its right, forward and up in metres along LOD space and up, w: the height of its middle above sea level,
    // the front of its cab, and unused.
    right: vec4f,
    forward: vec4f,
    up: vec4f,
    // The linear colour of its paint.
    paint: vec4f,
    // Half its width, its front and its back from the middle, and its height, in metres.
    size: vec4f,
}

@group(0) @binding(1) var<uniform> cars: array<Car, 16>;
@group(0) @binding(2) var depth: texture_depth_2d;
// xy: the render size in pixels.
@group(0) @binding(3) var<uniform> render_size: vec4f;

struct CarIn {
    @location(0) at: vec3f,
    // w: 1 for a lamp.
    @location(1) normal: vec4f,
    // The square root of the linear colour; a: 0 where the car's paint takes its place.
    @location(2) colour: vec4f,
}

struct CarOut {
    @builtin(position) clip: vec4f,
    @location(0) relative: vec3f,
    @location(1) altitude: f32,
    @location(2) @interpolate(flat) normal: vec3f,
    @location(3) @interpolate(flat) albedo: vec3f,
    @location(4) @interpolate(flat) lamp: f32,
    // The terrain's share of the sun, below 0 in a tunnel.
    @location(5) @interpolate(flat) sun: f32,
}

// Farther than NEAR_ROAD_M the terrain's own levels hold the road, a little off its true height: a car stands on them. Ground
// that lies this much higher than the road is the hill over a tunnel.
const NEAR_ROAD_M: f32 = 110.0;
const HILL_M: f32 = 4.0;
// The light of the lamps by day, and of a tunnel, over the colour, as TUNNEL_LIGHT of structures.wgsl.
const LAMP: f32 = 0.9;
const TUNNEL: vec3f = vec3f(0.5, 0.48, 0.45);

// The height of a car's middle, and whether it is in a tunnel.
fn standing(car: Car, s: vec2f) -> vec2f {
    let road = car.right.w;
    let ground = drawn_height(s);
    if (!known(ground) || ground > road + HILL_M) {
        return vec2f(road, select(0.0, 1.0, known(ground)));
    }
    return vec2f(mix(road, max(road, ground), smoothstep(NEAR_ROAD_M, 1.5 * NEAR_ROAD_M, length(s))), 0.0);
}

fn place(car: Car, s: vec2f, z: f32, p: vec3f) -> vec3f {
    let q = car.right.xyz * p.x + car.forward.xyz * p.y + car.up.xyz * p.z;
    return render_at(s + q.xy, z + q.z);
}

@vertex
fn car_vertex(v: CarIn, @builtin(instance_index) k: u32) -> CarOut {
    let car = cars[k];
    let s = lod_space(vec2f(car.at - surface.anchor) + car.part);
    let stand = standing(car, s);
    var out: CarOut;
    out.relative = place(car, s, stand.x, v.at);
    out.clip = frame.view_proj * vec4f(out.relative, 1.0);
    out.altitude = stand.x + v.at.z;
    out.normal = render_normal(car.right.xyz * v.normal.x + car.forward.xyz * v.normal.y + car.up.xyz * v.normal.z);
    out.albedo = select(car.paint.rgb, v.colour.rgb * v.colour.rgb, v.colour.a > 0.5);
    out.lamp = v.normal.w;
    out.sun = select(sun_at(s), -1.0, stand.y > 0.5);
    return out;
}

@fragment
fn car_fragment(in: CarOut) -> @location(0) vec4f {
    let n = normalize(in.normal);
    var lit = in.albedo * TUNNEL * (0.8 + 0.2 * n.z);
    if (in.sun >= 0.0) {
        lit = light_up(in.albedo, n, sun_share(in.sun, in.relative, n, LIFT_SOLID), 1.0, look.horizon.w);
    }
    return vec4f(atmosphere(lit + in.albedo * LAMP * in.lamp, in.relative, in.altitude), 1.0);
}

struct ShadowOut {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(flat) middle: vec3f,
    @location(1) @interpolate(flat) sun: f32,
    @location(2) @interpolate(flat) k: u32,
}

// As NEAR of frame/camera.ts.
const NEAR: f32 = 0.1;
// A shadow reaches at most this far, and the box this much farther. It fades out up to FADED_M from the eye.
const SHADOW_M: f32 = 9.0;
const RIM_M: f32 = 0.8;
const FADED_M: f32 = 160.0;
// The share of the sky's light that the ground under a car loses.
const UNDER: f32 = 0.75;

@vertex
fn shadow_vertex(@builtin(vertex_index) v: u32, @builtin(instance_index) k: u32) -> ShadowOut {
    // As in pool_vertex of light-pools.wgsl.
    var corners = array<u32, 36>(0u, 2u, 3u, 0u, 3u, 1u, 4u, 5u, 7u, 4u, 7u, 6u, 0u, 1u, 5u, 0u, 5u, 4u,
                                 2u, 6u, 7u, 2u, 7u, 3u, 0u, 4u, 6u, 0u, 6u, 2u, 1u, 3u, 7u, 1u, 7u, 5u);
    let corner = corners[v];
    let car = cars[k];
    let s = lod_space(vec2f(car.at - surface.anchor) + car.part);
    let stand = standing(car, s);
    var out: ShadowOut;
    out.middle = render_at(s, stand.x);
    out.sun = select(sun_at(s), 0.0, stand.y > 0.5);
    out.k = k;
    let reach = RIM_M + select(0.0, min(SHADOW_M, car.size.w * length(look.sun.xy) / max(look.sun.z, 0.05)), out.sun > 0.0);
    let low = vec3f(-car.size.x - reach, -car.size.z - reach, -1.2);
    let high = vec3f(car.size.x + reach, car.size.y + reach, 0.5);
    out.clip = frame.view_proj * vec4f(place(car, s, stand.x, select(low, high, (vec3u(corner, corner >> 1u, corner >> 2u) & vec3u(1u)) == vec3u(1u))), 1.0);
    return out;
}

// The metres of the way from q toward `to` that lie in a block.
fn crossed(q: vec3f, to: vec3f, low: vec3f, high: vec3f) -> f32 {
    let a = (low - q) / to;
    let b = (high - q) / to;
    let enter = max(min(a, b), vec3f(0.0));
    let leave = max(a, b);
    return min(leave.x, min(leave.y, leave.z)) - max(enter.x, max(enter.y, enter.z));
}

// A way of render space along the right, the forward and the up of a car.
fn in_car(car: Car, way: vec3f) -> vec3f {
    return vec3f(dot(way, render_normal(car.right.xyz)), dot(way, render_normal(car.forward.xyz)), dot(way, render_normal(car.up.xyz)));
}

@fragment
fn shadow_fragment(in: ShadowOut) -> @location(0) vec4f {
    let car = cars[in.k];
    let pixel = vec2i(in.clip.xy);
    let ndc = (vec2f(pixel) + 0.5) / render_size.xy * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    let relative = (look.forward.xyz + ndc.x * look.right.xyz + ndc.y * look.up.xyz) * (NEAR / max(textureLoad(depth, pixel, 0), 1e-9));
    let q = in_car(car, relative - in.middle);
    let size = car.size;
    let past = vec2f(abs(q.x) - size.x, max(q.y - size.y, -size.z - q.y));
    let outside = length(max(past, vec2f(0.0))) + min(max(past.x, past.y), 0.0);
    // Toward the sun in the car's frame. No part of it is 0: it divides.
    let sun = look.sun.xyz;
    let to = in_car(car, sun) + 1e-4;
    let body = crossed(q, to, vec3f(0.03 - size.x, 0.05 - size.z, 0.22), vec3f(size.x - 0.03, size.y - 0.05, 0.55 * size.w));
    let cab = crossed(q, to, vec3f(0.16 - size.x, 0.2 - size.z, 0.5 * size.w), vec3f(size.x - 0.16, car.forward.w, size.w - 0.05));
    let up = vec3f(0.0, 0.0, 1.0);
    let sky_light = luma(look.ambient.rgb);
    let sun_light = luma(look.sun_colour.rgb) * max(sun.z, 0.0) * sun_share(in.sun, relative, up, LIFT_SOLID);
    let lost = sky_light * UNDER * (1.0 - smoothstep(-0.35, 0.55, outside)) + sun_light * smoothstep(0.0, 0.3, max(body, cab));
    // The car's own sides take none of it.
    let share = lost / max(sky_light + sun_light, 1e-6) * (1.0 - smoothstep(0.1, 0.42, q.z)) * (1.0 - smoothstep(0.7 * FADED_M, FADED_M, length(in.middle)));
    return vec4f(0.0, 0.0, 0.0, share);
}
