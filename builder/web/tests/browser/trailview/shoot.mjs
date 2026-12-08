// Draws a list of views of the built TrailView page in headless Chromium and writes one PNG per view.
//
//   npm run pretest:trailview --prefix builder/web/tests/browser     # build against the fixture
//   node builder/web/tests/browser/trailview/shoot.mjs [--views FILE] [--out DIR] [--width PX] [--height PX] [--tiles FILE] [--ground DIR] [--colour V] [--features DIR] [--rules FILE] [--catalog URL] [--hud] [--gpu] [--audit] [--pages N] [--query Q]
//
// --views is a JSON list of {name, view}, where view is a query string (default: views.json).
// --width and --height are the size of the page (default 1280 × 800).
// --tiles serves a `planner-dem` MBTiles instead of the fixture. --ground serves the TrailView bakes
// of a folder, --colour its colour variant (webp-12), --features a folder of feature tiles `z/x/y.bin`.
// --rules answers every request for `trailview/rules.json`, the served release's too, with FILE.
// --catalog answers the page's request for the planner catalogue with the one at URL, such as that of
// another `obc data serve --port`: the page reads the catalogue that its build names.
// --audit prints the invariant audit of each view.
// --gpu draws on the machine's GPU, headless on Linux and in a window on macOS, else SwiftShader
// draws on the CPU. Prints one JSON line per view: the file, the adapter, the nodes drawn, the
// requests, the red pixels of a `debug=cracks` view and page errors.
// --pages is the number of views that draw at once, each on its own page (default 3 with --gpu, else
// 1). The JSON lines come in the order in which the views finish. --query Q appends `&Q` to each view,
// such as `plan=faces`. A line holds the plan's cells, failures, ready time and heap, the records, and the meshes: the cells that draw, their triangles and slots in view, their bytes and the
// milliseconds to the first frame in which every cell of level 18 draws its mesh.

import { mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { parseArgs } from 'node:util';
import { errorsOf, launch, redPixels, routeFixture, serve } from './harness.js';

const { values } = parseArgs({
    options: {
        views: { type: 'string', default: new URL('./views.json', import.meta.url).pathname },
        out: { type: 'string', default: new URL('../../../../../.artifacts/trailview-shots', import.meta.url).pathname },
        width: { type: 'string', default: '1280' },
        height: { type: 'string', default: '800' },
        tiles: { type: 'string' },
        ground: { type: 'string' },
        colour: { type: 'string' },
        features: { type: 'string' },
        rules: { type: 'string' },
        catalog: { type: 'string' },
        hud: { type: 'boolean' },
        audit: { type: 'boolean' },
        gpu: { type: 'boolean' },
        pages: { type: 'string' },
        query: { type: 'string' },
    },
});
/** The longest wait for the page and for an idle view. */
const TIMEOUT_MS = 120_000;
const pages = Number(values.pages ?? (values.gpu ? 3 : 1));
if (!Number.isInteger(pages) || pages < 1) throw new Error(`--pages ${values.pages}: not a positive whole number`);
const views = JSON.parse(readFileSync(values.views, 'utf8'));
const rules = values.rules && readFileSync(values.rules);
mkdirSync(values.out, { recursive: true });
const { origin, close } = await serve();
const browser = await launch(values.gpu);
/** Resolves after `waitForIdle()`; rejects after TIMEOUT_MS. */
const idle = page => page.evaluate(ms => Promise.race([
    window.trailView.waitForIdle(),
    new Promise((_, reject) => setTimeout(() => reject(new Error(`not idle after ${ms} ms`)), ms)),
]), TIMEOUT_MS);
async function shoot({ name, view }) {
    const page = await browser.newPage({ viewport: { width: Number(values.width), height: Number(values.height) }, deviceScaleFactor: 1 });
    const errors = errorsOf(page);
    await routeFixture(page, values.tiles, values.ground, values.colour, values.features);
    // Registered last, so it wins over the fixture's route.
    if (values.catalog) await page.route(url => url.pathname.endsWith('/planner/catalog.json'), async route => route.fulfill({ response: await route.fetch({ url: values.catalog }) }));
    if (rules) await page.route(url => url.pathname.endsWith('/trailview/rules.json'), route => route.fulfill({ body: rules, contentType: 'application/json', headers: { 'access-control-allow-origin': '*' } }));
    await page.goto(`${origin}/trailview.html${view}${values.query ? `&${values.query}` : ''}`);
    await page.waitForFunction(() => window.trailView, null, { timeout: TIMEOUT_MS });
    await idle(page);
    await page.evaluate(() => window.trailView.showMarker(null));
    if (!values.hud) await page.addStyleTag({ content: '#hud { display: none; }' });
    // The cleared marker changes the still view: it takes its jittered frames again.
    await idle(page);
    const file = join(values.out, `${name}.png`);
    await page.screenshot({ path: file });
    await page.evaluate(() => window.trailView.stats());
    await new Promise(done => setTimeout(done, 300));
    const stats = await page.evaluate(() => window.trailView.stats());
    const red = view.includes('debug=cracks') ? { redPixels: await redPixels(page) } : {};
    const audit = values.audit ? { audit: await page.evaluate(() => window.trailView.audit()) } : {};
    const plan = stats.plan ? { plan: { cells: stats.plan.cells, failed: stats.plan.failed, ready: stats.plan.ready, heap: stats.plan.heap, debugVertices: stats.plan.debugVertices, build: stats.plan.build, error: stats.plan.error } } : {};
    const records = stats.terrain?.records ? { records: stats.terrain.records } : {};
    const pieces = stats.terrain?.pieces ? { pieces: stats.terrain.pieces } : {};
    console.log(JSON.stringify({ name, file, adapter: stats.adapter, drawn: stats.drawn, instances: stats.faces, requests: stats.requests, ...red, ...audit, ...plan, ...records, ...pieces, errors }));
    await page.close();
}
try {
    let next = 0;
    await Promise.all(Array.from({ length: pages }, async () => {
        while (next < views.length) {
            const view = views[next++];
            await shoot(view).catch(error => { throw new Error(`${view.name}: ${error.message}`, { cause: error }); });
        }
    }));
} finally {
    await browser.close();
    close();
}
