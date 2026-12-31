import json
G='once,plan pieces,plan details'
L='once,terrain'
sig='let world = look.place.xy + relative.xy;\n    let scale = look.screen.z;'
r='return atmosphere(c, relative, altitude);'
V={
 'flat':[[G,sig,'if (true) { return vec3f(0.1,0.12,0.05); }\n'+sig]],
 'noroad':[[G,'road = road_at(s, mat2x2f(dpdx(s), dpdy(s)) * scale, world, footprint, length(relative.xy), region, pixel, facet.z);','']],
 'nonoise':[[G,'if (footprint < 16.0) {','if (false) {'],[G,'if (footprint < 2.0) {','if (false) {'],[G,'if (traits.a > 0.0 && surface_size < GRAIN_M)','if (false)'],[G,'if (DETAIL && traits.z < 0.0','if (false && traits.z < 0.0']],
 'norock':[[G,'if (rocky > 0.02) {','if (false) {']],
 'nowall':[[G,'if (walled > 0.0) {','if (false) {'],[G,'if (big > 0.0) {','if (false) {'],[G,'if (paint > 0.0 && surface_size < 25.0) {','if (false) {']],
 'nosward':[[G,'if (turf > 0.0) {','if (false) {']],
 'norows':[[G,'if (rows.y > 2.0 * lateral && road.cover < 1.0) {','if (false) {']],
 'nopatch':[[G,'albedo = patched(','_ = patched(']],
 'nosun':[[G,'sun_share(g.sun, relative, n, LIFT_GROUND)','g.sun']],
 'noair':[[G,r,'return c;']],
}
P='plan pieces'
V['pflat']=[[P,sig,'if (true) { return vec3f(0.1,0.12,0.05); }\n'+sig]]
V['pout']=[[P,'    let mat = in.word & MAT_BITS;\n    if (!PIECE && mat','    if (PIECE) { return vec4f(0.1,0.12,0.05,1.0); }\n    let mat = in.word & MAT_BITS;\n    if (!PIECE && mat']]
json.dump(V,open('vars.json','w'))
