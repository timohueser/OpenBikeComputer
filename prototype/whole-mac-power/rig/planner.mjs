// Opens TrailView in the planner over Engelberg and weighs its page parts while the view moves.
import { createRequire } from 'node:module'; import { execFile } from 'node:child_process';
const require = createRequire(new URL('../../../builder/web/tests/browser/package.json', import.meta.url)); const { chromium } = require('playwright');
const c = await chromium.launchPersistentContext(process.env.PROFILE + '-planner', { executablePath: process.env.OBC_CHROMIUM, headless: true, viewport: { width: 1512, height: 858 }, deviceScaleFactor: 2, args: ['--headless=new'] });
const p = c.pages()[0]; p.on('pageerror', e => console.log('threw', String(e).slice(0, 200)));
await p.addInitScript(() => { // the frames that MapLibre draws, by canvas
  window.__draws = new Map(); const P = WebGL2RenderingContext.prototype, s = P.clear; P.clear = function (...a) { if (!this.getParameter(this.FRAMEBUFFER_BINDING)) { const k = this.canvas.width + 'x' + this.canvas.height; window.__draws.set(k, (window.__draws.get(k) ?? 0) + 1); } return s.apply(this, a); }; });
await p.goto(`http://localhost:5291/planner.html${process.argv[2] ?? '#/planner'}`); await p.waitForSelector('.maplibregl-canvas'); await p.waitForTimeout(4000);
console.log(p.url()); await p.screenshot({ path: '../../work/planner-0.png' });
const b = p.getByRole('button', { name: 'Drag onto the map to open TrailView' }), from = await b.boundingBox();
await p.mouse.move(from.x + 10, from.y + 10); await p.mouse.down(); await p.mouse.move(900, 430, { steps: 10 }); await p.mouse.up();
await p.waitForSelector('dialog .minimap', { timeout: 60000 }); await p.waitForTimeout(9000); await p.screenshot({ path: '../../work/planner-1.png' });
const meter = label => new Promise(r => execFile('../viewer/meter0', ['4', label], { env: { ...process.env, ROOT: String(process.pid) } }, (e, o) => r(JSON.parse(o))));
// Drags with the mouse: a look around, back and forth.
let on = true; const drag = (async () => { await p.mouse.move(700, 350); await p.mouse.down(); const t0 = Date.now(); while (on) { const t = (Date.now() - t0) / 1000; await p.mouse.move(700 + 350 * Math.sin(t / 1.5), 350 + 30 * Math.sin(t)); await p.waitForTimeout(8); } await p.mouse.up(); })();
await p.waitForTimeout(1500);
for (let r = 0; r < 2; r++) for (const [label] of (r % 2 ? [['css'], ['ten'], ['frozen'], ['all']] : [['all'], ['frozen'], ['ten'], ['css']])) {
  await p.evaluate(m => { window.__mini = m; }, label); await p.waitForTimeout(700); await p.evaluate(() => window.__draws.clear());
  const m = await meter(label); console.log(label, m.gpuW, 'gpu W', m.cpuW, 'cpu W', JSON.stringify(await p.evaluate(() => Object.fromEntries(window.__draws))));
}
on = false; await drag; await c.close();
