// Flies 6 km at 500 m/s from far away tiles and samples how much still waits; then the time until all is there.
const run = async (label, m) => {
    motion(m); stop(); const tv = trailView, base = tv.view;
    tv.view = { ...base, mode: 'fly', lat: 46.95, lon: 8.20, height: 1500, heading: 120, pitch: -12 }; await tv.waitForIdle();   // away, so that the way is let go
    tv.view = { ...tv.view, lat: 46.8200, lon: 8.3700, heading: 25, height: 1700 }; await tv.waitForIdle();
    const t0 = performance.now(), s = 12, out = { n: 0, loads: 0, left: 0, meshes: 0, short: 0, busy: 0 };
    let on = true; const go = () => { if (!on) return; const t = Math.min(1, (performance.now() - t0) / 1000 / s); tv.view = { ...tv.view, lat: 46.8200 + 0.0490 * t, lon: 8.3700 + 0.0330 * t, heading: 25 }; requestAnimationFrame(go); }; go();
    while (performance.now() - t0 < s * 1000) { await sleep(100); const st = tv.stats(), T = st.terrain; out.n++; out.loads += tv.terrain.pages.loads; out.left += T.left.reduce((a, b) => a + b, 0); out.meshes += T.records.building + T.records.build + T.records.mesh; out.short += st.ground.shortage; out.busy += tv.loading ? 1 : 0; }
    on = false; const t1 = performance.now(); await tv.waitForIdle(); const wait = performance.now() - t1, n = out.n;
    return { label, tilesOnTheWay: +(out.loads / n).toFixed(1), tilesLeftToMake: +(out.left / n).toFixed(1), meshesWaiting: +(out.meshes / n).toFixed(1), groundShort: +(out.short / n).toFixed(1), busyShare: +(out.busy / n).toFixed(2), readyAfterStopMs: Math.round(wait) };
};
