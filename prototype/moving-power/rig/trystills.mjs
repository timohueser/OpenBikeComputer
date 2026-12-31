// Opens the page of stills, picks variant 3, and says whether each picture is there.
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const require = createRequire(new URL('../../../builder/web/tests/browser/package.json', import.meta.url));
const { chromium } = require('playwright'); const out = fileURLToPath(new URL('../../work/', import.meta.url));
const browser = await chromium.launch({ channel: 'chromium', headless: true }), page = await browser.newPage({ viewport: { width: 1440, height: 1250 } });
page.on('pageerror', e => console.log('threw', String(e))); page.on('response', r => { if (r.status() >= 400) console.log(r.status(), r.url()); });
await page.goto(`http://127.0.0.1:${process.env.PORT ?? 9550}/stills/index.html`, { waitUntil: 'networkidle' }); await page.keyboard.press('3'); await page.waitForTimeout(600);
console.log(await page.evaluate(() => [document.querySelector('[aria-pressed=true]').textContent, [...document.images].every(i => i.complete && i.naturalWidth > 0), document.images.length]));
await page.screenshot({ path: `${out}stills.png` }); await browser.close();
