// tryviewer.mjs PLACE : presses the demo's own buttons, prints what it says and takes a picture of each version in flight
import { createRequire } from 'node:module';
const require = createRequire(new URL('../../../builder/web/tests/browser/package.json', import.meta.url));
const { chromium } = require('playwright'), place = process.argv[2];
const c = await chromium.launchPersistentContext(process.env.PROFILE, { executablePath: process.env.OBC_CHROMIUM, headless: false, viewport: { width: 1512, height: 858 }, deviceScaleFactor: 2, args: ['--headless=new'] });
const p = c.pages()[0] ?? await c.newPage(); p.on('pageerror', e => console.log('PAGE ERROR', e.message));
const wait = ms => new Promise(r => setTimeout(r, ms)), says = () => p.evaluate(() => document.querySelector('#variants output')?.textContent);
await p.goto('http://127.0.0.1:9560/'); await p.waitForSelector('#variants button:has-text("Summit")', { timeout: 60000 }); await p.reload(); await p.waitForSelector('#variants button:has-text("Summit")', { timeout: 60000 });
await p.evaluate(() => trailView.waitForIdle()); await p.click(`#variants button:has-text("${place}")`); await wait(3000);
for (const k of ['1', '2']) { await p.keyboard.press(k); await wait(2600); console.log(k, await says()); await p.screenshot({ path: `../../work/cmp/demo${k}.png` }); }
if (process.argv[3]) { await p.click('#variants button:has-text("Compare power")'); for (let i = 0; i < 150; i++) { await wait(1000); const s = await says(); if (/1: /.test(s)) { console.log(s); break; } } }
await c.close();
