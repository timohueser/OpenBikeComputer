// Opens the built TrailView page in a browser window on the machine's GPU, with the tiles that
// flight.mjs serves, until the window closes. `box.sh view` passes the bake of box.sh.
//
//   node builder/web/tests/browser/trailview/view.mjs [--view QUERY] [--bake DIR] [--tiles FILE] [--ground DIR] [--colour V] [--features DIR]
//
// --view is a view as a query string (default: the first view of views.json).

import { readFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { launch, routeFixture, bakedView, serve } from './harness.js';

const views = JSON.parse(readFileSync(new URL('./views.json', import.meta.url), 'utf8'));
const { values } = parseArgs({
    options: {
        view: { type: 'string' },
        bake: { type: 'string' },
        tiles: { type: 'string' },
        ground: { type: 'string' },
        colour: { type: 'string' },
        features: { type: 'string' },
    },
});
const openBake = values.bake && await bakedView(values.bake);
const { origin, close } = await serve();
const browser = await launch(true, true);
const page = await browser.newPage({ viewport: null });
const url = `${origin}/trailview.html${values.view ?? (openBake ? '' : views[0].view)}`;
if (openBake) await openBake(page, url);
else {
    await routeFixture(page, values.tiles, values.ground, values.colour, values.features);
    await page.goto(url);
}
await page.waitForEvent('close', { timeout: 0 });
await browser.close();
close();
