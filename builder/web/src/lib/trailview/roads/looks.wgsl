// The looks of the faces of a way: asphalt with its grain and markings by class; concrete, setts
// and pavers; gravel, dirt and grass tracks; trodden trails; a track's ballast; a town street's kerb and sidewalk. Each detail
// fades to its mean once a pixel spans it, so the far look keeps the colour of the paint. A look says the share
// of the ground that shows through it, and plan/piece.wgsl mixes that share of the ground's colour into it.
// What moves a way's shape reads the place, so it runs on over any border. Only what shades reads the way's count.
// #include ../ground/look.wgsl
// #include track-looks.wgsl
// #include details.wgsl
// #include look-codes.wgsl

// As MAT of section.ts.
const MAT_KERB: u32 = 2u;
const MAT_SIDEWALK: u32 = 3u;
// A ground plan slab's kerb top (kerb_top_m of roads.json) and its bevel, and the edging stone along its back edge on
// a slab at least EDGING_MIN_M wide, as the kerb profile of section.ts.
const KERB_TOP_M: f32 = 0.16;
const KERB_BEVEL_M: f32 = 0.025;
const EDGING_M: f32 = 0.1;
const EDGING_MIN_M: f32 = 0.36;
// As CF of section.ts.
const CF_NO_LEFT_LINE: u32 = 8u;
const CF_NO_RIGHT_LINE: u32 = 16u;
const CODE_MAIN: u32 = 1u;
const LOOK_GIVE_WAY: u32 = 15u;
const LOOK_ZEBRA: u32 = 16u;
const LOOK_ZEBRA_SETT: u32 = 17u;
const LOOK_ZEBRA_PAVERS: u32 = 18u;
const LOOK_ZEBRA_CONCRETE: u32 = 19u;
// Asphalt turns to each class's paint toward this distance.
const CORRIDOR_RANGE_M: f32 = 600.0;
// A zebra's stripes keep this far off the carriageway's edges.
const ZEBRA_CLEAR_M: f32 = 0.35;
// The give-way line; its dashes keep this far off the edges; then the outlined triangle in the lane that stops, pointing at its driver: metres back from the line, its base, its length and its stroke.
const GIVE_WAY_M: f32 = 0.3;
const GIVE_WAY_CLEAR_M: f32 = 0.15;
const TRIANGLE_BACK_M: f32 = 1.2;
const TRIANGLE_BASE_M: f32 = 1.2;
const TRIANGLE_LENGTH_M: f32 = 2.6;
const TRIANGLE_STROKE_M: f32 = 0.15;

// The half-width's step, HALF_STEP_M of look-codes.wgsl.
const EDGE_SLACK_M: f32 = 0.025;
// As section.ts: how far a track's bed runs past its half-width.
const SPILL_M: f32 = 0.35;
// The mean of the gravel's tuft noise, by the table of ground.ts.
const GRAVEL_TUFT_MEAN: f32 = 0.27;
// How far in from the mesh's edge a soil way ends: the least, and how much more a noise adds.
const SOIL_REACH_M: f32 = 0.08;
const SOIL_REACH_WANDER_M: f32 = 0.12;
// The shoulders of SHOULDER_M of bins.ts by a way's drawn code, and how far in a paved one ends. A one-way road and a one-way
// main road share code 7, so both take the narrower shoulder.
const SHOULDER_MAIN_M: f32 = 0.6;
const SHOULDER_ROAD_M: f32 = 0.4;
const PAVED_REACH_M: f32 = 0.12;

// The first material of details.wgsl.
const DETAIL_MATS: u32 = 40u;

struct WayLook {
    albedo: vec3f,
    // A bump of the normal, in the world. Only its part along the face counts (bumped).
    bump: vec3f,
    // The share of the ground that shows through.
    ground: f32,
    // Gloss, and the share of a mirror: a puddle.
    spec: f32,
    mirror: f32,
}

// What a pixel of a way shows: `p` in world metres, `across` metres from the middle and `half` metres wide on
// each side, `along` its count along the way, a pixel `pw` metres wide that spans `cw` across and `aw` along.
struct WayPixel {
    p: vec2f,
    across: f32,
    half: f32,
    along: f32,
    pw: f32,
    cw: f32,
    aw: f32,
    // The share by which its edge opens whatever its flags: a piece's, where its face goes on past its frame's edge.
    open: f32,
}

fn surface_colour(region: u32, code: u32) -> vec3f {
    return rule(region, slot_roads() + i32(code) - 1).rgb;
}

// A detail of `size` metres where a pixel is `pw` metres wide: 1 while it is resolved, 0 once a pixel spans it.
fn seen(size: f32, pw: f32) -> f32 {
    return 1.0 - smoothstep(0.25 * size, size, pw);
}

// Pebbles about `size` metres across: x their tone in [-0.5, 0.5], y how deep in a joint (0 in the joint),
// z a second hash; faded to their mean beyond resolution.
fn pebbles(p: vec2f, size: f32, pw: f32) -> vec3f {
    let s = seen(size, pw);
    if (s <= 0.0) {
        return vec3f(0.0, 1.0, 0.5);
    }
    let v = voronoi(p, size);
    return vec3f((v.x - 0.5) * s, mix(1.0, smoothstep(0.0, 0.3, v.y), s), v.z);
}

// The asphalt's own texture: tone patches, aggregate, chips. Mean about 1.
fn asphalt_grain(p: vec2f, pw: f32) -> f32 {
    var t = 0.86 + 0.19 * noise(p / 9.0) + 0.09 * noise(p / 37.0 + 11.0);
    let fine = seen(0.03, pw);
    let mid = seen(0.12, pw);
    t *= 1.0 + 0.16 * mid * (noise(p / 0.05 + 3.0) - 0.5) + 0.3 * fine * (noise(p / 0.011) - 0.5);
    // Light chips of aggregate, about 1 cm.
    let chip = step(0.9, hash(floor(p / 0.012)));
    t *= 1.0 + fine * (0.5 * chip - 0.05);
    return t;
}

// A carriageway's asphalt, a function of the place alone, so that the ways at a junction and its faces show one
// surface. Main, minor and one-way roads share one base near the eye, which turns to each class's own paint
// toward CORRIDOR_RANGE_M.
fn asphalt(code: u32, region: u32, p: vec2f, pw: f32) -> vec3f {
    var base = surface_colour(region, code);
    if (code <= 2u || code == CODE_ONEWAY) {
        let mean = 0.5 * (surface_colour(region, 1u) + surface_colour(region, 2u));
        base = mix(mean, base, smoothstep(0.4 * CORRIDOR_RANGE_M, 0.9 * CORRIDOR_RANGE_M, length(p - look.place.xy)));
    }
    return base * asphalt_grain(p, pw);
}

// The share by which a pixel's edge opens: on a side of its way that opens into a junction's faces (`flags` are the
// face's, CF of section.ts), or by the pixel's own share. An open edge has no line, and it does not fray.
fn opens(w: WayPixel, flags: u32) -> f32 {
    let side = (w.across > 0.0 && (flags & CF_NO_LEFT_LINE) != 0u) || (w.across < 0.0 && (flags & CF_NO_RIGHT_LINE) != 0u);
    return select(w.open, 1.0, side);
}

// The lines of a way, by class: `mat` LOOK_MAIN or LOOK_MOTORWAY, `oneway` without a middle line.
fn markings(mat: u32, oneway: bool, region: u32, w: WayPixel, flags: u32) -> f32 {
    let inside = w.half - abs(w.across);
    let dash = rule(region, slot_dashes());
    let edge = 1.0 - opens(w, flags);
    var m = 0.0;
    if (mat == LOOK_MOTORWAY) {
        m = band(inside, 0.25, 0.45, w.cw) * edge;
        if (oneway) {
            let lanes = max(1.0, round(2.0 * w.half / 3.5));
            let lane = 2.0 * w.half / lanes;
            for (var k = 1.0; k < lanes; k += 1.0) {
                m = max(m, band(w.across + w.half - k * lane, -0.075, 0.075, w.cw) * dashes(w.along, dash.z, dash.w, k * 3.0, w.aw));
            }
        } else {
            m = max(m, band(w.across, -0.075, 0.075, w.cw));
        }
    } else if (w.half >= MARKED_HALF_M) {
        m = band(inside, 0.2, 0.35, w.cw) * edge;
        if (!oneway) {
            m = max(m, band(w.across, -0.06, 0.06, w.cw) * dashes(w.along, dash.x, dash.y, 0.0, w.aw));
        } else {
            let lanes = round(2.0 * w.half / 3.4);
            if (lanes >= 2.0) {
                let lane = 2.0 * w.half / lanes;
                for (var k = 1.0; k < lanes; k += 1.0) {
                    m = max(m, band(w.across + w.half - k * lane, -0.06, 0.06, w.cw) * dashes(w.along, dash.x, dash.y, 0.0, w.aw));
                }
            }
        }
    }
    return m;
}

// A paved road: the asphalt of the place and, by class, markings. Past `half` it is the shoulder: a paved strip
// on a main road, a gravel verge on a minor one, each fraying into the ground at its outer edge.
fn paved_look(mat: u32, code: u32, region: u32, w: WayPixel, flags: u32) -> WayLook {
    var out = WayLook(vec3f(0.0), vec3f(0.0), 0.0, 0.0, 0.0);
    let p = w.p;
    let edge = w.half - abs(w.across);
    if (edge < 0.0) {
        let out_m = -edge;
        let room = select(SHOULDER_ROAD_M, SHOULDER_MAIN_M, code == CODE_MAIN) - out_m;
        if (mat == LOOK_ASPHALT) {
            // A gravel verge: pebbles and grass that takes over toward its outer edge.
            let peb = pebbles(p, 0.035, w.pw);
            out.albedo = surface_colour(region, CODE_GRAVEL) * (0.92 + 0.12 * noise(p / 0.7)) * (1.0 + 0.4 * peb.x) * mix(0.75, 1.0, peb.y);
            out.ground = gives_way(smoothstep(0.05, 0.45, out_m + 0.18 * (noise(p / 0.6) - 0.5) + 0.1 * (noise(p / 0.17) - 0.5)), room, PAVED_REACH_M);
        } else {
            // A paved shoulder: the road's asphalt, dustier, with grit; grass creeps over its outer edge.
            out.albedo = asphalt(code, region, p, w.pw) * 1.08 * (1.0 + 0.1 * (noise(p / 0.4) - 0.5));
            out.ground = gives_way(smoothstep(0.42, 0.62, out_m + 0.12 * (noise(p / 0.5) - 0.5) + 0.06 * seen(0.11, w.pw) * (noise(p / 0.11) - 0.5)), room, PAVED_REACH_M);
        }
        return out;
    }
    var c = asphalt(code, region, p, w.pw);
    // A compacted edge separates narrow asphalt paths from the carriageway.
    // On residential roads the two wheel paths per lane polish the aggregate.
    if (mat == LOOK_ASPHALT) {
        let closed = (1.0 - opens(w, flags)) * seen(0.8, w.cw);
        if (w.half < 2.0) {
            let rim = 1.0 - smoothstep(0.08, 0.18 + w.cw, edge);
            c *= 1.23 + closed * (0.50 * rim - 0.16 * (1.0 - smoothstep(0.12, 0.4, edge)));
        } else {
            let wheel = abs(abs(abs(w.across) - 0.5 * w.half) - 0.73);
            let wear = 1.0 - smoothstep(0.05, 0.51, wheel);
            c *= 1.0 + closed * (0.18 * (1.0 - smoothstep(0.0, 0.34, edge)) - 0.065 * wear);
        }
    } else {
        let paint = markings(mat, code == CODE_ONEWAY, region, w, flags);
        let worn = 1.0 - 0.45 * seen(0.02, w.pw) * smoothstep(0.6, 0.7, noise(p / 0.018) * 0.6 + noise(p / 0.4) * 0.5);
        c = mix(c, rule(region, slot_road_line()).rgb * 1.08, paint * worn);
    }
    out.albedo = c;
    // A narrow way without a shoulder: grass creeps over its edges.
    if (w.half < 2.0) {
        out.ground = (1.0 - opens(w, flags)) * (1.0 - smoothstep(0.0, 0.1, edge + 0.08 * (noise(p / 0.3) - 0.5) + 0.04 * seen(0.07, w.pw) * (noise(p / 0.07) - 0.5)));
    }
    return out;
}

// Paint on a road, worn in patches.
fn paint_wear(p: vec2f) -> f32 {
    return 0.82 + 0.18 * noise(p / 0.7);
}

// A zebra over its road's own surface: `across` is metres off the straight line through its crossing node; `piece` on
// a mesh of the ground plan.
fn zebra_look(mat: u32, code: u32, region: u32, w: WayPixel, piece: bool) -> WayLook {
    var out = WayLook(vec3f(0.0), vec3f(0.0), 0.0, 0.0, 0.0);
    switch mat {
        case LOOK_ZEBRA_SETT: {
            out = sett_look(region, w);
        }
        case LOOK_ZEBRA_PAVERS: {
            out = pavers_look(region, w);
        }
        case LOOK_ZEBRA_CONCRETE: {
            if (piece) {
                out = concrete_look(code, region, w, false, false);
            } else {
                out = corridor_concrete_look(code, region, w, false);
            }
        }
        default: {
            out.albedo = asphalt(code, region, w.p, w.pw);
        }
    }
    let stripe = band(abs(fract(w.across + 0.5) - 0.5), -0.25, 0.25, w.cw) * band(w.half - abs(w.across), ZEBRA_CLEAR_M, 100.0, w.cw);
    let paint = rule(region, select(slot_zebra(), slot_zebra_setts(), mat == LOOK_ZEBRA_SETT)).rgb;
    out.albedo = mix(out.albedo, paint * (0.9 + 0.1 * noise(w.p / 0.3)), stripe * paint_wear(w.p));
    out.bump *= 1.0 - stripe;
    return out;
}

// A give-way line and its triangle on asphalt: `along` is metres back from the line, and `across` is positive toward the lane that stops.
fn give_way_look(code: u32, region: u32, w: WayPixel) -> WayLook {
    let form = rule(region, slot_give_way());
    let dash = band(abs(fract(w.across / (2.0 * form.x) + 0.25) - 0.5), -0.25, 0.25, w.cw / (2.0 * form.x)) * band(w.half - abs(w.across), GIVE_WAY_CLEAR_M, 100.0, w.cw) * band(w.along, 0.0, GIVE_WAY_M, w.aw);
    let u = w.along - GIVE_WAY_M - TRIANGLE_BACK_M;
    let side = 0.5 * TRIANGLE_BASE_M * (1.0 - u / TRIANGLE_LENGTH_M);
    let inside = min(u, (side - abs(w.across - 0.5 * w.half)) * 0.97);
    let triangle = select(0.0, band(inside, 0.0, TRIANGLE_STROKE_M, w.aw), form.y > 0.0 && u < TRIANGLE_LENGTH_M);
    let c = mix(asphalt(code, region, w.p, w.pw), rule(region, slot_road_line()).rgb, max(dash, triangle) * paint_wear(w.p));
    return WayLook(c, vec3f(0.0), 0.0, 0.0, 0.0);
}

// A lane's width, by which a concrete way counts its lanes for the tyre tracks.
const CONCRETE_LANE_M: f32 = 4.0;

// Concrete: one pale grey with fine grain and faint tyre tracks; on a narrow track two strips on the way's asphalt.
// Its tone is a function of the place, so the faces of a junction show one surface; only the tracks read the frame,
// `framed` where `across` is the lanes of a road, not a zebra's or a path's. Every detail but the tracks has a mean of
// 1, so the far paint keeps about the slot's colour.
fn concrete_look(code: u32, region: u32, w: WayPixel, track: bool, framed: bool) -> WayLook {
    var out = WayLook(vec3f(0.0), vec3f(0.0), 0.0, 0.0, 0.0);
    let p = w.p;
    // The tracks fade where the frame runs faster than the world, as in a triangle between two arms' frames in a
    // junction. The rate is constant over a triangle, thus a track can end on a triangle's edge in a junction face.
    let frame = select(0.0, 1.0 - smoothstep(2.5, 5.0, max(w.aw, w.cw) * look.screen.z / max(w.pw, 1e-5)), framed);
    var c = rule(region, slot_concrete()).rgb * concrete_tone(p);
    // Cement paste and aggregate: mottled at a few cm, grains at 1 cm, each its mean once a pixel spans it.
    c *= 1.0 + 0.05 * seen(0.15, w.pw) * (noise(p / 0.07 + 5.0) - 0.5) + 0.1 * seen(0.03, w.pw) * (noise(p / 0.011) - 0.5);
    c *= 1.0 + seen(0.02, w.pw) * (0.25 * step(0.93, hash(floor(p / 0.009))) - 0.0175);
    // Worn tyre tracks, soft bands about 1 m wide 0.8 m each side of a lane's middle, faint and darker in long patches.
    let lanes = max(1.0, round(2.0 * w.half / CONCRETE_LANE_M));
    let lane = 2.0 * w.half / lanes;
    let u = (fract((w.across + w.half) / lane) - 0.5) * lane;
    let tyre = smoothstep(0.55, 0.05, abs(abs(u) - 0.8));
    c *= 1.0 - 0.028 * frame * tyre * (0.6 + 0.8 * noise(p / 7.0 + 3.0));
    out.albedo = c;
    if (track && w.half <= STRIPS_HALF_M) {
        // 0.55 m wide, their middles 0.75 m out.
        out.albedo = mix(asphalt(code, region, p, w.pw), out.albedo, on_strips(w.across, w.cw));
    }
    return out;
}

// Concrete: slabs 5 m long with sealed joints and a tone of its own; on a narrow track two strips on the way's asphalt.
fn corridor_concrete_look(code: u32, region: u32, w: WayPixel, track: bool) -> WayLook {
    var out = WayLook(vec3f(0.0), vec3f(0.0), 0.0, 0.0, 0.0);
    let p = w.p;
    let across = w.across;
    let along = w.along;
    let wide = w.half > STRIPS_HALF_M;
    let slab = vec2f(floor(along / 5.0), select(0.0, sign(across), wide));
    var c = rule(region, slot_concrete()).rgb * (0.95 + 0.1 * hash(slab)) * (0.95 + 0.1 * noise(p / 3.0));
    // Brushed across, fine.
    c *= 1.0 + 0.08 * seen(0.03, w.pw) * (noise(vec2f(along / 0.015, across / 0.5)) - 0.5) + 0.12 * seen(0.02, w.pw) * (noise(p / 0.009) - 0.5);
    let joint = max(band((fract(along / 5.0 + 0.5) - 0.5) * 5.0, -0.008, 0.008, w.aw), select(0.0, band(across, -0.008, 0.008, w.cw), wide));
    c = mix(c, vec3f(0.04), 0.85 * joint);
    // A crack across a corner of some slabs.
    let local = vec2f(fract(along / 5.0) * 5.0, abs(across));
    let diag = abs(local.x * 0.6 + local.y - 1.2 - 2.0 * hash(slab + 4.0)) * 0.8;
    c *= 1.0 - 0.5 * step(hash(slab + 8.0), 0.3) * band(diag + 0.05 * (noise(p / 0.2) - 0.5), -0.005, 0.005, w.cw + w.aw) * seen(0.05, w.pw);
    c *= 1.0 - 0.15 * smoothstep(0.5, 0.0, w.half - abs(across));
    out.albedo = c;
    if (track && !wide) {
        // 0.55 m wide, their middles 0.75 m out.
        out.albedo = mix(asphalt(code, region, p, w.pw), out.albedo * (0.95 + 0.1 * smoothstep(0.2, 0.0, abs(abs(across) - 0.75))), on_strips(across, w.cw));
    }
    return out;
}

// Setts: cubes about 11 cm in rows across the way, each its own tone and domed, in sandy joints.
fn sett_look(region: u32, w: WayPixel) -> WayLook {
    var out = WayLook(vec3f(0.0), vec3f(0.0), 0.0, 0.0, 0.0);
    let s = seen(0.1, w.pw);
    let stone = rule(region, slot_setts()).rgb;
    let row = floor(w.along / 0.115);
    let q = vec2f(w.across / 0.11 + 0.5 * (row % 2.0) + 0.3 * hash(vec2f(row, 1.0)), fract(w.along / 0.115));
    let cell = vec2f(floor(q.x), row);
    let local = vec2f(fract(q.x), q.y) - 0.5 + 0.06 * (vec2f(hash(cell + 3.0), hash(cell + 7.0)) - 0.5);
    let h = hash(cell);
    let tone = stone * mix(vec3f(1.11, 1.115, 1.12), mix(vec3f(1.22, 1.155, 1.14), vec3f(0.925, 0.98, 1.06), step(0.5, hash(cell + 11.0))), step(0.6, h));
    let joint = smoothstep(0.5, 0.36, max(abs(local.x), abs(local.y)));
    out.albedo = mix(stone, mix(vec3f(0.24, 0.21, 0.17), tone * (0.85 + 0.3 * hash(cell + 5.0)), joint), s);
    out.bump = vec3f(s * joint * 0.9 * local, 0.0);
    return out;
}

// Pavers: concrete blocks 22 by 11 cm in a running bond, grey with a warm tint, bevelled.
fn pavers_look(region: u32, w: WayPixel) -> WayLook {
    var out = WayLook(vec3f(0.0), vec3f(0.0), 0.0, 0.0, 0.0);
    let p = w.p;
    let base = rule(region, slot_roads() + i32(PAVING_CODE) - 1).rgb;
    let s = seen(0.06, w.pw);
    let row = floor(w.along / 0.11);
    let q = vec2f(w.across / 0.22 + 0.5 * (row % 2.0), fract(w.along / 0.11));
    let cell = vec2f(floor(q.x), row);
    let local = vec2f(fract(q.x) - 0.5, q.y - 0.5);
    let edge = min(0.5 - abs(local.x), (0.5 - abs(local.y)) * 0.5);
    let bevel = smoothstep(0.0, 0.035, edge);
    let tone = base * (0.86 + 0.24 * hash(cell)) * mix(vec3f(1.0), vec3f(1.05, 1.0, 0.92), step(0.7, hash(cell + 2.0)));
    out.albedo = base * pavers_tone(p);
    out.albedo = mix(out.albedo, tone * mix(0.45, 1.0, bevel) * (1.0 + 0.1 * (noise(p / 0.02) - 0.5)), s);
    out.bump = vec3f(s * (1.0 - bevel) * 0.6 * sign(local) * vec2f(step(abs(local.y) * 0.5, abs(local.x) - 0.25), step(abs(local.x) - 0.25, abs(local.y) * 0.5)), 0.0);
    return out;
}

// The irregular edge of an unpaved way, seen by a pixel `pw` metres wide: metres in from its edge, moved by noise so it frays.
fn frayed(p: vec2f, edge: f32, amount: f32, pw: f32) -> f32 {
    return edge + amount * (0.6 * (noise(p / 0.9) - 0.5) + 0.3 * (noise(p / 0.27) - 0.5) + 0.2 * seen(0.08, pw) * (noise(p / 0.08) - 0.5));
}

// A share of the ground that is all ground by the edge of the mesh, `room` metres off, and within `reach` of it: a way
// that ends before the ground has taken over shows a hard line there. The slack holds the quantized half-width.
fn gives_way(share: f32, room: f32, reach: f32) -> f32 {
    return max(share, 1.0 - smoothstep(EDGE_SLACK_M, reach, room));
}

// As gives_way at a soil way's own edge, over a width that wanders, so the line that it leaves is no straight one.
fn soil_gives_way(share: f32, w: WayPixel) -> f32 {
    return gives_way(share, w.half - abs(w.across), SOIL_REACH_M + SOIL_REACH_WANDER_M * noise(w.p / 0.6));
}

// A gravel track: compacted wheel tracks, loose stones between and beside them, grass in the middle of a
// little-used one, and an edge that frays into the ground. A gravel path is one tread.
fn gravel_look(region: u32, w: WayPixel, flags: u32) -> WayLook {
    var out = WayLook(vec3f(0.0), vec3f(0.0), 0.0, 0.0, 0.0);
    let p = w.p;
    let x = abs(w.across);
    let track = w.half > 1.3;
    // A few tufts in the middle of a track, never a patch: a patch of shaded meadow reads as a hole.
    let middle = select(0.0, smoothstep(0.3, 0.1, x + 0.1 * (noise(p / 0.3) - 0.5)) * smoothstep(0.45, 0.7, noise(vec2f(w.along / 20.0, 6.0))), track);
    let edge = (1.0 - opens(w, flags)) * soil_gives_way(1.0 - smoothstep(0.0, 0.3, frayed(p, w.half - x, 0.35, w.pw)), w);
    // Past a pixel's reach the tufts are their mean.
    out.ground = max(edge, 0.35 * middle * mix(GRAVEL_TUFT_MEAN, smoothstep(0.55, 0.75, noise(p / 0.07)), seen(0.07, w.pw)));
    if (out.ground >= 1.0) {
        return out;
    }
    let base = surface_colour(region, CODE_GRAVEL);
    let wheels = select(smoothstep(w.half * 0.7, 0.0, x), smoothstep(0.32, 0.1, abs(x - 0.78 + 0.05 * (noise(p / 9.0 + 2.0) - 0.5))), track);
    let loose = 1.0 - wheels;
    let peb = pebbles(p, mix(0.022, 0.04, loose), w.pw);
    let big = pebbles(p + 17.0, 0.09, w.pw);
    var c = base * (0.9 + 0.12 * noise(p / 2.5) + 0.08 * noise(p / 11.0));
    c *= 1.0 + mix(0.35, 0.7, loose) * peb.x;
    c *= mix(mix(0.82, 0.62, loose), 1.0, peb.y);
    // A scatter of bigger stones off the wheel tracks.
    c = mix(c, base * (0.75 + 0.5 * big.z), loose * step(0.82, big.z) * big.y * seen(0.09, w.pw));
    // Compacted: finer, darker and warmer.
    c = mix(c, base * vec3f(0.86, 0.83, 0.78) * (0.96 + 0.08 * noise(p / 0.3)), 0.5 * wheels);
    out.albedo = c;
    out.bump = vec3f(loose * 0.35 * (big.y - 1.0) * (vec2f(noise(p / 0.05), noise(p / 0.05 + 9.0)) - 0.5), 0.0);
    return out;
}

// Dirt and grass tracks: two worn ruts of soil, grass in the middle and beside them, mud in some stretches; on
// a grass track the ruts are grassed over in part.
fn dirt_look(code: u32, region: u32, w: WayPixel) -> WayLook {
    var out = WayLook(vec3f(0.0), vec3f(0.0), 0.0, 0.0, 0.0);
    let p = w.p;
    let x = abs(w.across);
    let grassy = code == CODE_GRASS;
    let wob = 0.08 * (noise(p / 7.0 + sign(w.across) * 3.0) - 0.5);
    let rut_w = select(0.25, 0.19, grassy) + 0.06 * noise(p / 3.0 + sign(w.across));
    let d = abs(x - 0.75 + wob);
    let rut = 1.0 - smoothstep(rut_w - 0.04, rut_w + 0.06, d + 0.05 * (noise(p / 0.2) - 0.5));
    // Grass covers what is not rut; on a grass track the ruts too, in streaks along them.
    let grassed = select(0.0, 0.7 * smoothstep(0.58, 0.8, noise(vec2f(w.along / 2.5, w.across / 0.3) + 5.0)), grassy);
    // Worn grass beside the ruts: soil shows through.
    let worn = smoothstep(rut_w + 0.3, rut_w, d) * 0.35;
    out.ground = soil_gives_way(max(max(1.0 - max(rut, worn), grassed), 1.0 - smoothstep(0.0, 0.25, frayed(p, w.half - x, 0.3, w.pw))), w);
    if (out.ground >= 1.0) {
        return out;
    }
    let soil = surface_colour(region, CODE_DIRT);
    // The bottom of the rut darker and moister; mud where the ruts hold water.
    let wet = smoothstep(0.62, 0.78, noise(vec2f(w.along / 6.0, 7.0) + p * 0.05)) * select(1.0, 0.4, grassy);
    let deep = smoothstep(rut_w, 0.0, d);
    var c = soil * (0.88 + 0.2 * noise(p / 0.6) + 0.1 * noise(p / 3.0)) * (1.0 - 0.15 * deep);
    let peb = pebbles(p, 0.03, w.pw);
    c *= (1.0 + 0.4 * peb.x * (1.0 - wet)) * mix(0.85, 1.0, peb.y);
    c = mix(c, soil * vec3f(0.45, 0.42, 0.4), wet * deep);
    out.albedo = c;
    out.spec = 0.5 * wet * deep;
    // Puddles where the ruts are wettest.
    out.mirror = smoothstep(0.55, 0.75, wet * deep * (0.7 + 0.6 * noise(p / 0.8)));
    out.bump = vec3f(-sign(w.across) * sign(x - 0.75 + wob) * 0.25 * rut * (1.0 - deep), 0.0, 0.0);
    return out;
}

// A trodden trail: a tread of soil narrower than the way, wandering across it, with stones in it and rocks set
// in it; a trampled margin of grass; on steep or high ground stonier and greyer.
fn trail_look(region: u32, su: vec2f, w: WayPixel, slope: f32, altitude: f32) -> WayLook {
    var out = WayLook(vec3f(0.0), vec3f(0.0), 0.0, 0.0, 0.0);
    let p = w.p;
    let rocky = clamp(smoothstep(0.92, 0.7, slope) + smoothstep(1700.0, 2300.0, altitude), 0.0, 1.0);
    // The tread keeps within TREAD_CLEAR_M of the middle, where kept_off of features.wgsl lets plants grow.
    let room = min(max(w.half - 0.35, 0.05), 0.65);
    let centre = room * 0.45 * (noise(p / 13.0 + 1.0) - 0.5) + 0.08 * (noise(p / 4.0 + 2.0) - 0.5);
    let tread = min(0.23 + 0.16 * noise(p / 5.0 + 3.0) + 0.1 * rocky, w.half - 0.05);
    // At a footbridge, centre the tread and fan it out within the same plant clearance.
    let landing = min(TREAD_CLEAR_M, w.half - 0.05) - abs(w.across);
    let d = frayed(p, mix(tread - abs(w.across - centre), landing, w.open), 0.22, w.pw);
    // A trampled margin: grass with soil showing through in clumps, which keep its mean once a pixel spans them.
    let solid = smoothstep(-0.03, 0.05, d);
    let patches = mix(1.0, 0.5 + smoothstep(0.35, 0.65, 0.6 * noise(p / 0.07) + 0.4 * noise(p / 0.2)), seen(0.07, w.pw));
    out.ground = soil_gives_way(clamp(1.0 - solid - 0.35 * patches * smoothstep(-0.3, -0.03, d) * (1.0 - solid), 0.0, 1.0), w);
    if (out.ground >= 1.0) {
        return out;
    }
    let cell = cell_at(su, u32(ceil(lod(su))));
    let rock = rule(cell.b, slot_lithologies() + i32(cell.g)).rgb;
    let soil = mix(mix(surface_colour(region, CODE_DIRT), surface_colour(region, CODE_PATH), 0.4), rock * 0.75, 0.85 * rocky);
    // Soil, darker where feet dig in and in the shade of the grass of the margin; on the tread grit, small stones, and rocks set in it, domed, in the colour of the
    // rock under it, more on rocky ground. The margin is soil alone: stones in it read as cobbles under the grass.
    var c = soil * mix(0.6, 1.0, solid) * (0.85 + 0.25 * noise(p / 0.5) + 0.1 * noise(p / 2.0)) * (1.0 - 0.12 * smoothstep(0.15, 0.0, abs(w.across - centre)));
    if (solid > 0.0) {
        let peb = pebbles(p, 0.03, w.pw);
        c *= mix(1.0, (1.0 + 0.5 * peb.x) * mix(0.8, 1.0, peb.y), solid);
        let r = voronoi(p, mix(0.12, 0.17, rocky));
        let set_in = solid * step(1.0 - mix(0.08, 0.25, rocky), r.x) * smoothstep(0.05, 0.16, r.y) * seen(0.2, w.pw);
        c = mix(c, rock * (0.95 + 0.3 * r.z) * mix(0.8, 1.08, smoothstep(0.05, 0.4, r.y)), set_in);
        out.bump = vec3f(set_in * 1.2 * (vec2f(hash(floor(p / 0.2) + 1.0), r.z) - 0.5), 0.0);
    }
    out.albedo = c;
    return out;
}

// A track's bed: crushed stone, rusty between and beside the rails, darker in the middle; on its slopes and past
// them dirtier, fraying into the ground; far off the sleepers and rails that its details draw near the eye.
fn ballast_look(code: u32, w: WayPixel) -> WayLook {
    var out = WayLook(vec3f(0.0), vec3f(0.0), 0.0, 0.0, 0.0);
    let p = w.p;
    let gauge = rail_gauge(code);
    let x = abs(w.across);
    // Crushed stone: two sizes over each other, each stone its own tone, shallow gaps.
    let peb = pebbles(p, 0.032, w.pw);
    let big = pebbles(p * 1.13 + 7.0, 0.055, w.pw);
    let tone = 1.0 + 0.5 * peb.x + 0.35 * big.x;
    var c = BALLAST * vec3f(1.0 + 0.1 * big.x, 1.0, 1.0 - 0.1 * big.x) * (0.9 + 0.15 * noise(p / 2.0)) * tone * mix(0.72, 1.0, min(peb.y, mix(1.0, big.y, 0.6)));
    // Rust from the rails and brake dust.
    c = mix(c, c * vec3f(1.25, 0.9, 0.7), 0.6 * smoothstep(0.4, 0.0, abs(x - gauge)));
    c *= 1.0 - 0.25 * smoothstep(0.35, 0.0, x);
    c = mix(c, c * vec3f(0.9, 0.85, 0.78), smoothstep(w.half - 0.45, w.half, x));
    // Each stone a facet of its own slope: crushed, not rounded.
    let facet = vec2f(hash(floor(p / 0.038) + 3.0), peb.z) - 0.5;
    out.bump = vec3f(0.9 * seen(0.038, w.pw) * facet, 0.0);
    // Past the bed: the formation's dirt, weeds and the ground.
    out.ground = gives_way(smoothstep(0.0, 0.35, frayed(p, x - w.half, 0.25, w.pw)), w.half + SPILL_M - x, PAVED_REACH_M);
    if (length(p - look.place.xy) >= DETAIL_M && x < w.half - 0.3) {
        // Sleepers 0.26 m wide, rail heads 6 cm, rusty sides, a rack between.
        let reach = sleeper_half(code);
        let off = (fract(w.along + 0.5) - 0.5) * SLEEPER_SPACING_M;
        let along_m = w.aw * SLEEPER_SPACING_M;
        let lying = mix(band(off, -0.13, 0.13, along_m), 0.26 / SLEEPER_SPACING_M, smoothstep(0.1, 0.4, along_m));
        c = mix(c, vec3f(0.2, 0.195, 0.185), lying * band(w.across, -reach, reach, w.cw));
        c = mix(c, vec3f(0.13, 0.075, 0.045), band(x - gauge, -0.05, 0.05, w.cw));
        c = mix(c, vec3f(0.42, 0.43, 0.44), band(x - gauge, -0.031, 0.031, w.cw));
        if (code >= RAIL_CODE + 2u) {
            c = mix(c, vec3f(0.1), band(w.across, -0.08, 0.08, w.cw));
        }
    }
    out.albedo = c;
    return out;
}

// The look of a face of material `mat`; `slope` is its normal's z and `altitude` its height, `piece` on a mesh of the
// ground plan.
fn way_look(mat: u32, code: u32, region: u32, su: vec2f, w: WayPixel, flags: u32, slope: f32, altitude: f32, piece: bool) -> WayLook {
    if (mat >= DETAIL_MATS) {
        return detail_look(mat, su, w, altitude, slope);
    }
    switch mat {
        case MAT_KERB: {
            return WayLook(rule(region, slot_kerb()).rgb * (0.94 + 0.12 * noise(w.p / 0.9)), vec3f(0.0), 0.0, 0.0, 0.0);
        }
        case MAT_SIDEWALK: {
            if (!piece) {
                return WayLook(paving(region, w.p, w.pw), vec3f(0.0), 0.0, 0.0, 0.0);
            }
            // A slab's frame: the metres from its kerb across, its width as the half.
            let kerb = rule(region, slot_kerb()).rgb * (0.94 + 0.12 * noise(w.p / 0.9));
            let top = 1.0 - smoothstep(KERB_TOP_M - w.pw, KERB_TOP_M + w.pw, w.across);
            let bevel = 1.0 - smoothstep(KERB_BEVEL_M - w.pw, KERB_BEVEL_M + w.pw, w.across);
            let back = w.half - EDGING_M;
            let edge = select(0.0, smoothstep(back - w.pw, back + w.pw, w.across), w.half >= EDGING_MIN_M);
            var c = mix(paving(region, w.p, w.pw), kerb * 0.9, edge);
            c = mix(c, kerb * (1.0 - 0.1 * bevel), top);
            return WayLook(c, vec3f(0.0), 0.0, 0.0, 0.0);
        }
        case LOOK_ZEBRA, LOOK_ZEBRA_SETT, LOOK_ZEBRA_PAVERS, LOOK_ZEBRA_CONCRETE: {
            return zebra_look(mat, code, region, w, piece);
        }
        case LOOK_GIVE_WAY: {
            return give_way_look(code, region, w);
        }
        case LOOK_CONCRETE, LOOK_STRIPS: {
            if (piece) {
                return concrete_look(code, region, w, mat == LOOK_STRIPS, code != CODE_PATH);
            }
            return corridor_concrete_look(code, region, w, mat == LOOK_STRIPS);
        }
        case LOOK_SETT: {
            return sett_look(region, w);
        }
        case LOOK_PAVERS: {
            return pavers_look(region, w);
        }
        case LOOK_GRAVEL: {
            return gravel_look(region, w, flags);
        }
        case LOOK_DIRT: {
            return dirt_look(code, region, w);
        }
        case LOOK_TRAIL: {
            return trail_look(region, su, w, slope, altitude);
        }
        case LOOK_BALLAST: {
            return ballast_look(code, w);
        }
        case LOOK_TREAD, LOOK_RISER, LOOK_SLEEPER, LOOK_TIMBER, LOOK_RAIL, LOOK_RAIL_HEAD, LOOK_RACK, LOOK_CABLE, LOOK_LOG: {
            return track_look(mat, code, w, slope);
        }
        default: {
            return paved_look(mat, code, region, w, flags);
        }
    }
}

// A face's normal with a look's bump: the bump's part along the normal is dropped, so a bump tilts the normal as much
// on an upright face as on a level one, and never turns it into the face.
fn bumped(n: vec3f, bump: vec3f) -> vec3f {
    return normalize(n + bump - n * dot(bump, n));
}

// A look that the ground shows through, lit in the haze: it reads only the near shadow map, and takes no gloss or mirror.
// It keeps the bump, or a rut's or a rock's light stops on the line where the ground's share starts.
fn margin_lit(l: WayLook, n: vec3f, su: vec2f, relative: vec3f, altitude: f32) -> vec3f {
    let nn = bumped(n, l.bump);
    return atmosphere(light_up(l.albedo, nn, shared_sun(sun_at(su), relative, nn, LIFT_SOLID, false), 1.0, look.horizon.w), relative, altitude);
}

// A look lit, in the haze: `n` the face's normal and `relative` the point about the eye.
fn way_lit(l: WayLook, n: vec3f, su: vec2f, relative: vec3f, altitude: f32) -> vec3f {
    var nn = n;
    if (dot(l.bump, l.bump) > 0.0) {
        nn = bumped(n, l.bump);
    }
    let share = sun_share(sun_at(su), relative, nn, LIFT_SOLID);
    var lit = light_up(l.albedo, nn, share, 1.0, look.horizon.w);
    if (l.spec > 0.0) {
        let r = reflect(normalize(relative), nn);
        lit += look.sun_colour.rgb * l.spec * share * pow(max(dot(r, look.sun.xyz), 0.0), 40.0) * 0.5;
        lit = mix(lit, sky(r), 0.12 * min(l.spec, 1.0) * (1.0 - max(r.z, 0.0) * 0.5));
    }
    if (l.mirror > 0.0) {
        let r = reflect(normalize(relative), vec3f(0.0, 0.0, 1.0));
        lit = mix(lit, 0.6 * sky(r) * (0.6 + 0.4 * share) + look.sun_colour.rgb * share * pow(max(dot(r, look.sun.xyz), 0.0), 200.0), l.mirror * 0.8);
    }
    return atmosphere(lit, relative, altitude);
}
