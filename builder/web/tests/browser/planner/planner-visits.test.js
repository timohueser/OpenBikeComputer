import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import { denseRoutes, fill, gpxRide } from './library.js';
import { countRequests } from './stubs.js';

const { visits } = JSON.parse(readFileSync(new URL('./request-budget.json', import.meta.url), 'utf8'));
// The area of the test build, and a view of Explore around the routes of the catalog in `stubs.js`.
const LIBRARY = { routes: denseRoutes(visits.routes, [7.45, 47.5, 10.5, 49.85]), rides: [gpxRide([8, 48], 200)] };
const PAGES = {
  planner: { hash: '#/planner', shown: page => page.getByLabel('Find a place or ask about the route') },
  routes: { hash: '#/routes', shown: page => page.getByRole('searchbox', { name: 'Search your routes' }) },
  explore: { hash: '#/explore?view=7.8,47.96,7.92,48.02', shown: page => page.getByRole('combobox', { name: 'Say what you want' }) },
};
const SIZES = { desktop: { viewport: { width: 1366, height: 820 }, deviceScaleFactor: 1 }, phone: { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2 } };
/** A file of the build without the hash of its name. */
const unhashed = url => new URL(url).pathname.split('/').at(-1).replace(/-[\w-]{8}(\.\w+)$/, '$1');

for (const [size, use] of Object.entries(SIZES)) {
  test.describe(size, () => {
    test.use(use);
    for (const first of Object.keys(PAGES)) {
      // While the test answers the requests, the browser keeps no HTTP cache: a count is what the app asks for, never what a cache saves.
      test(`a direct visit to ${first} and two rounds through the pages ask for no more than the budget`, async ({ page }) => {
        await fill(page, '/planner.html', LIBRARY);
        const { asked, order, idle, phase } = await countRequests(page);
        const eager = new Set();
        page.on('request', request => { if (request.url().endsWith('.wasm')) eager.add(unhashed(request.url())); });
        page.on('worker', worker => eager.add(worker.url().startsWith('blob:') ? 'worker from a blob' : unhashed(worker.url())));
        /** What was asked since question `from`: the requests by kind, and of them the ones that repeat a question of the part. */
        const part = from => {
          const repeats = {};
          for (let at = from; at < asked.length; at++) if (asked.indexOf(asked[at], from) !== at) repeats[order[at]] = (repeats[order[at]] ?? 0) + 1;
          return { requests: phase(), repeats };
        };

        await page.goto(`/planner.html${PAGES[first].hash}`);
        await expect(PAGES[first].shown(page)).toBeVisible();
        await idle();
        const measured = { visit: part(0), eager: [...eager].sort(), rows: 0 };
        const before = asked.length;
        for (let round = 0; round < 2; round++) for (const name of [...Object.keys(PAGES).filter(name => name !== first), first]) {
          await page.getByRole('navigation', { name: 'Pages' }).getByRole('link', { name: name[0].toUpperCase() + name.slice(1) }).click();
          await expect(PAGES[name].shown(page)).toBeVisible();
          await idle();
          if (name === 'routes') measured.rows = Math.max(measured.rows, await page.getByRole('listitem').count());
        }
        measured.rounds = part(before);

        const limits = visits[size][first];
        console.log(`${size} ${first} ${JSON.stringify(measured)}`);
        const over = (counts, allowed) => Object.entries(counts).filter(([kind, count]) => count > (allowed?.[kind] ?? 0));
        for (const name of ['visit', 'rounds']) {
          expect(over(measured[name].requests, limits[name]), `${name}: kinds over their limit in request-budget.json (kind, count)`).toEqual([]);
          expect(over(measured[name].repeats, limits.repeats?.[name]), `${name}: kinds that repeat more questions than their limit (kind, count)`).toEqual([]);
        }
        expect(measured.eager, 'the WebAssembly modules and workers of the direct visit').toEqual(limits.eager);
        expect(measured.rows, 'mounted rows of the Routes list').toBeLessThanOrEqual(visits.rows);
      });
    }
  });
}
