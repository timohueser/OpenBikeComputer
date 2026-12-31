// The switch between the variants, over the landscape: keys 1 to 5. A place button flies by itself; a drag or a key takes over.
(async () => {
const VARIANTS = [
    ['Today', {}],
    ['Fewer pixels', { scale: 0.5 }],
    ['Every 2nd picture drawn', { shows: 2 }],
    ['Both', { scale: 0.5, shows: 2 }],
    ['30 pictures a second', { rate: 30 }],
];
const base = { date: '2026-08-15', time: '15:00', weather: 'sunny', debug: 'off', plan: 'off' };
const line = (a, b) => t => { const x = t % 1, k = x < 0.5 ? 2 * x : 2 - 2 * x; return { ...base, ...a, ...Object.fromEntries(Object.keys(b).map(key => [key, a[key] + (b[key] - a[key]) * k])) }; };
const PLACES = {
    'Valley': [40, line({ mode: 'fly', height: 1350, lat: 46.8160, lon: 8.3850, heading: 80, pitch: -12 }, { lat: 46.8190, lon: 8.4030, heading: 110, pitch: -8 })],
    'Forest road': [33, line({ mode: 'walk', height: 1.6, lat: 46.8150, lon: 8.3890, heading: 75, pitch: 0 }, { lat: 46.815233, lon: 8.390268, heading: 70, pitch: 0 })],
    'Meadow': [33, line({ mode: 'walk', height: 1.6, lat: 46.8165, lon: 8.3925, heading: 60, pitch: -4 }, { lat: 46.817278, lon: 8.391844, heading: 60, pitch: -4 })],
    'Summit': [40, t => ({ ...base, mode: 'fly', height: 2450, lat: 46.6131, lon: 7.9411, heading: 360 * (t % 1), pitch: -4 })],
};
const style = document.createElement('style');
style.textContent = `
#variants { position: fixed; left: 50%; bottom: 18px; transform: translateX(-50%); z-index: 50; display: flex; align-items: center; gap: 14px; padding: 8px 14px 8px 8px; border-radius: 14px; background: rgb(18 20 22 / .82); color: #fff; font: 500 13px/1.2 -apple-system, system-ui, sans-serif; white-space: nowrap; user-select: none; }
#variants div { display: flex; gap: 4px; }
#variants button { font: inherit; color: inherit; background: none; border: 0; border-radius: 8px; padding: 7px 10px; cursor: pointer; }
#variants button b { opacity: .55; margin-right: 6px; font-weight: 600; }
#variants button:hover { background: rgb(255 255 255 / .1); }
#variants button[aria-pressed=true] { background: #f2efe6; color: #16181a; }
#variants .places { border-left: 1px solid rgb(255 255 255 / .18); padding-left: 10px; }
#variants output { font-variant-numeric: tabular-nums; font-size: 19px; font-weight: 600; min-width: 66px; text-align: right; }`;
document.head.append(style);
const panel = document.createElement('div'); panel.id = 'variants';
const group = name => { const div = document.createElement('div'); div.className = name; panel.append(div); return div; };
const button = (into, html, act) => { const b = document.createElement('button'); b.type = 'button'; b.innerHTML = html; b.setAttribute('aria-pressed', 'false'); b.addEventListener('click', () => { act(); b.blur(); }); into.append(b); return b; };
const picks = group('picks'), places = group('places'), watt = document.createElement('output');
watt.title = "The graphics chip, with all programs"; panel.append(watt); document.body.append(panel);
while (!window.trailView) await new Promise(r => setTimeout(r, 100));
const tv = window.trailView, hud = document.querySelector('#hud'); if (hud) hud.hidden = true;
let flying = 0, turn = 0, recent = [];
const rate = tv.pacer.rate;
const choose = i => { recent = []; tv.motion = { scale: Infinity, rate: Infinity, shows: 1, ...VARIANTS[i][1] }; tv.pacer.rate = rate; pickButtons.forEach((b, k) => b.setAttribute('aria-pressed', String(k === i))); };
const pickButtons = VARIANTS.map(([name], i) => button(picks, `<b>${i + 1}</b>${name}`, () => choose(i)));
const placeButtons = {};
const stop = () => { cancelAnimationFrame(flying); flying = 0; turn++; for (const b of Object.values(placeButtons)) b.setAttribute('aria-pressed', 'false'); };
const fly = async name => {
    const on = placeButtons[name].getAttribute('aria-pressed') === 'true'; stop(); if (on) return;
    const [lap, at] = PLACES[name], mine = turn; flying = -1; placeButtons[name].setAttribute('aria-pressed', 'true');
    tv.view = at(0); await tv.waitForIdle(); if (turn !== mine) return;
    const start = performance.now(), go = () => { tv.view = at((performance.now() - start) / 1000 / lap); flying = requestAnimationFrame(go); }; go();
};
for (const name in PLACES) placeButtons[name] = button(places, name, () => fly(name));
choose(0);
addEventListener('keydown', e => { if (e.ctrlKey || e.metaKey || e.altKey) return; const i = Number(e.key) - 1; if (VARIANTS[i]) choose(i); else if (flying) stop(); });
tv.canvas.addEventListener('pointerdown', () => { if (flying) stop(); }, { capture: true }); tv.canvas.addEventListener('wheel', () => { if (flying) stop(); }, { capture: true, passive: true });
setInterval(async () => { if (document.hidden) return; const { watts } = await (await fetch('/watts')).json().catch(() => ({})); if (watts == null) return; recent = [...recent, watts].slice(-3); watt.textContent = `${(recent.reduce((a, b) => a + b, 0) / recent.length).toFixed(1)} W`; }, 1000);
// A page's first load can draw a broken ground (../../broken-load): steps of hundreds of metres. It loads once more then.
await tv.waitForIdle();
const heights = (await tv.check(Array.from({ length: 60 }, (_, i) => [8.3841 + i * 0.00033, 46.8175]))).probe, step = Math.max(...heights.slice(1).map((h, i) => Math.abs(h - heights[i])));
if ((step > 100 || Math.min(...heights) < 500) && !sessionStorage.again) { sessionStorage.again = 1; location.reload(); }
})();
