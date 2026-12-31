// The look of the water's surface, which the water meshes (water.wgsl) and the ground plan's water faces
// (plan/piece.wgsl) share. Gusts ruffle it in patches, and ripples tilt it near the eye (`water_surface`): they stand
// still at 0 on the clock (look.place.z), and else the wind or the river carries them. It is dark from above and a mirror toward the horizon: of the sky, and of the land where the
// caller has its image (`seen`). The sun glints on it, small near the eye and a path far away. At a lake's shore the
// bed shows through and broken foam lies at its edge. It foams where it falls
// steeply along its flow (`fall`, rise per metre). `sea`: the deep colour of the regions about the eye. `pixel`
// (metres of a pixel per metre of distance) and `curvature` are the frame's. Linear light, before the haze.
// #include ../ground/look.wgsl

// For lakes the terrain is a bed with its own shore shading (bed_depth of stamp-core.wgsl).
override BED_DRAW: bool = false;

// The body of the water in linear light.
const BODY: vec3f = vec3f(0.025, 0.098, 0.175);
// The water turns white where it falls more steeply than FOAM_LOW along its flow, up to FOAM_MOST at FOAM_HIGH.
const FOAM_LOW: f32 = 0.4;
const FOAM_HIGH: f32 = 1.0;
const FOAM_MOST: f32 = 0.35;
// The wind blows along WIND. The long ripples run across it, the short ones across WIND_2.
const WIND: vec2f = vec2f(0.8, 0.6);
const WIND_2: vec2f = vec2f(0.38, 0.925);
// Metres a second of the long and the short ripples, of the wide and the narrow gusts.
const RUNS: vec4f = vec4f(1.7, 0.8, 5.0, 3.0);
// The seconds that a pattern of ripples runs with a river before the next one takes its place: one that ran on would
// shear apart where the river's speed changes.
const RIVER_S: f32 = 3.0;
// Only the first slope of the lake bed shows through (BED_DEPTH / SHORE_SLOPE in stamp-core.wgsl).
const SHORE_M: f32 = 8.0;
// The distance to the shore of water that shows none.
const NO_SHORE: f32 = 1e6;
// The pale bed of a shore, which the ground's own colour tints.
const PEBBLES: vec3f = vec3f(0.34, 0.32, 0.26);

// The surface at a point.
struct WaterSurface {
    up: vec3f,
    // How ruffled the water is where its ripples are smaller than a pixel: 0 glassy to 1.
    rough: f32,
    // The glints of single ripples in the sun's path.
    sparks: f32,
    // How much of the long ripples the pixel resolves: 1 near the eye to 0.
    calm: f32,
    // The broken foam of steep water, 0 to 1.
    froth: f32,
}

// The noises of the long and the short ripples at two points in metres, as noise_slope gives them.
struct Ripples {
    long: vec3f,
    short: vec3f,
    froth: f32,
}

fn ripples_at(a: vec2f, b: vec2f, foams: bool) -> Ripples {
    var froth = 0.0;
    if (foams) {
        froth = noise(a / 0.8);
    }
    return Ripples(noise_slope(vec2f(dot(a, WIND) / 1.8, dot(a, vec2f(-WIND.y, WIND.x)) / 5.0)), noise_slope(vec2f(dot(b, WIND_2) / 0.4, dot(b, vec2f(-WIND_2.y, WIND_2.x)) / 1.1) + 9.0), froth);
}

// Metres a second of a river that falls along `g`, in metres per metre.
fn river_flow(g: vec2f) -> vec2f {
    let fall = max(length(g), 1e-6);
    return g * min(12.0 / sqrt(fall), 3.5 / fall);
}

// The value of the noise at q and its slope along q's two axes, from one read of the table's four texels.
fn noise_slope(q: vec2f) -> vec3f {
    let i = floor(q);
    let f = q - i;
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let t = textureGather(0, noise_table, filtered, (i + 1.0) / 256.0);
    let k = t.w - t.z - t.x + t.y;
    return vec3f(t.w + (t.z - t.w) * u.x + (t.x - t.w) * u.y + k * u.x * u.y, du.x * (t.z - t.w + k * u.y), du.y * (t.x - t.w + k * u.x));
}

// `river`: whether the water runs with `flow` in metres a second and not with the wind. `fall`: as in water_look.
fn water_surface(relative: vec3f, pixel: f32, curvature: f32, river: bool, flow: vec2f, fall: f32) -> WaterSurface {
    let world = relative.xy + look.place.xy;
    let clock = look.place.z;
    // Metres across a pixel. Far away, where a pixel spans several ripples, the surface lies flat.
    let size = pixel * length(relative);
    let calm = 1.0 - smoothstep(0.5, 4.0, size);
    let fine = 1.0 - smoothstep(0.12, 1.0, size);
    // Gusts ruffle the water in patches some hundred metres across, and leave it glassy between them.
    let gust = smoothstep(0.34, 0.62, 0.65 * noise((world - WIND * RUNS.z * clock) / 170.0) + 0.35 * noise((world - WIND * RUNS.w * clock) / 41.0 + 31.0));
    // Two sets of ripples with long crests across their wind: 1.8 m by 5 m, and 0.4 m by 1.1 m near the eye.
    let side = vec2f(-WIND.y, WIND.x);
    let side_2 = vec2f(-WIND_2.y, WIND_2.x);
    let foams = fall > FOAM_LOW;
    var at: Ripples;
    if (river && clock > 0.0) {
        // Two patterns, half their time apart, each fading in and out. Their time runs apart from place to place.
        let since = clock / RIVER_S + 2.0 * noise(world / 90.0);
        for (var i = 0; i < 2; i++) {
            let turn = since + 0.5 * f32(i);
            let share = 1.0 - abs(2.0 * fract(turn) - 1.0);
            let p = world - flow * (fract(turn) - 0.5) * RIVER_S + vec2f(23.7, 41.3) * (floor(turn) % 16.0) + 7.1 * f32(i);
            let r = ripples_at(p, p, foams);
            at.long += share * r.long;
            at.short += share * r.short;
            at.froth += share * r.froth;
        }
    } else {
        at = ripples_at(world - WIND * RUNS.x * clock, world - WIND_2 * RUNS.y * clock, foams);
    }
    let a = at.long;
    let b = at.short;
    let slope = (WIND * a.y / 1.8 + side * a.z / 5.0) * 0.19 * (0.25 + 0.75 * gust) * calm
        + (WIND_2 * b.y / 0.4 + side_2 * b.z / 1.1) * 0.05 * (0.15 + 0.85 * gust) * fine;
    // Sparks a few pixels large: of the short ripples where a pixel is under a metre, of the long ones past it.
    let sparks = smoothstep(0.72, 0.84, b.x) * fine * smoothstep(0.04, 0.12, size) * (0.3 + 0.7 * gust) + smoothstep(0.8, 0.9, a.x) * calm * (1.0 - fine) * gust;
    // The ripples that the normal does not show ruffle the mirror image.
    let rough = (0.12 + 0.88 * gust) * (1.0 - 0.6 * calm);
    return WaterSurface(normalize(vec3f(2.0 * curvature * relative.xy - slope, 1.0)), rough, sparks, calm, at.froth);
}

// How much of a lake's shore a point shows: none where a pixel spans the shore, or where the terrain is too
// coarse there to hold the bed's shelf.
fn shore_near(relative: vec3f, s: vec2f, pixel: f32) -> f32 {
    return (1.0 - smoothstep(0.25 * SHORE_M, 0.6 * SHORE_M, pixel * length(relative))) * smoothstep(12.6, 13.6, lod(s));
}

// `s`: the point in LOD space. `at`: its surface. `held`: its ground page (held_at at its LOD). `seen`: the land in
// the mirror image along the reflected ray, and in `a` how far it covers the sky. `shore`: metres from a lake's shore,
// NO_SHORE for other water.
fn water_look(relative: vec3f, s: vec2f, fall: f32, sea: bool, at: WaterSurface, held: Held, seen: vec4f, shore: f32, pixel: f32) -> vec3f {
    let dir = normalize(relative);
    let world = relative.xy + look.place.xy;
    let mirrored = reflect(dir, at.up);
    // The reflection is held to 90 %: the far bank that it would show is darker than the sky.
    var fresnel = 0.02 + 0.98 * pow(clamp(1.0 - dot(-dir, at.up), 0.0, 1.0), 5.0);
    let sun = sun_share(sun_held(held), relative, vec3f(0.0, 0.0, 1.0), LIFT_GROUND);
    let lit = look.ambient.rgb + 0.8 * look.sun_colour.rgb * max(look.sun.z, 0.0) * sun;
    var body = 0.55 * select(BODY, look.sea.rgb, sea) * lit;
    // At steep viewing angles the mirror nearly vanishes. Sun-facing ripples still scatter more light.
    let ripple = clamp(2.5 * dot(at.up.xy, look.sun.xy), -0.3, 0.3);
    body *= 1.0 + select(0.0, ripple * sun * at.calm, !sea && !BED_DRAW);
    var foam = FOAM_MOST * smoothstep(FOAM_LOW, FOAM_HIGH, fall) * (0.6 + 0.4 * at.froth);
    let x = shore / SHORE_M;
    if (x < 1.0) {
        let near = shore_near(relative, s, pixel);
        // The lake absorbs the red of the bed first. Let the bottom fade into the local
        // water colour, with a little variation along the bank.
        let ground = albedo_held(held);
        let bed = mix(select(PEBBLES, ground, dot(ground, vec3f(1.0)) > 0.0), PEBBLES, 0.6);
        let wash = noise(world / 6.0 + 7.0);
        let depth = x * (1.3 - 0.3 * wash);
        let clear = near * (1.0 - smoothstep(0.0, 1.0, depth));
        body = mix(body, bed * vec3f(0.44, 0.64, 0.74) * lit, clear * (0.45 + 0.35 * wash));
        // Less of the sky mirrors where the bed shows.
        fresnel *= 1.0 - 0.4 * clear;
        // A broken line of foam at the water's edge, at least a pixel wide.
        let width = max(0.22 + 0.35 * noise(world / 0.9), pixel * length(relative));
        let lace = smoothstep(0.36, 0.78, noise(world / 0.35 + 3.0)) * wash;
        foam = max(foam, 0.65 * lace * (1.0 - smoothstep(0.0, width, shore)) * clear);
    }
    // Ruffled water mirrors the sky from higher up, and less of it. The land's image lies over the sky's, fainter
    // on ruffled water.
    fresnel *= 1.0 - 0.3 * at.rough;
    let reflected = mix(sky(normalize(mirrored + vec3f(0.0, 0.0, 0.22 * at.rough))), seen.rgb, seen.a * (1.0 - 0.6 * at.rough));
    var c = mix(body, reflected, min(0.96 * fresnel, 0.9));
    // The sun's image is small on water whose ripples show, and ruffled water far away widens it to a path. The
    // ripples glint in sparks about it.
    let glint = max(dot(mirrored, look.sun.xyz), 0.0);
    let far = at.rough * (1.0 - at.calm);
    c += look.sun_colour.rgb * (4.0 * pow(glint, mix(1500.0, 60.0, far)) * (1.0 - 0.8 * far) + 2.5 * at.sparks * pow(glint, mix(80.0, 30.0, at.rough))) * sun;
    return mix(c, vec3f(0.85) * lit, foam);
}
