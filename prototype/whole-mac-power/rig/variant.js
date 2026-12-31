;// Runtime variants for the first look at the cost, before the engine has any switch.
(() => {
const tv = window.trailView;
window.variant = ({ scale, rate = 60 } = {}) => {
    window.renderScale = scale; tv.pacer.rate = rate;
    Object.defineProperty(tv, 'scaleNow', { configurable: true, get: () => tv.extras.debug === 'off' ? (window.renderScale ?? tv.scale) : 1 });
    return [window.renderScale ?? tv.scale, tv.pacer.rate];
};
return 1;
})()
;// Leaves parts of a frame out, to weigh them: names of the parts, or none for the whole frame.
(() => {
const tv = window.trailView, none = () => {};
const parts = { plants: [tv.instances, 'draw'], ground: [tv.terrain, 'once'], under: [tv.terrain, 'draw'], houses: [tv.houses, 'draw'], sky: [tv.sky, 'draw'], pools: [tv.lightPools, 'encode'] };
window.only = (...names) => without(...[...Object.keys(parts), 'place'].filter(k => !names.includes(k)));
window.without = (...names) => { for (const [k, [o, m]] of Object.entries(parts)) { if (names.includes(k)) o[m] = none; else delete o[m]; }
    if (names.includes('place')) tv.vegetation = () => none; else delete tv.vegetation; return names; };
return 1;
})()
;// The engine's own switch, in a build that has it.
window.motion = ({ scale = Infinity, rate = Infinity, shows = 1 } = {}) => { trailView.motion = { scale, rate, shows }; trailView.pacer.rate = 60; return 1; };
;window.reuse = on => { trailView.reuse = on; return on; };
;(() => { const tv = trailView, T = tv.terrain, none = () => {};
const parts2 = { pieces: [T.pieces, 'draw'], structures: [T.structures, 'draw'], water: [T.water, 'draw'], resolve0: [tv.resolve, 'encode'] };
window.cut = (...names) => { for (const [k, [o, m]] of Object.entries(parts2)) { if (names.includes(k)) o[m] = none; else delete o[m]; }
  if (names.includes('bodies')) { const d = T.water.draw.bind(T.water); T.water.draw = (p, a, b, c, kinds) => kinds.includes('ribbons') && d(p, a, b, c, kinds); }
  if (names.includes('ribbons')) { const d = T.water.draw.bind(T.water); T.water.draw = (p, a, b, c, kinds) => !kinds.includes('ribbons') && d(p, a, b, c, kinds); } return names; };
return 1; })();
;(() => { const T = trailView.terrain, once = T.once.bind(T); window.__marks = 1; T.once = (encoder, ...rest) => { const begin = encoder.beginRenderPass; encoder.beginRenderPass = function (d) { const p = begin.call(this, d); if (d.colorAttachments.length || window.__marks < 2) return p; const calls = [], q = {}; for (const m of ['setViewport', 'setBindGroup', 'setPipeline', 'draw']) q[m] = (...a) => { calls.push([m, a]); p[m](...a); }; q.end = () => { p.end(); for (let i = 1; i < window.__marks; i++) { const e = begin.call(this, { ...d, timestampWrites: undefined }); for (const [m, a] of calls) e[m](...a); e.end(); } }; return q; }; try { return once(encoder, ...rest); } finally { delete encoder.beginRenderPass; } }; })();
;(() => { const P = trailView.terrain.pieces, draw = P.draw.bind(P); window.__twice = 0; P.draw = (...a) => { if (!window.__twice) return draw(...a); const v = window.__v ?? []; window.__v = ['pre']; draw(...a); window.__v = ['eq', ...v]; draw(...a); window.__v = v; }; window.twice = on => { window.__twice = on; use(...(on ? ['lazy'] : [])); return on; }; })();
// order(0) as built; order(1) the houses before the pieces and the ground; order(2) before the plants too.
;(() => { const tv = trailView, H = tv.houses, I = tv.instances, T = tv.terrain; window.order = k => { delete H.draw; delete I.draw; delete T.draw; if (k) { const h = H.draw.bind(H), i = I.draw.bind(I), t = T.draw.bind(T); H.draw = () => {}; if (k === 2) I.draw = (p, g) => { h(p, g); i(p, g); }; else T.draw = (p, g, o, part) => { if (part !== 'over') h(p, g); t(p, g, o, part); }; } tv.temporal?.reset?.(); tv.request(); return k; }; })();
;(() => { const R = trailView.resolve, e = R.encode; window.__resolves = 1; R.encode = function (...a) { for (let i = 1; i < window.__resolves; i++) trailView.__resolve(...a.slice(0, 6)); return e.apply(this, a); }; })();
;(() => { const tv = trailView; window.seldom = on => { delete tv.vegetation; if (on) { const v = tv.vegetation.bind(tv); let k = 0; tv.vegetation = (...a) => k++ % 2 ? () => {} : v(...a); } return on; }; })();
// In a build that draws the houses first: old(1) draws them last again.
;(() => { const tv = trailView, H = tv.houses, S = tv.sky; window.old = on => { delete H.draw; delete S.draw; if (on) { const h = H.draw.bind(H), s = S.draw.bind(S); H.draw = () => {}; S.draw = (p, g) => { h(p, g); s(p, g); }; } tv.temporal?.reset?.(); tv.request(); return on; }; })();
// The indoor ride's settings, with each picture shown `shows` times: ride(1) as today.
;(() => { const tv = trailView, full = tv.outputPixels; let left = 0;
window.ride = (shows = 1, pixels = 2.3e6, rate = 30) => { tv.outputPixels = Math.min(pixels, full); tv.pacer.rate = rate; tv.reuse = shows > 1; left = 0;
  Object.defineProperty(tv, 'reuses', { configurable: true, get: () => tv.reuse });
  delete tv.fresh; if (shows > 1) Object.defineProperty(tv, 'fresh', { configurable: true, get: () => left > 0, set: on => { left = on ? shows - 1 : left - 1; } }); else tv.fresh = false;
  tv.request(); return shows; };
window.rest = () => { stop(); return 1; }; })();
// The normal view: `rate` shown, each picture `shows` times, at the render scale `scale` while the view moves only.
;(() => { const tv = trailView; window.moving = (rate = 60, shows = 2, scale) => { ride(shows, 1e9, rate);
  if (scale) Object.defineProperty(tv, 'scaleNow', { configurable: true, get: () => tv.extras.debug !== 'off' ? 1 : performance.now() - tv.movedAt < 100 ? scale : tv.scale }); else delete tv.scaleNow; return [rate, shows, scale]; }; })();
