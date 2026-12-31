// Opens the viewer as a new visitor does, uses its keys and buttons, and takes pictures of it.
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const require = createRequire(new URL('../../../builder/web/tests/browser/package.json', import.meta.url));
const { chromium } = require('playwright');
const out = fileURLToPath(new URL('../../work/', import.meta.url)), t0 = Date.now(), say = (...a) => console.log(((Date.now() - t0) / 1000).toFixed(1) + ' s', ...a);
const context = await chromium.launchPersistentContext(process.env.PROFILE ?? `${out}viewer-profile`, { channel: 'chromium', headless: true, viewport: { width: 1512, height: 858 }, deviceScaleFactor: 2, args: ['--enable-webgpu-developer-features'] });
const page = context.pages()[0]; let loads = 0;
page.on('pageerror', e => say('page threw', String(e).slice(0, 300))); page.on('load', () => say('load', ++loads));
page.on('console', m => { if (m.type() === 'error') say('page error', m.text().slice(0, 200)); });
await page.goto(`http://127.0.0.1:${process.env.PORT ?? 9550}/`); await page.waitForFunction(() => window.trailView, null, { timeout: 60000 });
await page.evaluate(() => trailView.waitForIdle()); say('ready'); await page.waitForTimeout(1500); await page.waitForFunction(() => window.trailView); await page.evaluate(() => trailView.waitForIdle());
const state = () => page.evaluate(() => ({ pressed: [...document.querySelectorAll('#variants [aria-pressed=true]')].map(b => b.textContent), motion: trailView.motion, watts: document.querySelector('#variants output').textContent, lat: trailView.view.lat.toFixed(4) }));
await page.screenshot({ path: `${out}viewer-1.png` }); say(JSON.stringify(await state()));
await page.click('text=Valley'); await page.waitForTimeout(3500); for (const key of ['3', '5']) { await page.keyboard.press(key); await page.waitForTimeout(3200); say(key, JSON.stringify(await state())); }
await page.keyboard.press('3'); await page.click('text=Meadow'); await page.waitForTimeout(6000); say('meadow', JSON.stringify(await state())); await page.screenshot({ path: `${out}viewer-2.png` });
await page.mouse.move(700, 300); await page.mouse.down(); await page.mouse.move(500, 320, { steps: 12 }); await page.mouse.up(); await page.waitForTimeout(500); say('after a drag', JSON.stringify(await state()));
await context.close();
