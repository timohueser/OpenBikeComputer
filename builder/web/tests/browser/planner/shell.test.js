import { expect, test } from '@playwright/test';
import { stubHosts } from './stubs.js';

async function start(page, path) {
  // A GPU without an adapter: the TrailView window opens with its notice in a headless browser.
  await page.addInitScript(() => Object.defineProperty(Navigator.prototype, 'gpu', {
    configurable: true,
    get: () => ({ requestAdapter: async () => null, getPreferredCanvasFormat: () => 'bgra8unorm' }),
  }));
  await stubHosts(page);
  await page.goto(path);
  await expect(page.locator('.maplibregl-canvas')).toBeVisible();
  await expect(page.getByRole('navigation', { name: 'Pages' }).getByRole('link', { name: 'Planner' })).toHaveAttribute('aria-current', 'page');
}

test('a change of the hash closes an open window of the planner', async ({ page }) => {
  await start(page, '/planner.html#/planner');
  await page.getByRole('button', { name: 'Drag onto the map to open TrailView' }).click();
  const map = await page.locator('.maplibregl-canvas').boundingBox();
  await page.mouse.click(map.x + map.width / 2, map.y + map.height / 2);
  const view = page.getByRole('dialog', { name: 'TrailView' });
  await expect(view).toBeVisible();
  await page.evaluate(() => { location.hash = '#/device'; });
  await expect(view).toHaveCount(0);
  await expect(page.getByRole('navigation', { name: 'Pages' }).getByRole('link', { name: 'Device' })).toHaveAttribute('aria-current', 'page');
  await page.getByRole('link', { name: 'Planner' }).click();
  await expect(page.locator('.maplibregl-canvas')).toBeVisible();
});

test('a focused tab that the narrow top bar cuts scrolls into the bar', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 640 });
  await start(page, '/planner.html#/planner');
  const nav = page.getByRole('navigation', { name: 'Pages' });
  const tab = nav.getByRole('link').last();
  // The bar scrolls by whole pixels and the words are not, so a box may stand out by a fraction of one.
  const right = box => Math.round(box.x + box.width);
  const [rest, cut] = [await nav.boundingBox(), await tab.boundingBox()];
  expect(cut.x).toBeLessThan(rest.x + rest.width);
  expect(right(cut)).toBeGreaterThan(right(rest));
  await tab.focus();
  const [bar, shown] = [await nav.boundingBox(), await tab.boundingBox()];
  expect(Math.round(shown.x)).toBeGreaterThanOrEqual(Math.round(bar.x));
  expect(right(shown) + 4).toBeLessThanOrEqual(right(bar));
});

test('the planner credits open and close in place even when the text wraps', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await start(page, '/planner.html#/planner');
  const credits = page.locator('.maplibregl-ctrl-attrib');
  const text = credits.locator('.maplibregl-ctrl-attrib-inner');
  await expect(credits).toHaveClass(/maplibregl-compact( |$)/);
  await expect(text).toBeHidden();
  const button = credits.getByLabel('Toggle attribution');
  await button.hover();
  await expect(text).toBeHidden();
  const box = await button.boundingBox();
  await button.click();
  await expect(text).toBeVisible();
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await expect(text).toBeHidden();
});

test.describe('TrailView on a touch phone', () => {
  test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });

  test('the hint follows the input and tapping the map opens TrailView', async ({ page }) => {
    await start(page, '/planner.html#/planner');
    const binoculars = page.getByRole('button', { name: 'Drag onto the map to open TrailView' });
    const hint = page.getByRole('status').filter({ hasText: 'TrailView' });
    await binoculars.press('Enter');
    await expect(hint).toContainText('Enter opens the map centre');
    await hint.getByRole('button', { name: 'Cancel' }).tap();
    await expect(hint).toHaveCount(0);
    await binoculars.tap();
    await expect(hint).toHaveText(/^Tap the map for TrailView\s*Cancel$/);
    await page.locator('.maplibregl-canvas').tap();
    await expect(page.getByRole('dialog', { name: 'TrailView' })).toBeVisible();
  });
});
