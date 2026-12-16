import { expect, test } from '@playwright/test';
import { CORS_PREFLIGHT, stubHosts } from './stubs.js';

test('2D relief waits for detail, reads only visible products and never falls back to heights', async ({ page }) => {
  const tiles = [], errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.setViewportSize({ width: 390, height: 844 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await stubHosts(page);
  await page.route(/tiles\.test\/(shade|contours|terrain)\//, route => {
    const [, kind, z] = new URL(route.request().url()).pathname.split('/');
    tiles.push([kind, Number(z)]);
    return route.fulfill({ ...CORS_PREFLIGHT, status: kind === 'shade' ? 500 : 204 });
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
