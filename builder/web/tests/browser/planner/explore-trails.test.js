import { logical } from './objects.js';
import { expect, test } from '@playwright/test';
import { CORS_PREFLIGHT, respond } from './stubs.js';

const CORS = CORS_PREFLIGHT.headers;
const FREIBURG = { name: 'Freiburg', kind: 'city', lon: 7.85, lat: 47.99, west: 7.8, south: 47.96, east: 7.92, north: 48.02, region: 'Testland' };
/** The zoom 7 cell of the far file around Freiburg, and the zoom 9 cell of the stages. */
const FAR_CELL = '7-66-44', CELL = '9-267-177';
const udeg = points => points.map(point => point.map(value => Math.round(value * 1e6)))
  .flatMap((point, i, all) => i ? [point[0] - all[i - 1][0], point[1] - all[i - 1][1]] : point);
/** Three trails of two stages that cross the town from west to east. The catalog of `stubs.js` has none of their stages. */
const TRAILS = ['Höhenweg', 'Mittelweg', 'Talweg'].map((name, i) => {
  const id = 700 + 100 * i, lat = 47.975 + 0.012 * i, entry = { id, kind: 'hiking', name, rank: 3, loop: false, length_m: 9000, ascent_m: 300, hardest: 1, stage_count: 2 };
  return {
    entry: { ...entry, far_udeg: [udeg([[7.82, lat], [7.86, lat + 0.004], [7.9, lat]])] },
    record: { ...entry, descent_m: 250, cells: [CELL], trail_profile_m: Array.from({ length: 201 }, (_, at) => 400 + at),
      parts: [{ id: id + 1, stage: 1, length_m: 4000, ascent_m: 120, end_m: 4000, cells: [CELL] },
        { id: id + 2, stage: 2, length_m: 5000, end_m: 9000, missing: true, start_udeg: [7_860_000, 47_980_000], end_udeg: [7_900_000, 47_980_000] }] },
  };
});
const idOf = name => TRAILS.find(trail => trail.entry.name === name).entry.id;

/** Answers the far file of `TRAILS`, and the rest as `stubs.js`. Each trail record file waits in `held` for its `release`,
 * its `fail` or its `missing`. */
function stub(page, held) {
  return page.route(url => url.hostname !== '127.0.0.1', route => {
    const request = route.request(), pathname = logical(new URL(request.url()));
    const json = body => route.fulfill({ headers: CORS, json: body });
    if (request.method() === 'OPTIONS') return route.fulfill(CORS_PREFLIGHT);
    if (request.url().endsWith('/query')) return json({ type: 'places', request: { type: 'place' }, results: [FREIBURG] });
    if (pathname === `/routes/tiles/trails/${FAR_CELL}.json`) return json({ format: 1, tolerance_m: 50, trails: TRAILS.map(trail => trail.entry) });
    const trail = TRAILS.find(trail => pathname === `/routes/tiles/long/${trail.entry.id}.json`);
    if (trail) {
      return void held.push({ id: trail.entry.id, release: () => json({ format: 1, routes: [trail.record] }),
        fail: () => route.fulfill({ headers: CORS, status: 500 }), missing: () => route.fulfill({ headers: CORS, status: 404 }) });
    }
    const response = respond(request);
    return response ? route.fulfill(response) : route.abort();
  });
}

test.use({ viewport: { width: 1366, height: 820 } });

test('a long trail opens at once and closes at once while its record waits, and a late, a reversed or a failed record changes no selection', async ({ page }) => {
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  const held = [];
  /** The waiting record file of the trail `name`, taken out of `held`. */
  const take = async name => {
    await expect.poll(() => held.some(one => one.id === idOf(name))).toBe(true);
    return held.splice(held.findIndex(one => one.id === idOf(name)), 1)[0];
  };
  await stub(page, held);
  await page.goto('/planner.html#/explore');
  await page.getByRole('combobox', { name: 'Say what you want' }).fill('Freiburg');
  await page.getByRole('option', { name: /^Freiburg/ }).click();
  await page.getByRole('tab', { name: /^Long trails/ }).click();
  const row = name => page.locator('.cards > .list .row', { hasText: name });
  const card = name => page.getByRole('region', { name });
  const stages = page.getByRole('button', { name: 'Plan these stages' });
  await expect(page.locator('.cards > .list .row')).toHaveText(TRAILS.map(trail => new RegExp(trail.entry.name)));
  expect(held).toEqual([]);

  // The card has the name, the link to the page of the trail, the figures and the line of the far file before its record.
  await row('Höhenweg').click();
  const high = card('Höhenweg');
  await expect(high.getByRole('link', { name: 'Höhenweg' })).toHaveAttribute('href', `#/trail/${idOf('Höhenweg')}`);
  await expect(high).toContainText(/9\.0\s?km/);
  await expect(high).toContainText('One way');
  await expect(high.locator('.cover svg')).toBeVisible();
  await expect(stages).toHaveCount(0);
  const highRecord = await take('Höhenweg');

  // The next trail takes the card while the first record waits. Its own record comes first; the record of the first comes
  // last and changes nothing.
  await row('Mittelweg').press('Enter');
  await expect(high).toHaveCount(0);
  const middle = card('Mittelweg');
  await expect(middle).toContainText(/9\.0\s?km/);
  (await take('Mittelweg')).release();
  await expect(stages).toBeEnabled();
  await expect(middle).toContainText('Stage 1');
  highRecord.release();
  await expect(middle).toBeVisible();
  await expect(high).toHaveCount(0);
  // The record that came for the other card is there when that card opens again.
  await row('Höhenweg').click();
  await expect(high).toContainText('Stage 1');
  expect(held).toEqual([]);

  // A card that closes does not wait for its record, and the record that fails after opens nothing and says nothing.
  await row('Talweg').click();
  const valley = card('Talweg');
  await expect(valley).toBeVisible();
  const first = await take('Talweg');
  await valley.getByRole('button', { name: 'Close' }).click();
  await expect(valley).toHaveCount(0);
  await first.fail();
  await expect(row('Talweg')).not.toHaveAttribute('aria-current', 'true');
  await expect(page.locator('.selected')).toHaveCount(0);
  await expect(page.getByRole('alert')).toHaveCount(0);

  // A record that the release does not have leaves the card with what the far file says.
  await row('Talweg').click();
  (await take('Talweg')).missing();
  await expect(valley.getByRole('alert')).toHaveText('The trail could not load.');
  await expect(valley.getByRole('link', { name: 'Talweg' })).toBeVisible();
  await expect(valley).toContainText(/9\.0\s?km/);
  await expect(stages).toHaveCount(0);
  expect(errors).toEqual([]);
});
