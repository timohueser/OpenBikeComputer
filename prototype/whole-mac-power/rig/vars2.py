import json
G='once,plan pieces'; P='plan pieces'
need='var<private> wants_shape: bool = true;\n'
old='return ground_terms(moved_at(s, top), select(MASK_M, mask.edge, known), select(MASK_M, mask.half, known));'
new='''let edge = select(MASK_M, mask.edge, known);
    let half = select(MASK_M, mask.half, known);
    var moved = 0.0;
    if (wants_shape || (half < PATH_HALF_M && edge < PATH_SHAPED_M)) { moved = moved_at(s, top); }
    return ground_terms(moved, edge, half);'''
road='road = road_at(s, mat2x2f(dpdx(s), dpdy(s)) * scale, world, footprint, length(relative.xy), region, pixel, facet.z);'
lazy=[[G,'fn model_ground(',need+'fn model_ground('],[G,old,new],['once',road,'wants_shape = sloped; '+road],
 [P,'let g = reach * ground_terms(moved_at(su, u32(ceil(level))), edge, in.road.y);','''var moved = 0.0;
    if (reach > 0.0 && (render_normal(n.xyz).z < SLOPED || (in.road.y < PATH_HALF_M && edge < PATH_SHAPED_M))) { moved = moved_at(su, u32(ceil(level))); }
    let g = reach * ground_terms(moved, edge, in.road.y);''']]
ret='return Road(vec3f(0.0), 0.0, 0.0, ground.x, ground.y, ground.z);\n    }\n    // Its `kind.y`'
skip=[['once','fn model_road(','''fn road_near(s: vec2f, top: u32, w: f32) -> bool {
    for (var level = top; level >= MASK_LEVEL; level--) {
        let t = texel_of(s, level);
        let whole = t.whole + vec2i(round(t.part));
        let slot = mask_of(level, whole);
        if (slot != 0u) {
            let texel = shape_at(slot - 1u, whole);
            let code = u32(round(texel.w * 255.0)) & 15u;
            return code != 0u && mask_metres(texel.x) < max(w + 0.5, PATH_SHAPED_M) + 3.0 * texel_metres(level, whole.y);
        }
    }
    return false;
}
fn model_road('''],
 ['once','let mask = mask_at(s, u32(ceil(level)), true);\n    let ground','''var mask = Mask(0.0, vec2u(0u), 0u, vec2f(0.0), 0.0, 0.0, 0.0, vec2f(0.0), 0.0, false, false, 0u);
    if (road_near(s, u32(ceil(level)), w)) { mask = mask_at(s, u32(ceil(level)), true); }
    let ground''']]
sig='let world = look.place.xy + relative.xy;\n    let scale = look.screen.z;'
V={
 'nodrop':lazy+[[P,'if (PIECE && CUT && corridor_dropped(raw)) {','if (false) {'],[P,'    if (PIECE && CUT) {\n        var share','    if (false) {\n        var share']],
 'oflat':[['once',sig,'if (true) { return vec3f(0.1,0.12,0.05); }\n'+sig]],
 'skip':skip, 'lean':lazy+skip,
 'pflat':[[P,sig,'if (true) { return vec3f(0.1,0.12,0.05); }\n'+sig]],
 'pout':[[P,'    let mat = in.word & MAT_BITS;\n    if (!PIECE && mat','    if (PIECE) { return vec4f(0.1,0.12,0.05,1.0); }\n    let mat = in.word & MAT_BITS;\n    if (!PIECE && mat']],
 'lazy':lazy,
 'nomoved':[['once',old,'return vec3f(0.0);']],
 'nopaint':[['once','if (mask.level == 0u || mask.kind.x == 0u || mask.edge > w + 0.5) {','if (true) {']],
 'noroad':[['once',road,'']],
 'norock':[['once','if (rocky > 0.02) {','if (false) {']],
}
json.dump(V,open('vars.json','w'))
