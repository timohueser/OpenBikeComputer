;// Flies a flight frame by frame, one view for each display frame whatever its time, and keeps the canvas of chosen frames.
(() => {
const tv = window.trailView, canvas = tv.canvas, G = window.__grab ??= { hooks: [] };
if (!G.on) { G.on = 1; const r = tv.render.bind(tv); tv.render = now => { G.touched = false; r(now); for (const h of G.hooks.splice(0)) h(); };
    const c = tv.context, get = c.getCurrentTexture.bind(c); c.getCurrentTexture = () => { G.touched = true; return get(); }; }
const kept = () => new Promise(resolve => G.hooks.push(() => { if (!G.touched) { resolve('untouched'); return; } const c = new OffscreenCanvas(canvas.width, canvas.height); c.getContext('2d').drawImage(canvas, 0, 0); resolve(c); }));
const url = async c => { const b = await c.convertToBlob({ type: 'image/png' }), a = new Uint8Array(await b.arrayBuffer()); let s = ''; for (let i = 0; i < a.length; i += 32768) s += String.fromCharCode(...a.subarray(i, i + 32768)); return btoa(s); };
// `at` is a flight; the view of frame i is that of `from` + i / 60 / lap laps. After the last frame the view rests: `stills` keeps that many frames of the stop too.
window.frames = async ({ name, from = 0, lap = 40, n = 90, keep = [], stop = [], rest = false }) => {
    window.__steps = []; window.stop(); const at = FLIGHTS[name], view = i => at(from + i / 60 / lap), out = {};
    tv.view = view(0); await tv.waitForIdle(); await raf();
    for (let i = 1; i <= n; i++) { tv.view = view(i); const wait = keep.includes(i) ? kept() : new Promise(r => G.hooks.push(r)); const c = await wait; if (c) out[i] = c; }
    for (let k = 1; k <= Math.max(0, ...stop); k++) { const c = await Promise.race([kept(), sleep(400)]); if (!c) break; if (stop.includes(k)) out[`stop${k}`] = c; (window.__steps ??= []).push([k, G.touched, tv.temporal.k, tv.converging]); }
    // The finished picture of the resting view: its jittered frames again, and the last of them.
    if (rest) { await tv.waitForIdle(); tv.temporal.reset(); tv.request(); do out.rest = await kept(); while (tv.temporal.converging); }
    window.__untouched = Object.keys(out).filter(k => out[k] === 'untouched'); const answer = {}; for (const k in out) if (out[k]?.width) answer[k] = await url(out[k]); return answer;
};
return 1;
})()
