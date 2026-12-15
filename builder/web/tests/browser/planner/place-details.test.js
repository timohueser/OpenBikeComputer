import { expect, test } from '@playwright/test';
import { CORS_PREFLIGHT, respond } from './stubs.js';

const CORS = CORS_PREFLIGHT.headers;

/** The marks of the place tile of `stubs.js`: the fountain is `n3` and the water tap `n5`. */
test('a place of the map opens at once while its details wait, and late or failed details change no selection', async ({ page }) => {
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  /** The details requests that wait, by the source of their place. An answer names its place in a website. */
  const held = new Map();
  await page.route(url => url.hostname !== '127.0.0.1', route => {
    const request = route.request();
    if (request.method() === 'OPTIONS') return route.fulfill(CORS_PREFLIGHT);
    const source = request.url().endsWith('/query') && request.postDataJSON().source;
    if (source) {
      // A request that the page stopped has no one to answer.
      const answer = response => route.fulfill({ headers: CORS, ...response }).catch(() => {});
      return void held.set(source, {
        release: () => answer({ json: { type: 'places', results: [{ source, name: source, kind: 'fountain', lon: 8.975, lat: 48.6887, website: `https://${source}.example` }] } }),
        fail: () => answer({ status: 500, json: { error: 'down' } }),
      });
    }
    const response = respond(request);
    return response ? route.fulfill(response) : route.abort();
  });
  const take = async source => {
    await expect.poll(() => held.has(source)).toBe(true);
    const request = held.get(source);
    held.delete(source);
    return request;
  };
  await page.goto('/planner.html#/planner');
  // The quiet icons show from zoom 16. With reduced motion, a zoom step takes no time.
  await page.emulateMedia({ reducedMotion: 'reduce' });
  for (let i = 0; i < 9; i++) await page.getByRole('button', { name: 'Zoom in' }).click();
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  const marks = page.getByRole('group', { name: 'Places on the map' });
  const popup = page.getByRole('dialog', { name: 'Map details' });
  const fountain = marks.getByRole('button', { name: 'Town fountain, Fountain' }), tap = marks.getByRole('button', { name: 'Square tap, Water tap' });

  // The popup has the name and the keys of the place before any answer.
  await fountain.click();
  await expect(popup).toContainText('Town fountain');
  await expect(popup.getByRole('button', { name: 'Start here' })).toBeEnabled();
  const first = await take('n3');

  // A key opens the next place while the details of the first wait; the late answer of the first shows nowhere.
  await tap.focus();
  await page.keyboard.press('Enter');
  await expect(popup).toContainText('Square tap');
  await expect(popup.getByRole('button', { name: 'Start here' })).toBeEnabled();
  const second = await take('n5');
  first.release();
  second.release();
  await expect(popup.getByRole('link')).toHaveText('n5.example');
  await expect(popup).toContainText('Square tap');

  // Details that fail leave the place and its keys, with a line that says so.
  await page.keyboard.press('Escape');
  await fountain.click();
  (await take('n3')).fail();
  await expect(popup).toContainText('Place details are unavailable.');
  await expect(popup).toContainText('Town fountain');
  await expect(popup.getByRole('button', { name: 'Start here' })).toBeEnabled();

  // The popup closes while a request waits, and the answer opens nothing.
  await page.keyboard.press('Escape');
  await fountain.click();
  const late = await take('n3');
  await page.keyboard.press('Escape');
  await expect(popup).toHaveCount(0);
  late.release();
  await fountain.click();
  await expect(popup).toContainText('Town fountain');
  await expect(popup.getByRole('link')).toHaveCount(0);
  expect(errors).toEqual([]);
});
