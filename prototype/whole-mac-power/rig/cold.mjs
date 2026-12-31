// A cold load of a view in a fresh browser, with the stamps made here (new) and taken from the server (stamped): time and energy of the first 14 s.
import { createRequire } from 'node:module'; import { execFile } from 'node:child_process'; import { mkdtempSync, rmSync } from 'node:fs'; import { tmpdir } from 'node:os';
import { serve } from './serve.mjs';
const require = createRequire(new URL('../../../builder/web/tests/browser/package.json', import.meta.url)); const { chromium } = require('playwright');
const { origin } = await serve(9543), S = 14;
for (const build of ['new', 'stamped', 'stamped', 'new']) {
  const dir = mkdtempSync(tmpdir() + '/tvcold-');
  const c = await chromium.launchPersistentContext(dir, { executablePath: process.env.OBC_CHROMIUM, headless: true, viewport: { width: 1512, height: 858 }, deviceScaleFactor: 2, args: ['--headless=new'] });
  const p = c.pages()[0]; let warned = 0; p.on('console', m => { if (/stamp_version/.test(m.text())) warned++; }); await p.waitForTimeout(1500);
  const meter = new Promise(r => execFile('../viewer/meter0', [String(S), build], { env: { ...process.env, ROOT: String(process.pid) } }, (e, o) => r(JSON.parse(o))));
  const t0 = Date.now(); await p.goto(`${origin}/${build}/trailview.html?lat=46.8160&lon=8.3850&height=1350&mode=fly&heading=80&pitch=-12&date=2026-08-15&time=15:00`);
  await p.waitForFunction(() => window.trailView); await p.evaluate(() => trailView.waitForIdle()); const idle = (Date.now() - t0) / 1000;
  const m = await meter; console.log(build.padEnd(8), 'ready', idle.toFixed(1), 's  cpu', (m.cpuW * m.s).toFixed(1), 'J  gpu', (m.gpuW * m.s).toFixed(1), 'J  cpuPct', m.cpuPct, warned ? 'stale' : 'baked');
  await c.close(); rmSync(dir, { recursive: true, force: true });
}
process.exit();
