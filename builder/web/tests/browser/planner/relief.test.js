import { logical, tileZoom } from './objects.js';
import { expect, test } from '@playwright/test';
import { CORS_PREFLIGHT, stubHosts } from './stubs.js';

test('2D relief waits for detail, reads only visible products and never falls back to heights', async ({ page }) => {
  const tiles = [], errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.setViewportSize({ width: 390, height: 844 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await stubHosts(page);
  await page.route(url => /^\/(shade|contours|terrain)\//.test(logical(url)), route => {
    const [, kind] = logical(new URL(route.request().url())).split('/');
    const z = tileZoom(route.request());
    if (z === undefined) return route.fallback();
    tiles.push([kind, z]);
    return kind === 'shade' ? route.fulfill({ ...CORS_PREFLIGHT, status: 500 }) : route.fallback();
  });
  const button = name => page.getByRole('button', { name, exact: true });
  const toggle = async () => {
    await button('Map settings').click();
    await button('Contours').click();
    await page.keyboard.press('Escape');
  };
  await page.goto('/planner.html#/planner');
  await toggle();
  expect(tiles).toEqual([]);
  for (let i = 0; i < 5; i++) await button('Zoom in').click();
  await expect.poll(() => tiles).toContainEqual(['shade', 12]);
  expect(tiles.every(([kind]) => kind === 'shade')).toBe(true);
  await toggle();
  await expect.poll(() => tiles).toContainEqual(['contours', 12]);
  await button('Zoom in').click();
  await button('Zoom in').click();
  await page.locator('.map-area canvas').first().click();
  await expect(button('Start here')).toBeVisible();
  expect(tiles.every(([kind, z]) => kind !== 'terrain' && z >= 10 && z <= 12)).toBe(true);
  await expect(page.getByText('Some map data could not load.', { exact: false })).toHaveCount(0);
  expect(errors).toEqual([]);
});
