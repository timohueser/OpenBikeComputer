// The ways of a stroke page, drawn from its cell's far block. Each centre-line segment of a record line is one
// instance: a quad about it, and per fragment the capsule of the segment. The union of a line's capsules is its
// stroke with round joins and ends; the depth test is the overlay's "least key wins". Four passes into a tile of
// the atlas per job, which both stamp entries read (stamp.wgsl):
// - owner: the winning line, its surface and its frame (depth: key, then the distance);
// - distances: the least distance past each band's edge over all lines (blend min);
// - fill: the greatest fill cone (depth greater); cut: the least cut, raised to the fill below it (depth less).
// #include heights.wgsl

struct StrokeJob {
    // The page's corner in frame units from the cell's origin, and its tile's first pixel in the atlas.
    q0: vec2i,
    tile: vec2f,
    // Frame units per texel of the page's level.
    upt: f32,
    // The far block's first word in model_words.
    block: u32,
    // The count of key ranks of the cell, and a height of the cell at the middle of the cone passes' depth.
    keys: f32,
    base: f32,
}

@group(0) @binding(0) var<uniform> sj: StrokeJob;
// The cut pass reads the fills.
@group(1) @binding(0) var lower: texture_2d<f32>;

// The pass whose radius the vertex stage draws: owner, distances, cones.
override PASS: u32 = 0u;
// As MASK_RANGE and PAINT_TEXELS of stamp.wgsl.
const S_MASK_RANGE: f32 = 12.75;
const S_PAINT_TEXELS: f32 = 2.0;
const S_BIG: f32 = 60000.0;
// Metres that the cone passes' depth spans about `base`.
const S_SPAN: f32 = 8192.0;
// Line end kinds, as records.rs.
const S_MEETS: u32 = 1u;
const S_LEVEL: u32 = 2u;
// The segments on each side of its own that a stroke reads (records::far::WINDOW).
const S_WINDOW: u32 = 4u;

struct VOut {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) inst: vec4u,
}

// The first word of line l.
fn s_line_at(l: u32) -> u32 {
    return sj.block + mw(sj.block + 6u) + M_LINE * l;
}

// The plain terrain where the cones of sample s (of the block) let go on its left (side > 0) or right, less H_BASE.
fn s_side(s: u32, side: f32) -> f32 {
    return h_known_word(sj.block + mw(sj.block + 9u) + 2u * s + select(1u, 0u, side > 0.0));
}

@vertex
fn stroke_vertex(@builtin(vertex_index) v: u32, @location(0) inst: vec4u) -> VOut {
    let block = sj.block;
    let ln = h_line(block, inst.x);
    let at = s_line_at(inst.x);
    let wa = block + mw(block + 7u) + M_SAMPLE * (ln.first + (inst.y & 0xffffu));
    let a = vec2f(mi(wa), mi(wa + 1u));
    let b = vec2f(mi(wa + M_SAMPLE), mi(wa + M_SAMPLE + 1u));
    let mpu = h_scale(block, 0.5 * (a + b));
    let half = max(mf(wa + 2u), mf(wa + M_SAMPLE + 2u)) * mpu;
    let sh = mf(at + 8u);
    var r = half + max(sh, S_PAINT_TEXELS * sj.upt * mpu);
    if (PASS == 1u) {
        r = max(half + sh + mf(at + 9u) + ln.reach, half + S_MASK_RANGE);
    } else if (PASS == 2u) {
        r = half + sh + ln.reach;
    }
    let ru = r / mpu * 1.01 + sj.upt;
    let ab = b - a;
    let len = length(ab);
    let u = select(vec2f(1.0, 0.0), ab / len, len > 0.0);
    let n = vec2f(-u.y, u.x);
    let c = vec2f(f32(v & 1u), f32(v >> 1u)) * 2.0 - 1.0;
    let p = select(a - u * ru, b + u * ru, c.x > 0.0) + n * ru * c.y;
    let texel = (p - vec2f(sj.q0)) / sj.upt;
    var out: VOut;
    out.pos = vec4f(texel.x / 128.0 - 1.0, 1.0 - texel.y / 128.0, 0.5, 1.0);
    out.inst = inst;
    return out;
}

// A texel and the segment of an instance.
struct Hit {
    q: vec2f,
    ln: HLine,
    line: u32,
    i: u32,
    sa: HSample,
    sb: HSample,
    wa: u32,
    u: vec2f,
    mpu: f32,
    // The clamped share of the nearest point on the segment, and the metres to it.
    t: f32,
    d: f32,
    // Metres across from the middle as model.wgsl signs them (sign of cross(u, q − a)).
    across: f32,
    // The half-width at t, the shoulder and the verge, metres.
    half: f32,
    sh: f32,
    verge: f32,
    // Whether the texel lies past a square end (a level change, a leg's cut), or in the round past an end that
    // meets a junction or a joint, which only fills what no other stroke's own segments cover.
    cut: bool,
    cap: bool,
}

fn s_hit(pos: vec4f, inst: vec4u) -> Hit {
    var k: Hit;
    let block = sj.block;
    H = h_rules(block);
    H_BASE = 0.0;
    let texel = floor(pos.xy - sj.tile);
    k.q = vec2f(sj.q0) + (texel + 0.5) * sj.upt;
    k.line = inst.x;
    k.i = inst.y & 0xffffu;
    k.ln = h_line(block, inst.x);
    k.mpu = h_scale(block, k.q);
    k.sa = h_sample(block, k.ln, k.i, k.mpu);
    k.sb = h_sample(block, k.ln, k.i + 1u, k.mpu);
    k.wa = block + mw(block + 7u) + M_SAMPLE * (k.ln.first + k.i);
    let ab = k.sb.p - k.sa.p;
    let l2 = max(dot(ab, ab), 1e-9);
    let tu = dot(k.q - k.sa.p, ab) / l2;
    k.t = clamp(tu, 0.0, 1.0);
    k.d = length(k.q - k.sa.p - k.t * ab) * k.mpu;
    k.u = ab / sqrt(l2);
    k.across = sign(m_cross(ab, k.q - k.sa.p)) * k.d;
    k.half = mix(k.sa.h, k.sb.h, k.t);
    let at = s_line_at(inst.x);
    k.sh = mf(at + 8u);
    k.verge = mf(at + 9u);
    let square = vec2<bool>(mw(at + 12u) == S_LEVEL || (inst.y & 0x10000u) != 0u, mw(at + 13u) == S_LEVEL || (inst.y & 0x20000u) != 0u);
    let past = vec2<bool>(k.i == 0u && tu < 0.0, k.i + 2u == k.ln.count && tu > 1.0);
    k.cut = (past.x && square.x) || (past.y && square.y);
    k.cap = (past.x && mw(at + 12u) == S_MEETS) || (past.y && mw(at + 13u) == S_MEETS);
    return k;
}

// The owner line's own surface at the texel, as heights::present makes a line's surface, over the line's segments
// within S_WINDOW of the instance's: each healthy quad weighs its health times φ of its metres across past the least,
// and the fallback (a soft nearest of the segments' surfaces at their nearest points) takes the rest.
// The second component is signed distance to the nearest segment of this line. The key can give a
// neighbouring segment's round end priority even where the line continues straight.
fn s_surface(k: Hit) -> vec2f {
    let lo = select(0u, k.i - S_WINDOW, k.i > S_WINDOW);
    let hi = min(k.i + S_WINDOW, k.ln.count - 2u);
    var least = H_BIG;
    for (var j = lo; j <= hi; j++) {
        let sa = h_sample(sj.block, k.ln, j, k.mpu);
        let sb = h_sample(sj.block, k.ln, j + 1u, k.mpu);
        least = min(least, h_point_segment(sa.p, sb.p, k.q) * k.mpu);
    }
    var across = H_BIG;
    var zs: array<vec3f, 9>;
    var fb_w = 0.0;
    var fb_z = 0.0;
    var lateral = H_BIG;
    for (var j = lo; j <= hi; j++) {
        let sa = h_sample(sj.block, k.ln, j, k.mpu);
        let sb = h_sample(sj.block, k.ln, j + 1u, k.mpu);
        let f = h_segment(sj.block, k.ln, j, sa, sb, k.q, k.mpu);
        zs[j - lo] = select(vec3f(0.0, 0.0, H_BIG), vec3f(f.z, f.nu, abs(f.delta)), f.ok);
        if (f.ok) {
            across = min(across, abs(f.delta));
        }
        let ab = sb.p - sa.p;
        let l2 = dot(ab, ab);
        let g = select(0.0, clamp(dot(k.q - sa.p, ab) / l2, 0.0, 1.0), l2 > 0.0);
        let dist = length(k.q - sa.p - g * ab) * k.mpu;
        let support = (sa.h + g * (sb.h - sa.h)) + k.ln.side + k.ln.reach;
        let psi = h_phi((dist - least) / H.leg_reach) * h_phi(dist / support);
        let len_m = sqrt(l2) * k.mpu;
        let side = select(-1.0, 1.0, m_cross(ab, k.q - sa.p) <= 0.0);
        if (dist < abs(lateral)) {
            lateral = -side * dist;
        }
        fb_w += psi;
        fb_z += psi * (h_hermite(sa.z, sb.z, sa.grade * len_m, sb.grade * len_m, g) + (sa.bank + g * (sb.bank - sa.bank)) * side * dist);
    }
    var sw = 0.0;
    var z = 0.0;
    for (var j = lo; j <= hi; j++) {
        let r = zs[j - lo];
        if (r.y > 0.0 && r.z - across < H.leg_reach) {
            let a = r.y * h_phi((r.z - across) / H.leg_reach);
            sw += a;
            z += a * r.x;
        }
    }
    let fb = max(1.0 - sw, 0.0);
    let zf = select(mix(k.sa.z, k.sb.z, k.t), fb_z / fb_w, fb_w > 0.0);
    return vec2f((z + fb * zf) / max(sw + fb, 1e-6), lateral);
}

struct OwnerOut {
    // The surface, owner's metres across, paint's metres across (along for rails), owner's half-width.
    @location(0) frame: vec4f,
    // The line, its part in bits 16–17 (carriageway, shoulder, paint only), then the direction across.
    @location(1) owner: u32,
    @builtin(frag_depth) depth: f32,
}

@fragment
fn owner_fragment(in: VOut) -> OwnerOut {
    let k = s_hit(in.pos, in.inst);
    let reach = k.half + max(k.sh, S_PAINT_TEXELS * sj.upt * k.mpu);
    if (k.cut || k.d > reach) {
        discard;
    }
    let part = select(select(2u, 1u, k.d <= k.half + k.sh), 0u, k.d <= k.half);
    let key = f32(select(in.inst.z, in.inst.w, k.t >= 0.5));
    let dn = clamp(k.d / max(reach, 1e-3), 0.0, 0.999);
    var depth = (f32(select(part, max(part, 1u), k.cap)) * sj.keys + key + dn) / (3.0 * sj.keys);
    if (part == 2u) {
        depth = (2.0 + dn) / 3.0;
    }
    var out: OwnerOut;
    let surface = s_surface(k);
    let along = mix(mf(k.wa + 3u), mf(k.wa + M_SAMPLE + 3u), k.t);
    out.frame = vec4f(surface.x, k.across, select(surface.y, along, (k.ln.rank & H_RAIL) != 0u), k.half);
    // Dominant direction of increasing signed distance in texel space: +x, -x, +y, -y.
    let normal = select(select(4u, 3u, k.u.x > 0.0), select(2u, 1u, k.u.y < 0.0), abs(k.u.y) >= abs(k.u.x));
    out.owner = k.line | (part << 16u) | (normal << 18u);
    out.depth = depth;
    return out;
}

// The distances past the carriageway's edge, the core's (shoulder and verge) and the slope band's; the blend keeps
// the least of each.
@fragment
fn distance_fragment(in: VOut) -> @location(0) vec4f {
    let k = s_hit(in.pos, in.inst);
    let core = k.half + k.sh + k.verge;
    let band = core + k.ln.reach;
    if (k.cut || k.d > max(band, k.half + S_MASK_RANGE)) {
        discard;
    }
    return vec4f(k.d - k.half, k.d - core, k.d - band, S_BIG);
}

// The shoulder's outer edge on one side (s = +1 where the metres across are positive) as an outline edge of the
// near block: the segment between the edge points at both samples, the paved heights there, the plain terrain
// where the cones let go, and the metres along and off it at the texel.
struct Edge {
    along: f32,
    out: f32,
    len: f32,
    d: f32,
    inside: f32,
    h: vec2f,
    t: vec2f,
    known: vec2<bool>,
}

fn s_edge(k: Hit, s: f32) -> Edge {
    var e: Edge;
    let n = vec2f(k.u.y, -k.u.x) * s;
    let ra = k.sa.h + k.sh;
    let rb = k.sb.h + k.sh;
    let ae = k.sa.p + n * (ra / k.mpu);
    let be = k.sb.p + n * (rb / k.mpu);
    let ab = be - ae;
    let lu = length(ab);
    let ue = select(k.u, ab / lu, lu > 0.0);
    let v = k.q - ae;
    e.along = dot(v, ue) * k.mpu;
    e.out = abs(m_cross(ue, v)) * k.mpu;
    e.len = lu * k.mpu;
    let foot = clamp(e.along, 0.0, e.len) - e.along;
    e.d = sqrt(foot * foot + e.out * e.out);
    // Past the edge into its paved side the cone falls on at face_max, as heights::groups.
    e.inside = max(-dot(v, n) - H_SIDE_UNITS, 0.0) * k.mpu * H.face_max;
    e.h = vec2f(k.sa.z + k.sa.bank * s * ra, k.sb.z + k.sb.bank * s * rb);
    let s0 = k.ln.first + k.i;
    e.t = vec2f(s_side(s0, s), s_side(s0 + 1u, s));
    e.known = e.t > vec2f(H_UNKNOWN * 0.5);
    return e;
}

// A segment's edge has no turn to its neighbours: past an end its cone is the end's own, so the strokes of a line
// join round.
fn s_fan(e: Edge) -> vec2f {
    return h_fan(e.along, e.out, e.len, vec2f(0.0), vec2<bool>(false));
}

fn s_need(e: Edge) -> f32 {
    return h_at_share(e.h - e.t, e.known, select(0.0, clamp(e.along / e.len, 0.0, 1.0), e.len > 0.0));
}

fn s_wall(k: Hit) -> f32 {
    return select(0.0, H.wall_max, (k.ln.rank & H_WALL) != 0u);
}

struct ConeOut {
    @location(0) h: f32,
    @builtin(frag_depth) depth: f32,
}

fn s_depth(h: f32) -> f32 {
    return clamp(0.5 + (h - sj.base) / S_SPAN, 0.0, 1.0);
}

// The line's fill at the texel over both edges of the segment, as heights::groups and h_close.
@fragment
fn fill_fragment(in: VOut) -> ConeOut {
    let k = s_hit(in.pos, in.inst);
    if (k.cut || k.d <= k.half + k.sh) {
        discard;
    }
    let wall = s_wall(k);
    var fill = -H_BIG;
    var near = H_BIG;
    for (var j = 0u; j < 2u; j++) {
        let e = s_edge(k, select(-1.0, 1.0, j == 0u));
        if (e.d >= k.ln.reach) {
            continue;
        }
        near = min(near, e.d);
        let f = h_fit(k.ln.fill, k.ln.fill_max, s_need(e) + k.ln.rise, any(e.known), wall, k.ln.reach, k.ln.crest);
        fill = max(fill, h_edge_cone(e.along, e.out, e.len, e.h + k.ln.rise - f.y, f.x, 1.0, s_fan(e), H.face_max, k.ln.crest) - h_release(e.d, k.ln.reach).y - e.inside);
    }
    if (near >= H_BIG * 0.5) {
        discard;
    }
    fill += h_round_back(k.ln.fill, max(near - k.ln.crest, 0.0), H.round);
    return ConeOut(fill, s_depth(fill));
}

// The line's cut at the texel, risen toward the fills there up to its steepest cut from its highest wall, as
// heights::slope's `hi` without the soft corners.
@fragment
fn cut_fragment(in: VOut) -> ConeOut {
    let k = s_hit(in.pos, in.inst);
    if (k.cut || k.d <= k.half + k.sh) {
        discard;
    }
    let wall = s_wall(k);
    let steepest = min(max(k.ln.cut_max, k.ln.cut), H.face_max);
    var cut = H_BIG;
    var steep = H_BIG;
    var near = H_BIG;
    for (var j = 0u; j < 2u; j++) {
        let e = s_edge(k, select(-1.0, 1.0, j == 0u));
        if (e.d >= k.ln.reach) {
            continue;
        }
        near = min(near, e.d);
        let go = h_release(e.d, k.ln.reach).y + e.inside;
        let need = s_need(e);
        let fan = s_fan(e);
        let c = h_fit(k.ln.cut, k.ln.cut_max, -need, any(e.known), wall, k.ln.reach, 0.0);
        cut = min(cut, h_edge_cone(e.along, e.out, e.len, e.h + c.y, c.x, -1.0, fan, H.face_max, 0.0) + go);
        let s = h_fit(steepest, steepest, -need - wall, any(e.known), 0.0, k.ln.reach, 0.0);
        steep = min(steep, h_edge_cone(e.along, e.out, e.len, e.h + wall, s.x, -1.0, fan, H.face_max, 0.0) + go);
    }
    if (near >= H_BIG * 0.5) {
        discard;
    }
    cut -= h_round_back(k.ln.cut, near, H.round);
    steep -= h_round_back(steepest, near, select(H_SIDE_UNITS * k.mpu, H.round, (k.ln.rank & H_WALL) != 0u));
    let fill = textureLoad(lower, vec2i(in.pos.xy), 0).x;
    let up = max(cut, min(fill, steep));
    return ConeOut(up, s_depth(up));
}
