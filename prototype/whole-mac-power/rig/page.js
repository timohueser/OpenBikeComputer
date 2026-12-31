;// The helpers of the rig in the page.
(() => {
const tv = window.trailView, R = Math.PI / 180;
window.sleep = ms => new Promise(r => setTimeout(r, ms));
window.raf = () => new Promise(requestAnimationFrame);
// A view along a flight at t in [0, 1]. Flights are functions of t, so a variant with fewer frames flies the same way in the same time.
window.FLIGHTS ??= {};
// Drives the view in real time: one view per display frame, `seconds` per lap, there and back again without a cut.
window.fly = (name, seconds) => {
    cancelAnimationFrame(window.flying); const at = FLIGHTS[name], t0 = performance.now();
    window.drive = () => { const lap = (performance.now() - t0) / 1000 / seconds; tv.view = at(lap); window.flying = requestAnimationFrame(window.drive); };
    window.drive();
};
window.stop = () => { cancelAnimationFrame(window.flying); window.flying = 0; };
// The GPU time of the frames, each timed frame once, and how many frames the engine drew.
const drawn = window.__drawn ??= { n: 0, times: [], last: 0, sizes: new Map() };
if (!tv.__resolve) {
    tv.__resolve = tv.resolve.encode.bind(tv.resolve);
    tv.resolve.encode = (...a) => { const f = a[4]; drawn.n++; const key = f.render.join('x'); drawn.sizes.set(key, (drawn.sizes.get(key) ?? 0) + 1); return tv.__resolve(...a); };
}
const poll = () => { const { ms, tag } = tv.gpuState.times; if (tag && tag.frame !== drawn.last && tag.frame > 0) { drawn.last = tag.frame; drawn.times.push({ ...ms }); } requestAnimationFrame(poll); };
if (!window.__polls) { window.__polls = 1; requestAnimationFrame(poll); }
window.count = () => { const out = { n: drawn.n, times: drawn.times, sizes: Object.fromEntries(drawn.sizes), at: performance.now() }; drawn.n = 0; drawn.times = []; drawn.sizes = new Map(); return out; };
window.sum = ({ n, times, sizes, at }, from) => {
    const passes = {}; for (const t of times) for (const k in t) if (t[k] > 0 && t[k] < 200) passes[k] = (passes[k] ?? 0) + t[k];
    for (const k in passes) passes[k] = +(passes[k] / times.length).toFixed(3);
    const total = Object.values(passes).reduce((a, b) => a + b, 0);
    return { fps: +(n / (at - from) * 1000).toFixed(1), gpuMs: +total.toFixed(2), timed: times.length, passes, sizes };
};
return 1;
})()
;// The largest step between neighbours 25 m apart along a line about the eye: a broken load has cliffs of hundreds of metres.
window.cliffs = async (lat = 46.8175, lon = 8.394) => { const p = []; for (let i = 0; i < 60; i++) p.push([lon - 0.0099 + i * 0.00033, lat]); const h = (await trailView.check(p)).probe; let m = 0; for (let i = 1; i < h.length; i++) m = Math.max(m, Math.abs(h[i] - h[i - 1])); return [Math.round(m), Math.round(Math.min(...h)), Math.round(Math.max(...h))]; };
