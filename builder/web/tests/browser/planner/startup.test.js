import { readFile } from 'node:fs/promises';
import { expect, test } from '@playwright/test';
import { CORS_PREFLIGHT, drawn, respond } from './stubs.js';

// The planner starts with neither the builder core nor TrailView. The core loads at a GPX import, and the renderer at
// the binoculars or at a cover that a hardware adapter can render. The page of a route loads the core at an export.

/** The kinds of code that the page fetches, by their content and not their hashed names: `wasm` for a WebAssembly
 * module, `wgsl` for a script with shaders. `settled` waits for the answers to the requests made so far, and fails
 * when it cannot read a script. */
function fetchedCode(page) {
  const kinds = [], reads = [];
  page.on('request', request => reads.push(request.response().then(async response => {
    const type = response?.headers()['content-type'] ?? '';
    if (type.includes('wasm')) kinds.push('wasm');
    else if (type.includes('javascript') && /@(vertex|fragment|compute)\b/.test(await response.text())) kinds.push('wgsl');
  })));
  return { kinds, settled: () => Promise.all(reads) };
}

/** Whether the cover job stored a map picture, or a failed try at one, for `id`: it does that after it chose no renderer. */
const mapTried = (page, id) => page.evaluate(id => new Promise((resolve, reject) => {
  const open = indexedDB.open('obc-library');
  open.onerror = () => reject(open.error);
  open.onsuccess = () => {
    const get = open.result.transaction('covers').objectStore('covers').get(id);
    get.onerror = () => reject(get.error);
    get.onsuccess = () => { open.result.close(); resolve(Boolean(get.result?.map)); };
  };
}), id);

/** Stores `record` as the active route through the test page of a cover, so the planner opens it. */
async function seed(page, record) {
  await page.route(url => url.hostname !== '127.0.0.1', route => {
    if (route.request().method() === 'OPTIONS') return route.fulfill(CORS_PREFLIGHT);
    const response = respond(route.request());
    return response ? route.fulfill(response) : route.abort();
  });
  await page.goto('/planner.html?cover=none');
  await page.waitForFunction(() => window.coverTest);
  await page.evaluate(async record => {
    await window.coverTest.library.saveRoute(record);
    await window.coverTest.library.setState('active', record.id);
  }, record);
}

const twoDays = {
  id: 'two', name: 'Two days', updatedAt: 0, summary: null,
  trip: {
    mode: 'trip', bike: 'touring', days: 2, daysSet: true, routeOrder: ['night-1'], points: [
      drawn('start', 'start', 8, 400, 400), drawn('night-1', 'night', 8.1, 400, 600, { night: 1, label: 'Inn' }), drawn('finish', 'finish', 8.2, 600, 400),
    ],
  },
};
const gpx = name => ({ name, mimeType: 'application/gpx+xml',
  buffer: Buffer.from('<gpx><trk><name>north ride</name><trkseg><trkpt lat="47" lon="8"/><trkpt lat="47.01" lon="8.02"/></trkseg></trk></gpx>') });

test('a drawn route opens, changes and saves with no core or shaders, and a GPX import loads the core again after a failed load', async ({ page }) => {
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await seed(page, twoDays);
  const code = fetchedCode(page);
  await page.goto('/planner.html#/planner');
  await expect(page.getByRole('heading', { name: 'Two days', exact: true })).toBeVisible();
  await expect(page.locator('main')).toHaveAttribute('aria-busy', 'false');
  const days = page.getByRole('group', { name: 'Number of days' });
  await days.getByRole('button', { name: 'One day more' }).click();
  await expect(days).toContainText('3 days');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(days).toContainText('2 days');
  await page.getByRole('button', { name: 'Redo', exact: true }).click();
  const save = page.locator('.trip-bar .save > button');
  await save.click();
  await expect(save).toHaveAccessibleName('Saved');
  await code.settled();
  expect(code.kinds).toEqual([]);

  const importGpx = async () => {
    const chooser = page.waitForEvent('filechooser');
    await page.getByRole('button', { name: 'More', exact: true }).click();
    await page.getByRole('button', { name: 'Import GPX or plan…', exact: true }).click();
    await (await chooser).setFiles([gpx('north.gpx')]);
  };
  const library = page.getByRole('region', { name: 'My routes', exact: true });
  await page.route('**/*.wasm', route => route.abort('internetdisconnected'));
  await importGpx();
  await expect(library.getByRole('alert')).toHaveText('The GPX reader did not load. Check the connection, then import again.');
  await expect(page.getByRole('heading', { name: 'Two days', exact: true })).toBeVisible();
  await page.unroute('**/*.wasm');
  await importGpx();
  await page.getByRole('button', { name: "Keep the file's line", exact: true }).click();
  await expect(page.getByRole('heading', { name: 'north ride', exact: true })).toBeVisible();
  await code.settled();
  expect(code.kinds).toEqual(['wasm']);
  expect(errors).toEqual([]);
});

test('the page of a route loads the core at its first export, and again after a failed load', async ({ page }) => {
  await seed(page, twoDays);
  const code = fetchedCode(page);
  await page.goto('/planner.html#/route/two');
  const item = name => page.locator('menu').getByRole('button', { name, exact: true });
  const open = page.getByRole('button', { name: 'Share or export' });
  await open.click();
  await expect(item('Export GPX track')).toBeEnabled();
  await code.settled();
  expect(code.kinds).toEqual([]);

  await page.route('**/*.wasm', route => route.abort('internetdisconnected'));
  await item('Export GPX track').click();
  await expect(page.getByText('The export did not load. Check the connection, then export again.')).toBeVisible();
  await page.unroute('**/*.wasm');
  for (const [name, file, start] of [['Export GPX track', 'Two days.gpx', '<?xml'], ['Export FIT course', 'Two days.fit', '.FIT']]) {
    await open.click();
    const [saved] = await Promise.all([page.waitForEvent('download'), item(name).click()]);
    expect(saved.suggestedFilename()).toBe(file);
    expect((await readFile(await saved.path())).toString('latin1')).toContain(start);
  }
  await expect(page.getByText('The export did not load.')).toHaveCount(0);
  await code.settled();
  expect(code.kinds).toEqual(['wasm']);
});

test('a library of routes with a software adapter loads no renderer and asks for no device', async ({ page }) => {
  // A software adapter, as Chromium's SwiftShader gives it; the page counts the checks and the device requests.
  await page.addInitScript(() => Object.defineProperty(Navigator.prototype, 'gpu', {
    configurable: true,
    get: () => ({
      getPreferredCanvasFormat: () => 'bgra8unorm',
      requestAdapter: async () => {
        window.adapters = (window.adapters ?? 0) + 1;
        return { info: { isFallbackAdapter: true, vendor: 'google', architecture: 'swiftshader', description: '' },
          requestDevice: async () => { window.devices = (window.devices ?? 0) + 1; throw new Error('No device in this test.'); } };
      },
    }),
  }));
  const ring = Array.from({ length: 12 }, (_, i) => [8.1 + 0.05 * Math.cos(i * Math.PI / 6), 48 + 0.035 * Math.sin(i * Math.PI / 6)]);
  await seed(page, { id: 'loop', name: 'Loop', updatedAt: 0, trip: {}, summary: {
    line: ring.flat(), heights: ring.map(() => null), bounds: [8.05, 47.965, 8.15, 48.035], lengthM: 22_000, climbM: 0, highestM: null, seconds: 4000,
    bike: 'road', days: 1 } });
  const code = fetchedCode(page);
  await page.goto('/planner.html#/routes');
  // The card of the selected route asks for its cover at once; a row asks only once it is near the view.
  await page.getByRole('button', { name: /^Loop/ }).click();
  await expect.poll(() => mapTried(page, 'loop')).toBe(true);
  await code.settled();
  expect([code.kinds, await page.evaluate(() => [window.adapters, window.devices ?? 0])]).toEqual([[], [1, 0]]);
});
