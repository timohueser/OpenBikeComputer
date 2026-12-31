import { logical } from './objects.js';
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { expect, test } from '@playwright/test';
import { CORS_PREFLIGHT, respond } from './stubs.js';

const CORS = CORS_PREFLIGHT.headers;
const FREIBURG = { name: 'Freiburg', kind: 'city', lon: 7.85, lat: 47.99, west: 7.8, south: 47.96, east: 7.92, north: 48.02, region: 'Testland' };
const CELL = '9-267-177', LOOK = '1|0715-1000|960|640', SET = '0123456789abcdef';
/** The collections of the page in their order, each with the facts that put a hike in it and in no other. */
const SHELVES = [['By the water', { water_pct: 50 }], ['Easy walks', {}], ['Ridge walks', { ridge_m: 1500, ridge_longest_m: 800 }], ['Forest trails', { canopy_pct: 80 }]];
const udeg = points => points.map(point => point.map(value => Math.round(value * 1e6)))
  .flatMap((point, i, all) => i ? [point[0] - all[i - 1][0], point[1] - all[i - 1][1]] : point);
/** Four loops for each collection, so each has a shelf of three cards. Each loop has a cover. */
const HIKES = SHELVES.flatMap(([title], shelf) => Array.from({ length: 4 }, (_, i) => {
  const lon = 7.82 + 0.02 * i, lat = 47.97 + 0.01 * shelf;
  const line_udeg = udeg([[lon, lat], [lon + 0.004, lat + 0.002], [lon + 0.002, lat + 0.004], [lon, lat]]);
  return { id: 1 + shelf * 4 + i, kind: 'hiking', name: `${title} ${i + 1}`, rank: 1, loop: true, length_m: 3000, ascent_m: 100, descent_m: 100, hardest: title === 'Easy walks' ? 0 : 1,
    cells: [CELL], line_udeg, via: [1, 2], profile_m: Array.from({ length: 31 }, (_, at) => 400 + 6 * Math.min(at, 30 - at)),
    key: createHash('sha256').update(`${LOOK}|${line_udeg.join(',')}`).digest('hex').slice(0, 16) };
}));
const FACTS = { format: 1, places: {}, routes: Object.fromEntries(HIKES.map(hike =>
  [hike.id, { paved_pct: 10, big_road_pct: 0, water_pct: 0, canopy_pct: 0, ...SHELVES[Math.floor((hike.id - 1) / 4)][1] }])) };
const POINTS = { x: [100, 860, 480, 100], y: [100, 300, 540, 100], eye: [140, 140, 140, 140] };
// A real cover at a quarter of its size: the page decodes it.
const IMAGE = await readFile(new URL('../../../src/lib/covers/testdata/cover.webp', import.meta.url));

/** Answers the catalog, the facts and the route pictures of `HIKES`, and the rest as `stubs.js`. `asked` gets the path of each
 * cover file that the page asks for. With `held`, each cover image waits there for its `release` or its `fail`. */
function stub(page, asked, held) {
  return page.route(url => url.hostname !== '127.0.0.1', route => {
    const request = route.request(), pathname = logical(new URL(request.url()));
    const json = body => route.fulfill({ headers: CORS, json: body });
    if (request.method() === 'OPTIONS') return route.fulfill(CORS_PREFLIGHT);
    if (request.url().endsWith('/query')) return json({ type: 'places', request: { type: 'place' }, results: [FREIBURG] });
    if (pathname.startsWith('/route-pictures/')) {
      const path = pathname.slice('/route-pictures/'.length);
      if (path === 'manifest.json') return json({ format: 1, set: SET, look: LOOK, months: { '07': '0715-1000' }, default_month: '07', credits: ['© Test terrain'] });
      if (path === `sets/${SET}/cells/${CELL}.json`) return json({ format: 1, routes: Object.fromEntries(HIKES.map(hike => [hike.id, hike.key])) });
      if (!HIKES.some(hike => path.startsWith(`covers/${hike.id}/${hike.key}`))) return route.fulfill({ headers: CORS, status: 404 });
      asked.push(path);
      if (path.endsWith('.json')) return json(POINTS);
      // A load that the page stopped has no one to answer.
      const answer = response => route.fulfill({ headers: CORS, ...response }).catch(() => {});
      if (!held) return answer({ contentType: 'image/webp', body: IMAGE });
      return void held.push({ path, release: () => answer({ contentType: 'image/webp', body: IMAGE }), fail: () => answer({ status: 500 }) });
    }
    const activity = /^\/routes\/tiles\/(hiking|bicycle|mtb)\//.exec(pathname)?.[1];
    if (activity && pathname.includes('/9-')) return json({ format: 1, routes: pathname.endsWith(`/hiking/${CELL}.json`) ? HIKES.map(({ key, ...hike }) => hike) : [] });
    if (pathname === `/routes/tiles/facts/${CELL}.json`) return json(FACTS);
    const response = respond(request);
    return response ? route.fulfill(response) : route.abort();
  });
}

/** Counts the cover bitmaps that the page holds open: a cover is the only WebP that the page decodes itself. */
const countBitmaps = page => page.addInitScript(() => {
  const make = window.createImageBitmap;
  window.openCovers = 0;
  window.createImageBitmap = async (source, ...rest) => {
    const bitmap = await make(source, ...rest);
    if (source instanceof Blob && source.type === 'image/webp') {
      const close = bitmap.close.bind(bitmap);
      window.openCovers++;
      bitmap.close = () => { window.openCovers--; close(); };
    }
    return bitmap;
  };
});
const openCovers = page => page.evaluate(() => window.openCovers);

const list = page => page.locator('.cards > .list ul');
/** `NEAR` of `CollectionShelf.svelte`: a card is near from this far above and below the view. */
const NEAR_PX = 100;
/** The names of the cards of the shelves: those near the list and the screen and in their row of cards, those that show a
 * picture, and those whose picture is a cover. */
const cards = page => list(page).evaluate((list, margin) => {
  const meets = (box, other) => box.right > other.left && box.left < other.right && box.bottom + margin > other.top && box.top - margin < other.bottom;
  const screen = { left: 0, top: 0, right: innerWidth, bottom: innerHeight }, near = [], pictured = [], covered = [];
  for (const card of list.querySelectorAll('.previews .row')) {
    const box = card.getBoundingClientRect(), name = card.querySelector('strong').textContent;
    if ([list.getBoundingClientRect(), card.parentElement.getBoundingClientRect(), screen].every(clip => meets(box, clip))) near.push(name);
    if (card.querySelector('.picture .cover')) pictured.push(name);
    if (card.querySelector('.picture canvas')) covered.push(name);
  }
  return { near, pictured, covered };
}, NEAR_PX);
/** Waits until the cards near the view, and no others, show a cover and hold an open bitmap; gives their names. */
async function settled(page) {
  await expect(async () => {
    const { near, covered } = await cards(page);
    expect(covered).toEqual(near);
    expect(await openCovers(page)).toBe(near.length);
  }).toPass({ timeout: 15_000 });
  return (await cards(page)).near;
}
const rowImage = name => { const hike = HIKES.find(hike => hike.name === name); return `covers/${hike.id}/${hike.key}-0715-1000-row.webp`; };
const fullImage = name => rowImage(name).replace('-row', '');
const shelfCard = (page, name) => list(page).locator('.row', { hasText: name });
const images = asked => asked.filter(path => path.endsWith('.webp'));

async function open(page, asked, held) {
  await countBitmaps(page);
  await stub(page, asked, held);
  await page.goto('/planner.html#/explore');
  await page.getByRole('combobox', { name: 'Say what you want' }).fill('Freiburg');
  await page.getByRole('option', { name: /^Freiburg/ }).click();
  await expect(page.locator('.cards > .list h2')).toHaveText(SHELVES.map(([title]) => title));
}
/** Waits until each card near the view waits for its cover image in `held`; gives the names of the cards. */
async function loading(page, held) {
  let near;
  await expect(async () => {
    ({ near } = await cards(page));
    expect(near.length).toBeGreaterThan(0);
    expect(held).toHaveLength(near.length);
  }).toPass({ timeout: 15_000 });
  return near;
}
/** Scrolls the list alone: a wheel at the end of the list on a phone scrolls the page on. */
const scrollList = (page, top) => list(page).evaluate((list, top) => list.scrollTo({ top, behavior: 'instant' }), top);

// The window of a laptop shows two shelves, and the third is a few pixels under them. A small phone shows two shelves with two
// cards each, and the third is two wheel steps under them.
for (const [device, viewport, deviceScaleFactor, still] of [['a laptop', { width: 1366, height: 820 }, 1, 9], ['a phone', { width: 360, height: 740 }, 2, 4]]) {
  test.describe(device, () => {
    test.use({ viewport, deviceScaleFactor });
    test(`on ${device}, the shelves load the covers of the cards near the view, and a scroll to the end and back holds no other`, async ({ page }) => {
      const asked = [];
      await open(page, asked);
      const first = await settled(page);
      expect(first).toHaveLength(still);
      // One image and one points file for each card near the view, of the 12 cards.
      expect(images(asked).sort()).toEqual(first.map(rowImage).sort());
      expect(asked).toHaveLength(2 * still);
      // Each card shows its line before its cover, and without one.
      expect((await cards(page)).pictured).toHaveLength(12);
      const boxes = () => list(page).locator('.picture').evaluateAll(pictures => pictures.map(picture => [picture.offsetWidth, picture.offsetHeight]));
      const sizes = await boxes();

      await scrollList(page, 10_000);
      const last = await settled(page);
      expect(last).toContain('Forest trails 1');
      expect(last).not.toContain('By the water 1');
      await scrollList(page, 0);
      expect(await settled(page)).toEqual(first);
      expect(await boxes()).toEqual(sizes);

      if (device === 'a phone') {
        // The page scrolls as well: a card more than `NEAR_PX` over the screen holds no cover.
        const { y, height } = await shelfCard(page, 'By the water 1').boundingBox(), over = y + height + 1.5 * NEAR_PX;
        await page.evaluate(top => scrollBy({ top, behavior: 'instant' }), over);
        expect(await settled(page)).not.toContain('By the water 1');
        await page.evaluate(top => scrollBy({ top, behavior: 'instant' }), -over);
        // The third card of a shelf loads its cover when its row of cards shows it.
        expect(first).not.toContain('By the water 3');
        await list(page).locator('.previews').first().evaluate(row => row.scrollTo({ left: row.scrollWidth, behavior: 'instant' }));
        expect(await settled(page)).toContain('By the water 3');
      }
      // The shelves go with a search that finds nothing, and their bitmaps with them.
      await page.getByRole('radio', { name: 'Cycling' }).click();
      await expect(list(page)).toHaveCount(0);
      await expect.poll(() => openCovers(page)).toBe(0);
    });
  });
}

test.describe('a laptop', () => {
  test.use({ viewport: { width: 1366, height: 820 } });

  test('a card that leaves the view, or whose shelf goes, before its cover comes stops its load and opens no bitmap', async ({ page }) => {
    const asked = [], held = [], stopped = [];
    page.on('requestfailed', request => stopped.push(new URL(request.url()).pathname.slice('/route-pictures/'.length)));
    await open(page, asked, held);
    const first = await loading(page, held);
    await scrollList(page, 10_000);
    const gone = first.filter(name => name.startsWith('By the water'));
    await expect.poll(() => images(stopped).sort()).toEqual(gone.map(rowImage).sort());
    // The shelves go with a search that finds nothing: each load that still waits stops.
    await page.getByRole('radio', { name: 'Cycling' }).click();
    await expect(list(page)).toHaveCount(0);
    await expect.poll(() => images(stopped).sort()).toEqual(images(asked).sort());
    while (held.length) held.pop().release();
    await page.getByRole('radio', { name: 'Hiking' }).click();
    await loading(page, held);
    expect(await openCovers(page)).toBe(0);
  });

  test('a card of a shelf opens at once and closes at once while its cover waits, and a late or a failed cover changes no selection', async ({ page }) => {
    // A card rises 6 px as it opens: without the motion, its box is final as soon as it shows.
    await page.emulateMedia({ reducedMotion: 'reduce' });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    const asked = [], held = [];
    const take = async path => {
      await expect.poll(() => held.some(one => one.path === path)).toBe(true);
      return held.splice(held.findIndex(one => one.path === path), 1)[0];
    };
    await open(page, asked, held);
    await loading(page, held);
    while (held.length) held.pop().release();
    const still = await settled(page);
    const card = name => page.getByRole('region', { name });
    const back = page.getByRole('button', { name: 'Back to results' });

    // The card has its name, its figures, its line and its key before any answer for its cover.
    await shelfCard(page, 'By the water 1').click();
    const water = card('By the water 1');
    await expect(water.getByRole('link', { name: 'By the water 1' })).toBeVisible();
    await expect(water).toContainText(/3\.0\s?km/);
    await expect(water.getByRole('button', { name: 'Plan this route' })).toBeEnabled();
    await expect(water.locator('.cover svg')).toBeVisible();
    const waterCover = await take(fullImage('By the water 1'));

    // The next card comes while the cover of the first still waits. Its own cover comes late and moves nothing.
    await back.click();
    await expect(water).toHaveCount(0);
    await shelfCard(page, 'Easy walks 2').click();
    const easy = card('Easy walks 2');
    await expect(easy.getByRole('button', { name: 'Plan this route' })).toBeEnabled();
    const easyCover = await take(fullImage('Easy walks 2'));
    const box = await easy.boundingBox();
    easyCover.release();
    waterCover.release();
    await expect(easy.locator('.cover canvas')).toBeVisible();
    expect(await easy.boundingBox()).toEqual(box);
    await expect(water).toHaveCount(0);

    // A card that closes does not wait for its cover, and the cover that comes after opens nothing.
    await back.click();
    await shelfCard(page, 'By the water 2').click();
    const late = await take(fullImage('By the water 2'));
    await page.keyboard.press('Escape');
    await expect(card('By the water 2')).toHaveCount(0);
    late.release();
    expect(await settled(page)).toEqual(still);
    await expect(page.locator('.cards > .details')).toHaveCount(0);

    // A cover that fails leaves the card with its line and its key.
    await shelfCard(page, 'By the water 1').click();
    (await take(fullImage('By the water 1'))).fail();
    await expect(water.locator('.cover svg')).toBeVisible();
    await expect(water.locator('.cover canvas')).toHaveCount(0);
    await expect(water.getByRole('button', { name: 'Plan this route' })).toBeEnabled();
    expect(errors).toEqual([]);
  });
});

test.describe('a phone', () => {
  test.use({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2 });

  test('the selected card holds its cover in a shelf that does not show it', async ({ page }) => {
    const asked = [];
    await open(page, asked);
    expect(await settled(page)).not.toContain('By the water 3');
    // The line of the third card of the first shelf, on the map under the list.
    await page.getByRole('button', { name: 'Show map' }).click();
    await expect(page.locator('.routes-map')).toHaveAttribute('data-loaded', 'true');
    await expect(page).toHaveURL(/view=/);
    const [west, south, east, north] = new URL(page.url()).hash.match(/view=([-\d.,]+)/)[1].split(',').map(Number);
    const box = await page.locator('.routes-map canvas').boundingBox(), y = latitude => Math.log(Math.tan(Math.PI / 4 + latitude * Math.PI / 360));
    await page.mouse.click(box.x + (7.864 - west) / (east - west) * box.width, box.y + (y(north) - y(47.972)) / (y(north) - y(south)) * box.height);
    await expect(page.getByRole('region', { name: 'By the water 3' })).toBeVisible();
    // Its row of cards still cuts the card off.
    await expect(shelfCard(page, 'By the water 3').locator('.picture canvas')).toBeAttached();
    expect((await cards(page)).near).not.toContain('By the water 3');
  });
});
