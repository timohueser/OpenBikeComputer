import { logical } from './objects.js';
import { expect, test } from '@playwright/test';
import { CORS_PREFLIGHT, respond } from './stubs.js';

/** The marks of the place tile of `stubs.js`: a fountain alone, and two restaurants on one spot. */
test('a mark opens the popup of its place, or a list of its places, under the pins and the popup; a pin stands in for its place', async ({ page }) => {
  const tiles = [];
  await page.route(url => url.hostname !== '127.0.0.1', route => {
    const request = route.request();
    const path = logical(new URL(request.url()));
    if (path.startsWith('/places/')) tiles.push([path, request.headers().range.startsWith('bytes=0-')]);
    if (request.method() === 'OPTIONS') return route.fulfill(CORS_PREFLIGHT);
    const response = respond(request);
    return response ? route.fulfill(response) : route.abort();
  });
  await page.goto('/planner.html#/planner');
  // The quiet icons show from zoom 16; the map starts at zoom 7. With reduced motion, a zoom step takes no time; the
  // rest of the journey has the motion of a rider.
  await page.emulateMedia({ reducedMotion: 'reduce' });
  for (let i = 0; i < 9; i++) await page.getByRole('button', { name: 'Zoom in' }).click();
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  const marks = page.getByRole('group', { name: 'Places on the map' });
  const popup = page.getByRole('dialog', { name: 'Map details' });
  const fountain = marks.getByRole('button', { name: 'Town fountain, Fountain' });
  await expect(fountain).toBeVisible();

  // The directory covers both 11/1075/705 and 706. Only 706 has a body.
  expect(tiles).toEqual([['/places/9-268-176.pmtiles', true], ['/places/9-268-176.pmtiles', false]]);

  // The keyboard reaches the marks inside the map, north to south and west to east, and not the café in the margin.
  const restaurants = marks.getByRole('button', { name: '2 places, Food' });
  const tap = marks.getByRole('button', { name: 'Square tap, Water tap' });
  await page.locator('.maplibregl-canvas').focus();
  await page.keyboard.press('Tab');
  await expect(tap).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(restaurants).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(fountain).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(fountain).toBeFocused();
  const centre = async locator => { const { x, y, width, height } = await locator.boundingBox(); return [x + width / 2, y + height / 2]; };
  const over = ([x, y], selector) => page.evaluate(([x, y, selector]) => !!document.elementFromPoint(x, y)?.closest(selector), [x, y, selector]);

  // A pin takes the place of the mark that opened its popup, so Escape gives the focus to the map.
  await page.keyboard.press('Enter');
  await expect(popup).toContainText('Town fountain');
  await expect(fountain).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(page.locator('.maplibregl-canvas')).toBeFocused();

  await fountain.click();
  await expect(popup).toContainText('Town fountain');
  const order = await marks.evaluate(root => ({
    beforePin: !!(root.compareDocumentPosition(document.querySelector('.planner-map-pin')) & Node.DOCUMENT_POSITION_FOLLOWING),
    beforePopup: !!(root.compareDocumentPosition(document.querySelector('.maplibregl-popup')) & Node.DOCUMENT_POSITION_FOLLOWING),
    isolation: getComputedStyle(root).isolation,
  }));
  expect(order).toEqual({ beforePin: true, beforePopup: true, isolation: 'isolate' });
  // The pin of the chosen place takes the place of its mark.
  const pin = page.getByRole('button', { name: 'Town fountain', exact: true });
  await expect(pin).toBeVisible();
  await expect(fountain).toHaveCount(0);

  const list = page.getByRole('dialog', { name: 'Places here' });
  // The list draws over the tap. The pin of the open place takes the popup back from the list.
  await restaurants.click();
  await expect(list).toBeVisible();
  expect(await over(await centre(tap), '.maplibregl-popup')).toBe(true);
  await pin.focus();
  await page.keyboard.press('Enter');
  await expect(popup).toContainText('Town fountain');
  await expect(list).toHaveCount(0);

  // Escape gives the focus back to the opener of the list, also when the popup of the place comes back.
  await restaurants.click();
  await expect(list.getByRole('button', { name: /^Bistro/ })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(popup).toContainText('Town fountain');
  await expect(restaurants).toBeFocused();

  await restaurants.click();
  await expect(list.getByRole('listitem')).toHaveCount(2);
  await list.getByRole('button', { name: /^Pizzeria/ }).click();
  await expect(popup).toContainText('Pizzeria');
  // The chosen place leaves the count of its group, and the fountain has its mark again.
  const bistro = marks.getByRole('button', { name: 'Bistro, Restaurant' });
  await expect(bistro).toBeVisible();
  await expect(restaurants).toHaveCount(0);
  await expect(fountain).toBeVisible();

  // The pointer on a kind previews its highlight, a click keeps it, and a second click ends it.
  await page.getByRole('button', { name: 'Highlight places' }).click();
  const kinds = page.getByRole('dialog', { name: 'Highlight places' });
  const water = kinds.getByRole('button', { name: 'Water' }), food = kinds.getByRole('button', { name: 'Food' });
  const title = kinds.getByRole('heading', { name: 'Highlight places' });
  await expect(marks.locator('.disc')).toHaveCount(0);
  await water.hover();
  await expect(fountain).toHaveClass(/disc/);
  await expect(water).toHaveAttribute('aria-pressed', 'false');
  await title.hover();
  await expect(marks.locator('.disc')).toHaveCount(0);
  await water.click();
  await title.hover();
  await expect(fountain).toHaveClass(/disc/);
  await expect(bistro).not.toHaveClass(/disc/);
  await food.click();
  await title.hover();
  await expect(bistro).toHaveClass(/disc/);
  await expect(fountain).not.toHaveClass(/disc/);
  await expect(water).toHaveAttribute('aria-pressed', 'false');
  await food.click();
  await title.hover();
  await expect(marks.locator('.disc')).toHaveCount(0);
  await expect(bistro).toBeVisible();
});
