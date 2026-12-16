import { expect, test } from '@playwright/test';
import { stubHosts } from './stubs.js';

const COUNT = 300;
// As `OVERSCAN` of `src/pages/routes/window.ts`.
const OVERSCAN = 5;

/** The list draws the rows that its view cuts, the overscan on each side, and the seven rows that it keeps: its two ends,
 * the selected one, the one that it last brought, and the one with the focus with the two beside it. No row is lower than
 * 104 px. */
const mostRows = viewHeight => Math.ceil(viewHeight / 104) + 1 + 2 * OVERSCAN + 7;

/** The drawn rows, and whether they fill the view of the list. */
const drawn = page => page.evaluate(() => {
  const list = document.querySelector('.list ul'), view = list.getBoundingClientRect();
  const rows = [...list.querySelectorAll(':scope > [data-id]')].map(row => ({ box: row.getBoundingClientRect(), place: Number(row.ariaPosInSet), of: Number(row.ariaSetSize) }));
  const inView = rows.filter(row => row.box.bottom > view.top && row.box.top < view.bottom);
  return {
    count: rows.length, viewHeight: view.height, places: inView.map(row => row.place), of: [...new Set(rows.map(row => row.of))],
    // Each row in the view follows the one before, the first starts at or over the top of the view, and the last ends at
    // or under its bottom unless it is the last of the list.
    filled: inView.length > 0 && inView[0].box.top <= view.top + 1 && inView.every((row, i) => !i || (row.place === inView[i - 1].place + 1 && Math.abs(row.box.top - inView[i - 1].box.bottom) < 1))
      && (inView.at(-1).box.bottom >= view.bottom - 1 || inView.at(-1).place === inView.at(-1).of),
  };
});
/** Scrolls the list to `to` px or to its end, or by `by` px from where it is. */
const scrollList = (page, to, by = 0) => page.evaluate(([to, by]) => {
  const list = document.querySelector('.list ul');
  list.scrollTop = (to === 'end' ? list.scrollHeight : to ?? list.scrollTop) + by;
}, [to, by]);
const frames = page => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));

/** A plan of two points with a drawn leg. Every seventh name has two lines in the row, so the rows differ in height. */
function plan(r, lat) {
  const name = r % 7 === 3 ? `Plan ${r} over the pass and back along the long shore of the lake` : `Plan ${r}`;
  return { id: `r${r}`, name, updatedAt: r + 1,
    trip: { mode: 'route', bike: 'road', days: 1, routeOrder: [], points: [
      { id: 'a', kind: 'start', coordinate: [8, lat], label: 'Lake' },
      { id: 'b', kind: 'finish', coordinate: [8.2, lat], label: 'Hill', leg: 'drawn', drawn: [[8, lat, 400], [8.2, lat, 409]] }] },
    summary: { line: [8, lat, 8.2, lat], heights: [400, 409], bounds: [8, lat, 8.2, lat], lengthM: 15_000, climbM: 50, highestM: 409, seconds: 3600, bike: 'road', days: 1 } };
}

/** A track of one day on a line at `lat`. Tracks on one line make a group. */
function track(r, lat) {
  const start = 1_700_000_000 + r * 86_400;
  return { key: new Date(start * 1000).toISOString().replace(/[-:]|\.\d+/g, ''), name: `Track ${r}`, source: 'file', format: 'gpx', maxHr: null, ftp: null,
    summary: { line: [8, lat, 8.2, lat], heights: [400, 409], bounds: [8, lat, 8.2, lat], lengthM: 15_000, climbM: 50, highestM: 409, seconds: 3600, bike: 'road', start, movingS: 3600 } };
}

async function seed(context, fill, values) {
  const page = await context.newPage();
  await stubHosts(page);
  await page.goto('/planner.html?cover=none');
  await page.waitForFunction(() => window.coverTest);
  await page.evaluate(fill, values);
  await page.close();
}

test('a long list of routes draws the rows near its view, and scrolling, the keys, the map, a search and Undo reach every row', async ({ context, page }) => {
  // The ten oldest plans, which end the list, lie south of the others, so a click on their line selects a row far down.
  await seed(context, async plans => { for (const plan of plans) await window.coverTest.library.addRoute(plan); },
    Array.from({ length: COUNT }, (_, r) => plan(r, r < 10 ? 48 : 48.3)));
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await stubHosts(page);
  await page.goto('/planner.html#/routes');
  const list = page.locator('.list ul'), rows = list.locator('.row');
  await expect(page.getByRole('tab', { name: `Planned ${COUNT}` })).toBeVisible();
  await expect(rows.first()).toContainText(`Plan ${COUNT - 1}`);
  await expect(page.locator('.foot')).toContainText(`${COUNT} routes`);

  // Each row tells its place in the whole list, and the height of the rows that are not drawn is no item of the list.
  await expect.poll(async () => (await drawn(page)).filled).toBe(true);
  let state = await drawn(page);
  expect(state.places[0]).toBe(1);
  expect(state.of).toEqual([COUNT]);
  expect(state.count).toBeLessThanOrEqual(mostRows(state.viewHeight));
  await expect(list.getByRole('listitem')).toHaveCount(state.count);
  expect(await list.locator(':scope > li').count()).toBeGreaterThan(state.count);
  // A picture is in a row that the view shows or touches.
  await expect.poll(() => list.locator('.thumb .cover').count()).toBeGreaterThan(0);
  expect(await list.locator('.thumb .cover').count()).toBeLessThanOrEqual(state.places.length + 2);

  // Through the whole list and back: the view is filled at each stop, and the count of rows follows the view.
  const height = await list.evaluate(node => node.scrollHeight);
  for (const share of [0.2, 0.4, 0.6, 0.8, 1, 0.5, 0]) {
    await scrollList(page, Math.round(share * height));
    await frames(page);
    state = await drawn(page);
    expect(state.filled, `filled at ${share}`).toBe(true);
    expect(state.count).toBeLessThanOrEqual(mostRows(state.viewHeight));
    if (share === 1) expect(state.places.at(-1)).toBe(COUNT);
  }
  expect(state.places[0]).toBe(1);

  // After a jump to the end, the rows over the view come with their real heights: a row in the view moves as far as
  // the list scrolls, and no further.
  await scrollList(page, 'end');
  await frames(page);
  for (let step = 0; step < 10; step++) {
    const before = await list.evaluate(node => {
      const top = node.getBoundingClientRect().top;
      window.watched = [...node.querySelectorAll(':scope > [data-id]')].find(row => row.getBoundingClientRect().top >= top);
      return window.watched.getBoundingClientRect().top;
    });
    await scrollList(page, undefined, -300);
    await frames(page);
    expect(Math.abs(await page.evaluate(() => window.watched.getBoundingClientRect().top) - before - 300), `step ${step}`).toBeLessThanOrEqual(1);
  }

  // The keys move as through a whole list. The row with the focus stays while the list scrolls away, and Tab goes on to
  // the row after it; Shift and Tab from the switch under the list go to the last row.
  const focusedPlace = () => page.evaluate(() => Number(document.activeElement.closest('li')?.ariaPosInSet));
  await scrollList(page, 0);
  await expect(rows.first()).toBeInViewport();
  await rows.first().focus();
  await page.keyboard.press('End');
  await expect(rows.last()).toBeInViewport();
  expect(await focusedPlace()).toBe(1);
  await page.keyboard.press('Tab');
  expect(await focusedPlace()).toBe(2);
  await expect(list.locator('.row:focus')).toBeInViewport({ ratio: 0.95 });
  await page.getByRole('switch', { name: 'Only in this map view' }).focus();
  for (const place of [COUNT, COUNT - 1]) {
    await page.keyboard.press('Shift+Tab');
    expect(await focusedPlace()).toBe(place);
    await expect(list.locator('.row:focus')).toBeInViewport({ ratio: 0.95 });
    await frames(page);
  }
  state = await drawn(page);
  expect(state.filled).toBe(true);
  expect(state.count).toBeLessThanOrEqual(mostRows(state.viewHeight));

  // A row that comes under the pointer while the list scrolls is the one lit row.
  await scrollList(page, 0);
  const view = await list.boundingBox();
  await page.mouse.move(view.x + view.width / 2, view.y + view.height / 2);
  await expect(list.locator('[data-hover]')).toHaveCount(1);
  for (const to of [3000, 15_000, 3100]) {
    await scrollList(page, to);
    await expect.poll(() => page.evaluate(([x, y]) => {
      const lit = [...document.querySelectorAll('.list [data-hover]')];
      return lit.length === 1 && lit[0] === document.elementFromPoint(x, y).closest('.row');
    }, [view.x + view.width / 2, view.y + view.height / 2]), { message: `lit row at ${to}` }).toBe(true);
  }
  await page.mouse.move(0, 0);

  // A click on the line of the oldest plans selects one of them: the list brings its row, and closing the card gives it
  // the focus where it is.
  await scrollList(page, 0);
  const map = page.locator('.routes-map');
  await expect(map).toHaveAttribute('data-loaded', 'true');
  /** Clicks the lowest line of the map, which the pointer finds on its way up the middle. */
  async function clickLowestLine() {
    const canvas = await map.locator('canvas').boundingBox(), x = canvas.x + canvas.width / 2;
    for (let y = canvas.y + canvas.height - 4; y > canvas.y; y -= 3) {
      await page.mouse.move(x, y);
      if (await map.locator('canvas').evaluate(node => node.style.cursor === 'pointer')) return page.mouse.click(x, y);
    }
    throw new Error('no line on the map');
  }
  await clickLowestLine();
  const card = page.locator('.selected').getByRole('region');
  await expect(card).toBeVisible();
  const current = list.locator('.row[aria-current="true"]');
  await expect(current).toBeInViewport({ ratio: 0.95 });
  expect(Number(await list.locator('li:has(.row[aria-current="true"])').getAttribute('aria-posinset'))).toBeGreaterThan(COUNT - 10);
  expect((await drawn(page)).filled).toBe(true);
  const named = name => rows.filter({ has: page.locator('.name', { hasText: new RegExp(`^${name}$`) }) });
  let chosen = await current.locator('.name').textContent();
  const at = await list.evaluate(node => node.scrollTop);
  await card.getByRole('button', { name: 'Close' }).click();
  await expect(card).toHaveCount(0);
  await expect(named(chosen)).toBeFocused();
  expect(await list.evaluate(node => node.scrollTop)).toBe(at);

  // The selected row stays drawn while the list is elsewhere, so the close button of its card finds it.
  await clickLowestLine();
  await expect(current).toBeInViewport();
  chosen = await current.locator('.name').textContent();
  await scrollList(page, 0);
  await frames(page);
  await card.getByRole('button', { name: 'Close' }).click();
  await expect(named(chosen)).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(list.locator('.row:focus')).toBeInViewport();

  // A search typed fast: the counts are of the whole list, and the rows follow the view again.
  const search = page.getByRole('searchbox');
  await search.pressSequentially('Plan 1', { delay: 5 });
  await expect(page.locator('.foot')).toContainText(`111 of ${COUNT} routes`);
  await scrollList(page, 'end');
  await frames(page);
  state = await drawn(page);
  expect(state.filled).toBe(true);
  expect(state.of).toEqual([111]);
  expect(state.places.at(-1)).toBe(111);
  // A list at its top stays there when rows come back over its first row.
  await scrollList(page, 0);
  await frames(page);
  await search.fill('');
  await expect(page.locator('.foot')).toContainText(`${COUNT} routes`);
  await frames(page);
  state = await drawn(page);
  expect(state.filled).toBe(true);
  expect(state.places[0]).toBe(1);
  expect(state.count).toBeLessThanOrEqual(mostRows(state.viewHeight));

  // Undo after a delete on the page of a route far down the list: its row comes into the view and takes the focus.
  await page.evaluate(() => { location.hash = '#/route/r5'; });
  await page.getByRole('button', { name: 'More' }).click();
  await page.getByRole('button', { name: 'Delete' }).click();
  await expect(page.locator('.foot')).toContainText(`${COUNT - 1} routes`);
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(page.locator('.foot')).toContainText(`${COUNT} routes`);
  const restored = rows.filter({ hasText: /^\s*Plan 5\s/ });
  await expect(restored).toBeFocused();
  await expect(restored).toBeInViewport({ ratio: 0.95 });
  expect(errors).toEqual([]);
});

test('Back from the page of a route or of a track brings the list to the place where the rider left it', async ({ context, page }) => {
  // The twelve newest tracks share a line, so they make one group at the start of the list once the groups are found.
  const tracks = Array.from({ length: 123 }, (_, r) => track(r, r > 110 ? 48.5 : 48 + r * 0.002));
  await seed(context, async ({ plans, tracks }) => {
    for (const plan of plans) await window.coverTest.library.addRoute(plan);
    for (const track of tracks) await window.coverTest.library.addRide(track, new Blob(['track']));
  }, { plans: Array.from({ length: COUNT }, (_, r) => plan(r, 48)), tracks });
  await stubHosts(page);
  await page.goto('/planner.html#/routes');
  const list = page.locator('.list ul'), rows = list.locator('.row');
  await expect(rows.first()).toContainText(`Plan ${COUNT - 1}`);
  /** The first row that the view shows or cuts, and where it starts under the top of the view. */
  const place = () => list.evaluate(node => {
    const top = node.getBoundingClientRect().top, row = [...node.querySelectorAll(':scope > [data-id]')].find(row => row.getBoundingClientRect().bottom > top);
    return { key: row.dataset.id, top: row.getBoundingClientRect().top - top };
  });
  /** Waits until the list is at the place `left`, to the pixel that the scroll position rounds to, and stays there when
   * the rows over the view get their real heights. */
  async function isAt(left) {
    const there = async () => { const now = await place(); return now.key === left.key && Math.abs(now.top - left.top) <= 1; };
    await expect.poll(there).toBe(true);
    await frames(page);
    expect(await there()).toBe(true);
    expect((await drawn(page)).filled).toBe(true);
  }
  /** Opens the card of the row after the row of `key`, which is whole in the view, and from the card the page of the
   * row, and comes back. */
  async function awayAndBack(key) {
    await list.locator(`:scope > [data-id="${key}"] + li .row`).click();
    await page.locator('.selected').getByRole('region').getByRole('link').first().click({ force: true });
    await expect(page).toHaveURL(/#\/(route|track)\/\w+$/);
    await page.goBack();
    await expect(page).toHaveURL(/#\/routes/);
  }

  // Far down, over rows of two heights that the list never drew, and with the first row cut by the view.
  await scrollList(page, 15_040);
  await frames(page);
  let left = await place();
  expect(left.top).toBeLessThan(0);
  expect(left.key).toMatch(/^r1\d\d$/);

  // A search that keeps this row keeps it in its place, and so does the end of the search.
  const search = page.getByRole('searchbox');
  await search.fill('Plan 1');
  await expect(page.locator('.foot')).toContainText(`111 of ${COUNT} routes`);
  await isAt(left);
  await search.fill('');
  await expect(page.locator('.foot')).toContainText(`${COUNT} routes`);
  await isAt(left);

  await awayAndBack(left.key);
  await isAt(left);

  // A list at its top comes back at its top.
  await scrollList(page, 0);
  await frames(page);
  await awayAndBack(`r${COUNT - 1}`);
  await expect(rows.first()).toContainText(`Plan ${COUNT - 1}`);
  await frames(page);
  expect(await list.evaluate(node => node.scrollTop)).toBe(0);

  // The tracks: the list has its place again after it found the group, which takes eleven rows from over the view.
  await page.getByRole('tab', { name: 'Recorded 123' }).click();
  await expect(rows.first()).toBeVisible();
  await expect.poll(async () => (await drawn(page)).of).toEqual([112]);
  await scrollList(page, 6000);
  await frames(page);
  left = await place();
  expect(left.key).toMatch(/^ride:/);
  await awayAndBack(left.key);
  await expect(rows.first()).toBeVisible();
  await expect.poll(async () => (await drawn(page)).of).toEqual([112]);
  await isAt(left);
});

test('a long list of tracks on a phone: the rows near the view, a group at its end, and Undo', async ({ context, page }) => {
  // One track a day on its own line, and before them three tracks on one line, which make a group at the end of the list.
  const tracks = Array.from({ length: 123 }, (_, r) => track(r, 48 + Math.max(0, r - 2) * 0.002));
  await seed(context, async tracks => { for (const track of tracks) await window.coverTest.library.addRide(track, new Blob(['track'])); }, tracks);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.setViewportSize({ width: 390, height: 844 });
  await stubHosts(page);
  await page.goto('/planner.html#/routes/recorded');
  const list = page.locator('.list ul'), rows = list.locator('.row');
  await expect(page.getByRole('tab', { name: 'Recorded 123' })).toBeVisible();
  // 120 tracks and the group, once the groups are found.
  await expect(rows.first()).toContainText('Track 122');
  await expect.poll(async () => (await drawn(page)).of).toEqual([121]);
  await expect.poll(async () => (await drawn(page)).filled).toBe(true);
  let state = await drawn(page);
  expect(state.count).toBeLessThanOrEqual(mostRows(state.viewHeight));

  // The list scrolls in its own box, and the page with it stays where it is.
  await scrollList(page, 'end');
  await frames(page);
  state = await drawn(page);
  expect(state.filled).toBe(true);
  expect(state.places.at(-1)).toBe(121);
  expect(state.count).toBeLessThanOrEqual(mostRows(state.viewHeight));
  expect(await page.evaluate(() => scrollY)).toBe(0);

  // The group opens to its tracks and closes to the whole list.
  await list.getByRole('button', { name: '3 tracks ›' }).click();
  await expect(rows).toHaveText([/Track 2/, /Track 1/, /Track 0/]);
  await expect(list.locator(':scope > li')).toHaveCount(3);
  await page.getByRole('button', { name: '‹ All tracks' }).click();
  await expect.poll(async () => (await drawn(page)).of).toEqual([121]);

  // Undo after a delete on the page of a track far down the list. On a phone the key is in the menu.
  await page.evaluate(key => { location.hash = `#/track/${key}`; }, tracks[10].key);
  await page.getByRole('button', { name: 'More' }).click();
  await page.getByRole('button', { name: 'Delete' }).click();
  await expect(page.getByRole('tab', { name: 'Recorded 122' })).toBeVisible();
  await page.getByRole('button', { name: 'Undo' }).click();
  const restored = rows.filter({ hasText: /^\s*Track 10\s/ });
  await expect(restored).toBeFocused();
  await expect(restored).toBeInViewport();
  expect(errors).toEqual([]);
});
