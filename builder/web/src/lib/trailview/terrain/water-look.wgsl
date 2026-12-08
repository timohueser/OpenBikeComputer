// The look of the water's surface, which the water meshes (water.wgsl) and the ground plan's water faces
// (plan/piece.wgsl) share: a still body, dark from above and a mirror of the sky toward the horizon, with a
// sun glint, small waves near the eye, and foam where the surface falls steeply along its flow (`fall`, rise per
// metre). `sea`: the deep colour of the regions about the eye. `pixel` (metres of a pixel per metre of distance)
// and `curvature` are the frame's. Linear light, before the haze.
//
// PROTOTYPE (#4054): `look.modes.z` holds a switch per effect, from `water=` of the address. With no switch the
// look is the one before the prototype.
// #include ../ground/look.wgsl

// The body of the water in linear light.
const BODY: vec3f = vec3f(0.025, 0.098, 0.175);
// The water turns white where it falls more steeply than FOAM_LOW along its flow, up to FOAM_MOST at FOAM_HIGH.
const FOAM_LOW: f32 = 0.4;
const FOAM_HIGH: f32 = 1.0;
const FOAM_MOST: f32 = 0.35;

// The switches of the prototype, as WATER_SWITCHES of engine.ts.
const WATER_WAVES: u32 = 1u;
const WATER_SHORE: u32 = 2u;
const WATER_HORIZON: u32 = 4u;
const WATER_MIRROR: u32 = 8u;
const WATER_MARCH: u32 = 16u;
const WATER_BANDS: u32 = 32u;
const WATER_WIDE: u32 = 64u;

// `waterfixed=BITS` of the address builds the switches into the shader, as a design without switches would be.
const WATER_FIXED: i32 = -1;

fn water_has(bit: u32) -> bool {
    if (WATER_FIXED >= 0) {
        return (u32(WATER_FIXED) & bit) != 0u;
    }
    return (look.modes.z & bit) != 0u;
}

// The wind blows along this, and a second set of ripples along the other.
const WIND: vec2f = vec2f(0.8, 0.6);
const WIND_2: vec2f = vec2f(0.38, 0.925);
// Past this many metres from the shore a lake's bed is at its depth: SHORE of stamp-core.wgsl, and its wide bed.
const BED_REACH_M: f32 = 8.0;
const WIDE_SHORE_M: f32 = 24.0;
const WIDE_FIRST_M: f32 = 0.5;
// The colour of water a metre deep over a pale bed.
const SHALLOW: vec3f = vec3f(0.03, 0.2, 0.2);
// The pale bed of a shore, which the ground's own colour tints.
const PEBBLES: vec3f = vec3f(0.34, 0.32, 0.26);
// Land in a lake's mirror image where the picture does not show it.
const LAND: vec3f = vec3f(0.03, 0.045, 0.035);

// The surface at a point: its normal, how ruffled the water is where its ripples are smaller than a pixel
// (0 glassy to 1), the sparks of the sun's path, and how much of the ripples the pixel resolves.
struct WaterSurface {
    up: vec3f,
    rough: f32,
    sparks: f32,
    calm: f32,
}

// What the mirror image shows along the reflected ray: the colour of the land there and how far it covers the
// sky, and how far the picture knows the ray (0 off the screen).
struct Seen {
    colour: vec3f,
    hit: f32,
    known: f32,
}

// The value of the noise at q and its slope along q's two axes, from one fetch of the table's four texels.
fn noise_slope(q: vec2f) -> vec3f {
    let i = floor(q);
    let f = q - i;
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let t = textureGather(0, noise_table, filtered, (i + 1.0) / 256.0);
    let k = t.w - t.z - t.x + t.y;
    return vec3f(t.w + (t.z - t.w) * u.x + (t.x - t.w) * u.y + k * u.x * u.y, du.x * (t.z - t.w + k * u.y), du.y * (t.x - t.w + k * u.x));
}

fn water_surface(relative: vec3f, pixel: f32, curvature: f32) -> WaterSurface {
    let world = relative.xy + look.place.xy;
    let size = pixel * length(relative);
    // Small waves tilt the surface by the slope of the noise; far away, where a pixel spans several, it lies calm.
    let calm = 1.0 - smoothstep(0.5, 4.0, size);
    if (!water_has(WATER_WAVES)) {
        let q = world / 1.7;
        let tilt = vec2f(noise(q + vec2f(0.35, 0.0)) - noise(q - vec2f(0.35, 0.0)), noise(q + vec2f(0.0, 0.35)) - noise(q - vec2f(0.0, 0.35))) * 0.06 * calm;
        let sparks = smoothstep(0.8, 0.86, noise(q + 17.0)) * calm;
        return WaterSurface(normalize(vec3f(2.0 * curvature * relative.xy - tilt, 1.0)), 0.0, sparks, calm);
    }
    // Gusts ruffle the water in patches some hundred metres across, and leave it glassy between them.
    let gust = smoothstep(0.34, 0.62, 0.65 * noise(world / 170.0) + 0.35 * noise(world / 41.0 + 31.0));
    // Two sets of ripples with long crests across their wind: 1.3 m and 0.4 m from crest to crest.
    let side = vec2f(-WIND.y, WIND.x);
    let side_2 = vec2f(-WIND_2.y, WIND_2.x);
    let a = noise_slope(vec2f(dot(world, WIND) / 1.8, dot(world, side) / 5.0));
    let b = noise_slope(vec2f(dot(world, WIND_2) / 0.4, dot(world, side_2) / 1.1) + 9.0);
    let fine = 1.0 - smoothstep(0.12, 1.0, size);
    let slope = (WIND * a.y / 1.8 + side * a.z / 5.0) * 0.19 * (0.25 + 0.75 * gust) * calm
        + (WIND_2 * b.y / 0.4 + side_2 * b.z / 1.1) * 0.05 * (0.15 + 0.85 * gust) * fine;
    // Sparks as large as a few pixels: of the fine ripples where a pixel is under a metre, of the long ones past it.
    let sparks = smoothstep(0.72, 0.84, b.x) * fine * smoothstep(0.04, 0.12, size) * (0.3 + 0.7 * gust) + smoothstep(0.8, 0.9, a.x) * calm * (1.0 - fine) * gust;
    // What the normal does not show of the ripples ruffles the mirror image.
    let rough = (0.12 + 0.88 * gust) * (1.0 - 0.6 * calm);
    return WaterSurface(normalize(vec3f(2.0 * curvature * relative.xy - slope, 1.0)), rough, sparks, calm);
}

// Metres from the shore to where the bed is at its depth.
fn shore_reach(sea: bool) -> f32 {
    return select(select(BED_REACH_M, WIDE_SHORE_M, water_has(WATER_WIDE)), 16.0, sea);
}

// How much of the shore a point shows: none where a pixel spans the shore's reach, or where the ground is too
// coarse there to hold the bed.
fn shore_near(relative: vec3f, s: vec2f, pixel: f32, sea: bool) -> f32 {
    let reach = shore_reach(sea);
    let wide = water_has(WATER_WIDE) && !sea;
    return (1.0 - smoothstep(0.25 * reach, 0.6 * reach, pixel * length(relative))) * smoothstep(select(14.0, 12.6, wide), select(15.0, 13.6, wide), lod(s));
}

// The horizon's altitude in radians at a point of a held page, toward a bearing in turns clockwise from north; below
// the horizon where no page holds the point.
fn horizon_toward(held: Held, turns: f32) -> f32 {
    if (held.page < 0) {
        return -1.0;
    }
    let base = (held.t.whole + vec2i(held.t.part >= vec2f(0.5))) & vec2i(~255);
    let q = clamp((vec2f(held.t.whole - base) + held.t.part + 0.5) / f32(HORIZON_SPAN), vec2f(0.5), vec2f(f32(HORIZON) - 0.5));
    let uv = (vec2f(in_horizon(held.page, vec2i(0))) + q) / f32(HORIZON * GROUND_SIDE);
    let way = fract(turns) * f32(BEARINGS);
    let k = u32(way) % BEARINGS;
    let next = (k + 1u) % BEARINGS;
    let layer = i32(BEARINGS / 4u) * page_layer(held.page);
    let a = textureSampleLevel(horizons, filtered, uv, layer + i32(k / 4u), 0.0)[k % 4u];
    let b = textureSampleLevel(horizons, filtered, uv, layer + i32(next / 4u), 0.0)[next % 4u];
    return mix(a, b, fract(way)) * HORIZON_TOP;
}

// `s`: the point in LOD space. `depth`: metres of water over the bed, 1e6 where the water has no bed (a river, a
// stream). `seen`: the mirror image of the picture along the reflected ray.
fn water_look(relative: vec3f, s: vec2f, fall: f32, sea: bool, surface_at: WaterSurface, seen: Seen, depth: f32, pixel: f32) -> vec3f {
    let dir = normalize(relative);
    let world = relative.xy + look.place.xy;
    let up = surface_at.up;
    let rough = surface_at.rough;
    let mirrored = reflect(dir, up);
    // The reflection is held to 90 %: the far bank that it would show is darker than the sky.
    var fresnel = 0.02 + 0.98 * pow(clamp(1.0 - dot(-dir, up), 0.0, 1.0), 5.0);
    let held = held_at(s, u32(ceil(lod(s))));
    let sun = sun_share(sun_held(held), relative, vec3f(0.0, 0.0, 1.0), LIFT_GROUND);
    let lit = look.ambient.rgb + 0.8 * look.sun_colour.rgb * max(look.sun.z, 0.0) * sun;
    var body = select(BODY, look.sea.rgb, sea) * lit * 0.55;

    // The shore: the bed shows through shallow water, then the water turns from a pale green to its deep colour.
    var rim = 0.0;
    let near = shore_near(relative, s, pixel, sea);
    // Metres from the shore by the depth, as the bed falls (stamp-core.wgsl), and the share of the bed's reach.
    let reach = shore_reach(sea);
    var shore = depth / select(0.5, 0.3, sea);
    if (water_has(WATER_WIDE) && !sea && depth >= WIDE_FIRST_M) {
        shore = 1.0 + (depth - WIDE_FIRST_M) / (4.0 - WIDE_FIRST_M) * (WIDE_SHORE_M - 1.0);
    }
    let x = clamp(shore / reach, 0.0, 1.0);
    if (water_has(WATER_SHORE) && x < 1.0 && near > 0.0) {
        // The bed's colour is the dry ground's of the shore, wet and pale.
        let ground = albedo_held(held);
        let bed = mix(select(PEBBLES, ground, dot(ground, vec3f(1.0)) > 0.0), PEBBLES, 0.6) * vec3f(0.62, 0.74, 0.7) * lit;
        let shallow = mix(bed, SHALLOW * lit, smoothstep(0.0, 0.3, x));
        body = mix(body, mix(shallow, body, smoothstep(0.12, 1.0, x)), near);
        // Less of the sky mirrors where the bed shows.
        fresnel *= 1.0 - 0.5 * near * (1.0 - smoothstep(0.0, 0.25, x));
        // A broken line of foam at the water's edge, at least a pixel wide while a pixel is under a metre.
        let width = max(0.25 + 0.35 * noise(world / 0.9), 1.2 * pixel * length(relative));
        rim = (1.0 - smoothstep(0.3 * width, width, shore)) * (0.45 + 0.55 * noise(world / 0.35 + 3.0)) * near;
        if (water_has(WATER_BANDS) && x < 0.38) {
            // Lines of foam along the shore, as small waves leave them: each follows a depth, bent by the noise.
            let lines = pow(max(sin(shore * select(1.7, 0.9, sea) - 0.9 + 3.0 * noise(world / 13.0) + 1.5 * noise(world / 3.7)), 0.0), 12.0);
            let lace = smoothstep(0.3, 0.7, noise(world / 0.45 + 5.0)) * smoothstep(0.25, 0.55, noise(world / 6.0 + 7.0));
            rim = max(rim, lines * lace * (1.0 - smoothstep(0.12, 0.38, x)) * smoothstep(0.02, 0.06, x) * select(0.6, 0.8, sea) * near);
        }
    }

    // Ruffled water mirrors the sky from higher up, and less of it.
    let sky_dir = normalize(mirrored + vec3f(0.0, 0.0, 0.22 * rough));
    var reflected = sky(sky_dir);
    fresnel *= 1.0 - 0.3 * rough;
    // The land in the mirror image: from the picture where it knows the ray, else a dark shape under the stored horizon.
    var land = seen.colour;
    var cover = seen.hit;
    if (water_has(WATER_HORIZON) && seen.known < 1.0) {
        // The bearing of the ray in LOD space, as the sun's bearing is to its direction in the frame.
        let turn = look.sun.w - atan2(look.sun.x, look.sun.y) / 6.2831853;
        let horizon = horizon_toward(held, atan2(mirrored.x, mirrored.y) / 6.2831853 + turn);
        let under = smoothstep(-0.02, 0.02, horizon - asin(clamp(mirrored.z, -1.0, 1.0)));
        let shape = mix(LAND * lit, sky(normalize(vec3f(mirrored.xy, 0.0) + vec3f(0.0, 0.0, 1e-6))), 0.15);
        land = mix(shape, land, seen.hit);
        cover = mix(under, cover, seen.known);
    }
    reflected = mix(reflected, land, cover * (1.0 - 0.6 * rough));
    var c = mix(body, reflected, min(0.96 * fresnel, 0.9));
    // The sun's path glints in sparks rather than a sheen; ruffled water spreads it wide.
    let glint = max(dot(mirrored, look.sun.xyz), 0.0);
    let far = rough * (1.0 - surface_at.calm);
    // With waves the sun's image is small and the ripples break it into a path of glints.
    let sharp = select(400.0, 1500.0, water_has(WATER_WAVES));
    c += look.sun_colour.rgb * (4.0 * pow(glint, mix(sharp, 60.0, far)) * (1.0 - 0.8 * far) + 2.5 * surface_at.sparks * pow(glint, mix(80.0, 30.0, rough))) * sun;
    let foam = max(FOAM_MOST * smoothstep(FOAM_LOW, FOAM_HIGH, fall) * (0.6 + 0.4 * noise(world / 0.8)), rim);
    return mix(c, vec3f(0.85) * lit, foam);
}
