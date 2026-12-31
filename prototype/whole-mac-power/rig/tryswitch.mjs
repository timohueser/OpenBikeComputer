// Switches the variants in the viewer while it flies, and counts the drawn and the shown pictures a second and the watts of each.
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const require = createRequire(new URL('../../../builder/web/tests/browser/package.json', import.meta.url));
const { chromium } = require('playwright'), out = fileURLToPath(new URL('../../work/', import.meta.url));
const context = await chromium.launchPersistentContext(`${out}viewer-profile`, { channel: 'chromium', headless: true, viewport: { width: 1512, height: 858 }, deviceScaleFactor: 2, args: ['--enable-webgpu-developer-features'] });
const page = context.pages()[0]; page.on('pageerror', e => console.log('threw', String(e).slice(0, 300)));
await page.goto(`http://127.0.0.1:${process.env.PORT ?? 9550}/`); await page.waitForFunction(() => window.trailView, null, { timeout: 60000 }); await page.evaluate(() => trailView.waitForIdle());
await page.waitForTimeout(1500); await page.waitForFunction(() => window.trailView); await page.evaluate(() => trailView.waitForIdle());
await page.evaluate(() => { const tv = trailView; window.drawn = window.shown = 0; const scene = tv.scene, show = tv.show; tv.scene = function (...a) { if (!a[4]) shown++; drawn++; return scene.apply(this, a); }; tv.show = function (...a) { const r = show.apply(this, a); if (r) shown++; return r; }; });
await page.click('text=Valley'); await page.waitForTimeout(2500);
for (const key of ['5', '1', '5', '3', '5', '2', '5', '4', '1']) {
    await page.keyboard.press(key); await page.waitForTimeout(400);
    const r = await page.evaluate(async () => { drawn = shown = 0; const t = performance.now(); await new Promise(r => setTimeout(r, 4600)); const s = (performance.now() - t) / 1000; return { drawn: Math.round(drawn / s), shown: Math.round(shown / s), watts: document.querySelector('#variants output').textContent, name: document.querySelector('#variants .picks [aria-pressed=true]').textContent.slice(1) }; });
    console.log(key, r.name.padEnd(24), `drawn ${r.drawn}/s  shown ${r.shown}/s  ${r.watts}`);
}
await context.close();
