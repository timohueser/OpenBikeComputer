// PROTOTYPE (#4054): shoots each view once per set of water switches, on the machine's GPU, headless.
//
//   npx vite build --mode trailview --outDir DIR        # in builder/web: the page against the live release
//   node prototype-water-shoot.mjs --page DIR --views FILE --out DIR [--variants 'name=spec;…'] [--only NAME,…] [--catalog URL]
//
// A view is {name, view}. A variant is a name and the value of `water=` (empty: the look before the prototype).
// The switches change on the loaded page; `wide` shapes the lake beds at the start, so its variants load the page again.
import { mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { parseArgs } from 'node:util';
import { chromium } from 'playwright';
import { errorsOf, GPU, serve } from './harness.js';

const { values } = parseArgs({
    options: {
        page: { type: 'string' },
        views: { type: 'string' },
        out: { type: 'string' },
        variants: { type: 'string', default: 'before=;waves=waves;shore=waves,shore;horizon=waves,shore,horizon;mirror=waves,shore,mirror;all2=all2;all3=all3' },
        only: { type: 'string' },
        catalog: { type: 'string' },
        width: { type: 'string', default: '1920' },
        height: { type: 'string', default: '1080' },
    },
});
const TIMEOUT_MS = 180_000;
const variants = values.variants.split(';').map(text => text.split('=')).map(([name, spec = '']) => ({ name, spec, wide: /\b(wide|all3)\b/.test(spec) }));
const views = JSON.parse(readFileSync(values.views, 'utf8')).filter(({ name }) => !values.only || values.only.split(',').includes(name));
mkdirSync(values.out, { recursive: true });
const { origin, close } = await serve(values.page.endsWith('/') ? values.page : `${values.page}/`);
// The new headless mode has the Metal adapter, and opens no window.
const browser = await chromium.launch({ channel: 'chromium', headless: true, args: GPU });
const idle = page => page.evaluate(ms => Promise.race([
    window.trailView.waitForIdle(),
    new Promise((_, reject) => setTimeout(() => reject(new Error(`not idle after ${ms} ms`)), ms)),
]), TIMEOUT_MS);
try {
    for (const { name, view } of views) {
        for (const wide of [false, true]) {
            const set = variants.filter(variant => variant.wide === wide);
            if (!set.length) continue;
            const page = await browser.newPage({ viewport: { width: Number(values.width), height: Number(values.height) }, deviceScaleFactor: 1 });
            const errors = errorsOf(page);
            if (values.catalog) await page.route(url => url.pathname.endsWith('/planner/catalog.json'), async route => route.fulfill({ response: await route.fetch({ url: values.catalog }) }));
            await page.goto(`${origin}/trailview.html${view}${wide ? '&water=wide' : ''}`);
            await page.waitForFunction(() => window.trailView, null, { timeout: TIMEOUT_MS });
            await idle(page);
            await page.evaluate(() => window.trailView.showMarker(null));
            await page.addStyleTag({ content: '#hud { display: none; }' });
            for (const { name: variant, spec } of set) {
                await page.evaluate(value => window.trailView.setWater(value), spec);
                await idle(page);
                const file = join(values.out, `${name}.${variant}.png`);
                await page.screenshot({ path: file });
                const stats = await page.evaluate(() => window.trailView.stats());
                console.log(JSON.stringify({ name, variant, file, adapter: stats.adapter, drawn: stats.drawn, errors: errors.slice(0, 3) }));
            }
            await page.close();
        }
    }
} finally {
    await browser.close();
    close();
}
