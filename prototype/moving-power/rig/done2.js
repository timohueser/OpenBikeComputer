;// How long after the start of its frame the canvas of each shown frame is done: the first submit that touched the canvas.
(() => {
const tv = window.trailView, q = tv.gpu.device.queue, D = window.__done2 = { list: [], starts: [] };
if (!tv.__waits2) { tv.__waits2 = 1; const r = tv.render.bind(tv), ctx = tv.context, get = ctx.getCurrentTexture.bind(ctx); let touched = false;
    ctx.getCurrentTexture = () => { touched = true; return get(); };
    tv.render = now => { const start = performance.now(); touched = false; let seen = false; const s = q.submit; q.submit = (...a) => { s.apply(q, a); if (touched && !seen) { seen = true; q.onSubmittedWorkDone().then(() => window.__done2.list.push(performance.now() - start)); window.__done2.starts.push(now); } }; try { r(now); } finally { delete q.submit; } }; }
window.waits2 = () => { const l = D.list.splice(0).sort((a, b) => a - b), s = D.starts.splice(0), at = p => +(l[Math.min(l.length - 1, Math.floor(p * l.length))] ?? 0).toFixed(1); const gaps = s.slice(1).map((v, i) => v - s[i]);
    return { shown: l.length, p50: at(.5), p90: at(.9), p99: at(.99), max: +(l.at(-1) ?? 0).toFixed(1), later_than_16ms: l.filter(x => x > 16.6).length, gapsOver20ms: gaps.filter(g => g > 20).length }; };
return 1;
})()
