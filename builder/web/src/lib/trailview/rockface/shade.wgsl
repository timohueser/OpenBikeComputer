// The rock faces' colour: one pixel shader run per pixel of a face that draw.wgsl shaped, in the ground's own
// colours and light with the facet's normal.
// #include faces.wgsl
// #include ../terrain/view.wgsl
// #include ../ground/look.wgsl

@group(0) @binding(9) var shaped: texture_2d<u32>;

@vertex
fn screen_vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

// The neighbour of a pixel along one axis of the screen: of the two that are faces the nearer one, which lies on
// the pixel's own surface where the other lies past an edge. `side` is 1 for the one after, -1 for the one before, 0
// without one.
struct Near {
    place: vec3f,
    side: f32,
}

fn beside(p: vec3f, here: vec2i, axis: vec2i) -> Near {
    let after = textureLoad(shaped, here + axis, 0);
    let before = textureLoad(shaped, here - axis, 0);
    let a = bitcast<vec3f>(after.rgb);
    let b = bitcast<vec3f>(before.rgb);
    let la = select(1e30, dot(a - p, a - p), after.a != 0u);
    let lb = select(1e30, dot(b - p, b - p), before.a != 0u);
    if (min(la, lb) > 1e29) {
        return Near(p, 0.0);
    }
    if (la <= lb) {
        return Near(a, 1.0);
    }
    return Near(b, -1.0);
}

// The way a pixel of a face stands out of its ground, in the axes of LOD space.
fn way_of(word: u32) -> vec2f {
    let turn = f32((word >> 10u) & 1023u) / 1024.0 * 6.2831853;
    return vec2f(cos(turn), sin(turn));
}

// The point of the ground that a pixel of a face stands out of, in LOD space, with its altitude: to_render is linear
// but for a small cubic part.
fn ground_of(p: vec3f, word: u32) -> vec3f {
    var moved = lod_axes(p.xy - to_render(vec2f(0.0)));
    moved += lod_axes(p.xy - to_render(moved));
    return vec3f(moved - way_of(word) * (f32(word & 1023u) * 0.04), p.z + frame.eye + frame.curvature * dot(p.xy, p.xy));
}

// How far the relief shapes a pixel of a face, 0 to 1.
fn weight_of(word: u32) -> f32 {
    return f32((word >> 20u) & 15u) / 15.0;
}

// The linear part of to_render, back: a vector of render space in the axes of LOD space.
fn lod_axes(r: vec2f) -> vec2f {
    let a = vec2f(coefficient(1u), coefficient(11u));
    let b = vec2f(coefficient(2u), coefficient(12u));
    return vec2f(r.x * b.y - b.x * r.y, a.x * r.y - r.x * a.y) / (a.x * b.y - b.x * a.y);
}

// The fine detail in one plane of the world: `origin` and `q` are the eye and the point about the eye along the
// plane's two axes, `dq` how `q` changes from one pixel to the next, `period` the metres that the picture spans, a power
// of two. The rock's habit lays the picture: on its side for columns, and `lay` times as high as wide. xy: the slope
// along the plane's two axes. z: the hollow, 1 at the mean. w: the tone about 0.
fn detail_in(origin: vec2f, q: vec2f, dq: mat2x2f, period: f32, habit: Habit) -> vec4f {
    let size = period * vec2f(1.0, habit.lay);
    let turned = habit.upright > 0.5;
    let a = select(dq[0], dq[0].yx, turned) / size;
    let b = select(dq[1], dq[1].yx, turned) / size;
    // The level whose texel is as wide as the pixel along the longer of its two steps: none of the detail shimmers.
    let level = 0.5 * log2(max(max(dot(a, a), dot(b, b)), 1e-12)) + log2(512.0);
    let t = textureSampleLevel(rock_detail, rock_detail_sampler, fract(select(origin, origin.yx, turned) / size) + select(q, q.yx, turned) / size, 0, level);
    let slope = (t.xy - 0.5) * 2.0 * DETAIL_SLOPE / vec2f(1.0, habit.lay);
    return vec4f(select(slope, slope.yx, turned), t.z / DETAIL_HOLLOWS.x, t.w - 0.5);
}

// The fine detail of the rock at a pixel of a face, a metre wide `far` metres from the eye: its place `p` about the
// eye, `d` as in face_colour, `n` the face's normal and `ground` the normal of the ground under it. xyz: the slope of
// the detail as a vector along the face. w of the second: the hollow and the tone as detail_in gives them.
struct Fine {
    slope: vec3f,
    hollow: f32,
    tone: f32,
}

fn fine_of(p: vec3f, d: mat2x3f, n: vec3f, ground: vec3f, habit: Habit) -> Fine {
    // Two pictures, one twice as wide as the other, cross-fade with the distance: the detail stays a few pixels wide.
    // The finer picture spans DETAIL_FINEST_M at the least: its small faces are a hand wide, and grow on the screen from there.
    let k = max(log2(max(length(p) * frame.pixel * faces.fine * 512.0, 1e-3)), log2(DETAIL_FINEST_M));
    let near = exp2(floor(k));
    // Most pixels read one picture (DETAIL_FADE).
    let share = smoothstep(1.0 - DETAIL_FADE, 1.0, fract(k));
    // The two upright planes of the world, by the ground's own turn, which changes slowly along a cliff. A ledge's top
    // lies in neither: a picture of beds would run across it in stripes.
    let upright = 1.0 - smoothstep(0.6, 0.85, abs(n.z));
    let east = smoothstep(0.3, 0.7, ground.y * ground.y / max(dot(ground.xy, ground.xy), 1e-6));
    let z = p.z + frame.curvature * dot(p.xy, p.xy);
    var slope = vec3f(0.0);
    var rest = vec2f(0.0);
    for (var i = 0u; i < 2u; i++) {
        let period = near * f32(1u << i);
        let w = select(1.0 - share, share, i == 1u);
        if (w <= 0.0) {
            continue;
        }
        if (upright > 0.0 && east > 0.0) {
            let t = detail_in(vec2f(look.place.x, frame.eye), vec2f(p.x, z), mat2x2f(d[0].xz, d[1].xz), period, habit);
            slope += w * east * vec3f(t.x, 0.0, t.y);
            rest += w * east * (t.zw - vec2f(1.0, 0.0));
        }
        if (upright > 0.0 && east < 1.0) {
            let t = detail_in(vec2f(look.place.y, frame.eye), vec2f(p.y, z), mat2x2f(d[0].yz, d[1].yz), period, habit);
            slope += w * (1.0 - east) * vec3f(0.0, t.x, t.y);
            rest += w * (1.0 - east) * (t.zw - vec2f(1.0, 0.0));
        }
    }
    // A far face keeps a share of its detail: the air between softens what stands a pixel out of a wall.
    let kept = upright * mix(1.0, faces.far, smoothstep(7.5, 10.5, k));
    slope *= kept;
    rest *= kept;
    return Fine(slope - n * dot(slope, n), 1.0 + rest.x, rest.y);
}

@fragment
fn face_colour(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let data = textureLoad(shaped, vec2u(pixel.xy), 0);
    if (data.a == 0u) {
        discard;
    }
    let p = bitcast<vec3f>(data.rgb);
    // The face's normal toward the eye, from the places of the pixels about this one: the triangles of a wall are
    // long and twisted, so their own normals turn from one to the next.
    let here = vec2i(pixel.xy);
    let next = beside(p, here, vec2i(1, 0));
    let below = beside(p, here, vec2i(0, 1));
    let across = next.side * (next.place - p);
    let down = below.side * (below.place - p);
    let lone = next.side == 0.0 || below.side == 0.0;
    // How the place changes from one pixel to the next, as dpdx and dpdy of a triangle; of a pixel alone, a metre.
    var d = mat2x3f(across, down);
    if (lone) {
        d = mat2x3f(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0));
    }
    let g = ground_of(p, data.a);
    let s = g.xy;
    let ground = drawn_relief(s);
    let weight = weight_of(data.a);
    var facet = cross(across, down);
    facet = normalize(select(facet, -p, lone || dot(facet, facet) < 1e-20));
    facet *= -sign(dot(facet, p));
    if (faces.debug > 0.5) {
        return vec4f(vec3f(0.35 + 0.3 * facet.z), 1.0);
    }
    // Where the relief ends the mesh lies on the ground and takes the ground's own normal: it shows no seam.
    let share = select(min(4.0 * weight, 1.0), 0.0, lone);
    let under = render_normal(ground.xyz);
    rock_z = under.z;
    // A step of the heights that the ground's normal smooths over is rock, as the terrain draws it (skirt).
    rock_skirt = smoothstep(0.25, 0.5, under.z - f32((data.a >> 25u) & 63u) / 63.0);
    // A wall that looks away from the sun shades its own ledges.
    rock_sun = smoothstep(-0.05, 0.15, dot(under, look.sun.xyz));
    rock_ground = 1.0 - share;
    if (faces.grain + faces.hollows + faces.tones > 0.0) {
        let habit = habit_at(s, u32(ceil(lod(s))));
        let fine = fine_of(p, d, facet, under, habit);
        rock_lean = faces.grain * habit.grain * share * fine.slope;
        rock_fine = vec2f(1.0 + 2.0 * faces.tones * share * fine.tone, mix(1.0, fine.hollow, faces.hollows * habit.grain * share));
    }
    let own_normal = vec3f(lod_axes(facet.xy), facet.z);
    return vec4f(ground_colour(s, p, d, g.z, u32(ceil(lod(s))), pixel.xy, no_road(), vec4f(normalize(mix(ground.xyz, own_normal, share)), ground.w * (1.0 - share))), 1.0);
}
