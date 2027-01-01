// The cars of a ride and the rider ahead, as company.ts places them. They draw before the terrain, as the plants do. After
// the frame, each near car draws the back faces of a box about its shadow; a pixel finds its point from the depth, as in
// light-pools.wgsl, and loses the light that the car keeps from it: the sun, where the way toward it crosses the car's two
// blocks (the body and the cab), and much of the sky under the car. The rider ahead does so too, with a rod for each limb.
// #include ../terrain/drawn-mesh.wgsl
// #include ../terrain/view.wgsl
// #include ../ground/look.wgsl

// Where a model stands.
struct Stand {
    // Its middle on the ground in world units, and the rest of a unit.
    at: vec2i,
    part: vec2f,
    // The ways to its right, forward and up in metres along LOD space and up, w: the height of its middle above sea level,
    // or UNKNOWN_M, and two numbers of its own.
    right: vec4f,
    forward: vec4f,
    up: vec4f,
}

// As CAR_WORDS of company.ts.
struct Car {
    // forward.w: the front of its cab.
    stand: Stand,
    // The linear colour of its paint.
    paint: vec4f,
    // Half its width, its front and its back from the middle, and its height, in metres.
    size: vec4f,
}

struct Rod {
    // w: its radius.
    from_end: vec4f,
    to_end: vec4f,
}

// As LEADER_WORDS of company.ts.
struct Leader {
    // forward.w: the rear light, 0 to 1. up.w: how far the bike leans to its right for each metre up.
    stand: Stand,
    // xyz: the rear light.
    lamp: vec4f,
    // The rows of each piece's frame.
    pieces: array<mat3x4f, 20>,
    rods: array<Rod, 12>,
}

@group(0) @binding(1) var<uniform> cars: array<Car, 16>;
@group(0) @binding(2) var<uniform> leader: Leader;
@group(0) @binding(3) var depth: texture_depth_2d;
// xy: the render size in pixels.
@group(0) @binding(4) var<uniform> render_size: vec4f;

struct SolidIn {
    @location(0) at: vec3f,
    // w: 1 for a lamp.
    @location(1) normal: vec4f,
    // The square root of the linear colour; a: 0 where the car's paint takes its place, or the number of the rider's piece.
    @location(2) colour: vec4f,
}

struct SolidOut {
    @builtin(position) clip: vec4f,
    @location(0) relative: vec3f,
    @location(1) altitude: f32,
    @location(2) normal: vec3f,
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
// As UNKNOWN_M of company.ts.
const UNKNOWN_M: f32 = -1e4;

// The height of a model's middle, and whether it is in a tunnel.
fn standing(stand: Stand, s: vec2f) -> vec2f {
    let road = stand.right.w;
    let ground = plain_height(s);
    if (road <= UNKNOWN_M) {
        return vec2f(ground, 0.0);
    }
    if (!known(ground) || ground > road + HILL_M) {
        return vec2f(road, select(0.0, 1.0, known(ground)));
    }
    return vec2f(mix(road, max(road, ground), smoothstep(NEAR_ROAD_M, 1.5 * NEAR_ROAD_M, length(s))), 0.0);
}

fn place(stand: Stand, s: vec2f, z: f32, p: vec3f) -> vec3f {
    let q = stand.right.xyz * p.x + stand.forward.xyz * p.y + stand.up.xyz * p.z;
    return render_at(s + q.xy, z + q.z);
}

fn middle(stand: Stand) -> vec2f {
    return lod_space(vec2f(stand.at - surface.anchor) + stand.part);
}

fn solid(stand: Stand, p: vec3f, n: vec3f, albedo: vec3f, lamp: f32) -> SolidOut {
    let s = middle(stand);
    let height = standing(stand, s);
    var out: SolidOut;
    out.relative = place(stand, s, height.x, p);
    out.clip = frame.view_proj * vec4f(out.relative, 1.0);
    out.altitude = height.x + p.z;
    out.normal = render_normal(stand.right.xyz * n.x + stand.forward.xyz * n.y + stand.up.xyz * n.z);
    out.albedo = albedo;
    out.lamp = lamp;
    out.sun = select(sun_at(s), -1.0, height.y > 0.5);
    return out;
}

@vertex
fn car_vertex(v: SolidIn, @builtin(instance_index) k: u32) -> SolidOut {
    return solid(cars[k].stand, v.at, v.normal.xyz, select(cars[k].paint.rgb, v.colour.rgb * v.colour.rgb, v.colour.a > 0.5), v.normal.w * LAMP);
}

@vertex
fn rider_vertex(v: SolidIn) -> SolidOut {
    let piece = leader.pieces[u32(round(v.colour.a * 255.0))];
    return solid(leader.stand, vec4f(v.at, 1.0) * piece, vec4f(v.normal.xyz, 0.0) * piece, v.colour.rgb * v.colour.rgb, v.normal.w * (0.3 + 3.0 * leader.stand.forward.w));
}

@fragment
fn solid_fragment(in: SolidOut) -> @location(0) vec4f {
    let n = normalize(in.normal);
    var lit = in.albedo * TUNNEL * (0.8 + 0.2 * n.z);
    if (in.sun >= 0.0) {
        lit = light_up(in.albedo, n, sun_share(in.sun, in.relative, n, LIFT_SOLID), 1.0, look.horizon.w);
    }
    return vec4f(atmosphere(lit + in.albedo * in.lamp, in.relative, in.altitude), 1.0);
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

// As in pool_vertex of light-pools.wgsl.
const CORNERS = array<u32, 36>(0u, 2u, 3u, 0u, 3u, 1u, 4u, 5u, 7u, 4u, 7u, 6u, 0u, 1u, 5u, 0u, 5u, 4u,
                               2u, 6u, 7u, 2u, 7u, 3u, 0u, 4u, 6u, 0u, 6u, 2u, 1u, 3u, 7u, 1u, 7u, 5u);

@vertex
fn shadow_vertex(@builtin(vertex_index) v: u32, @builtin(instance_index) k: u32) -> ShadowOut {
    var corners = CORNERS;
    return boxed(cars[k].stand, k, corners[v], cars[k].size);
}

// The bike and its rider: half the width, the front, the back and the height.
const LEADER_SIZE: vec4f = vec4f(0.3, 0.95, 0.8, 1.7);

@vertex
fn rider_shadow_vertex(@builtin(vertex_index) v: u32) -> ShadowOut {
    var corners = CORNERS;
    return boxed(leader.stand, 0u, corners[v], LEADER_SIZE);
}

// A corner of the box about the shadow of a model.
fn boxed(stand: Stand, k: u32, corner: u32, size: vec4f) -> ShadowOut {
    let s = middle(stand);
    let height = standing(stand, s);
    var out: ShadowOut;
    out.middle = render_at(s, height.x);
    // As in `solid`: under 0 in a tunnel.
    out.sun = select(sun_at(s), -1.0, height.y > 0.5);
    out.k = k;
    let reach = RIM_M + select(0.0, min(SHADOW_M, size.w * length(look.sun.xy) / max(look.sun.z, 0.05)), out.sun > 0.0);
    let low = vec3f(-size.x - reach, -size.z - reach, -1.2);
    let high = vec3f(size.x + reach, size.y + reach, 0.5);
    out.clip = frame.view_proj * vec4f(place(stand, s, height.x, select(low, high, (vec3u(corner, corner >> 1u, corner >> 2u) & vec3u(1u)) == vec3u(1u))), 1.0);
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

// A way of render space along the right, the forward and the up of a model.
fn along_axes(stand: Stand, way: vec3f) -> vec3f {
    return vec3f(dot(way, render_normal(stand.right.xyz)), dot(way, render_normal(stand.forward.xyz)), dot(way, render_normal(stand.up.xyz)));
}

// The point of the frame at a pixel, from the eye.
fn point_at(clip: vec4f) -> vec3f {
    let pixel = vec2i(clip.xy);
    let ndc = (vec2f(pixel) + 0.5) / render_size.xy * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    return (look.forward.xyz + ndc.x * look.right.xyz + ndc.y * look.up.xyz) * (NEAR / max(textureLoad(depth, pixel, 0), 1e-9));
}

// The share of its light that a point of the ground loses, which has lost these shares of the sky's and of the sun's. What
// stands over the road takes none of it.
fn lost_share(in: ShadowOut, relative: vec3f, above: f32, under: f32, veil: f32) -> f32 {
    let sky_light = luma(look.ambient.rgb);
    let sun_light = luma(look.sun_colour.rgb) * max(look.sun.z, 0.0) * sun_share(max(in.sun, 0.0), relative, vec3f(0.0, 0.0, 1.0), LIFT_SOLID);
    return (sky_light * under + sun_light * veil) / max(sky_light + sun_light, 1e-6) * (1.0 - smoothstep(0.1, 0.42, above)) * (1.0 - smoothstep(0.7 * FADED_M, FADED_M, length(in.middle)));
}

@fragment
fn shadow_fragment(in: ShadowOut) -> @location(0) vec4f {
    let car = cars[in.k];
    let relative = point_at(in.clip);
    let q = along_axes(car.stand, relative - in.middle);
    let size = car.size;
    let past = vec2f(abs(q.x) - size.x, max(q.y - size.y, -size.z - q.y));
    let outside = length(max(past, vec2f(0.0))) + min(max(past.x, past.y), 0.0);
    // Toward the sun in the car's frame. No part of it is 0: it divides.
    let to = along_axes(car.stand, look.sun.xyz) + 1e-4;
    let body = crossed(q, to, vec3f(0.03 - size.x, 0.05 - size.z, 0.22), vec3f(size.x - 0.03, size.y - 0.05, 0.6 * size.w));
    let cab = crossed(q, to, vec3f(0.16 - size.x, 0.2 - size.z, 0.5 * size.w), vec3f(size.x - 0.16, car.stand.forward.w, size.w - 0.05));
    return vec4f(0.0, 0.0, 0.0, lost_share(in, relative, q.z, UNDER * (1.0 - smoothstep(-0.35, 0.55, outside)), smoothstep(0.0, 0.3, max(body, cab))));
}

// How much of the sun a rod takes from q, whose way toward it is `to`: the nearer the rod, the sharper its edge.
fn behind_rod(q: vec3f, to: vec3f, rod: Rod) -> f32 {
    let a = rod.from_end.xyz;
    let d = rod.to_end.xyz - a;
    let w = q - a;
    let across = dot(to, d);
    let p = a + d * clamp((dot(d, w) - across * dot(to, w)) / max(dot(d, d) - across * across, 1e-6), 0.0, 1.0);
    let t = max(dot(p - q, to), 0.0);
    let soft = 0.008 + 0.02 * t;
    return 1.0 - smoothstep(rod.from_end.w - soft, rod.from_end.w + soft, length(w + a + t * to - p));
}

// The same for the tyre of the wheel whose hub lies at y, over the road by its radius.
const WHEEL_M: f32 = 0.34;
fn behind_wheel(q: vec3f, to: vec3f, y: f32) -> f32 {
    let t = (leader.stand.up.w * q.z - q.x) / (to.x - leader.stand.up.w * to.z);
    let p = q + t * to;
    let soft = 0.01 + 0.02 * abs(t);
    return select(0.0, 1.0 - smoothstep(0.02 - 0.5 * soft, 0.02 + soft, abs(length(p.yz - vec2f(y, WHEEL_M)) - WHEEL_M + 0.02)), t > 0.0 && t < 4.0);
}

const REAR_LIGHT: vec3f = vec3f(1.0, 0.05, 0.025);

@fragment
fn rider_shadow_fragment(in: ShadowOut) -> @location(0) vec4f {
    let relative = point_at(in.clip);
    let stand = leader.stand;
    let q = along_axes(stand, relative - in.middle);
    let to = along_axes(stand, look.sun.xyz) + 1e-4;
    var veil = 0.0;
    if (in.sun > 0.0 && q.z < 0.42) {
        for (var i = 0; i < 12; i++) {
            veil = max(veil, behind_rod(q, to, leader.rods[i]));
        }
        veil = max(veil, max(behind_wheel(q, to, -0.43), behind_wheel(q, to, 0.6)));
    }
    // The ground under the wheels sees less of the sky, and takes the red of the lamp.
    let under = 0.5 * (1.0 - smoothstep(0.0, 0.34, length(vec2f(q.x, q.y - clamp(q.y, -0.43, 0.6)))));
    let red = stand.forward.w * (1.0 - smoothstep(0.0, 1.0, length(vec2f(q.x / 0.5, (q.y + 1.05) / 0.9)))) * (1.0 - smoothstep(0.1, 0.4, abs(q.z)));
    // Daylight drowns the red. In a tunnel there is none.
    let day = select(luma(look.ambient.rgb) + luma(look.sun_colour.rgb) * max(look.sun.z, 0.0), 0.0, in.sun < 0.0);
    return vec4f(REAR_LIGHT * 0.12 * red / (1.0 + 8.0 * day), lost_share(in, relative, q.z, under, veil));
}

struct HaloOut {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
}

@vertex
fn halo_vertex(@builtin(vertex_index) v: u32) -> HaloOut {
    var quad = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
    let stand = leader.stand;
    let s = middle(stand);
    let light = stand.forward.w;
    var p = place(stand, s, standing(stand, s).x, leader.lamp.xyz);
    // Before the lamp, and as large as the eye sees a lamp of this light.
    p *= 1.0 - 0.06 / max(length(p), 0.1);
    let wide = normalize(look.right.xyz);
    let high = normalize(look.up.xyz);
    var out: HaloOut;
    out.at = quad[v];
    out.clip = frame.view_proj * vec4f(p + (wide * quad[v].x + high * quad[v].y) * (0.05 + 0.17 * light), 1.0);
    return out;
}

@fragment
fn halo_fragment(in: HaloOut) -> @location(0) vec4f {
    let d = length(in.at);
    let light = leader.stand.forward.w;
    return vec4f((REAR_LIGHT * pow(max(0.0, 1.0 - d), 2.6) * 0.9 + vec3f(1.0, 0.6, 0.45) * smoothstep(0.13, 0.03, d)) * (0.15 + light), 0.0);
}
